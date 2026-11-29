//! Experimental no-copy fallback for large, non-aliased mapped buffers.
//! Never applies to loose windows, holes, disjoint sections or GPU-local
//! allocations that already succeeded. Pins only the requested 64 KiB span.
//! Off in every launcher profile: coherence with overlapping mirrored views
//! and aliases introduced later is not yet established by the native tests.
use super::*;

const MIN: u64 = 1 << 20;
const MAX: u64 = 64 << 20;
static PINNED: AtomicU64 = AtomicU64::new(0);
static COUNTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn cap() -> u64 {
    static CAP: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *CAP.get_or_init(|| {
        if !std::env::var_os("VICTORY_MAPPED_BUFFER_INPLACE").is_some_and(|v| v == "1") {
            return 0;
        }
        std::env::var("VICTORY_MAPPED_BUFFER_MB")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&mb| (1..=256).contains(&mb))
            .unwrap_or(128)
            << 20
    })
}

fn eligible(start: u64, len: u64) -> bool {
    start >= LOW && (MIN..=MAX).contains(&len) && start.checked_add(len).is_some()
}

fn place_checked(
    device: &ID3D12Device,
    start: u64,
    len: u64,
    used: &AtomicU64,
    cap: u64,
) -> Result<Placed, (usize, String)> {
    if !eligible(start, len) {
        return Err((3, "not an eligible large mapped buffer".into()));
    }
    let at = start & !(K64 - 1);
    let end = start
        .checked_add(len)
        .and_then(|end| end.checked_add(K64 - 1))
        .map(|end| end & !(K64 - 1))
        .ok_or_else(|| (3, "mapped buffer range overflows".into()))?;
    // Other title aliases could still be using a mirrored copy; their GPU
    // writes are not visible to CPU write watching. Keep that case on the
    // existing conservative copy/copyback path.
    if crate::inplace::has_alias(at as usize, end as usize) {
        return Err((3, "physical pages have another title alias".into()));
    }
    place_in_budget(device, start, len, Some((used, cap)))
}

pub(crate) fn place_buffer(start: u64, len: u64) -> Option<Placed> {
    let cap = cap();
    if cap == 0 || !eligible(start, len) {
        return None;
    }
    COUNTS[0].fetch_add(1, Ordering::Relaxed);
    let host = crate::host::host()?;
    match place_checked(&host.device, start, len, &PINNED, cap) {
        Ok(placed) => {
            crate::inplace::counted(false, len);
            let n = COUNTS[1].fetch_add(1, Ordering::Relaxed) + 1;
            if n <= 8 || n.is_power_of_two() {
                tracing::info!(
                    start = format_args!("{start:#x}"),
                    len,
                    pinned = PINNED.load(Ordering::Relaxed),
                    cap,
                    "mapped title buffer uses bounded no-copy fallback"
                );
            }
            Some(placed)
        }
        Err((_, reason)) => {
            tracing::debug!(start = format_args!("{start:#x}"), len, %reason, "mapped buffer retains copy fallback");
            None
        }
    }
}

