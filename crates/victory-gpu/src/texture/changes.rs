//! Versions of live staging ranges, updated only by overlapping completions.
//! No global event history expires and readers never lock the range index.
//! Registration lifetime follows staging; notifications acquire no staging locks.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type Key = (usize, u64);
type Link = Option<Box<Node>>;
struct Node {
    key: Key,
    end: usize,
    max_end: usize,
    priority: u64,
    version: Arc<AtomicU64>,
    left: Link,
    right: Link,
}
impl Node {
    fn update(&mut self) {
        self.max_end = self
            .end
            .max(self.left.as_ref().map_or(0, |n| n.max_end))
            .max(self.right.as_ref().map_or(0, |n| n.max_end));
    }
}
fn priority(mut n: u64) -> u64 {
    n = n.wrapping_add(0x9e3779b97f4a7c15);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d049bb133111eb);
    n ^ (n >> 31)
}
fn split(root: Link, key: Key) -> (Link, Link) {
    let Some(mut n) = root else {
        return (None, None);
    };
    if n.key < key {
        let (a, b) = split(n.right.take(), key);
        n.right = a;
        n.update();
        (Some(n), b)
    } else {
        let (a, b) = split(n.left.take(), key);
        n.left = b;
        n.update();
        (a, Some(n))
    }
}
fn insert(root: Link, mut node: Box<Node>) -> Link {
    let Some(mut n) = root else { return Some(node) };
    if node.priority > n.priority {
        (node.left, node.right) = split(Some(n), node.key);
        node.update();
        Some(node)
    } else {
        if node.key < n.key {
            n.left = insert(n.left.take(), node);
        } else {
            n.right = insert(n.right.take(), node);
        }
        n.update();
        Some(n)
    }
}
fn merge(a: Link, b: Link) -> Link {
    match (a, b) {
        (None, b) => b,
        (a, None) => a,
        (Some(mut a), Some(mut b)) => {
            if a.priority > b.priority {
                a.right = merge(a.right.take(), Some(b));
                a.update();
                Some(a)
            } else {
                b.left = merge(Some(a), b.left.take());
                b.update();
                Some(b)
            }
        }
    }
}
fn remove(root: Link, key: Key) -> Link {
    let Some(mut n) = root else { return None };
    if key == n.key {
        return merge(n.left.take(), n.right.take());
    }
    if key < n.key {
        n.left = remove(n.left.take(), key);
    } else {
        n.right = remove(n.right.take(), key);
    }
    n.update();
    Some(n)
}
fn notify(root: &Link, start: usize, end: usize, counts: &mut [u64; 2]) {
    let Some(n) = root.as_ref().filter(|n| n.max_end > start) else {
        return;
    };
    counts[0] += 1;
    notify(&n.left, start, end, counts);
    if n.key.0 < end {
        if n.end > start {
            n.version.fetch_add(1, Ordering::Release);
            counts[1] += 1;
        }
        notify(&n.right, start, end, counts);
    }
}
struct Index {
    root: Link,
    next: u64,
    live: u64,
}
impl Index {
    const fn new() -> Self {
        Self {
            root: None,
            next: 0,
            live: 0,
        }
    }
    fn add(&mut self, start: usize, len: usize) -> Option<(Key, Arc<AtomicU64>)> {
        let end = start.saturating_add(len);
        if end <= start {
            return None;
        }
        self.next += 1;
        self.live += 1;
        let key = (start, self.next);
        let version = Arc::new(AtomicU64::new(0));
        self.root = insert(
            self.root.take(),
            Box::new(Node {
                key,
                end,
                max_end: end,
                priority: priority(self.next),
                version: version.clone(),
                left: None,
                right: None,
            }),
        );
        Some((key, version))
    }
    fn forget(&mut self, key: Key) {
        self.root = remove(self.root.take(), key);
        self.live -= 1;
    }
    fn written(&self, start: usize, len: usize) -> [u64; 2] {
        let end = start.saturating_add(len);
        let mut counts = [0; 2];
        if end > start {
            notify(&self.root, start, end, &mut counts);
        }
        counts
    }
}
static INDEX: Mutex<Index> = Mutex::new(Index::new());
#[cfg(feature = "diagnostics")]
static STATS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_TEXTURE_GENERATIONS").is_some_and(|v| v == "1"))
}

