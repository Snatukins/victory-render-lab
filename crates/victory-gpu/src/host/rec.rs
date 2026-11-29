//! A host list's D3D12 list, with barrier calls joined
//! (`VICTORY_JOIN_BARRIERS=1`; off by default; A/B-able with
//! `VICTORY_AB=<s>,VICTORY_JOIN_BARRIERS`).
//!
//! The state changes the host asks for (`crate::list::ensure_state`, the
//! aliasing before a texture's first upload) and the title's own barriers
//! wait here instead of going to the list at once; they go, in the order
//! they were asked for, in one call, at the next use of the list for
//! anything else. Every use goes through [`Rec`]'s `Deref`, so nothing is
//! recorded before a barrier asked for earlier. In a replay of capture
//! replay5 joining the calls that had no work between them saved 2.4 ms of
//! 79.5 (2,490 calls joined, 1,619 of them a texture's state change after
//! its upload followed by the next texture's aliasing).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

/// Whether barriers are held now (`VICTORY_JOIN_BARRIERS=1`, or its phase
/// of `VICTORY_AB`).
pub(crate) fn on() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_JOIN_BARRIERS") {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_JOIN_BARRIERS").is_some_and(|v| v == "1"))
}

/// Barriers held. Their resources are borrowed: the list's states hold the
/// textures (`HostList::transition`), and the title's barriers name what
/// the title keeps alive until the list has run.
struct Held(Vec<D3D12_RESOURCE_BARRIER>, super::ByCopy<()>, bool);

fn compact() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_COMPACT_BARRIERS").is_some_and(|v| v == "1"))
}

impl Held {
    fn clear(&mut self) { self.0.clear(); self.1.clear(); self.2 = false; }

    fn conflicts(&self, barriers: &[D3D12_RESOURCE_BARRIER], indexed: bool) -> bool {
        barriers.iter().filter_map(named).any(|r| {
            if indexed && self.2 { self.1.contains_key(&r) }
            else { self.0.iter().filter_map(named).any(|h| h == r) }
        })
    }

    fn append(&mut self, barriers: &[D3D12_RESOURCE_BARRIER], compact: bool) -> u64 {
        let mut omitted = 0;
        for barrier in barriers {
            if compact && self.0.last().is_some_and(|last| same_uav(last, barrier)) {
                omitted += 1;
                continue;
            }
            if compact && self.2 && let Some(resource) = named(barrier) { self.1.insert(resource, ()); }
            // SAFETY: borrowed interfaces, as in Held's original recording path.
            self.0.push(unsafe { std::ptr::read(barrier) });
            // A short linear walk is cheaper for tiny batches. Allocate the
            // index only once enough barriers accumulate to justify it.
            if compact && !self.2 && self.0.len() >= 16 {
                self.1.extend(self.0.iter().filter_map(named).map(|r| (r, ())));
                self.2 = true;
            }
        }
        omitted
    }
}

/// Only immediately consecutive identical full UAV waits are redundant.
/// A transition/aliasing barrier between them ends this opportunity.
fn same_uav(a: &D3D12_RESOURCE_BARRIER, b: &D3D12_RESOURCE_BARRIER) -> bool {
    if a.Type != D3D12_RESOURCE_BARRIER_TYPE_UAV || b.Type != a.Type
        || a.Flags != D3D12_RESOURCE_BARRIER_FLAG_NONE || b.Flags != a.Flags { return false; }
    // SAFETY: both unions have the UAV tag. The pointers are borrowed.
    unsafe {
        let resource = |barrier: &D3D12_RESOURCE_BARRIER| {
            barrier.Anonymous.UAV.pResource.as_ref().map(windows::core::Interface::as_raw)
        };
        resource(a) == resource(b)
    }
}

static COALESCED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// SAFETY: borrowed interface pointers of free-threaded objects.
unsafe impl Send for Held {}

/// Since the last frame-rate line: barrier calls asked for while held, and
/// calls made of them.
pub(crate) static STATS: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

pub(crate) struct Rec {
    list: ID3D12GraphicsCommandList,
    any: AtomicBool,
    held: Mutex<Held>,
}

impl Rec {
    pub(crate) fn new(list: ID3D12GraphicsCommandList) -> Self {
        Self { list, any: AtomicBool::new(false), held: Mutex::new(Held(Vec::new(), super::ByCopy::default(), false)) }
    }

    /// Closes an unused recording for reset without emitting held barriers.
    ///
    /// # Safety
    /// The caller owns the recording. The list is open and will not be submitted.
    pub(super) unsafe fn close_discarded(&self) -> windows::core::Result<()> {
        self.held.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.any.store(false, Relaxed);
        // SAFETY: the caller's open, unsubmitted list.
        unsafe { self.list.Close() }
    }

