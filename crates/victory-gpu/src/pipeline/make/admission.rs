//! Admission applies only before a worker claims speculative pipeline work.
//! It cannot cancel a driver call or free an already-created pipeline.
use std::time::{Duration, Instant};

pub(super) const RESAMPLE: Duration = Duration::from_millis(250);

pub(super) struct EarlyMemoryGate {
    checked: Option<Instant>,
    sample: Option<(u64, u64)>,
    paused: bool,
}

impl EarlyMemoryGate {
    pub(super) const fn new() -> Self {
        Self {
            checked: None,
            sample: None,
            paused: false,
        }
    }

    pub(super) fn paused(&self) -> bool {
        self.paused
    }

    pub(super) fn sample(&self) -> Option<(u64, u64)> {
        self.sample
    }

    /// Share the residency policy: pause at <=3 GiB physical or <=4 GiB
    /// commit headroom; resume only at >=5 GiB physical AND >=6 GiB commit.
    /// Read failure pauses optional work, while demand remains eligible.
    pub(super) fn allows(
        &mut self,
        now: Instant,
        read: impl FnOnce() -> Option<(u64, u64)>,
    ) -> bool {
        if self
            .checked
            .is_none_or(|at| now.saturating_duration_since(at) >= RESAMPLE)
        {
            self.sample = read();
            self.paused = self.sample.is_none_or(|(physical, commit)| {
                crate::residency::next_pressure(self.paused, physical, commit)
            });
            self.checked = Some(now);
        }
        !self.paused
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GIB: u64 = 1 << 30;

    #[test]
    fn either_reserve_pauses_and_both_must_recover() {
        for low in [(3 * GIB, 10 * GIB), (10 * GIB, 4 * GIB)] {
            let mut gate = EarlyMemoryGate::new();
            let now = Instant::now();
            assert!(gate.allows(now, || Some((10 * GIB, 10 * GIB))));
            assert!(!gate.allows(now + RESAMPLE, || Some(low)));
            assert!(!gate.allows(now + RESAMPLE * 2, || Some((4 * GIB, 10 * GIB))));
            assert!(!gate.allows(now + RESAMPLE * 3, || Some((10 * GIB, 5 * GIB))));
            assert!(gate.allows(now + RESAMPLE * 4, || Some((5 * GIB, 6 * GIB))));
        }
    }

    #[test]
    fn fresh_counters_are_shared_between_worker_claims() {
        let mut gate = EarlyMemoryGate::new();
        let now = Instant::now();
        assert!(gate.allows(now, || Some((10 * GIB, 10 * GIB))));
        assert!(
            gate.allows(now + RESAMPLE - Duration::from_nanos(1), || panic!(
                "sampled too soon"
            ))
        );
        assert!(!gate.allows(now + RESAMPLE, || Some((GIB, GIB))));
        assert!(!gate.allows(now + RESAMPLE, || panic!("sampled twice")));
        assert_eq!(gate.sample(), Some((GIB, GIB)));
    }

    #[test]
    fn unavailable_counters_pause_speculation_and_recovery_is_rechecked() {
        let mut gate = EarlyMemoryGate::new();
        let now = Instant::now();
        assert!(!gate.allows(now, || None));
        assert!(gate.paused());
        assert_eq!(gate.sample(), None);
        assert!(!gate.allows(now + RESAMPLE, || Some((4 * GIB, 10 * GIB))));
        assert!(gate.allows(now + RESAMPLE * 2, || Some((5 * GIB, 6 * GIB))));
        assert!(!gate.allows(now + RESAMPLE * 3, || None));
    }
}
