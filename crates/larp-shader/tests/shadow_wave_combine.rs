//! The replacements of `07c93bfb77fecebb` (CS_TraceShadowRays_Full) and `191ecaed66eea3b1`
//! (CS_ShadowRenderTiledCascades): the Wave32 halves of the first combined through group
//! memory, and the second's wave and tile flags set with atomic ORs.
//!
//! From larpcity (git.larpcity.xyz/larpcity/larp) 065d677 (`tests/shadow_tile_count.rs`),
//! GPL-3.0-or-later. The `191ecaed` checks are rewritten for VIllow's form of that program
//! (the per-lane console listing, Larp-Navi's), which differs from larpcity's.

const CLASSIFY: &str = include_str!("../../../shaders/replace/191ecaed66eea3b1.compute.hlsl");
const TRACE_SHADOW_RAYS: &str =
    include_str!("../../../shaders/replace/07c93bfb77fecebb.compute.hlsl");

/// The lines of `source` without comments and indentation, empty ones left out.
fn code(source: &str) -> Vec<&str> {
    source
        .lines()
        .map(|l| l.split("//").next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Where `block` begins in `lines` as consecutive lines, if it does.
fn find(lines: &[&str], block: &[&str]) -> Option<usize> {
    lines.windows(block.len()).position(|w| w == block)
}

/// The one line of `lines` that `is` takes; `what` names it in the failure.
fn only<'a>(lines: &[&'a str], what: &str, is: impl Fn(&str) -> bool) -> &'a str {
    let found: Vec<&str> = lines.iter().copied().filter(|l| is(l)).collect();
    assert_eq!(found.len(), 1, "one line {what}: {found:?}");
    found[0]
}

/// The one line of `lines` that begins with `start`.
fn line<'a>(lines: &[&'a str], start: &str) -> &'a str {
    only(lines, &format!("begins with {start:?}"), |l| {
        l.starts_with(start)
    })
}

/// Hardens `191ecaed66eea3b1` so the console-wave exchange flags (`wave_flags`, before the
/// barriers at 0x3f88 and 0x7610) and bit 14 of the tile's flag word are set with
/// `InterlockedOr`: the plain stores wrote the constant 1 from many lanes, and the tile word
/// was read, ORed with `0x4000u` and written back by the first lane of every host wave.
#[test]
fn the_classifier_sets_wave_and_tile_flags_atomically() {
    let lines = code(CLASSIFY);
    assert_eq!(
        line(&lines, "RWBuffer<uint> heap_rwbuffer_uint("),
        "RWBuffer<uint> heap_rwbuffer_uint(uint i) { RWBuffer<uint> r = ResourceDescriptorHeap[i]; return r; }",
        "the integer view of the tile list an atomic needs"
    );
    assert_eq!(
        line(&lines, "void typed_rw_or("),
        "void typed_rw_or(uint e, uint i, uint w) { InterlockedOr(heap_rwbuffer_uint(min(e, NULL_SLOT))[min(i, MAX_INDEX)], w); }",
        "the classifier's atomic OR into a tile word"
    );
    for exchange in 0..2 {
        let atomic = format!("if (live && vcc) InterlockedOr(wave_flags[{exchange}u * 4u + (gi >> 6u)], 1u);");
        assert!(lines.contains(&atomic.as_str()), "exchange {exchange}'s flag must be set via InterlockedOr");
    }
    let all = lines.join("\n");
    assert!(
        !all.contains("] = 1u;"),
        "plain constant write to wave_flags should be hardened to InterlockedOr"
    );
    assert!(
        all.contains("typed_rw_or(e_0_780, i, 0x4000u);"),
        "tile flag bit 14 must be set via typed_rw_or"
    );
    assert!(
        !all.contains("| 0x4000u"),
        "non-atomic OR of tile flag bit 14 must be absent"
    );
}

