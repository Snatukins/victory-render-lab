//! Numeric GPU readback checks through the production sampler/cache helpers.
//! Related driver failure reproduced upstream by lut3d_probe; this test uses a
//! small two-colour texture and fresh processes, including reordered inventories.
use super::super::library;
use super::*;
use std::path::Path;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

fn sampler(linear: bool) -> StaticSampler {
    StaticSampler {
        filter: if linear { 0x15 } else { 0 },
        address: [3; 3],
        mip_lod_bias: 0.0,
        max_anisotropy: 1,
        comparison: 1,
        border: 0,
        min_lod: 0.0,
        max_lod: 12.0,
    }
}

#[test]
#[ignore = "RTX NVIDIA sampler library test, four fresh GPU processes"]
fn sampler_library_reuses_only_matching_positions_across_processes() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::current_exe().unwrap();
    for (mode, reversed, expected_loaded) in [
        ("cold", false, 0),
        ("warm", false, 1),
        ("reordered", true, 0),
        ("warm-reordered", true, 1),
    ] {
        let mut samplers = [sampler(false), sampler(true)];
        if reversed {
            samplers.reverse();
        }
        let list = samplers
            .iter()
            .map(|s| line(&words(s, false)) + "\n")
            .collect::<String>();
        std::fs::write(dir.path().join(FILE), list).unwrap();
        let output = std::process::Command::new(&exe)
            .args([
                "--exact",
                "pipeline::samplers::native_tests::sampler_library_worker",
                "--ignored",
                "--nocapture",
            ])
            .env("VICTORY_SAMPLER_TEST_DIR", dir.path())
            .env("VICTORY_SAMPLER_TEST_LOADS", expected_loaded.to_string())
            .env_remove("VICTORY_LIBRARY_STATIC_SAMPLERS")
            .env_remove("VICTORY_SAMPLER_ORDER")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        println!("{mode}: {out}\n{err}");
        assert!(output.status.success(), "{mode} failed");
        assert!(
            out.contains("64 colour/filter samples verified"),
            "worker did not verify output"
        );
        // Production defaults: remove rather than force any unsafe override.
    }
}

#[test]
#[ignore = "worker; launched only by the fresh-process parent test"]
fn sampler_library_worker() {
    let dir = std::env::var_os("VICTORY_SAMPLER_TEST_DIR").expect("requires the parent test");
    let dir = Path::new(&dir);
    use_folder(dir.to_owned());
    library::use_pipeline_cache(dir.to_owned());
    let host = crate::host::host().expect("native test requires a D3D12 GPU");
    assert_eq!(
        host.adapter_vendor_id(),
        Some(0x10de),
        "test requires NVIDIA hardware"
    );
    let expected: u64 = std::env::var("VICTORY_SAMPLER_TEST_LOADS")
        .unwrap()
        .parse()
        .unwrap();
    let samplers = [sampler(false), sampler(true)];
    let places = primed_places(&samplers).expect("both samplers must be primed");
    assert!(library::allows_static_samplers(host, true));
    let mut late = sampler(true);
    late.address = [2; 3];
    assert!(
        primed_places(&[late]).is_none(),
        "late sampler cannot inherit a primed slot"
    );
    assert!(
        !library::allows_static_samplers(host, false),
        "unknown slots must bypass the library"
    );
    run_filter(host, dir, &samplers, &places, expected);
}

