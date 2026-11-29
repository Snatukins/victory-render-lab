//! Bounded reuse of empty CPU vectors after a command list has finished.
//! This cache never keeps elements or changes command order.

pub(super) const PER_LIST_BYTES: usize = 16 << 10;

pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_DEFERRED_REUSE").is_some_and(|v| v == "1"))
}

pub(super) struct Budget {
    remaining: usize,
}

impl Budget {
    pub(super) fn new(bytes: usize) -> Self {
        Self { remaining: bytes }
    }

    /// Drop every element. Retain the allocation only when its complete
    /// capacity fits the remaining budget. Large vectors are freed whole;
    /// no shrinking or allocation is done on the reset path. Allocator
    /// metadata is outside this payload budget.
    pub(super) fn take<T>(&mut self, source: &mut Vec<T>) -> Vec<T> {
        let mut values = std::mem::take(source);
        let size = std::mem::size_of::<T>();
        let keep = size != 0
            && values.capacity().checked_mul(size).is_some_and(|bytes| {
                if bytes > self.remaining {
                    return false;
                }
                self.remaining -= bytes;
                true
            });
        if keep {
            values.clear();
            values
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    struct Held(Arc<AtomicUsize>);
    impl Drop for Held {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn reused_capacity_keeps_no_recorded_resources_alive() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut source: Vec<_> = (0..8).map(|_| Held(dropped.clone())).collect();
        let capacity = source.capacity();
        let mut budget = Budget::new(capacity * std::mem::size_of::<Held>());
        let reused = budget.take(&mut source);
        assert_eq!(dropped.load(Ordering::Relaxed), 8);
        assert!(source.is_empty());
        assert_eq!(source.capacity(), 0);
        assert!(reused.is_empty());
        assert_eq!(reused.capacity(), capacity);
        assert_eq!(budget.remaining, 0);
    }

    #[test]
    fn oversized_buffers_are_freed_without_using_smaller_buffers_budget() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut large: Vec<_> = (0..8).map(|_| Held(dropped.clone())).collect();
        let mut budget = Budget::new(4);
        assert_eq!(budget.take(&mut large).capacity(), 0);
        assert_eq!(dropped.load(Ordering::Relaxed), 8);
        assert_eq!(budget.remaining, 4);
        let mut small = vec![1u8; 4];
        assert_eq!(budget.take(&mut small).capacity(), 4);
        assert_eq!(budget.remaining, 0);
    }

    #[test]
    fn multiple_vectors_share_one_budget_and_count_capacity_not_length() {
        let mut first = Vec::<u64>::with_capacity(16);
        first.push(1);
        let mut second = vec![2u8; 64];
        let mut third = vec![3u8; 1];
        let bytes = first.capacity() * 8 + second.capacity();
        let mut budget = Budget::new(bytes);
        assert_eq!(budget.take(&mut first).capacity(), 16);
        assert_eq!(budget.take(&mut second).capacity(), 64);
        assert_eq!(budget.take(&mut third).capacity(), 0);
        assert_eq!(budget.remaining, 0);
    }

    #[test]
    fn zero_budget_empty_and_zero_sized_elements_are_conservative() {
        let mut budget = Budget::new(0);
        let mut occupied = vec![0u8; 32];
        assert_eq!(budget.take(&mut occupied).capacity(), 0);
        assert_eq!(budget.take(&mut Vec::<u8>::new()).capacity(), 0);
        let mut zeros = vec![(); 100];
        assert!(budget.take(&mut zeros).is_empty());
        assert_eq!(budget.remaining, 0);
    }

    #[test]
    fn repeated_resets_release_each_generation_without_growing_capacity() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut values = Vec::with_capacity(32);
        let capacity = values.capacity();
        for generation in 0..100 {
            values.extend((0..32).map(|_| Held(dropped.clone())));
            let mut budget = Budget::new(capacity * std::mem::size_of::<Held>());
            values = budget.take(&mut values);
            assert!(values.is_empty());
            assert_eq!(values.capacity(), capacity);
            assert_eq!(dropped.load(Ordering::Relaxed), (generation + 1) * 32);
        }
    }
}
