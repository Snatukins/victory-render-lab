//! Recording-time coverage of refreshes within one title-write epoch.
//! Remember only bytes already requested, never holes or other shadows.
use super::ByCopy;

const MAX_RANGES: usize = 16;

#[derive(Default)]
pub(super) struct Coverage {
    copies: ByCopy<Vec<(usize, usize)>>,
}
impl Coverage {
    /// True if the original refresh must still be recorded in its original
    /// position. A contained request can reuse earlier coverage; a request
    /// with even one new byte is recorded whole, without hoisting it.
    pub(super) fn request(&mut self, copy: usize, from: usize, len: usize) -> bool {
        let Some(to) = from.checked_add(len).filter(|&to| from < to) else {
            return true; // Preserve the existing handling of unusual ranges.
        };
        let ranges = self.copies.entry(copy).or_default();
        let first = ranges.partition_point(|&(_, end)| end < from);
        if ranges
            .get(first)
            .is_some_and(|&(start, end)| start <= from && to <= end)
        {
            return false;
        }
        let mut begin = from;
        let mut end = to;
        let mut last = first;
        while let Some(&(a, b)) = ranges.get(last) {
            if a > end {
                break;
            }
            begin = begin.min(a);
            end = end.max(b);
            last += 1;
        }
        if first == last && ranges.len() == MAX_RANGES {
            // Bounded cache: forget old coverage instead of widening across
            // a gap. Forgetting only causes extra refreshes, never omissions.
            ranges.clear();
            ranges.push((from, to));
        } else {
            ranges.splice(first..last, [(begin, end)]);
        }
        true
    }
    pub(super) fn clear(&mut self) {
        self.copies.clear();
    }
}

pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_REFRESH_COVERAGE").is_some_and(|s| s == "1"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contained_ranges_and_adjacent_coverage_are_reused_without_holes() {
        let mut c = Coverage::default();
        assert!(c.request(1, 100, 100));
        assert!(!c.request(1, 110, 10));
        assert!(c.request(1, 220, 20));
        assert!(c.request(1, 200, 20));
        assert!(!c.request(1, 100, 140));
        assert!(c.request(1, 90, 151));
        assert!(!c.request(1, 90, 151));
    }
    #[test]
    fn different_copies_and_title_write_epochs_are_independent() {
        let mut c = Coverage::default();
        assert!(c.request(1, 100, 100));
        assert!(c.request(2, 100, 100));
        c.clear();
        assert!(c.request(1, 100, 100));
    }
    #[test]
    fn overflow_empty_and_bounded_cache_keep_conservative_behavior() {
        let mut c = Coverage::default();
        assert!(c.request(1, usize::MAX - 2, 4));
        assert!(c.request(1, 100, 0));
        for n in 0..MAX_RANGES + 10 {
            assert!(c.request(1, n * 8, 4));
        }
        assert!(c.copies[&1].len() <= MAX_RANGES);
        assert!(c.request(1, 0, 8)); // The gap must never be fabricated.
    }
    #[test]
    fn randomized_skips_have_complete_prior_byte_coverage() {
        let mut c = Coverage::default();
        let mut known = [[false; 1024]; 4];
        let mut seed = 0x145b7a19u32;
        for n in 0..40_000 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let copy = (seed & 3) as usize;
            let from = ((seed >> 2) % 1000) as usize;
            let len = 1 + ((seed >> 16) as usize % (1024 - from));
            if n % 127 == 0 {
                c.clear();
                known = [[false; 1024]; 4];
            }
            if c.request(copy, from, len) {
                known[copy][from..from + len].fill(true);
            } else {
                assert!(known[copy][from..from + len].iter().all(|&v| v));
            }
        }
    }
    #[test]
    #[ignore = "recording-time coverage benchmark; no gameplay"]
    fn overlapping_refresh_recording_cost() {
        use std::{collections::HashSet, hint::black_box, time::Instant};
        type Exact = HashSet<
            (usize, usize, usize),
            std::hash::BuildHasherDefault<super::super::AddressHash>,
        >;
        let requests: Vec<_> = (0..14_000usize)
            .map(|i| {
                let copy = i % 64;
                if i < 64 {
                    (copy, copy * 65536, 65536)
                } else {
                    (copy, copy * 65536 + ((i / 64 * 32) % 65024), 256)
                }
            })
            .collect();
        let mut times = [Vec::new(), Vec::new()];
        let mut recorded = [0, 0];
        for _ in 0..21 {
            let mut exact = Exact::default();
            let began = Instant::now();
            recorded[0] = requests
                .iter()
                .filter(|&&r| exact.insert(black_box(r)))
                .count();
            times[0].push(began.elapsed().as_nanos());
            let mut coverage = Coverage::default();
            let began = Instant::now();
            recorded[1] = requests
                .iter()
                .filter(|&&(key, from, len)| coverage.request(black_box(key), from, len))
                .count();
            times[1].push(began.elapsed().as_nanos());
        }
        for t in &mut times {
            t.sort_unstable();
        }
        assert_eq!(recorded, [14000, 64]);
        eprintln!(
            "14,000 overlapping refresh requests: exact {:.3} ms ({} steps), coverage {:.3} ms ({} steps); helper-only synthetic measurement",
            times[0][10] as f64 / 1e6,
            recorded[0],
            times[1][10] as f64 / 1e6,
            recorded[1]
        );
    }
}
