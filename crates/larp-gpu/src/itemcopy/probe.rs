//! A probe on this PC's card (ignored: `cargo test -p larp-gpu --lib
//! itemcopy::probe -- --ignored --nocapture`), VIllow 25/12/2026: what a
//! copy out of a render target reads in each layout, and whether a target
//! made with `D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS` takes more or
//! less memory (room for compression metadata) and reads right everywhere.
//! A target of the phone photo's shape (960x536 R8G8B8A8, render target
//! only, committed, made in RENDER_TARGET as the layer makes it) is drawn
//! with a smooth picture whose top 32 rows are one colour, then copied into
//! a readback buffer from each layout; the copy from COPY_SOURCE is the
//! reference. Nothing of the layer runs.

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_12_0, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{Interface, s};

const W: u32 = 960;
const H: u32 = 536;

const VS: &str = "
float4 main(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}";
const PS: &str = "
float4 main(float4 p : SV_Position) : SV_Target {
    if (p.y < 32) return float4(0.25, 0.5, 0.75, 1);
    return float4(p.x / 960, p.y / 536, 0.5 + 0.25 * sin(p.x * 0.02) * cos(p.y * 0.03), 1);
}";

fn compile(source: &str, target: windows::core::PCSTR) -> ID3DBlob {
    let mut code = None;
    let mut errors = None;
    // SAFETY: a source of `len` bytes; the out pointers are ours.
    let made = unsafe {
        D3DCompile(source.as_ptr().cast(), source.len(), s!("probe"), None, None, s!("main"), target, 0, 0, &mut code, Some(&mut errors))
    };
    if made.is_err() {
        let words = errors.map(|e: ID3DBlob| {
            // SAFETY: the blob's bytes.
            unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(e.GetBufferPointer().cast::<u8>(), e.GetBufferSize())).into_owned() }
        });
        panic!("probe shader: {made:?} {words:?}");
    }
    code.unwrap()
}

fn bytes(blob: &ID3DBlob) -> D3D12_SHADER_BYTECODE {
    // SAFETY: the blob outlives the pipeline's creation.
    unsafe { D3D12_SHADER_BYTECODE { pShaderBytecode: blob.GetBufferPointer(), BytecodeLength: blob.GetBufferSize() } }
}

fn desc(width: u64, height: u32, format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width,
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: flags,
        ..Default::default()
    }
}

fn desc1(d: &D3D12_RESOURCE_DESC) -> D3D12_RESOURCE_DESC1 {
    D3D12_RESOURCE_DESC1 {
        Dimension: d.Dimension,
        Alignment: d.Alignment,
        Width: d.Width,
        Height: d.Height,
        DepthOrArraySize: d.DepthOrArraySize,
        MipLevels: d.MipLevels,
        Format: d.Format,
        SampleDesc: d.SampleDesc,
        Layout: d.Layout,
        Flags: d.Flags,
        SamplerFeedbackMipRegion: D3D12_MIP_REGION::default(),
    }
}

/// What a copy read, against the reference.
struct Read {
    differ: usize,
    zero: usize,
    /// Of the 8x8 cells of rows 32..256, those whose right half is all zero
    /// while their left half is not (the photos' pattern).
    half_cells: usize,
    cells: usize,
}

fn judge(got: &[u8], reference: Option<&[u8]>) -> Read {
    let px = |x: u32, y: u32| {
        let o = ((y * W + x) * 4) as usize;
        &got[o..o + 4]
    };
    let mut r = Read { differ: 0, zero: 0, half_cells: 0, cells: 0 };
    for y in 0..H {
        for x in 0..W {
            let p = px(x, y);
            if p == [0, 0, 0, 0] {
                r.zero += 1;
            }
            if let Some(reference) = reference {
                let o = ((y * W + x) * 4) as usize;
                if p.iter().zip(&reference[o..o + 4]).any(|(a, b)| a.abs_diff(*b) > 2) {
                    r.differ += 1;
                }
            }
        }
    }
    for cy in (32..256).step_by(8) {
        for cx in (0..W).step_by(8) {
            r.cells += 1;
            let any = |x0: u32| (0..8).any(|dy| (x0..x0 + 4).any(|x| px(cx + x, cy + dy) != [0, 0, 0, 0]));
            if any(0) && !any(4) {
                r.half_cells += 1;
            }
        }
    }
    r
}