    /// Records `barriers` now, or holds them for the next use of the list.
    ///
    /// # Safety
    /// As `ResourceBarrier`'s: an open list, live resources.
    pub(crate) unsafe fn barriers(&self, barriers: &[D3D12_RESOURCE_BARRIER]) {
        // SAFETY: the caller's open list and live resources.
        unsafe { self.barriers_with_policy(barriers, on(), compact()) }
    }

    unsafe fn barriers_with_policy(&self, barriers: &[D3D12_RESOURCE_BARRIER], join: bool, compact: bool) {
        if barriers.is_empty() {
            return;
        }
        if !join {
            // (What was held while it was on goes first.)
            if self.any.load(Relaxed) {
                self.flush();
            }
            // SAFETY: the caller's.
            unsafe { self.list.ResourceBarrier(barriers) };
            return;
        }
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        // A resource whose state changes again: what is held goes first, so
        // that no call holds two changes of one resource.
        if held.conflicts(barriers, compact) {
            // SAFETY: as in `flush`.
            unsafe { self.list.ResourceBarrier(&held.0) };
            held.clear();
            STATS[1].fetch_add(1, Relaxed);
        }
        let omitted = held.append(barriers, compact);
        if omitted > 0 { COALESCED.fetch_add(omitted, Relaxed); }
        STATS[0].fetch_add(1, Relaxed);
        self.any.store(true, Relaxed);
    }

    /// What is held goes to the list, in one call.
    fn flush(&self) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        self.any.store(false, Relaxed);
        if held.0.is_empty() {
            return;
        }
        // SAFETY: the barriers were asked for on this open list, in order;
        // their resources are alive (`Held`).
        unsafe { self.list.ResourceBarrier(&held.0) };
        held.clear();
        STATS[1].fetch_add(1, Relaxed);
    }
}

/// The resource a state change or aliasing names (its interface pointer).
fn named(b: &D3D12_RESOURCE_BARRIER) -> Option<usize> {
    // SAFETY: the union's member is the one `Type` says; a pointer read.
    unsafe {
        let p: Option<&ID3D12Resource> = match b.Type {
            D3D12_RESOURCE_BARRIER_TYPE_TRANSITION => b.Anonymous.Transition.pResource.as_ref(),
            D3D12_RESOURCE_BARRIER_TYPE_ALIASING => b.Anonymous.Aliasing.pResourceAfter.as_ref(),
            _ => None,
        };
        p.map(|r| windows::core::Interface::as_raw(r) as usize)
    }
}

impl std::ops::Deref for Rec {
    type Target = ID3D12GraphicsCommandList;

    /// The list, with what is held recorded first.
    fn deref(&self) -> &ID3D12GraphicsCommandList {
        if self.any.load(Relaxed) {
            self.flush();
        }
        &self.list
    }
}

