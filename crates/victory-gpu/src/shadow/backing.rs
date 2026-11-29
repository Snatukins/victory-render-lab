//! Title-buffer placement: preserve a successful no-copy opening after a
//! refused GPU allocation, and release unconsumed GPU budget reservations.

use std::sync::atomic::{AtomicU64, Ordering};

pub(super) enum Choice<C, P> {
    Placed(P),
    Copy(Option<C>),
}

/// Prefer no-copy for small buffers, GPU-local copies for eligible ones.
/// A rejected copy may still use no-copy; no staging allocation is needed
/// until this choice has completed. Call each allocator at most once.
pub(super) fn choose<C, P>(
    prefer_card: bool,
    fallback: bool,
    card: impl FnOnce() -> Option<C>,
    mut place: impl FnMut() -> Option<P>,
) -> Choice<C, P> {
    if !prefer_card && let Some(placed) = place() {
        return Choice::Placed(placed);
    }
    let copied = card();
    if prefer_card
        && copied.is_none()
        && fallback
        && let Some(placed) = place()
    {
        return Choice::Placed(placed);
    }
    Choice::Copy(copied)
}

/// An allocation charged by card_for but not yet owned by a Shadow.
/// The eventual Shadow owns the charge after into_resource; an early
/// return (for example a failed staging allocation) releases it here.
pub(super) struct Reservation<'a, T> {
    resource: Option<T>,
    bytes: u64,
    counter: &'a AtomicU64,
}

impl<'a, T> Reservation<'a, T> {
    pub(super) fn new(resource: Option<T>, bytes: u64, counter: &'a AtomicU64) -> Self {
        Self {
            resource,
            bytes,
            counter,
        }
    }

    pub(super) fn into_resource(mut self) -> Option<T> {
        self.resource.take()
    }
}

impl<T> Drop for Reservation<'_, T> {
    fn drop(&mut self) {
        if let Some(resource) = self.resource.take() {
            drop(resource);
            self.counter.fetch_sub(self.bytes, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn rejected_gpu_copy_keeps_the_existing_no_copy_opening() {
        let calls = RefCell::new(Vec::new());
        let selected = choose(
            true,
            true,
            || {
                calls.borrow_mut().push("card refused");
                None::<()>
            },
            || {
                calls.borrow_mut().push("placed");
                Some(17)
            },
        );
        assert!(matches!(selected, Choice::Placed(17)));
        assert_eq!(*calls.borrow(), ["card refused", "placed"]);
    }

    #[test]
    fn successful_gpu_copy_does_not_open_title_memory() {
        let selected = choose(
            true,
            true,
            || Some(23),
            || -> Option<()> { panic!("unneeded opening") },
        );
        assert!(matches!(selected, Choice::Copy(Some(23))));
    }

    #[test]
    fn small_buffers_keep_the_no_copy_priority() {
        let selected = choose(
            false,
            true,
            || -> Option<()> { panic!("unneeded GPU allocation") },
            || Some(9),
        );
        assert!(matches!(selected, Choice::Placed(9)));
    }

    #[test]
    fn unavailable_opening_uses_a_shared_copy_and_is_tried_once() {
        let calls = RefCell::new(Vec::new());
        let selected = choose(
            true,
            true,
            || {
                calls.borrow_mut().push("card");
                None::<()>
            },
            || {
                calls.borrow_mut().push("placed");
                None::<()>
            },
        );
        assert!(matches!(selected, Choice::Copy(None)));
        assert_eq!(*calls.borrow(), ["card", "placed"]);
        let selected = choose(false, true, || None::<()>, || None::<()>);
        assert!(matches!(selected, Choice::Copy(None)));
    }

    #[test]
    fn control_mode_and_forced_copy_do_not_retry_in_place() {
        let selected = choose(
            true,
            false,
            || None::<()>,
            || -> Option<()> { panic!("fallback disabled") },
        );
        assert!(matches!(selected, Choice::Copy(None)));
    }

    #[test]
    fn failed_staging_releases_the_gpu_budget_and_resource() {
        struct Resource<'a>(&'a AtomicU64);
        impl Drop for Resource<'_> {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let bytes = AtomicU64::new(128);
        let dropped = AtomicU64::new(0);
        {
            let _allocation = Reservation::new(Some(Resource(&dropped)), 128, &bytes);
            // An early return before Shadow ownership (failed staging).
        }
        assert_eq!(bytes.load(Ordering::Relaxed), 0);
        assert_eq!(dropped.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn successful_transfer_leaves_the_budget_for_the_shadow_to_release() {
        let bytes = AtomicU64::new(128);
        let resource = Reservation::new(Some(7), 128, &bytes).into_resource();
        assert_eq!(resource, Some(7));
        assert_eq!(bytes.load(Ordering::Relaxed), 128);
        bytes.fetch_sub(128, Ordering::Relaxed); // Shadow::drop owns it now.
        assert_eq!(bytes.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn absent_gpu_allocation_does_not_change_another_allocations_budget() {
        let bytes = AtomicU64::new(4096);
        drop(Reservation::<()>::new(None, 128, &bytes));
        assert_eq!(bytes.load(Ordering::Relaxed), 4096);
    }
}

#[cfg(all(test, feature = "diagnostics"))]
mod capabilities {
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::core::Interface;

    #[test]
    #[ignore = "read-only capability audit on the first hardware adapter"]
    fn hardware_memory_capabilities() {
        // SAFETY: adapter queries and creation of a temporary D3D12 device;
        // no firmware, driver settings or existing resource is modified.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter = factory.EnumAdapters(0).unwrap();
            let desc = adapter.cast::<IDXGIAdapter1>().unwrap().GetDesc1().unwrap();
            assert_eq!(desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32, 0);
            let end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..end]);
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            let device = device.unwrap();
            let mut arch = D3D12_FEATURE_DATA_ARCHITECTURE1::default();
            let arch_query = device.CheckFeatureSupport(
                D3D12_FEATURE_ARCHITECTURE1,
                (&raw mut arch).cast(),
                std::mem::size_of_val(&arch) as u32,
            );
            let mut uploads = D3D12_FEATURE_DATA_D3D12_OPTIONS16::default();
            let upload_query = device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS16,
                (&raw mut uploads).cast(),
                std::mem::size_of_val(&uploads) as u32,
            );
            let mut waves = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
            let wave_query = device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS1,
                (&raw mut waves).cast(),
                std::mem::size_of_val(&waves) as u32,
            );
            eprintln!(
                "adapter={name:?} vendor={:#x} device={:#x}",
                desc.VendorId, desc.DeviceId
            );
            eprintln!(
                "architecture_query={arch_query:?} uma={} cache_coherent_uma={}",
                arch.UMA.as_bool(),
                arch.CacheCoherentUMA.as_bool()
            );
            eprintln!(
                "gpu_upload_query={upload_query:?} supported={}",
                uploads.GPUUploadHeapSupported.as_bool()
            );
            eprintln!(
                "wave_query={wave_query:?} wave_ops={} lane_min={} lane_max={}",
                waves.WaveOps.as_bool(),
                waves.WaveLaneCountMin,
                waves.WaveLaneCountMax
            );
            eprintln!("device13={}", device.cast::<ID3D12Device13>().is_ok());
            assert!(arch_query.is_ok());
            assert!(wave_query.is_ok());
        }
    }
}