struct Gpu {
    device: ID3D12Device,
    device10: ID3D12Device10,
    queue: ID3D12CommandQueue,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    rtvs: ID3D12DescriptorHeap,
}

fn gpu() -> Gpu {
    // SAFETY: plain creation calls with our own out pointers and descriptions.
    unsafe {
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
        let device = device.unwrap();
        let device10: ID3D12Device10 = device.cast().expect("ID3D12Device10 (enhanced barriers)");
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
            .unwrap();
        let mut blob = None;
        D3D12SerializeRootSignature(
            &D3D12_ROOT_SIGNATURE_DESC { Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE, ..Default::default() },
            D3D_ROOT_SIGNATURE_VERSION_1,
            &mut blob,
            None,
        )
        .unwrap();
        let blob: ID3DBlob = blob.unwrap();
        let root: ID3D12RootSignature = device
            .CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()))
            .unwrap();
        let (vs, ps) = (compile(VS, s!("vs_5_0")), compile(PS, s!("ps_5_0")));
        let mut pso = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(root.clone())),
            VS: bytes(&vs),
            PS: bytes(&ps),
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                DepthClipEnable: true.into(),
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
        pso.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
        let pipeline: ID3D12PipelineState = device.CreateGraphicsPipelineState(&pso).unwrap();
        drop(ManuallyDrop::into_inner(pso.pRootSignature));
        let rtvs: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() })
            .unwrap();
        Gpu { device, device10, queue, root, pipeline, rtvs }
    }
}

fn texture_barrier(texture: &ID3D12Resource, sync: [D3D12_BARRIER_SYNC; 2], access: [D3D12_BARRIER_ACCESS; 2], layout: [D3D12_BARRIER_LAYOUT; 2]) -> D3D12_TEXTURE_BARRIER {
    D3D12_TEXTURE_BARRIER {
        SyncBefore: sync[0],
        SyncAfter: sync[1],
        AccessBefore: access[0],
        AccessAfter: access[1],
        LayoutBefore: layout[0],
        LayoutAfter: layout[1],
        // SAFETY: borrowed for the call; never released through the barrier.
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    }
}

/// How a case's target is made, drawn and left for the copy.
struct Case {
    what: &'static str,
    simultaneous: bool,
    made_in: D3D12_BARRIER_LAYOUT,
    /// The barrier before the draw: from this layout to RENDER_TARGET, with
    /// the discard flag or not (`None`: none, drawn in `made_in`).
    first: Option<(D3D12_BARRIER_LAYOUT, bool)>,
    /// The barrier before the copy: to this layout with this access
    /// (`None`: a global barrier only, the layout left as it was).
    layout: Option<(D3D12_BARRIER_LAYOUT, D3D12_BARRIER_ACCESS)>,
    /// Placed over the memory of another target of its description that was
    /// cleared to another colour first (a recycled allocation).
    stale: bool,
    /// The barrier before the copy names UNDEFINED as the layout before (a
    /// title that takes a texture it no longer needs the contents of, or a
    /// console texture with no compression to lose), with the discard flag
    /// or not.
    undefined: Option<bool>,
    /// The barrier before the copy with this sync (and access) before, the
    /// draw's writes not waited for as they should be (`Some(NONE)` with no
    /// access); with `layout` `None`: no barrier at all.
    sync_before: Option<D3D12_BARRIER_SYNC>,
    /// `LARP_ITEM_COPY_BARRIER`'s barrier just before the copy: from the
    /// layout the texture is in to COPY_SOURCE, waiting for all work before
    /// (`crate::barriers::around`).
    fix: bool,
    /// The same as a global barrier: all work before, all after, any access
    /// (`crate::barriers::FULL`), the layout left as it is.
    global_fix: bool,
}