#[test]
fn trace_shadow_rays_combines_both_wave32_halves_via_lds() {
    let lines = code(TRACE_SHADOW_RAYS);
    assert!(
        lines.contains(&"[WaveSize(32)]") && lines.contains(&"[numthreads(64, 1, 1)]"),
        "07c93bfb must compile as two 32-lane waves per 64-thread group"
    );
    assert!(
        lines.contains(&"groupshared uint _79[1155];"),
        "07c93bfb LDS allocation must be 1155 dwords"
    );
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("_14780") || l.contains("_14791")),
        "dead first-lane variables _14780/_14791 must be removed"
    );

    let lane0_start = lines
        .iter()
        .position(|l| *l == "if (0u == ((_115 << 3u) + _110))")
        .expect("lane-0 branch in 07c93bfb");
    let mut depth = 0i32;
    let mut lane0_end = None;
    for (i, l) in lines.iter().enumerate().skip(lane0_start + 1) {
        depth += l.matches('{').count() as i32 - l.matches('}').count() as i32;
        if depth == 0 && *l == "}" {
            lane0_end = Some(i);
            break;
        }
    }
    let lane0_end = lane0_end.expect("closing brace of lane-0 branch");

    // No half-wave `countbits(_13676 ? 0u : ...)` pattern may remain outside the lane-0 branch.
    for (i, l) in lines.iter().enumerate() {
        if (lane0_start..=lane0_end).contains(&i) {
            continue;
        }
        assert!(
            !l.contains("countbits(_13676") && !l.contains("countbits("),
            "half-wave countbits remained outside lane-0 branch at code line {i}: {l}"
        );
    }

    let combine1: &[&str] = &[
        "uint4 _13674 = WaveActiveBallot(4294967295u == _13667);",
        "uint _13675 = _13674.x;",
        "bool _13676 = _150 >= 32u;",
        "if (WaveIsFirstLane())",
        "{",
        "_79[_13676 ? 1153u : 1152u] = _13675;",
        "}",
        "GroupMemoryBarrierWithGroupSync();",
        "uint _13675_lo = _13676 ? _79[1152u] : _13675;",
        "uint _13675_hi = _13676 ? _13675 : _79[1153u];",
        "bool _13684 = (_13675_lo | _13675_hi) != 0u;",
    ];
    let combine1_start = find(&lines, combine1)
        .expect("first 32-lane LDS combine block (single barrier, no redundant second barrier)");
    let combine1_end = combine1_start + combine1.len() - 1;

    let combine2_start = lines
        .iter()
        .position(|l| *l == "uint4 _14775 = WaveActiveBallot(true);")
        .expect("start of second 32-lane LDS combine block");
    assert_eq!(
        lines.get(lane0_start - 1).copied(),
        Some("GroupMemoryBarrierWithGroupSync();"),
        "group barrier must precede the lane-0 branch"
    );
    let combine2_end = lane0_start - 1;
    let combine2 = &lines[combine2_start..=combine2_end];
    for expected in [
        "uint _lds_base1 = _13676 ? 1143u : 1136u;",
        "GroupMemoryBarrierWithGroupSync();",
        "uint _14777 = _13676 ? _79[1136u] : _14776;",
        "uint _14778 = _13676 ? _14776 : _79[1143u];",
        "uint _14792 = (_14777 != 0u) ? (_13676 ? _79[1137u] : _14790_local) : (_13676 ? _14790_local : _79[1144u]);",
        "uint _14805 = (_14777 != 0u) ? (_13676 ? _79[1138u] : _14767_local) : (_13676 ? _14767_local : _79[1145u]);",
        "uint _14819 = min(_13676 ? _79[1139u] : _14819_local, _13676 ? _14819_local : _79[1146u]);",
        "precise float _14820 = (_13676 ? asfloat(_79[1140u]) : _14820_local) + (_13676 ? _14820_local : asfloat(_79[1147u]));",
        "precise float _14821 = (_13676 ? asfloat(_79[1141u]) : _14821_local) + (_13676 ? _14821_local : asfloat(_79[1148u]));",
        "float _14836 = min(_13676 ? asfloat(_79[1142u]) : _14836_local, _13676 ? _14836_local : asfloat(_79[1149u]));",
        "uint _lds_base2 = _13676 ? 1152u : 1150u;",
        "uint _14796_lo = _13676 ? _79[1150u] : _14796;",
        "uint _14796_hi = _13676 ? _14796 : _79[1152u];",
        "uint _14809_lo = _13676 ? _79[1151u] : _14809;",
        "uint _14809_hi = _13676 ? _14809 : _79[1153u];",
        "bool _14858 = ((_14803 == 0u) && (4.0f < float(uint(_14843)))) && ((_14777 | _14778) != 0u);",
    ] {
        assert!(
            combine2.contains(&expected),
            "missing expected combine2 statement: {expected}"
        );
    }

    // `_79[1136..1153]` (and `_lds_base1`/`_lds_base2`) must be touched only inside the two combine blocks.
    for (i, l) in lines.iter().enumerate() {
        let in_combine = (combine1_start..=combine1_end).contains(&i)
            || (combine2_start..=combine2_end).contains(&i);
        if in_combine {
            continue;
        }
        assert!(
            !l.contains("_lds_base1") && !l.contains("_lds_base2"),
            "_lds_base used outside combine blocks at code line {i}: {l}"
        );
        let mut rest = *l;
        while let Some(pos) = rest.find("_79[") {
            let after = &rest[pos + 4..];
            let end = after.find(']').expect("closing bracket on _79");
            let index = &after[..end];
            assert!(
                matches!(index, "1155" | "1154u" | "1024u"),
                "_79[{index}] accessed outside combine blocks at code line {i}: {l}"
            );
            rest = &after[end + 1..];
        }
    }
}