pub(super) fn log() {
    let cap = cap();
    if cap == 0 {
        return;
    }
    tracing::info!(
        attempted = COUNTS[0].load(Ordering::Relaxed),
        placed = COUNTS[1].load(Ordering::Relaxed),
        lifetime_pinned_mb = PINNED.load(Ordering::Relaxed) >> 20,
        cap_mb = cap >> 20,
        "bounded mapped-buffer no-copy fallback (VICTORY_MAPPED_BUFFER_INPLACE)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eligibility_does_not_extend_low_memory_windows_or_unbounded_ranges() {
        assert!(!eligible(LOW - MIN, MIN));
        assert!(!eligible(LOW, MIN - 1));
        assert!(!eligible(LOW, MAX + 1));
        assert!(!eligible(u64::MAX - MIN + 1, MIN));
        assert!(eligible(LOW + 64, MIN));
    }
    #[test]
    fn bounded_mapped_buffers_are_coherent_on_warp_and_hardware() {
        for software in [true, false] {
            let Some(gpu) = crate::indirect::tests::WarpHarness::on(software) else {
                continue;
            };
            let device = &gpu.device;
            if windows::core::Interface::cast::<ID3D12Device13>(device).is_err() {
                continue;
            }
            const LEN: usize = 4 << 20;
            // SAFETY: private section/view owned by this fixture; GPU work
            // is completed by Rig before any mapping is removed.
            unsafe {
                let section = mem::CreateFileMappingW(
                    windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    mem::PAGE_READWRITE | mem::SEC_COMMIT,
                    0,
                    LEN as u32,
                    std::ptr::null(),
                );
                assert!(!section.is_null());
                // The test specifically needs a 64-bit title address. A
                // default Windows mapping may legitimately be below 4 GiB.
                // MapViewOfFileEx refuses occupied addresses; it replaces none.
                let view = [
                    0x20_0000_0000usize,
                    0x30_0000_0000,
                    0x40_0000_0000,
                    0x50_0000_0000,
                ]
                .into_iter()
                .map(|address| {
                    mem::MapViewOfFileEx(
                        section,
                        mem::FILE_MAP_WRITE,
                        0,
                        0,
                        LEN,
                        address as *const _,
                    )
                })
                .find(|view| !view.Value.is_null())
                .expect("an unused high test address");
                let base = view.Value as u64;
                assert!(base >= LOW);
                crate::inplace::title_memory_view(base as usize, LEN, section as usize, 0);
                let used = AtomicU64::new(0);
                let start = base + K64;
                let len = MIN;
                // Insufficient budget must not map/pin anything.
                assert!(place_checked(device, start, len, &used, MIN - 1).is_err());
                assert_eq!(used.load(Ordering::Relaxed), 0);
                let placed = place_checked(device, start, len, &used, MIN)
                    .expect("bounded mapped view opens");
                assert_eq!(
                    used.load(Ordering::Relaxed),
                    MIN,
                    "pin requested bytes, not the 4 MiB section"
                );
                let second = place_checked(device, start + K64, MIN, &used, MIN);
                assert!(
                    second.is_err(),
                    "a wider second opening cannot exceed the lifetime cap"
                );
                let same = place_checked(device, start, MIN, &used, MIN).unwrap();
                assert_eq!(
                    used.load(Ordering::Relaxed),
                    MIN,
                    "reusing the region charges nothing more"
                );
                std::ptr::write_bytes(start as *mut u8, 0x45, len as usize);
                let mut rig = crate::inplace::Rig::new(device).unwrap();
                assert!(
                    rig.fetch(&placed.buffer, placed.bias, len as usize)
                        .unwrap()
                        .iter()
                        .all(|&b| b == 0x45)
                );
                rig.store(&placed.buffer, placed.bias + 128, &[0x8d; 128])
                    .unwrap();
                assert!(
                    std::slice::from_raw_parts((start + 128) as *const u8, 128)
                        .iter()
                        .all(|&b| b == 0x8d)
                );
                // A second title alias is explicitly refused, even when a
                // compatible imported region already exists.
                let alias = mem::MapViewOfFile(section, mem::FILE_MAP_WRITE, 0, 0, LEN);
                assert!(!alias.Value.is_null());
                crate::inplace::title_memory_view(alias.Value as usize, LEN, section as usize, 0);
                assert!(place_checked(device, start, len, &used, MIN).is_err());
                crate::inplace::views_gone(alias.Value as usize, LEN);
                assert_ne!(mem::UnmapViewOfFile(alias), 0);
                drop((placed, same, rig));
                let regions_before = REGIONS.lock().unwrap().len();
                crate::inplace::title_memory_freeing(base as usize, LEN);
                assert!(
                    REGIONS.lock().unwrap().len() < regions_before,
                    "remapping invalidates imported region"
                );
                crate::inplace::views_gone(base as usize, LEN);
                assert_ne!(mem::UnmapViewOfFile(view), 0);
                windows_sys::Win32::Foundation::CloseHandle(section);
                assert_eq!(
                    used.load(Ordering::Relaxed),
                    MIN,
                    "pins remain charged for the process lifetime"
                );
            }
        }
    }
}
