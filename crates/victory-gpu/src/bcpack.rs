//! Opt-in, bounded BC4/BC5 BCPack compute decoding. Other requests use CPU.
//! `VICTORY_BCPACK_GPU=verify` compares every result; `1` selects compute.
//! This reference backend is off by default until measured faster end-to-end.
use std::mem::ManuallyDrop;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use victory_formats::bcpack::Tables;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::{
    Fxc::{D3DCOMPILE_WARNINGS_ARE_ERRORS, D3DCompile},
    ID3DBlob,
};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{Interface, s};

const MAX_INPUT: usize = 65536;
const MAX_OUTPUT: usize = 16384;
const ROUND_LIMIT: u32 = 65536;
const HEADER: usize = 16;
const SOURCE: &str = include_str!("bcpack/decode.hlsl");

fn eligible(bc: u8, input: usize, output: usize) -> bool {
    let block = match bc {
        4 => 8,
        5 => 16,
        _ => return false,
    };
    input > 0
        && input <= MAX_INPUT
        && output > 0
        && output <= MAX_OUTPUT
        && output.is_multiple_of(block)
}

struct Objects {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    input: ID3D12Resource,
    input_at: usize,
    tables: ID3D12Resource,
    output: ID3D12Resource,
    readback: ID3D12Resource,
    fence: ID3D12Fence,
    event: HANDLE,
}
impl Drop for Objects {
    fn drop(&mut self) {
        // SAFETY: the event is owned and no submission is outstanding.
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}
struct Decoder {
    gpu: ManuallyDrop<Objects>,
    table_words: Arc<[u32]>,
    next_fence: u64,
    copied_before: bool,
    in_flight: bool,
    disabled: bool,
}
// SAFETY: a Decoder is exclusively locked during use. COM resources are
// free-threaded; the mapped pointer is accessed only under that same lock.
unsafe impl Send for Decoder {}
impl Drop for Decoder {
    fn drop(&mut self) {
        // A timeout must not free resources still referenced by the queue.
        // Only one bounded context exists in runtime; it is then disabled.
        if !self.in_flight {
            unsafe {
                ManuallyDrop::drop(&mut self.gpu);
            }
        }
    }
}
fn buffer(
    device: &ID3D12Device,
    size: usize,
    kind: D3D12_HEAP_TYPE,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES {
        Type: kind,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let mut resource = None;
    unsafe {
        device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            state,
            None,
            &mut resource,
        )
    }
    .map_err(|e| e.to_string())?;
    resource.ok_or_else(|| "BCPack resource allocation returned null".into())
}
fn transition(
    list: &ID3D12GraphicsCommandList,
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) {
    let mut barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: ManuallyDrop::new(Some(resource.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
        ..Default::default()
    };
    unsafe {
        list.ResourceBarrier(std::slice::from_ref(&barrier));
        ManuallyDrop::drop(&mut (*barrier.Anonymous.Transition).pResource);
    }
}
impl Decoder {
    fn new(device: ID3D12Device, table_words: Arc<[u32]>) -> Result<Self, String> {
        let mut code: Option<ID3DBlob> = None;
        let mut errors: Option<ID3DBlob> = None;
        unsafe {
            let compiled = D3DCompile(
                SOURCE.as_ptr().cast(),
                SOURCE.len(),
                s!("bcpack"),
                None,
                None,
                s!("main"),
                s!("cs_5_1"),
                D3DCOMPILE_WARNINGS_ARE_ERRORS,
                0,
                &mut code,
                Some(&mut errors),
            );
            if let Err(e) = compiled {
                let text = errors
                    .map(|b| {
                        String::from_utf8_lossy(std::slice::from_raw_parts(
                            b.GetBufferPointer().cast::<u8>(),
                            b.GetBufferSize(),
                        ))
                        .into_owned()
                    })
                    .unwrap_or_default();
                return Err(format!("BCPack compile: {e}; {text}"));
            }
            let code = code.ok_or("BCPack compiler returned no shader")?;
            let bytes = std::slice::from_raw_parts(
                code.GetBufferPointer().cast::<u8>(),
                code.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, bytes)
                .map_err(|e| e.to_string())?;
            let pipeline = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: bytes.as_ptr().cast(),
                        BytecodeLength: bytes.len(),
                    },
                    ..Default::default()
                })
                .map_err(|e| e.to_string())?;
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_COMPUTE,
                    ..Default::default()
                })
                .map_err(|e| e.to_string())?;
            let allocator = device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE)
                .map_err(|e| e.to_string())?;
            let list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COMPUTE, &allocator, None)
                .map_err(|e| e.to_string())?;
            list.Close().map_err(|e| e.to_string())?;
            let input = buffer(
                &device,
                MAX_INPUT + 4,
                D3D12_HEAP_TYPE_UPLOAD,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                D3D12_RESOURCE_FLAG_NONE,
            )?;
            let tables = buffer(
                &device,
                table_words.len() * 4,
                D3D12_HEAP_TYPE_UPLOAD,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                D3D12_RESOURCE_FLAG_NONE,
            )?;
            let output = buffer(
                &device,
                MAX_OUTPUT + HEADER,
                D3D12_HEAP_TYPE_DEFAULT,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            )?;
            let readback = buffer(
                &device,
                MAX_OUTPUT + HEADER,
                D3D12_HEAP_TYPE_READBACK,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_FLAG_NONE,
            )?;
            let mut mapped = std::ptr::null_mut();
            tables
                .Map(0, None, Some(&mut mapped))
                .map_err(|e| e.to_string())?;
            std::ptr::copy_nonoverlapping(
                table_words.as_ptr(),
                mapped.cast::<u32>(),
                table_words.len(),
            );
            tables.Unmap(0, None);
            input
                .Map(0, None, Some(&mut mapped))
                .map_err(|e| e.to_string())?;
            let input_at = mapped as usize;
            let fence = device
                .CreateFence(0, D3D12_FENCE_FLAG_NONE)
                .map_err(|e| e.to_string())?;
            let event = CreateEventW(None, false, false, None).map_err(|e| e.to_string())?;
            Ok(Self {
                gpu: ManuallyDrop::new(Objects {
                    device,
                    queue,
                    allocator,
                    list,
                    root,
                    pipeline,
                    input,
                    input_at,
                    tables,
                    output,
                    readback,
                    fence,
                    event,
                }),
                table_words,
                next_fence: 0,
                copied_before: false,
                in_flight: false,
                disabled: false,
            })
        }
    }
    fn decode(&mut self, bc: u8, source: &[u8], bytes: usize) -> Result<Option<Vec<u8>>, String> {
        if self.disabled || !eligible(bc, source.len(), bytes) {
            return Ok(None);
        }
        let g = &self.gpu;
        unsafe {
            std::ptr::copy_nonoverlapping(source.as_ptr(), g.input_at as *mut u8, source.len());
            std::ptr::write_bytes((g.input_at as *mut u8).add(source.len()), 0, 4);
            g.allocator.Reset().map_err(|e| e.to_string())?;
            g.list
                .Reset(&g.allocator, &g.pipeline)
                .map_err(|e| e.to_string())?;
            transition(
                &g.list,
                &g.output,
                if self.copied_before {
                    D3D12_RESOURCE_STATE_COPY_SOURCE
                } else {
                    D3D12_RESOURCE_STATE_COMMON
                },
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            );
            g.list.SetComputeRootSignature(&g.root);
            let constants = [
                u32::from(bc),
                source.len() as u32,
                (bytes / if bc == 4 { 8 } else { 16 }) as u32,
                ROUND_LIMIT,
            ];
            g.list
                .SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            g.list
                .SetComputeRootShaderResourceView(1, g.input.GetGPUVirtualAddress());
            g.list
                .SetComputeRootShaderResourceView(2, g.tables.GetGPUVirtualAddress());
            g.list
                .SetComputeRootUnorderedAccessView(3, g.output.GetGPUVirtualAddress());
            g.list.Dispatch(1, 1, 1);
            transition(
                &g.list,
                &g.output,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            );
            g.list.CopyResource(&g.readback, &g.output);
            g.list.Close().map_err(|e| e.to_string())?;
            let list: ID3D12CommandList = g.list.cast().map_err(|e| e.to_string())?;
            self.in_flight = true;
            g.queue.ExecuteCommandLists(&[Some(list)]);
            self.next_fence += 1;
            g.queue
                .Signal(&g.fence, self.next_fence)
                .map_err(|e| e.to_string())?;
            g.fence
                .SetEventOnCompletion(self.next_fence, g.event)
                .map_err(|e| e.to_string())?;
            if WaitForSingleObject(g.event, 1000) != WAIT_OBJECT_0 {
                return Err("BCPack GPU timed out; context retained and disabled".into());
            }
            let completed = g.fence.GetCompletedValue();
            if completed == u64::MAX || completed < self.next_fence {
                return Err("BCPack fence did not complete successfully".into());
            }
            self.in_flight = false;
            self.copied_before = true;
            g.device
                .GetDeviceRemovedReason()
                .map_err(|e| e.to_string())?;
            let mut read = std::ptr::null_mut();
            g.readback
                .Map(
                    0,
                    Some(&D3D12_RANGE {
                        Begin: 0,
                        End: bytes + HEADER,
                    }),
                    Some(&mut read),
                )
                .map_err(|e| e.to_string())?;
            let status = std::ptr::read_unaligned(read.cast::<u32>());
            let out = if status == 0 {
                Some(std::slice::from_raw_parts(read.cast::<u8>().add(HEADER), bytes).to_vec())
            } else {
                None
            };
            g.readback.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            Ok(out)
        }
    }
}

