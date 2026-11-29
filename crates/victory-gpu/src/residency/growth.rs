//! A soft admission budget for NEW optional allocations, not a cap on the
//! game or its required submissions. Already-allocated slices remain usable.
//! Claims share one lock in the caller and charge the same 32 ms snapshot,
//! so several workers cannot each spend all of its reported free memory.
const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
const SAMPLE_MS: u64 = 32;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Refusal {
    Counters,
    Physical,
    Commit,
}

pub(super) struct Budget {
    sampled_at: Option<u64>,
    headroom: Option<(u64, u64)>,
    charged: u64,
}

impl Budget {
    pub(super) const fn new() -> Self {
        Self {
            sampled_at: None,
            headroom: None,
            charged: 0,
        }
    }

    /// Zero bytes is a preflight only. Pool blocks and individual allocations
    /// must call again with their real byte size immediately before creation.
    /// Failed allocations conservatively keep their charge until the next
    /// sample. Counters unavailable: defer optional growth and retry later.
    pub(super) fn admit(
        &mut self,
        now: u64,
        bytes: u64,
        bake: bool,
        read: impl FnOnce() -> Option<(u64, u64)>,
    ) -> Result<(), Refusal> {
        if self
            .sampled_at
            .is_none_or(|at| now.saturating_sub(at) >= SAMPLE_MS)
        {
            self.headroom = read();
            self.sampled_at = Some(now);
            self.charged = 0;
        }
        let (physical, commit) = self.headroom.ok_or(Refusal::Counters)?;
        let charged = self.charged.checked_add(bytes).ok_or(Refusal::Commit)?;
        let physical_reserve = if bake { 256 * MIB } else { 2 * GIB };
        let commit_reserve = if bake { 256 * MIB } else { GIB };
        if physical
            .checked_sub(charged)
            .is_none_or(|n| n < physical_reserve)
        {
            return Err(Refusal::Physical);
        }
        if commit
            .checked_sub(charged)
            .is_none_or(|n| n < commit_reserve)
        {
            return Err(Refusal::Commit);
        }
        self.charged = charged;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_pool_block_must_fit_beyond_both_reserves() {
        let block = 64 * MIB;
        let mut budget = Budget::new();
        assert_eq!(
            budget.admit(0, block, false, || Some((2 * GIB + block - 1, 8 * GIB))),
            Err(Refusal::Physical)
        );
        assert_eq!(
            budget.admit(32, block, false, || Some((8 * GIB, GIB + block - 1))),
            Err(Refusal::Commit)
        );
        assert_eq!(
            budget.admit(64, block, false, || Some((2 * GIB + block, GIB + block))),
            Ok(())
        );
    }

    #[test]
    fn a_large_individual_request_cannot_spend_the_reserve() {
        let mut budget = Budget::new();
        assert_eq!(
            budget.admit(0, 4 * GIB, false, || Some((5 * GIB, 20 * GIB))),
            Err(Refusal::Physical)
        );
        assert_eq!(
            budget.admit(32, 4 * GIB, false, || Some((20 * GIB, 4 * GIB))),
            Err(Refusal::Commit)
        );
    }

    #[test]
    fn preflight_is_free_and_repeated_claims_share_the_snapshot() {
        let mut budget = Budget::new();
        let block = 64 * MIB;
        assert_eq!(
            budget.admit(0, 0, false, || Some((2 * GIB + block, 8 * GIB))),
            Ok(())
        );
        assert_eq!(
            budget.admit(1, block, false, || panic!("sampled twice")),
            Ok(())
        );
        assert_eq!(
            budget.admit(31, 1, false, || panic!("sampled too soon")),
            Err(Refusal::Physical)
        );
        assert_eq!(
            budget.admit(32, block, false, || Some((2 * GIB + block, 8 * GIB))),
            Ok(())
        );
    }

    #[test]
    fn refusal_does_not_spend_the_remaining_budget() {
        let mut budget = Budget::new();
        assert_eq!(
            budget.admit(0, 128 * MIB, false, || Some((2 * GIB + 64 * MIB, 8 * GIB))),
            Err(Refusal::Physical)
        );
        assert_eq!(
            budget.admit(1, 64 * MIB, false, || panic!("cached")),
            Ok(())
        );
    }

    #[test]
    fn unavailable_counters_defer_and_recovery_is_sampled() {
        let mut budget = Budget::new();
        assert_eq!(budget.admit(0, MIB, false, || None), Err(Refusal::Counters));
        assert_eq!(
            budget.admit(1, 0, false, || panic!("cached")),
            Err(Refusal::Counters)
        );
        assert_eq!(
            budget.admit(32, MIB, false, || Some((8 * GIB, 8 * GIB))),
            Ok(())
        );
    }

    #[test]
    fn overflow_and_tiny_headroom_refuse_instead_of_wrapping() {
        let mut budget = Budget::new();
        assert_eq!(
            budget.admit(0, u64::MAX, false, || Some((u64::MAX, u64::MAX))),
            Err(Refusal::Physical)
        );
        assert_eq!(
            budget.admit(32, 1, false, || Some((0, 0))),
            Err(Refusal::Physical)
        );
    }

    #[test]
    fn simultaneous_workers_cannot_spend_the_same_free_block() {
        let budget = std::sync::Mutex::new(Budget::new());
        let barrier = std::sync::Barrier::new(4);
        let granted = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    barrier.wait();
                    if budget
                        .lock()
                        .unwrap()
                        .admit(0, 64 * MIB, false, || Some((2 * GIB + 64 * MIB, 8 * GIB)))
                        .is_ok()
                    {
                        granted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
        });
        assert_eq!(granted.load(std::sync::atomic::Ordering::Relaxed), 1);
    }
}