/// A fresh target drawn as `case` says and copied into a readback buffer:
/// its rows packed.
fn run(g: &Gpu, case: &Case) -> Option<Vec<u8>> {
    let Case { simultaneous, made_in, first, layout, stale, undefined, sync_before: racing, fix, global_fix, .. } = *case;
    let from_layout = match first {
        Some((before, discard)) if simultaneous && !discard => before,
        Some(_) => D3D12_BARRIER_LAYOUT_RENDER_TARGET,
        None => made_in,
    };
    let flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
        | if simultaneous { D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS } else { D3D12_RESOURCE_FLAG_NONE };
    let d = desc(u64::from(W), H, DXGI_FORMAT_R8G8B8A8_UNORM, flags);
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    // SAFETY: plain creation and recording on live objects, waited for before
    // the buffer is read.
    unsafe {
        let mut texture: Option<ID3D12Resource> = None;
        // A recycled allocation: a heap, another target over it cleared
        // first (in its own submission), then ours placed at the same offset.
        let mut stale_heap: Option<ID3D12Heap> = None;
        let made = if stale {
            let info = g.device.GetResourceAllocationInfo(0, &[desc(u64::from(W), H, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)]);
            let mut h: Option<ID3D12Heap> = None;
            g.device
                .CreateHeap(
                    &D3D12_HEAP_DESC {
                        SizeInBytes: info.SizeInBytes,
                        Properties: heap,
                        Alignment: info.Alignment,
                        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES,
                    },
                    &mut h,
                )
                .unwrap();
            let h = h.unwrap();
            let mut other: Option<ID3D12Resource> = None;
            let other_desc = desc(u64::from(W), H, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
            g.device10
                .CreatePlacedResource2(&h, 0, &desc1(&other_desc), D3D12_BARRIER_LAYOUT_RENDER_TARGET, None, None, &mut other)
                .unwrap();
            let other = other.unwrap();
            let allocator: ID3D12CommandAllocator = g.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList7 =
                g.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            let rtv = g.rtvs.GetCPUDescriptorHandleForHeapStart();
            g.device.CreateRenderTargetView(&other, None, rtv);
            let b = texture_barrier(
                &other,
                [D3D12_BARRIER_SYNC_NONE, D3D12_BARRIER_SYNC_RENDER_TARGET],
                [D3D12_BARRIER_ACCESS_NO_ACCESS, D3D12_BARRIER_ACCESS_RENDER_TARGET],
                [D3D12_BARRIER_LAYOUT_UNDEFINED, D3D12_BARRIER_LAYOUT_RENDER_TARGET],
            );
            let mut b = b;
            b.Flags = D3D12_TEXTURE_BARRIER_FLAG_DISCARD;
            list.Barrier(&[D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_TEXTURE, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: &b } }]);
            list.ClearRenderTargetView(rtv, &[0.9, 0.1, 0.3, 1.0], None);
            list.Close().unwrap();
            g.queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            wait(g);
            drop(other);
            let placed = g.device10.CreatePlacedResource2(&h, 0, &desc1(&d), made_in, None, None, &mut texture);
            stale_heap = Some(h);
            placed
        } else {
            g.device10.CreateCommittedResource3(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc1(&d),
                made_in,
                None,
                None::<&ID3D12ProtectedResourceSession>,
                None,
                &mut texture,
            )
        };
        if let Err(e) = made {
            println!("    not made: {e}");
            return None;
        }
        let texture = texture.unwrap();
        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0u64;
        g.device.GetCopyableFootprints(&d, 0, 1, 0, Some(&mut footprint), None, None, Some(&mut total));
        let back_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: total,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut back: Option<ID3D12Resource> = None;
        g.device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &back_desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut back,
            )
            .unwrap();
        let back = back.unwrap();
        let allocator: ID3D12CommandAllocator = g.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
        let list: ID3D12GraphicsCommandList7 =
            g.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, &g.pipeline).unwrap();
        let rtv = g.rtvs.GetCPUDescriptorHandleForHeapStart();
        g.device.CreateRenderTargetView(&texture, None, rtv);
        if let Some((before, discard)) = first {
            let mut b = texture_barrier(
                &texture,
                [D3D12_BARRIER_SYNC_NONE, D3D12_BARRIER_SYNC_RENDER_TARGET],
                [
                    if before == D3D12_BARRIER_LAYOUT_UNDEFINED { D3D12_BARRIER_ACCESS_NO_ACCESS } else { D3D12_BARRIER_ACCESS_COMMON },
                    D3D12_BARRIER_ACCESS_RENDER_TARGET,
                ],
                [before, if simultaneous && !discard { before } else { D3D12_BARRIER_LAYOUT_RENDER_TARGET }],
            );
            if simultaneous && discard {
                // (A simultaneous target's case of COMMON -> RENDER_TARGET.)
                b.Flags = D3D12_TEXTURE_BARRIER_FLAG_NONE;
            }
            if before != D3D12_BARRIER_LAYOUT_UNDEFINED {
                b.SyncBefore = D3D12_BARRIER_SYNC_ALL;
            }
            if discard && !simultaneous {
                b.Flags = D3D12_TEXTURE_BARRIER_FLAG_DISCARD;
            }
            list.Barrier(&[D3D12_BARRIER_GROUP {
                Type: D3D12_BARRIER_TYPE_TEXTURE,
                NumBarriers: 1,
                Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: &b },
            }]);
        }
        list.SetGraphicsRootSignature(&g.root);
        list.OMSetRenderTargets(1, Some(&rtv), false, None);
        list.RSSetViewports(&[D3D12_VIEWPORT { Width: W as f32, Height: H as f32, MaxDepth: 1.0, ..Default::default() }]);
        list.RSSetScissorRects(&[windows::Win32::Foundation::RECT { right: W as i32, bottom: H as i32, ..Default::default() }]);
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list.DrawInstanced(3, 1, 0, 0);
        match layout {
            Some((to, access)) => {
                let (sync_before, access_before) = if from_layout == D3D12_BARRIER_LAYOUT_RENDER_TARGET {
                    (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET)
                } else {
                    (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON)
                };
                let mut b = texture_barrier(&texture, [sync_before, D3D12_BARRIER_SYNC_COPY], [access_before, access], [from_layout, to]);
                if let Some(sync) = racing {
                    b.SyncBefore = sync;
                    if sync == D3D12_BARRIER_SYNC_NONE {
                        b.AccessBefore = D3D12_BARRIER_ACCESS_NO_ACCESS;
                    }
                }
                if let Some(discard) = undefined {
                    b.LayoutBefore = D3D12_BARRIER_LAYOUT_UNDEFINED;
                    b.AccessBefore = D3D12_BARRIER_ACCESS_NO_ACCESS;
                    if discard {
                        b.Flags = D3D12_TEXTURE_BARRIER_FLAG_DISCARD;
                    }
                }
                list.Barrier(&[D3D12_BARRIER_GROUP {
                    Type: D3D12_BARRIER_TYPE_TEXTURE,
                    NumBarriers: 1,
                    Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: &b },
                }]);
            }
            None if racing.is_some() => {}
            None => {
                let b = D3D12_GLOBAL_BARRIER {
                    SyncBefore: D3D12_BARRIER_SYNC_RENDER_TARGET,
                    SyncAfter: D3D12_BARRIER_SYNC_COPY,
                    AccessBefore: D3D12_BARRIER_ACCESS_RENDER_TARGET,
                    AccessAfter: D3D12_BARRIER_ACCESS_COPY_SOURCE,
                };
                list.Barrier(&[D3D12_BARRIER_GROUP {
                    Type: D3D12_BARRIER_TYPE_GLOBAL,
                    NumBarriers: 1,
                    Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &b },
                }]);
            }
        }
        if global_fix {
            let b = D3D12_GLOBAL_BARRIER {
                SyncBefore: D3D12_BARRIER_SYNC_ALL,
                SyncAfter: D3D12_BARRIER_SYNC_ALL,
                AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
                AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
            };
            list.Barrier(&[D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &b } }]);
        }
        if fix {
            let now = layout.map_or(from_layout, |(to, _)| to);
            let b = texture_barrier(
                &texture,
                [D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_SYNC_COPY],
                [D3D12_BARRIER_ACCESS_COMMON, D3D12_BARRIER_ACCESS_COPY_SOURCE],
                [now, D3D12_BARRIER_LAYOUT_COPY_SOURCE],
            );
            list.Barrier(&[D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_TEXTURE, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: &b } }]);
        }
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&back),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        if let Err(e) = list.Close() {
            println!("    the list was refused at Close: {e}");
            return None;
        }
        g.queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        wait(g);
        let mut mapped = std::ptr::null_mut();
        back.Map(0, None, Some(&mut mapped)).unwrap();
        let all = std::slice::from_raw_parts(mapped.cast::<u8>(), total as usize);
        let pitch = footprint.Footprint.RowPitch as usize;
        let rows = crate::photowatch::pack_rows(&all[footprint.Offset as usize..], pitch, (W * 4) as usize, H as usize);
        back.Unmap(0, None);
        drop(texture);
        drop(stale_heap);
        Some(rows)
    }
}