/// For the frame-rate line.
pub(crate) fn line(frames: f64) {
    let [asked, made] = [0, 1].map(|i| STATS[i].swap(0, Relaxed) as f64 / frames);
    let omitted = COALESCED.swap(0, Relaxed) as f64 / frames;
    if asked > 0.0 {
        tracing::info!(
            "barrier calls per frame (VICTORY_JOIN_BARRIERS): {asked:.0} asked for, {made:.0} made of them; {omitted:.0} adjacent identical UAV waits omitted (VICTORY_COMPACT_BARRIERS)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;

    fn uav() -> D3D12_RESOURCE_BARRIER {
        D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                pResource: ManuallyDrop::new(None),
            }) }, ..Default::default() }
    }
    fn alias() -> D3D12_RESOURCE_BARRIER {
        D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
            Anonymous: D3D12_RESOURCE_BARRIER_0 { Aliasing: ManuallyDrop::new(D3D12_RESOURCE_ALIASING_BARRIER {
                pResourceBefore: ManuallyDrop::new(None), pResourceAfter: ManuallyDrop::new(None),
            }) }, ..Default::default() }
    }
    #[test]
    fn only_consecutive_identical_uav_waits_are_coalesced() {
        for compact in [false, true] {
            let mut held = Held(Vec::new(), super::super::ByCopy::default(), false);
            assert_eq!(held.append(&[uav(), uav(), alias(), uav(), uav()], compact), if compact { 2 } else { 0 });
            assert_eq!(held.0.len(), if compact { 3 } else { 5 });
            assert_eq!(held.0[if compact { 1 } else { 2 }].Type, D3D12_RESOURCE_BARRIER_TYPE_ALIASING);
        }
    }
    #[test]
    fn clearing_and_indexed_conflicts_match_the_original_scan() {
        let Some(host) = super::super::host() else { return };
        let buffers: Vec<_> = (0..32).map(|_| host.uav_buffer(65536).unwrap()).collect();
        let mut held = Held(Vec::new(), super::super::ByCopy::default(), false);
        for buffer in &buffers[..20] {
            held.append(&[super::super::transition(buffer, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE)], true);
        }
        for buffer in &buffers {
            let barrier = super::super::transition(buffer, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON);
            assert_eq!(held.conflicts(std::slice::from_ref(&barrier), true), held.conflicts(std::slice::from_ref(&barrier), false));
        }
        assert!(held.2, "the larger batch should activate the index");
        held.clear();
        assert!(held.0.is_empty() && held.1.is_empty());
    }
    #[test]
    fn global_and_resource_specific_uav_waits_stay_distinct() {
        let Some(host) = super::super::host() else { return };
        let buffer = host.uav_buffer(65536).unwrap();
        let resource = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                // Borrow the live resource without taking ownership in the descriptor.
                pResource: ManuallyDrop::new(Some(buffer.clone())),
            }) }, ..Default::default() };
        let mut held = Held(Vec::new(), super::super::ByCopy::default(), false);
        assert_eq!(held.append(&[uav()], true), 0);
        assert_eq!(held.append(std::slice::from_ref(&resource), true), 0);
        assert_eq!(held.append(std::slice::from_ref(&resource), true), 1);
        assert_eq!(held.append(&[uav()], true), 0);
        assert_eq!(held.0.len(), 3);
        // SAFETY: release the one owning clone after the borrowed descriptors are gone.
        drop(held);
        let mut resource = resource;
        unsafe { ManuallyDrop::drop(&mut (*resource.Anonymous.UAV).pResource); }
    }
    #[test]
    fn queued_and_compacted_barriers_preserve_native_copies_on_warp_and_hardware() {
        for software in [true, false] {
            let Some(mut gpu) = crate::indirect::tests::WarpHarness::on(software) else { continue };
            let (src, ptr, _) = gpu.shared_buffer(256);
            let (back, read, _) = gpu.shared_buffer(256);
            let dst = gpu.default_uav(65536);
            let values = [0x12345678u32, 0xaabbccdd, 37, 0xffffffff];
            // SAFETY: mapped source holds these words, before any GPU submission.
            unsafe { std::ptr::copy_nonoverlapping(values.as_ptr(), ptr.cast::<u32>(), values.len()); }
            for (join, compact) in [(false, false), (true, false), (true, true)] {
                let rec = Rec::new(gpu.list.clone());
                // SAFETY: open list, live buffers, and matching before/after states.
                unsafe {
                    rec.barriers_with_policy(&[super::super::transition(&dst, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST)], join, compact);
                    rec.barriers_with_policy(&[uav(), uav()], join, compact);
                    rec.CopyBufferRegion(&dst, 0, &src, 0, 16);
                    rec.barriers_with_policy(&[super::super::transition(&dst, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)], join, compact);
                    rec.barriers_with_policy(&[uav()], join, compact);
                    rec.barriers_with_policy(&[uav()], join, compact);
                    rec.CopyBufferRegion(&back, 0, &dst, 0, 16);
                    rec.barriers_with_policy(&[super::super::transition(&dst, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON)], join, compact);
                }
                let _flushed = &*rec;
                gpu.submit_and_wait();
                // SAFETY: the fence completed all four output words.
                assert_eq!(unsafe { std::slice::from_raw_parts(read.cast::<u32>(), 4) }, values, "software={software}, join={join}, compact={compact}");
            }
        }
    }

    #[test]
    #[ignore = "barrier recording CPU benchmark; no gameplay"]
    fn barrier_collision_index_cost() {
        use std::{hint::black_box, time::Instant};
        let Some(host) = super::super::host() else { return };
        let buffers: Vec<_> = (0..64).map(|_| host.uav_buffer(65536).unwrap()).collect();
        let barriers: Vec<_> = buffers.iter().map(|b| super::super::transition(b, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE)).collect();
        let mut times = [Vec::new(), Vec::new()];
        for _ in 0..21 {
            for compact in [false, true] {
                let mut held = Held(Vec::new(), super::super::ByCopy::default(), false);
                let started = Instant::now();
                for _ in 0..512 {
                    for barrier in &barriers {
                        if held.conflicts(black_box(std::slice::from_ref(barrier)), compact) { held.clear(); }
                        held.append(std::slice::from_ref(barrier), compact);
                    }
                }
                assert_eq!(held.0.len(), barriers.len());
                times[usize::from(compact)].push(started.elapsed().as_nanos());
            }
        }
        for t in &mut times { t.sort_unstable(); }
        eprintln!("32,768 barrier-record requests in 64-resource batches: original scan {:.3} ms, adaptive index {:.3} ms; helper-only synthetic measurement", times[0][10] as f64 / 1e6, times[1][10] as f64 / 1e6);
    }

}