fn run_filter(
    host: &crate::host::Host,
    dir: &Path,
    samplers: &[StaticSampler],
    places: &[u32],
    expected_loads: u64,
) {
    let hlsl = r#"
RWStructuredBuffer<float4> output : register(u1);
SamplerState nearest : register(s0);
SamplerState smp_linear : register(s1);
[numthreads(64,1,1)] void main(uint3 id: SV_DispatchThreadID) {
    Texture2D<float4> tex = ResourceDescriptorHeap[0];
    float2 uv = float2(0.3 + 0.4 * (id.x + 0.5) / 64.0, 0.5);
    output[id.x] = float4(tex.SampleLevel(smp_linear, uv, 0).xyz, tex.SampleLevel(nearest, uv, 0).x);
}"#;
    let dxc = victory_shader::emit::validator::Validator::default_path()
        .expect("Windows SDK validator")
        .with_file_name("dxc.exe");
    let source = dir.join("filter.hlsl");
    let out = dir.join("filter.dxil");
    std::fs::write(&source, hlsl).unwrap();
    let result = std::process::Command::new(dxc)
        .args(["-T", "cs_6_6", "-E", "main", "-Fo"])
        .arg(&out)
        .arg(source)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let code = std::fs::read(out).unwrap();
    let root_uav = [D3D12_ROOT_PARAMETER1 {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
        Anonymous: D3D12_ROOT_PARAMETER1_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR1 {
                ShaderRegister: 1,
                ..Default::default()
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }];
    let static_samplers: Vec<_> = samplers
        .iter()
        .enumerate()
        .map(|(i, s)| D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER(s.filter_for_host(false) as i32),
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
            BorderColor: D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK,
            MaxLOD: 12.0,
            ShaderRegister: i as u32,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        })
        .collect();
    let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                NumParameters: 1,
                pParameters: root_uav.as_ptr(),
                NumStaticSamplers: static_samplers.len() as u32,
                pStaticSamplers: static_samplers.as_ptr(),
                Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED
                    | D3D12_ROOT_SIGNATURE_FLAG_SAMPLER_HEAP_DIRECTLY_INDEXED,
            },
        },
    };
    // SAFETY: all descriptions refer to live local arrays; GPU objects and
    // upload data stay alive through the fence wait and numeric readback.
    unsafe {
        let device = &host.device;
        let mut blob = None;
        D3D12SerializeVersionedRootSignature(&desc, &mut blob, None).unwrap();
        let blob = blob.unwrap();
        let root_bytes =
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        let root: ID3D12RootSignature = device.CreateRootSignature(0, root_bytes).unwrap();
        let pdesc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: code.as_ptr().cast(),
                BytecodeLength: code.len(),
            },
            ..Default::default()
        };
        let key = library::with_sampler_places(
            library::name("sampler-filter-test", root_bytes, &[&code], ""),
            Some(places),
        );
        let loaded_before = library::LOADED.load(std::sync::atomic::Ordering::Relaxed);
        let made_before = library::MADE.load(std::sync::atomic::Ordering::Relaxed);
        let pso = library::pipeline(
            Some(&key),
            |lib, name| lib.LoadComputePipeline(name, &pdesc),
            || device.CreateComputePipelineState(&pdesc),
        )
        .unwrap();
        let loaded = library::LOADED.load(std::sync::atomic::Ordering::Relaxed) - loaded_before;
        let made = library::MADE.load(std::sync::atomic::Ordering::Relaxed) - made_before;
        assert_eq!(loaded, expected_loads, "wrong cross-process library result");
        assert_eq!(made, 1 - expected_loads);
        let tdesc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 2,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &tdesc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut texture,
            )
            .unwrap();
        let texture = texture.unwrap();
        let (upload, ptr) = host.upload_buffer(256).unwrap();
        std::ptr::copy_nonoverlapping(
            [0.0f32, 0.25, 1.0, 1.0, 1.0, 0.75, 0.0, 1.0]
                .as_ptr()
                .cast::<u8>(),
            ptr,
            32,
        );
        let output = host.uav_buffer(1024).unwrap();
        let back = host.read_back_buffer(1024).unwrap();
        let heap = device
            .CreateDescriptorHeap::<ID3D12DescriptorHeap>(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            })
            .unwrap();
        device.CreateShaderResourceView(
            &texture,
            Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: tdesc.Format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV {
                        MipLevels: 1,
                        ..Default::default()
                    },
                },
            }),
            heap.GetCPUDescriptorHandleForHeapStart(),
        );
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .unwrap();
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .unwrap();
        list.CopyTextureRegion(
            &D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                ..Default::default()
            },
            0,
            0,
            0,
            &D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&upload),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: tdesc.Format,
                            Width: 2,
                            Height: 1,
                            Depth: 1,
                            RowPitch: 256,
                        },
                    },
                },
            },
            None,
        );
        list.ResourceBarrier(&[
            crate::host::transition(
                &texture,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            ),
            crate::host::transition(
                &output,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            ),
        ]);
        list.SetDescriptorHeaps(&[Some(heap)]);
        list.SetComputeRootSignature(&root);
        list.SetComputeRootUnorderedAccessView(0, output.GetGPUVirtualAddress());
        list.SetPipelineState(&pso);
        list.Dispatch(1, 1, 1);
        list.ResourceBarrier(&[crate::host::transition(
            &output,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        list.CopyResource(&back, &output);
        list.Close().unwrap();
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
            .unwrap();
        queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        queue.Signal(&fence, 1).unwrap();
        let event =
            windows::Win32::System::Threading::CreateEventW(None, false, false, None).unwrap();
        fence.SetEventOnCompletion(1, event).unwrap();
        assert_eq!(
            windows::Win32::System::Threading::WaitForSingleObject(event, 30000),
            windows::Win32::Foundation::WAIT_OBJECT_0
        );
        windows::Win32::Foundation::CloseHandle(event).unwrap();
        let mut data = std::ptr::null_mut();
        back.Map(0, None, Some(&mut data)).unwrap();
        let samples = std::slice::from_raw_parts(data.cast::<[f32; 4]>(), 64);
        for (i, sample) in samples.iter().enumerate() {
            let u = 0.3 + 0.4 * (i as f32 + 0.5) / 64.0;
            let t = (2.0 * u - 0.5).clamp(0.0, 1.0);
            let expect = [t, 0.25 + t * 0.5, 1.0 - t, if u < 0.5 { 0.0 } else { 1.0 }];
            for c in 0..4 {
                assert!(
                    (sample[c] - expect[c]).abs() < 0.0021,
                    "sample {i} channel {c}: {sample:?} expected {expect:?}"
                );
            }
        }
        back.Unmap(0, None);
        library::save(true);
        println!(
            "64 colour/filter samples verified; loaded={loaded} made={made} places={places:?}"
        );
    }
}