/// This token cannot outlive staging. The index owns only the atomic version;
/// removing an index node never drops another token or acquires a staging lock.
pub(super) struct Registration {
    key: Key,
    version: Arc<AtomicU64>,
}
impl Registration {
    pub(super) fn since(&self, before: u64) -> (u64, bool) {
        let now = self.version.load(Ordering::Acquire);
        #[cfg(feature = "diagnostics")]
        {
            STATS[1].fetch_add(1, Ordering::Relaxed);
            STATS[2].fetch_add(u64::from(now != before), Ordering::Relaxed);
        }
        (now, now != before)
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        INDEX
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forget(self.key);
    }
}
pub(super) fn track(start: usize, len: usize) -> Option<Registration> {
    if !on() {
        return None;
    }
    let (key, version) = INDEX
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .add(start, len)?;
    Some(Registration { key, version })
}
/// Only normal completed-storage and mapped-view paths call this, never VEH.
pub(crate) fn note(start: usize, len: usize) {
    if !on() || len == 0 {
        return;
    }
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    let counts = INDEX
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .written(start, len);
    #[cfg(feature = "diagnostics")]
    {
        STATS[0].fetch_add(1, Ordering::Relaxed);
        STATS[3].fetch_add(counts[1], Ordering::Relaxed);
        STATS[4].fetch_add(counts[0], Ordering::Relaxed);
        // Accumulate nanoseconds before conversion; sub-microsecond calls count.
        STATS[5].fetch_add(
            began.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
            Ordering::Relaxed,
        );
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = counts;
}
#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    let [events, checks, wakes, notified, visited, nanos] =
        std::array::from_fn(|i| STATS[i].swap(0, Ordering::Relaxed));
    if events + checks != 0 {
        let live = INDEX.lock().unwrap_or_else(|e| e.into_inner()).live;
        tracing::info!(
            events,
            checks,
            wakes,
            notified,
            visited,
            live,
            event_ms = nanos as f64 / 1e6,
            "texture range generations (interval; no expired-history wakeups)"
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_writes_never_expire_a_registered_version() {
        let mut i = Index::new();
        let (_, a) = i.add(100, 8).unwrap();
        for n in 0..100_000 {
            assert_eq!(i.written(1000 + n * 8, 4)[1], 0);
        }
        assert_eq!(a.load(Ordering::Acquire), 0);
        assert_eq!(i.written(100, 4)[1], 1);
        assert_eq!(a.load(Ordering::Acquire), 1);
    }
    #[test]
    fn aliases_nested_ranges_and_reused_addresses_have_independent_lifetimes() {
        let mut i = Index::new();
        let (ka, a) = i.add(100, 100).unwrap();
        let (_, b) = i.add(120, 10).unwrap();
        let (_, c) = i.add(100, 100).unwrap();
        assert_eq!(i.written(125, 1)[1], 3);
        assert_eq!(i.written(130, 1)[1], 2);
        assert_eq!(a.load(Ordering::Acquire), 2);
        assert_eq!(b.load(Ordering::Acquire), 1);
        i.forget(ka);
        let (_, next) = i.add(100, 100).unwrap();
        assert_eq!(next.load(Ordering::Acquire), 0);
        assert_eq!(i.written(125, 1)[1], 3);
        assert_eq!(a.load(Ordering::Acquire), 2);
        assert_eq!(c.load(Ordering::Acquire), 3);
        assert_eq!(next.load(Ordering::Acquire), 1);
    }
    #[test]
    fn interval_index_matches_an_exhaustive_oracle_after_removals() {
        let mut i = Index::new();
        let mut entries = Vec::new();
        for n in 0..1200usize {
            let start = (priority(n as u64) % 8192) as usize;
            let len = 1 + (priority(n as u64 + 2) % 1024) as usize;
            let (key, v) = i.add(start, len).unwrap();
            entries.push((key, start, len, v, 0u64));
        }
        for n in 0..600usize {
            if n % 3 == 0 {
                let e = entries.remove((n * 7) % entries.len());
                i.forget(e.0);
            }
            let start = (priority(n as u64 + 10000) % 10000) as usize;
            let len = 1 + (priority(n as u64) % 64) as usize;
            let mut expected = 0;
            for (_, at, size, v, seen) in &mut entries {
                if *at < start + len && start < *at + *size {
                    *seen += 1;
                    expected += 1;
                }
                assert_eq!(
                    v.load(Ordering::Acquire),
                    *seen - u64::from(*at < start + len && start < *at + *size)
                );
            }
            assert_eq!(i.written(start, len)[1], expected);
            for (_, _, _, v, seen) in &entries {
                assert_eq!(v.load(Ordering::Acquire), *seen);
            }
        }
        for e in entries {
            i.forget(e.0);
        }
        assert_eq!(i.live, 0);
        assert!(i.root.is_none());
    }
    #[test]
    fn snapshot_does_not_consume_a_concurrent_completion() {
        let mut i = Index::new();
        let (_, v) = i.add(100, 8).unwrap();
        i.written(100, 8);
        let read_version = v.load(Ordering::Acquire);
        let i = std::sync::Arc::new(i);
        let copy = i.clone();
        std::thread::spawn(move || {
            copy.written(100, 8);
        })
        .join()
        .unwrap();
        assert_eq!(read_version, 1);
        assert_eq!(v.load(Ordering::Acquire), 2);
    }
    #[test]
    fn half_open_empty_and_saturating_ranges_do_not_wrap() {
        let mut i = Index::new();
        assert!(i.add(1, 0).is_none());
        let (_, a) = i.add(100, 8).unwrap();
        assert_eq!(i.written(108, 8)[1], 0);
        assert_eq!(i.written(99, 1)[1], 0);
        assert_eq!(i.written(100, 0)[1], 0);
        let (_, v) = i.add(usize::MAX - 8, 32).unwrap();
        assert_eq!(i.written(usize::MAX - 2, 32)[1], 1);
        assert_eq!(v.load(Ordering::Acquire), 1);
        assert_eq!(a.load(Ordering::Acquire), 0);
    }
}