/// True only after complete output is available. A refusal leaves `out`
/// unchanged, allowing the DirectStorage worker to run its existing CPU path.
pub fn try_decode(bc: u8, source: &[u8], out: &mut [u8], tables: &Tables) -> bool {
    static MODE: OnceLock<u8> = OnceLock::new();
    let mode = *MODE.get_or_init(|| match std::env::var("VICTORY_BCPACK_GPU").as_deref() {
        Ok("1") => 1,
        Ok("verify") => 2,
        _ => 0,
    });
    if mode == 0 || !eligible(bc, source.len(), out.len()) {
        return false;
    }
    static CONTEXT: OnceLock<Result<Mutex<Decoder>, String>> = OnceLock::new();
    let words = tables.gpu_bc45_tables();
    let ctx = CONTEXT.get_or_init(|| {
        let device = crate::external::host_device().ok_or("no host device")?;
        Decoder::new(device, words.clone()).map(Mutex::new)
    });
    let Ok(ctx) = ctx else {
        static WARNED: OnceLock<()> = OnceLock::new();
        WARNED.get_or_init(|| tracing::warn!(error = ?ctx.as_ref().err(), "GPU BCPack initialization failed; CPU fallback retained"));
        return false;
    };
    // Busy compute must not block the title's CPU decompression workers.
    let Ok(mut ctx) = ctx.try_lock() else {
        return false;
    };
    if ctx.disabled || !Arc::ptr_eq(&ctx.table_words, &words) {
        return false;
    }
    let began = Instant::now();
    match ctx.decode(bc, source, out.len()) {
        Ok(Some(decoded)) => {
            if mode == 2 {
                let mut reference = vec![0; out.len()];
                if victory_formats::bcpack::decode(bc, source, &mut reference, tables).is_err()
                    || reference != decoded
                {
                    ctx.disabled = true;
                    tracing::error!(
                        bc,
                        "GPU BCPack mismatch; CPU fallback retained and GPU context disabled"
                    );
                    return false;
                }
            }
            out.copy_from_slice(&decoded);
            tracing::debug!(
                bc,
                bytes = out.len(),
                micros = began.elapsed().as_micros(),
                verified = mode == 2,
                "GPU BCPack request complete"
            );
            true
        }
        Ok(None) => false,
        Err(error) => {
            ctx.disabled = true;
            tracing::warn!(%error,"GPU BCPack disabled; using CPU");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unsupported_unbounded_and_partial_requests() {
        for bc in [0, 1, 2, 3, 6, 7, 255] {
            assert!(!eligible(bc, 32, 16));
        }
        assert!(!eligible(4, 0, 8));
        assert!(!eligible(4, MAX_INPUT + 1, 8));
        assert!(!eligible(4, 32, 0));
        assert!(!eligible(5, 32, 8));
        assert!(!eligible(4, 32, MAX_OUTPUT + 8));
        assert!(eligible(4, MAX_INPUT, MAX_OUTPUT));
        assert!(eligible(5, MAX_INPUT, MAX_OUTPUT));
    }
    fn compare(device: ID3D12Device, full: bool) {
        let tables = Tables::builtin().unwrap();
        let mut decoder = Decoder::new(device, tables.gpu_bc45_tables()).unwrap();
        let sizes: &[usize] = if full {
            &[1, 2, 31, 255, 256, 257, 512, 1024]
        } else {
            &[1, 2, 31, 257]
        };
        for bc in [4, 5] {
            for &blocks in sizes {
                for chunk in [17, 4096] {
                    let source = victory_formats::bcpack::gpu_fixtures::make(
                        &tables,
                        bc,
                        blocks,
                        chunk,
                        0x1257 + blocks as u32,
                    );
                    let mut cpu = vec![0; blocks * if bc == 4 { 8 } else { 16 }];
                    victory_formats::bcpack::decode(bc, &source, &mut cpu, &tables).unwrap();
                    let gpu = decoder
                        .decode(bc, &source, cpu.len())
                        .unwrap()
                        .expect("valid stream rejected");
                    assert_eq!(gpu, cpu, "BC{bc}, blocks={blocks}, fragment={chunk}");
                    if blocks == 31 && chunk == 17 {
                        // Include truncated real fragments, not just random garbage.
                        let cuts = (0..24.min(source.len()))
                            .chain(source.len().saturating_sub(24)..source.len());
                        for end in cuts {
                            let mut reference = vec![0; cpu.len()];
                            let accepted = victory_formats::bcpack::decode(
                                bc,
                                &source[..end],
                                &mut reference,
                                &tables,
                            )
                            .is_ok();
                            let decoded =
                                decoder.decode(bc, &source[..end], reference.len()).unwrap();
                            if accepted {
                                assert_eq!(
                                    decoded.as_deref(),
                                    Some(reference.as_slice()),
                                    "BC{bc} prefix {end}"
                                );
                            } else {
                                assert!(
                                    decoded.is_none(),
                                    "BC{bc} accepted truncated prefix {end}"
                                );
                            }
                        }
                    }
                }
            }
        }
        for bc in [4, 5] {
            for n in [1, 2, 3, 7, 17, 41] {
                let source = vec![0xff; n];
                assert!(
                    decoder.decode(bc, &source, 32).unwrap().is_none(),
                    "invalid stream accepted"
                );
            }
        }
    }
    #[test]
    fn warp_bcpack_matches_cpu_on_history_resets_and_truncation() {
        let _turn = crate::indirect::tests::warp_turn();
        let device = unsafe {
            use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
            use windows::Win32::Graphics::Dxgi::*;
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            device.unwrap()
        };
        compare(device, false);
    }
    #[test]
    #[ignore = "GPU BCPack hardware correctness and end-to-end benchmark"]
    fn hardware_bcpack_matches_cpu_and_reports_cost() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Dxgi::*;
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter = factory.EnumAdapters(0).unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            let device = device.unwrap();
            compare(device.clone(), true);
            let t = Tables::builtin().unwrap();
            let mut gpu = Decoder::new(device, t.gpu_bc45_tables()).unwrap();
            for bc in [4, 5] {
                let source = victory_formats::bcpack::gpu_fixtures::make(&t, bc, 512, 4096, 113);
                let mut out = vec![0; 512 * if bc == 4 { 8 } else { 16 }];
                let mut cpus = Vec::new();
                let mut gpus = Vec::new();
                for _ in 0..11 {
                    let s = Instant::now();
                    victory_formats::bcpack::decode(bc, &source, &mut out, &t).unwrap();
                    cpus.push(s.elapsed().as_nanos());
                    let s = Instant::now();
                    let got = gpu.decode(bc, &source, out.len()).unwrap().unwrap();
                    gpus.push(s.elapsed().as_nanos());
                    assert_eq!(got, out);
                }
                cpus.sort_unstable();
                gpus.sort_unstable();
                eprintln!(
                    "BC{bc} 512 blocks end-to-end median: CPU {:.3} ms; GPU upload/dispatch/readback {:.3} ms",
                    cpus[5] as f64 / 1e6,
                    gpus[5] as f64 / 1e6
                );
            }
        }
    }
}