#[cfg(windows)]
fn find_dxc_exe() -> Option<std::path::PathBuf> {
    if let Some(named) = std::env::var_os("DXC").filter(|v| !v.is_empty()) {
        return Some(std::path::PathBuf::from(named));
    }
    let kits = std::path::Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|ver| ver.path().join("x64").join("dxc.exe"))
        .filter(|exe| exe.is_file())
        .collect();
    found.sort();
    if let Some(newest) = found.pop() {
        return Some(newest);
    }
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join("dxc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(windows)]
fn compile_wave32_probe_hlsl(source: &str) -> Result<Vec<u8>, String> {
    let Some(dxc) = find_dxc_exe() else {
        return Err("no dxc.exe found via DXC, Windows Kits 10, or PATH".to_owned());
    };
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("larp-wave32-probe-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let hlsl = dir.join("probe.compute.hlsl");
    let dxil = dir.join("probe.compute.dxil");
    std::fs::write(&hlsl, source).map_err(|e| format!("{}: {e}", hlsl.display()))?;
    let run = std::process::Command::new(&dxc)
        .args([
            "-nologo",
            "-T",
            "cs_6_6",
            "-E",
            "main",
            "-HV",
            "2021",
            "-O3",
            "-Qstrip_reflect",
            "-Qstrip_debug",
        ])
        .arg(&hlsl)
        .arg("-Fo")
        .arg(&dxil)
        .output();
    let bytes = match run {
        Ok(out) if out.status.success() => {
            std::fs::read(&dxil).map_err(|e| format!("read dxil: {e}"))
        }
        Ok(out) => {
            let _ = std::fs::remove_dir_all(&dir);
            panic!(
                "dxc ({}) failed compiling Wave32 combine kernel:\n{}",
                dxc.display(),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        Err(e) => Err(format!("dxc ({}) could not execute: {e}", dxc.display())),
    };
    let _ = std::fs::remove_dir_all(&dir);
    bytes
}

/// Executes the `07c93bfb` Wave32+LDS combine logic at `[WaveSize(32)] [numthreads(64, 1, 1)]` on
/// every available SM 6.6 Wave32 D3D12 adapter (hardware and WARP) across opposing half-wave cases.
#[cfg(windows)]
#[test]
fn trace_shadow_rays_wave32_lds_combine_handles_opposing_halves() {
    use std::mem::ManuallyDrop;
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::core::Interface;

    const KERNEL_HLSL: &str = r#"
ByteAddressBuffer inputs : register(t0, space0);
RWByteAddressBuffer outputs : register(u0, space0);
groupshared uint _79[1155];

[WaveSize(32)]
[numthreads(64, 1, 1)]
void main(uint3 group_id : SV_GroupID)
{
    _79[1154u] = 0u;
    GroupMemoryBarrierWithGroupSync();
    uint _107;
    InterlockedAdd(_79[1154u], (WaveGetLaneIndex() == 0u) ? 32u : 0u, _107);
    uint _108 = WaveReadLaneFirst(_107);
    uint _113 = _108 + WaveGetLaneIndex();
    uint _150 = _113 & 63u;
    bool _13676 = _150 >= 32u;

    uint in_off = (group_id.x * 64u + _150) * 24u;
    uint pred1 = inputs.Load(in_off + 0u);
    uint mask_active = inputs.Load(in_off + 4u);
    uint _14790 = inputs.Load(in_off + 8u);
    uint _14767 = inputs.Load(in_off + 12u);
    float _14769 = asfloat(inputs.Load(in_off + 16u));
    float depth_val = asfloat(inputs.Load(in_off + 20u));
    precise float _14786 = _14769 * _14769;

    uint _13667 = (pred1 != 0u) ? 4294967295u : 0u;
    uint4 _13674 = WaveActiveBallot(4294967295u == _13667);
    uint _13675 = _13674.x;
    if (WaveIsFirstLane())
    {
        _79[_13676 ? 1153u : 1152u] = _13675;
    }
    GroupMemoryBarrierWithGroupSync();
    uint _13675_lo = _13676 ? _79[1152u] : _13675;
    uint _13675_hi = _13676 ? _13675 : _79[1153u];
    bool _13684 = (_13675_lo | _13675_hi) != 0u;

    uint4 _14775 = WaveActiveBallot(mask_active != 0u);
    uint _14776 = _14775.x;
    uint first_local_lane = (_14776 != 0u) ? firstbitlow(_14776) : 0u;
    uint _14790_local = WaveReadLaneAt(_14790, first_local_lane);
    uint _14767_local = WaveReadLaneAt(_14767, first_local_lane);
    uint _14819_local = WaveActiveMin(_14767);
    float _14820_local = WaveActiveSum(_14769);
    float _14821_local = WaveActiveSum((_14769 == 0.0f) ? 0.0f : _14786);
    float _14836_local = WaveActiveMin(depth_val);
    uint _lds_base1 = _13676 ? 1143u : 1136u;
    if (WaveIsFirstLane())
    {
        _79[_lds_base1 + 0u] = _14776;
        _79[_lds_base1 + 1u] = _14790_local;
        _79[_lds_base1 + 2u] = _14767_local;
        _79[_lds_base1 + 3u] = _14819_local;
        _79[_lds_base1 + 4u] = asuint(_14820_local);
        _79[_lds_base1 + 5u] = asuint(_14821_local);
        _79[_lds_base1 + 6u] = asuint(_14836_local);
    }
    GroupMemoryBarrierWithGroupSync();
    uint _14777 = _13676 ? _79[1136u] : _14776;
    uint _14778 = _13676 ? _14776 : _79[1143u];
    uint _14792 = (_14777 != 0u) ? (_13676 ? _79[1137u] : _14790_local) : (_13676 ? _14790_local : _79[1144u]);
    uint _14805 = (_14777 != 0u) ? (_13676 ? _79[1138u] : _14767_local) : (_13676 ? _14767_local : _79[1145u]);
    uint _14819 = min(_13676 ? _79[1139u] : _14819_local, _13676 ? _14819_local : _79[1146u]);
    precise float _14820 = (_13676 ? asfloat(_79[1140u]) : _14820_local) + (_13676 ? _14820_local : asfloat(_79[1147u]));
    precise float _14821 = (_13676 ? asfloat(_79[1141u]) : _14821_local) + (_13676 ? _14821_local : asfloat(_79[1148u]));
    float _14836 = min(_13676 ? asfloat(_79[1142u]) : _14836_local, _13676 ? _14836_local : asfloat(_79[1149u]));
    uint4 _14795 = WaveActiveBallot(!(_14792 == _14790));
    uint _14796 = _14795.x;
    bool _14806 = _14805 == _14767;
    uint4 _14808 = WaveActiveBallot(!_14806);
    uint _14809 = _14808.x;
    uint _lds_base2 = _13676 ? 1152u : 1150u;
    if (WaveIsFirstLane())
    {
        _79[_lds_base2 + 0u] = _14796;
        _79[_lds_base2 + 1u] = _14809;
    }
    GroupMemoryBarrierWithGroupSync();
    uint _14796_lo = _13676 ? _79[1150u] : _14796;
    uint _14796_hi = _13676 ? _14796 : _79[1152u];
    uint _14803 = ((_14796_lo | _14796_hi) != 0u) ? 0u : 1u;
    bool _14804 = _14803 != 0u;
    uint _14809_lo = _13676 ? _79[1151u] : _14809;
    uint _14809_hi = _13676 ? _14809 : _79[1153u];
    bool _14818 = (_14809_lo | _14809_hi) == 0u;
    uint _14842 = ((10000.0f < _14836) || (10000.0f > _14836)) ? asuint(_14836) : 0u;
    float _14843 = asfloat(_14842);
    bool _14858 = ((_14803 == 0u) && (4.0f < float(uint(_14843)))) && ((_14777 | _14778) != 0u);

    uint out_off = (group_id.x * 64u + _150) * 40u;
    outputs.Store(out_off + 0u, _13684 ? 1u : 0u);
    outputs.Store(out_off + 4u, _14792);
    outputs.Store(out_off + 8u, _14805);
    outputs.Store(out_off + 12u, _14819);
    outputs.Store(out_off + 16u, asuint(_14820));
    outputs.Store(out_off + 20u, asuint(_14821));
    outputs.Store(out_off + 24u, asuint(_14836));
    uint flags = (_14803 & 1u) | (_14804 ? 2u : 0u) | (_14818 ? 4u : 0u) | (_14858 ? 8u : 0u);
    outputs.Store(out_off + 28u, flags);
    outputs.Store(out_off + 32u, _14777);
    outputs.Store(out_off + 36u, _14778);
}
"#;

    let dxil = match compile_wave32_probe_hlsl(KERNEL_HLSL) {
        Ok(bytes) => bytes,
        Err(why) => {
            eprintln!("Wave32 LDS combine execution test skipped: {why}");
            return;
        }
    };

    #[derive(Clone, Copy)]
    struct LaneIn {
        pred1: u32,
        mask_active: u32,
        v_14790: u32,
        v_14767: u32,
        v_14769: f32,
        depth: f32,
    }
    struct Expected {
        name: &'static str,
        b13684: u32,
        v_14792: u32,
        v_14805: u32,
        v_14819: u32,
        v_14820: f32,
        v_14821: f32,
        v_14836: f32,
        flags: u32,
        b14777: u32,
        b14778: u32,
    }

    let mut input_words: Vec<u32> = Vec::new();
    let mut expected_cases: Vec<Expected> = Vec::new();
    let mut push_case = |name: &'static str, lanes: [LaneIn; 64], exp: Expected| {
        for l in lanes {
            input_words.extend_from_slice(&[
                l.pred1,
                l.mask_active,
                l.v_14790,
                l.v_14767,
                l.v_14769.to_bits(),
                l.depth.to_bits(),
            ]);
        }
        let _ = name;
        expected_cases.push(exp);
    };

    // Case 0: ONLY upper half (lanes 32..63) votes active; lower half predicate/mask false.
    {
        let mut lanes = [LaneIn {
            pred1: 0,
            mask_active: 0,
            v_14790: 11,
            v_14767: 100,
            v_14769: 0.0,
            depth: 50.0,
        }; 64];
        for (i, l) in lanes.iter_mut().enumerate().skip(32) {
            l.pred1 = u32::from(i == 45);
            l.mask_active = u32::from(i == 37 || (45..=48).contains(&i));
            l.v_14790 = if i == 37 { 777 } else { 888 };
            l.v_14767 = match i {
                37 => 42,
                45 => 9,
                _ => 20,
            };
            l.v_14769 = match i {
                32..=35 => 0.25,
                36..=39 => 0.5,
                _ => 0.0,
            };
            l.depth = if i == 50 { 10.0 } else { 50.0 };
        }
        push_case(
            "upper-half-only-active",
            lanes,
            Expected {
                name: "upper-half-only-active",
                b13684: 1,
                v_14792: 777,
                v_14805: 42,
                v_14819: 9,
                v_14820: 3.0,
                v_14821: 1.25,
                v_14836: 10.0,
                flags: 8, // _14803=0, _14804=0, _14818=0, _14858=1
                b14777: 0,
                b14778: (1 << (37 - 32)) | (0b1111 << (45 - 32)),
            },
        );
    }

    // Case 1: Lower half (0..31) uniform (fails only in upper half), different sums & upper min < lower min.
    {
        let mut lanes = [LaneIn {
            pred1: 0,
            mask_active: 1,
            v_14790: 50,
            v_14767: 20,
            v_14769: 1.0,
            depth: 12.0,
        }; 64];
        for (i, l) in lanes.iter_mut().enumerate().skip(32) {
            l.pred1 = u32::from(i == 63);
            l.v_14790 = if i == 40 { 51 } else { 50 };
            l.v_14767 = match i {
                40 => 7,
                32 => 20,
                _ => 25,
            };
            l.v_14769 = 0.5;
            l.depth = if i == 55 { 6.0 } else { 12.0 };
        }
        push_case(
            "uniform-lower-varying-upper",
            lanes,
            Expected {
                name: "uniform-lower-varying-upper",
                b13684: 1,
                v_14792: 50,
                v_14805: 20,
                v_14819: 7,
                v_14820: 48.0, // 32*1.0 + 32*0.5
                v_14821: 40.0, // 32*1.0 + 32*0.25
                v_14836: 6.0,
                flags: 8,
                b14777: u32::MAX,
                b14778: u32::MAX,
            },
        );
    }

    // Case 2: Lower min < upper min, lower varies while upper is uniform, depth <= 4 suppresses _14858.
    {
        let mut lanes = [LaneIn {
            pred1: 0,
            mask_active: 1,
            v_14790: 10,
            v_14767: 12,
            v_14769: 0.25,
            depth: 3.5,
        }; 64];
        lanes[0].v_14767 = 3;
        lanes[15].v_14790 = 11;
        for l in lanes.iter_mut().skip(32) {
            l.v_14790 = 99;
            l.v_14767 = 99;
            l.v_14769 = 2.0;
            l.depth = 9.0;
        }
        push_case(
            "varying-lower-uniform-upper",
            lanes,
            Expected {
                name: "varying-lower-uniform-upper",
                b13684: 0,
                v_14792: 10,
                v_14805: 3,
                v_14819: 3,
                v_14820: 72.0,  // 32*0.25 + 32*2.0
                v_14821: 130.0, // 32*0.0625 + 32*4.0
                v_14836: 3.5,
                flags: 0,
                b14777: u32::MAX,
                b14778: u32::MAX,
            },
        );
    }

    // Case 3: Both halves uniform and equal (positive control for _14803/_14804/_14818 == 1).
    {
        let lanes = [LaneIn {
            pred1: 0,
            mask_active: 1,
            v_14790: 42,
            v_14767: 17,
            v_14769: 0.5,
            depth: 8.0,
        }; 64];
        push_case(
            "both-halves-uniform",
            lanes,
            Expected {
                name: "both-halves-uniform",
                b13684: 0,
                v_14792: 42,
                v_14805: 17,
                v_14819: 17,
                v_14820: 32.0,
                v_14821: 16.0,
                v_14836: 8.0,
                flags: 7, // _14803=1, _14804=1, _14818=1, _14858=0
                b14777: u32::MAX,
                b14778: u32::MAX,
            },
        );
    }

    // SAFETY: plain DXGI/D3D12 enumeration and compute dispatch; all resources outlive the fence wait.
    unsafe {
        let Ok(factory): Result<IDXGIFactory4, _> =
            CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))
        else {
            eprintln!("Wave32 LDS combine execution test skipped: CreateDXGIFactory2 failed");
            return;
        };
        let mut candidates: Vec<(String, IDXGIAdapter1)> = Vec::new();
        for idx in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(idx) else {
                break;
            };
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            candidates.push((String::from_utf16_lossy(&desc.Description[..end]), adapter));
        }
        if let Ok(warp) = factory.EnumWarpAdapter::<IDXGIAdapter1>() {
            candidates.push(("WARP".to_owned(), warp));
        }

        let mut ran = 0usize;
        for (label, adapter) in candidates {
            let mut device: Option<ID3D12Device> = None;
            if D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).is_err() {
                continue;
            }
            let Some(device) = device else { continue };
            let mut sm = D3D12_FEATURE_DATA_SHADER_MODEL {
                HighestShaderModel: D3D_SHADER_MODEL_6_6,
            };
            if device
                .CheckFeatureSupport(
                    D3D12_FEATURE_SHADER_MODEL,
                    (&raw mut sm).cast(),
                    size_of_val(&sm) as u32,
                )
                .is_err()
                || sm.HighestShaderModel.0 < D3D_SHADER_MODEL_6_6.0
            {
                eprintln!("{label}: no SM 6.6 support; skipped");
                continue;
            }
            let mut o1 = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
            if device
                .CheckFeatureSupport(
                    D3D12_FEATURE_D3D12_OPTIONS1,
                    (&raw mut o1).cast(),
                    size_of_val(&o1) as u32,
                )
                .is_err()
                || !o1.WaveOps.as_bool()
                || !(o1.WaveLaneCountMin..=o1.WaveLaneCountMax).contains(&32)
            {
                eprintln!(
                    "{label}: no Wave32 support ({}..{}); skipped",
                    o1.WaveLaneCountMin, o1.WaveLaneCountMax
                );
                continue;
            }

            let params = [
                D3D12_ROOT_PARAMETER1 {
                    ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
                    Anonymous: D3D12_ROOT_PARAMETER1_0 {
                        Descriptor: D3D12_ROOT_DESCRIPTOR1 {
                            ShaderRegister: 0,
                            RegisterSpace: 0,
                            Flags: D3D12_ROOT_DESCRIPTOR_FLAG_NONE,
                        },
                    },
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
                },
                D3D12_ROOT_PARAMETER1 {
                    ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                    Anonymous: D3D12_ROOT_PARAMETER1_0 {
                        Descriptor: D3D12_ROOT_DESCRIPTOR1 {
                            ShaderRegister: 0,
                            RegisterSpace: 0,
                            Flags: D3D12_ROOT_DESCRIPTOR_FLAG_NONE,
                        },
                    },
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
                },
            ];
            let rs_desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
                Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
                Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
                    Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                        NumParameters: params.len() as u32,
                        pParameters: params.as_ptr(),
                        NumStaticSamplers: 0,
                        pStaticSamplers: std::ptr::null(),
                        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
                    },
                },
            };
            let mut blob = None;
            D3D12SerializeVersionedRootSignature(&rs_desc, &mut blob, None).unwrap();
            let blob = blob.unwrap();
            let rs_bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device.CreateRootSignature(0, rs_bytes).unwrap();
            let pso_desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: dxil.as_ptr().cast(),
                    BytecodeLength: dxil.len(),
                },
                ..Default::default()
            };
            let pso: ID3D12PipelineState = device.CreateComputePipelineState(&pso_desc).unwrap();

            let make_buf = |bytes: u64,
                            heap: D3D12_HEAP_TYPE,
                            state: D3D12_RESOURCE_STATES|
             -> ID3D12Resource {
                let hp = D3D12_HEAP_PROPERTIES {
                    Type: heap,
                    ..Default::default()
                };
                let rd = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: bytes,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: if heap == D3D12_HEAP_TYPE_DEFAULT {
                        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
                    } else {
                        D3D12_RESOURCE_FLAG_NONE
                    },
                    ..Default::default()
                };
                let mut res = None;
                device
                    .CreateCommittedResource(&hp, D3D12_HEAP_FLAG_NONE, &rd, state, None, &mut res)
                    .unwrap();
                res.unwrap()
            };

            let in_bytes = (input_words.len() * 4) as u64;
            let out_words = expected_cases.len() * 64 * 10;
            let out_bytes = (out_words * 4) as u64;
            let upload = make_buf(
                in_bytes,
                D3D12_HEAP_TYPE_UPLOAD,
                D3D12_RESOURCE_STATE_GENERIC_READ,
            );
            let out_gpu = make_buf(
                out_bytes,
                D3D12_HEAP_TYPE_DEFAULT,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            );
            let readback = make_buf(
                out_bytes,
                D3D12_HEAP_TYPE_READBACK,
                D3D12_RESOURCE_STATE_COPY_DEST,
            );

            let mut mapped = std::ptr::null_mut();
            upload
                .Map(
                    0,
                    Some(&D3D12_RANGE { Begin: 0, End: 0 }),
                    Some(&mut mapped),
                )
                .unwrap();
            std::ptr::copy_nonoverlapping(
                input_words.as_ptr(),
                mapped.cast::<u32>(),
                input_words.len(),
            );
            upload.Unmap(0, None);

            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_COMPUTE,
                    ..Default::default()
                })
                .unwrap();
            let alloc: ID3D12CommandAllocator = device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE)
                .unwrap();
            let list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COMPUTE, &alloc, &pso)
                .unwrap();
            list.SetComputeRootSignature(&root);
            list.SetComputeRootShaderResourceView(0, upload.GetGPUVirtualAddress());
            list.SetComputeRootUnorderedAccessView(1, out_gpu.GetGPUVirtualAddress());
            list.Dispatch(expected_cases.len() as u32, 1, 1);
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: ManuallyDrop::new(std::mem::transmute_copy(&out_gpu)),
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                        StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                    }),
                },
                ..Default::default()
            };
            list.ResourceBarrier(&[barrier]);
            list.CopyResource(&readback, &out_gpu);
            list.Close().unwrap();

            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            queue.Signal(&fence, 1).unwrap();
            let deadline = Instant::now() + Duration::from_secs(30);
            while fence.GetCompletedValue() == 0 {
                assert!(
                    Instant::now() < deadline,
                    "{label}: D3D12 dispatch timed out"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            device.GetDeviceRemovedReason().unwrap();

            let mut rb_ptr = std::ptr::null_mut();
            readback
                .Map(
                    0,
                    Some(&D3D12_RANGE {
                        Begin: 0,
                        End: out_bytes as usize,
                    }),
                    Some(&mut rb_ptr),
                )
                .unwrap();
            let got = std::slice::from_raw_parts(rb_ptr.cast::<u32>(), out_words).to_vec();
            readback.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));

            for (case_idx, exp) in expected_cases.iter().enumerate() {
                for lane in 0..64usize {
                    let base = (case_idx * 64 + lane) * 10;
                    let w = &got[base..base + 10];
                    assert_eq!(w[0], exp.b13684, "{label} {} lane {lane}: _13684", exp.name);
                    assert_eq!(
                        w[1], exp.v_14792,
                        "{label} {} lane {lane}: _14792",
                        exp.name
                    );
                    assert_eq!(
                        w[2], exp.v_14805,
                        "{label} {} lane {lane}: _14805",
                        exp.name
                    );
                    assert_eq!(
                        w[3], exp.v_14819,
                        "{label} {} lane {lane}: _14819",
                        exp.name
                    );
                    assert_eq!(
                        f32::from_bits(w[4]),
                        exp.v_14820,
                        "{label} {} lane {lane}: _14820",
                        exp.name
                    );
                    assert_eq!(
                        f32::from_bits(w[5]),
                        exp.v_14821,
                        "{label} {} lane {lane}: _14821",
                        exp.name
                    );
                    assert_eq!(
                        f32::from_bits(w[6]),
                        exp.v_14836,
                        "{label} {} lane {lane}: _14836",
                        exp.name
                    );
                    assert_eq!(w[7], exp.flags, "{label} {} lane {lane}: flags", exp.name);
                    assert_eq!(w[8], exp.b14777, "{label} {} lane {lane}: _14777", exp.name);
                    assert_eq!(w[9], exp.b14778, "{label} {} lane {lane}: _14778", exp.name);
                }
            }
            eprintln!(
                "{label}: verified {} Wave32+LDS opposing half-wave cases across all 64 lanes",
                expected_cases.len()
            );
            ran += 1;
        }
        if ran == 0 {
            eprintln!(
                "Wave32 LDS combine execution test skipped: no Wave32 SM 6.6 D3D12 device available"
            );
        }
    }
}