/// Waits for the queue's work so far.
fn wait(g: &Gpu) {
    // SAFETY: plain calls on live objects.
    unsafe {
        let fence: ID3D12Fence = g.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        g.queue.Signal(&fence, 1).unwrap();
        let event = CreateEventW(None, false, false, None).unwrap();
        fence.SetEventOnCompletion(1, event).unwrap();
        assert_eq!(WaitForSingleObject(event, 10_000), WAIT_OBJECT_0, "probe fence");
        CloseHandle(event).unwrap();
        g.device.GetDeviceRemovedReason().unwrap();
    }
}

#[test]
#[ignore = "runs on this PC's D3D12 card; prints what a copy out of a render target reads"]
fn copy_out_of_a_target_by_layout() {
    let g = gpu();
    // SAFETY: plain queries on a live device.
    unsafe {
        let name = {
            let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory4 =
                windows::Win32::Graphics::Dxgi::CreateDXGIFactory2(windows::Win32::Graphics::Dxgi::DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter: windows::Win32::Graphics::Dxgi::IDXGIAdapter1 = factory.EnumAdapterByLuid(g.device.GetAdapterLuid()).unwrap();
            let d = adapter.GetDesc1().unwrap();
            String::from_utf16_lossy(&d.Description).trim_end_matches('\0').to_owned()
        };
        println!("card: {name}");
        let rt = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let sim = D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS;
        for (what, w, h, f, flags) in [
            ("photo 960x536 R8G8B8A8, target", 960u64, 536u32, DXGI_FORMAT_R8G8B8A8_UNORM, rt),
            ("thumbnail 536x536 R8G8B8A8, target", 536, 536, DXGI_FORMAT_R8G8B8A8_UNORM, rt),
            ("scene 1920x1080 R10G10B10A2, target+UAV (the photo draw's source)", 1920, 1080, DXGI_FORMAT_R10G10B10A2_UNORM, rt | uav),
            ("scene 1920x1080 R10G10B10A2, target", 1920, 1080, DXGI_FORMAT_R10G10B10A2_UNORM, rt),
            ("1920x1072 B5G5R5A1, target+UAV (the pool member over the source)", 1920, 1072, DXGI_FORMAT_B5G5R5A1_UNORM, rt | uav),
            ("1920x1072 B8G8R8A8, target (what the source is drawn from)", 1920, 1072, DXGI_FORMAT_B8G8R8A8_UNORM, rt),
        ] {
            let plain = g.device.GetResourceAllocationInfo(0, &[desc(w, h, f, flags)]);
            let simul = g.device.GetResourceAllocationInfo(0, &[desc(w, h, f, flags | sim)]);
            println!(
                "size {what}: {:#x} (align {:#x}); with simultaneous access {:#x} (align {:#x}){}",
                plain.SizeInBytes,
                plain.Alignment,
                simul.SizeInBytes,
                simul.Alignment,
                if plain.SizeInBytes != simul.SizeInBytes { "  <- differs: room for compression metadata" } else { "" }
            );
        }
    }
    let rt = D3D12_BARRIER_LAYOUT_RENDER_TARGET;
    let common = D3D12_BARRIER_LAYOUT_COMMON;
    let undefined = D3D12_BARRIER_LAYOUT_UNDEFINED;
    let to_copy = Some((D3D12_BARRIER_LAYOUT_COPY_SOURCE, D3D12_BARRIER_ACCESS_COPY_SOURCE));
    let reference = run(
        &g,
        &Case { what: "reference", simultaneous: false, made_in: rt, first: None, layout: to_copy, stale: false, undefined: None, sync_before: None, fix: false, global_fix: false },
    )
    .expect("the reference target");
    let r = judge(&reference, None);
    println!("reference (made in RENDER_TARGET, drawn, -> COPY_SOURCE, copied): {} zero pixels, {}/{} half cells", r.zero, r.half_cells, r.cells);
    let c = |what, simultaneous, made_in, first, layout, stale| Case { what, simultaneous, made_in, first, layout, stale, undefined: None, sync_before: None, fix: false, global_fix: false };
    let u = |what, discard, layout| Case { what, simultaneous: false, made_in: rt, first: None, layout: Some(layout), stale: false, undefined: Some(discard), sync_before: None, fix: false, global_fix: false };
    let r = |what, sync, layout| Case { what, simultaneous: false, made_in: rt, first: None, layout, stale: false, undefined: None, sync_before: Some(sync), fix: false, global_fix: false };
    let fixed = |what, sync, layout| Case { what, simultaneous: false, made_in: rt, first: None, layout, stale: false, undefined: None, sync_before: Some(sync), fix: true, global_fix: false };
    let global = |what, sync, layout| Case { what, simultaneous: false, made_in: rt, first: None, layout, stale: false, undefined: None, sync_before: Some(sync), fix: false, global_fix: true };
    let cases = [
        c("made in RENDER_TARGET, left there (a global barrier only)", false, rt, None, None, false),
        c("-> COMMON", false, rt, None, Some((common, D3D12_BARRIER_ACCESS_COPY_SOURCE)), false),
        c("-> GENERIC_READ", false, rt, None, Some((D3D12_BARRIER_LAYOUT_GENERIC_READ, D3D12_BARRIER_ACCESS_COPY_SOURCE)), false),
        c("-> DIRECT_QUEUE_GENERIC_READ", false, rt, None, Some((D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_GENERIC_READ, D3D12_BARRIER_ACCESS_COPY_SOURCE)), false),
        c("made in COMMON (as the layer makes an object at an address), COMMON -> RT, -> COPY_SOURCE", false, common, Some((common, false)), to_copy, false),
        c("made in COMMON, UNDEFINED -> RT without discard, -> COPY_SOURCE", false, common, Some((undefined, false)), to_copy, false),
        c("made in COMMON, UNDEFINED -> RT with discard, -> COPY_SOURCE", false, common, Some((undefined, true)), to_copy, false),
        c("made in COMMON, UNDEFINED -> RT without discard, left in RT", false, common, Some((undefined, false)), None, false),
        c("recycled memory, made in COMMON, UNDEFINED -> RT without discard, -> COPY_SOURCE", false, common, Some((undefined, false)), to_copy, true),
        c("recycled memory, made in COMMON, UNDEFINED -> RT with discard, -> COPY_SOURCE", false, common, Some((undefined, true)), to_copy, true),
        c("recycled memory, made in COMMON, UNDEFINED -> RT without discard, left in RT", false, common, Some((undefined, false)), None, true),
        c("recycled memory, made in RENDER_TARGET, no barrier, left in RT", false, rt, None, None, true),
        c("simultaneous, made in COMMON, drawn in COMMON, copied in COMMON", true, common, None, None, false),
        c("simultaneous, recycled memory, made in COMMON, drawn in COMMON, copied", true, common, None, None, true),
        c("simultaneous, made in COMMON, COMMON -> COMMON (access -> RT), drawn, global barrier, copied", true, common, Some((common, false)), None, false),
        c("simultaneous, made in COMMON, COMMON -> COMMON (access -> RT), drawn, COMMON -> COPY_SOURCE (refused?)", true, common, Some((common, false)), to_copy, false),
        c("simultaneous, made in COMMON, COMMON -> RENDER_TARGET (refused?)", true, common, Some((common, true)), None, false),
    ];
    let copy_source = (D3D12_BARRIER_LAYOUT_COPY_SOURCE, D3D12_BARRIER_ACCESS_COPY_SOURCE);
    let generic = (D3D12_BARRIER_LAYOUT_GENERIC_READ, D3D12_BARRIER_ACCESS_COPY_SOURCE);
    let cases: Vec<Case> = cases
        .into_iter()
        .chain([
            u("drawn, then UNDEFINED -> COPY_SOURCE (no discard), copied", false, copy_source),
            u("drawn, then UNDEFINED -> COPY_SOURCE with discard, copied", true, copy_source),
            u("drawn, then UNDEFINED -> GENERIC_READ (no discard), copied", false, generic),
            u("drawn, then UNDEFINED -> COMMON (no discard), copied", false, (D3D12_BARRIER_LAYOUT_COMMON, D3D12_BARRIER_ACCESS_COPY_SOURCE)),
            r("drawn, NO barrier at all before the copy (left in RT)", D3D12_BARRIER_SYNC_ALL, None),
            r("drawn, RT -> COPY_SOURCE with SyncBefore PIXEL_SHADING (not RENDER_TARGET)", D3D12_BARRIER_SYNC_PIXEL_SHADING, Some(copy_source)),
            r("drawn, RT -> COPY_SOURCE with SyncBefore COPY", D3D12_BARRIER_SYNC_COPY, Some(copy_source)),
            r("drawn, RT -> COPY_SOURCE with SyncBefore NONE, no access", D3D12_BARRIER_SYNC_NONE, Some(copy_source)),
            fixed("FIX: drawn, no barrier of the title's, then the fix's RT -> COPY_SOURCE (sync ALL)", D3D12_BARRIER_SYNC_ALL, None),
            fixed("FIX: drawn, RT -> COPY_SOURCE with SyncBefore NONE, then the fix's COPY_SOURCE -> COPY_SOURCE (sync ALL)", D3D12_BARRIER_SYNC_NONE, Some(copy_source)),
            global("GLOBAL FIX: drawn, no barrier of the title's, then a global ALL -> ALL barrier", D3D12_BARRIER_SYNC_ALL, None),
            global("GLOBAL FIX: drawn, RT -> COPY_SOURCE with SyncBefore NONE, then a global ALL -> ALL barrier", D3D12_BARRIER_SYNC_NONE, Some(copy_source)),
            c("NOT simultaneous, made in COMMON, drawn in COMMON (no barrier), copied in COMMON", false, common, None, None, false),
            c("NOT simultaneous, made in COMMON, drawn in COMMON, COMMON -> COPY_SOURCE, copied", false, common, None, to_copy, false),
            c("NOT simultaneous, made in DIRECT_QUEUE_COMMON, drawn there, copied", false, D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_COMMON, None, None, false),
            c("NOT simultaneous, made in GENERIC_READ, drawn there, copied", false, D3D12_BARRIER_LAYOUT_GENERIC_READ, None, None, false),
        ])
        .collect();
    for case in &cases {
        println!("case {}:", case.what);
        if let Some(got) = run(&g, case) {
            let r = judge(&got, Some(&reference));
            println!(
                "    {} pixels differ from the reference, {} zero, {}/{} cells of rows 32..256 with data in their left half only",
                r.differ, r.zero, r.half_cells, r.cells
            );
        }
    }
}

/// The bytes a target drawn with the probe's picture leaves in its memory:
/// drawn in a heap, then read through a target with simultaneous access (no
/// compression on this card) placed over the same bytes, as rows packed.
fn raw_after_draw(g: &Gpu) -> Vec<u8> {
    let plain = desc(u64::from(W), H, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
    let raw = desc(
        u64::from(W),
        H,
        DXGI_FORMAT_R8G8B8A8_UNORM,
        D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
    );
    // SAFETY: plain creation and recording, waited for before reading.
    unsafe {
        let info = g.device.GetResourceAllocationInfo(0, &[plain]);
        let mut h: Option<ID3D12Heap> = None;
        g.device
            .CreateHeap(
                &D3D12_HEAP_DESC {
                    SizeInBytes: info.SizeInBytes,
                    Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    Alignment: info.Alignment,
                    Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES,
                },
                &mut h,
            )
            .unwrap();
        let h = h.unwrap();
        let mut drawn: Option<ID3D12Resource> = None;
        g.device10.CreatePlacedResource2(&h, 0, &desc1(&plain), D3D12_BARRIER_LAYOUT_UNDEFINED, None, None, &mut drawn).unwrap();
        let drawn = drawn.unwrap();
        let allocator: ID3D12CommandAllocator = g.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
        let list: ID3D12GraphicsCommandList7 =
            g.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, &g.pipeline).unwrap();
        let rtv = g.rtvs.GetCPUDescriptorHandleForHeapStart();
        g.device.CreateRenderTargetView(&drawn, None, rtv);
        let mut b = texture_barrier(
            &drawn,
            [D3D12_BARRIER_SYNC_NONE, D3D12_BARRIER_SYNC_RENDER_TARGET],
            [D3D12_BARRIER_ACCESS_NO_ACCESS, D3D12_BARRIER_ACCESS_RENDER_TARGET],
            [D3D12_BARRIER_LAYOUT_UNDEFINED, D3D12_BARRIER_LAYOUT_RENDER_TARGET],
        );
        b.Flags = D3D12_TEXTURE_BARRIER_FLAG_DISCARD;
        list.Barrier(&[D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_TEXTURE, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: &b } }]);
        list.SetGraphicsRootSignature(&g.root);
        list.OMSetRenderTargets(1, Some(&rtv), false, None);
        list.RSSetViewports(&[D3D12_VIEWPORT { Width: W as f32, Height: H as f32, MaxDepth: 1.0, ..Default::default() }]);
        list.RSSetScissorRects(&[windows::Win32::Foundation::RECT { right: W as i32, bottom: H as i32, ..Default::default() }]);
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list.DrawInstanced(3, 1, 0, 0);
        list.Close().unwrap();
        g.queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        wait(g);
        // The same bytes through a target the card does not compress.
        let mut seen: Option<ID3D12Resource> = None;
        g.device10.CreatePlacedResource2(&h, 0, &desc1(&raw), D3D12_BARRIER_LAYOUT_COMMON, None, None, &mut seen).unwrap();
        let seen = seen.unwrap();
        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0u64;
        g.device.GetCopyableFootprints(&raw, 0, 1, 0, Some(&mut footprint), None, None, Some(&mut total));
        let mut back: Option<ID3D12Resource> = None;
        g.device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: total,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut back,
            )
            .unwrap();
        let back = back.unwrap();
        let list: ID3D12GraphicsCommandList7 =
            g.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&back),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&seen),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        list.Close().unwrap();
        g.queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        wait(g);
        let mut mapped = std::ptr::null_mut();
        back.Map(0, None, Some(&mut mapped)).unwrap();
        let all = std::slice::from_raw_parts(mapped.cast::<u8>(), total as usize);
        let rows = crate::photowatch::pack_rows(&all[footprint.Offset as usize..], footprint.Footprint.RowPitch as usize, (W * 4) as usize, H as usize);
        back.Unmap(0, None);
        drop((seen, drawn, allocator));
        rows
    }
}

#[test]
#[ignore = "runs on this PC's D3D12 card; prints what a compressed target's memory holds"]
fn what_a_drawn_target_holds_in_its_memory() {
    let g = gpu();
    let reference = run(
        &g,
        &Case {
            what: "reference",
            simultaneous: false,
            made_in: D3D12_BARRIER_LAYOUT_RENDER_TARGET,
            first: None,
            layout: Some((D3D12_BARRIER_LAYOUT_COPY_SOURCE, D3D12_BARRIER_ACCESS_COPY_SOURCE)),
            stale: false,
            undefined: None,
            sync_before: None,
            fix: false,
            global_fix: false,
        },
    )
    .unwrap();
    let raw = raw_after_draw(&g);
    let r = judge(&raw, Some(&reference));
    println!(
        "memory of a drawn target read raw: {} pixels differ from the picture, {} zero, {}/{} cells of rows 32..256 with data in their left half only",
        r.differ, r.zero, r.half_cells, r.cells
    );
    let zero = |y: u32| (0..W).filter(|&x| raw[((y * W + x) * 4) as usize..][..4] == [0, 0, 0, 0]).count();
    println!("zero pixels in rows 0, 16, 31, 32, 40, 100, 300: {:?}", [0, 16, 31, 32, 40, 100, 300].map(zero));
    let mut cell = [[0usize; 8]; 8];
    for cy in (32..256).step_by(8) {
        for cx in (0..W).step_by(8) {
            for (dy, row) in cell.iter_mut().enumerate() {
                for (dx, n) in row.iter_mut().enumerate() {
                    let o = (((cy + dy as u32) * W + cx + dx as u32) * 4) as usize;
                    if raw[o..o + 4] != [0, 0, 0, 0] {
                        *n += 1;
                    }
                }
            }
        }
    }
    println!("non-zero pixels by place in the 8x8 cells of rows 32..256 (as counted for the photos):");
    for row in cell {
        println!("    {row:?}");
    }
    let path = std::env::temp_dir().join("villow-probe-raw-960x536.rgba");
    std::fs::write(&path, &raw).unwrap();
    println!("raw memory written to {}", path.display());
}
