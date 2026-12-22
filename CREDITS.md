# Credits & Upstream Attribution

## Créditos da v16.9

- A correção para 24 variantes de terreno reutiliza o tratamento AMD de desvios condicionais de **iceboerg00** (`larp-amd`, `5414ec2`) e **LeagueRaINi** (`larp-amd` #1026), via **VGLALALA** (`vodka-rdna`, `6b35050` e `1d86ea3`). A seleção das variantes e o perfil de memória dos launchers são ajustes do Larp-Navi.
- A limpeza de texturas descartadas da v16.8 vem de **gabztoo e colaboradores** ([LumeGX-RDNA1](https://github.com/gabztoo/LumeGX-RDNA1), `d9b9e5e`), a partir de **Imontlaji/larp** (#4307, `69f09456` e `cff10e37`). Detalhes e licenças abaixo.

**Larp-Navi** is a derivative work built on top of multiple open-source projects and community forks under **GPL-3.0-or-later**. This document records every base project, upstream contributor, and community fork whose code, patches, or technical designs are included or adapted in this repository.

If any attribution is missing or inaccurate, please open an issue or PR and it will be updated immediately.

---

## 1. Core Upstream Foundations

| Project | Author / Maintainers | License | Contribution / Role in Larp-Navi |
|---|---|---|---|
| **Original `larp`** (commit `1c2a608`) | CNF | `GPL-3.0-or-later` | Original `larp` base repository. |
| **[VIctory](https://github.com/Marvisak/VIctory)** | Marvisak & contributors | `GPL-3.0-or-later` | Original Xbox Series compatibility layer foundation. |
| **[LarpCity (`larpcity/larp`)](https://github.com/larpcity/larp)** | LarpCity maintainers & community | `GPL-3.0-or-later` | Direct base branch (`v1.3.1-amd-rc.4`, commit `2554c234`), core GPU/HLE/shader runtime, `LARP_KILLS_GO_ON` (`#3535`), texture heap compaction & native total pool (`#5691`), population density hooks (`@ZerefDragnee1l`, `a55161f6`), live-quads fixes, UI/localisation, DualSense HID, and documentation. |
| **[Darner](https://github.com/tyr0nsur/Darner)** | tyr0nsur & contributors | `GPL-3.0-or-later` | Carried via LarpCity: DualSense HID, button prompts, `nv-profile`, HDR10, exposure, AMD `amdxc64` fixes, phone audio, direct mouse camera, Z-ROX controller hold. |
| **[XCL](https://github.com/ivall/xcl)** | ivall & contributors | `GPL-2.0-only` | Behavioral reference (carried via upstream). |

---

## 2. RDNA 1 / Pre-RDNA 2 & Performance Forks Credited

| Project | Repository / Author | License | What Was Ported / Adapted |
|---|---|---|---|
| **larp-nomesh-patch** | [cgz12345/larp-nomesh-patch](https://github.com/cgz12345/larp-nomesh-patch) | `GPL-3.0-or-later` | Core software mesh-shader emulation (`mesh_emu` compute + unpack VS, barycentric GS, FastMesh foundations) enabling GPUs without hardware Mesh Shaders (RDNA 1, Polaris, Pascal). |
| **LumeGX-RDNA1** | [gabztoo/LumeGX-RDNA1](https://github.com/gabztoo/LumeGX-RDNA1) | `GPL-3.0-or-later` | `LARP_MESH_EMU_SYNC=precise` stage-scoped Enhanced Barriers in `mesh_emu::flush_batch` (adapted from `LARP_MESH_RECORDS_SYNC` in `meshrecords.rs`), `LARP_EMPTY_WALKS=1` (`0fc7e85`), and population hook integration (`a9e35f5`). v16.5 (`d9b9e5e`): `LARP_FED_MAPPED`, the title's graphics heap fed straight into a GPU upload heap (`perf_flags::fed_mapped`, itself from ka1qux/clancy-larp `25f21397`). v16.6 (`d9b9e5e`): `LARP_TWIN_KEEP` depth-twin copy skipping (`TwinKept`); the `LARP_SAMPLE` in-process sampling profiler (`crates/larp-loader/src/sample.rs`); `LARP_RECORD_TIMES` per-command CPU timing of list recording (`list.rs`/`draw.rs`/`host.rs`); opt-in shader replacements behind `LARP_LUMEGX_REPLACE` (`shaders/replace`: composite `6318f669e4f17d65`, exposure histogram `fd46520032208bed`, deferred lighting `48e74d16cbfa45e3`/`1cd9bc634417a981`, cloth lighting `21e71a8255a23fba`/`78a7a69c077ecfdc`, shadow masks `5cf00dc39042edaf`/`0a5ecfee6b79e13b`, `tl_pbr_*.hlsli`; SonicRaT's work in LumeGX-RDNA1 #45). v16.8 (`d9b9e5e`): `LARP_ALIAS_CLEAR_UAV`, pooled textures the title discards cleared to zero (`barriers.rs` `plan_zero`/`zero_textures`, `poolheap.rs` `pooled`; LumeGX-RDNA1 has it from the Imontlaji/larp RDNA 1 line, #4307 `69f09456` + `cff10e37`). |
| **larp-more-better** | [larp-more-better/larp-more-better](https://github.com/larp-more-better/larp-more-better) (derived from larp-frontier) | `GPL-3.0-or-later` | v16.6 (`309fb14`): BCPack AVX2 lane decoder and BMI2 BC7 block path (`bcpack/avx2.rs`, `bcpack/bc7_fast.rs`, `LARP_BCPACK_AVX2`), mip texture pre-creation on the detiling thread (`LARP_MIPS_PRECREATE`); per-frame phase timeline `LARP_PHASE_LOG` and hitch flight recorder `LARP_FLIGHT_RECORDER` (`crates/larp-core/src/phase.rs`, `flight.rs` and their hooks, `5c6340c`), adapted with a configurable threshold (`LARP_FLIGHT_RECORDER_MS`) and a hitch histogram. |
| **victory-rx580 (Old Wolf)** | [bymsec/victory-rx580](https://github.com/bymsec/victory-rx580) | `GPL-3.0-or-later` | FastMesh vertex-shader lowering on AMD (`LARP_MESH_FAST_AMD`, `84b3f22`), `@lasting_wait` compute pipeline wait cap (`LARP_LASTING_LIVE_WAIT_MS`, `533901a`), and cull-first pipeline reference. |
| **Aura / aura-rx580** | [nogueiraaaabb/aura](https://github.com/nogueiraaaabb/aura) | `GPL-3.0-or-later` | `DYN_LOD` median/floor tuning, native AMD RDNA hardware float fast-paths (`LARP_RDNA_FLOAT`), and verified non-RT ScreenProbes skips (`skip_sptrace`, `skip_sprays`). |
| **Vodka & vodka-rdna** | [skuza-oss/vodka](https://github.com/skuza-oss/vodka), `VGLALALA/vodka-rdna` | `GPL-3.0-or-later` | DXIL optimizer passes (`INT_RANGE`, `IDIOMS`, `GUARDS`, `WIDE`, `DOM_LOADS`), Radeon `amd_branches` classifier/skinning workarounds (`6b35050`, `1d86ea3`, `#1162`, `#1489` by `hodenbaer`), texture heap compaction (`#947`, `#1008`), native total pool, and `FAST_FP` / `f16native` integration. |
| **Larp-Fall** | [Fall3D2/Larp-Fall](https://github.com/Fall3D2/Larp-Fall) | `GPL-3.0-or-later` | Intel XeSS-SR 3.0 & XeSS-FG/XeLL port (`v3.0.0`), MultiQueue / async compute and `mesh_emu` batching ideas. |
| **jaxe** | [MrEikka/jaxe](https://github.com/MrEikka/jaxe) | `GPL-3.0-or-later` | Original `xefg.rs` Intel XeSS-FG / XeLL swapchain implementation (ported via `clancy-larp` and `Larp-Fall`). |
| **clancy-larp** | [ka1qux/clancy-larp](https://github.com/ka1qux/clancy-larp) | `GPL-3.0-or-later` | Intermediate upstream port of XeSS-FG/XeLL and AMD fixes. |
| **pascal-gtx10** | [cicicitroen/pascal-gtx10](https://github.com/cicicitroen/pascal-gtx10) | `GPL-3.0-or-later` | Non-RT ray clean-miss lowering and shader optimization ideas. |
| **larp-amd** | `iceboerg00/larp-amd`, `Bov3rs`, `LeagueRaINi` | `GPL-3.0-or-later` | AMD Radeon shader workarounds (`5414ec2`, `#1026`) and RDNA live-quads research. |

---

## 3. Additional Upstream Projects & Technical References

- **DILIH** — `cullfirst.rs` (`LARP_CULL_FIRST`, culling pipeline compilation priority).
- **MiniXS** — Cull-first pipeline scheduling reference.
- **GIMZZY larp V4** (`GPL-3.0-or-later`) — `recguard.rs` type-`0x1a` record guard hook.
- **ReVIctory** (`staticman256`) — descriptor/host view and stripes fixes (via LarpCity).
- **VIctory-Hydra** (`ToLIManl`) — hook addresses/globals reference (via LarpCity).
- **VIctory-Belobug-AMD** (`beloooo`) — ambient lighting and magenta filter fixes (via LarpCity).
- **VIctory-7900XTX** (`avatarmanz`, `GPL-3.0-or-later`) — ambient shading reference (`77137b9`, `126acb3`).

---

## 4. LarpCity Community Contributors (Carried Upstream)

Larp-Navi preserves the full Git commit history and contributor acknowledgments from LarpCity:

- **Core Reviewers, GPU, Shaders, Memory & Stability:** `@vanya890`, `@ZerefDragnee1l`, `@Kal0s-design`, `@weidana678-star`, `@snakeed`, `@erdtreefaithful`, `@yyc160`, `@kadiratesdev`, `@ambrosia-works`, `@Lakanya`, `@smacket-dev`, `@prikhi`, `@SteamEngineAmur`, `@ExzoTikStyle`, `@unluckiestly`, `@mikakod`, `@az1111mb`, `@HolyRoses`, `@DriifterSelf`, `@Logan1h`, `@iws322112`, `@rtho782`, `@kirksw`, `@talfour`, `@Sans0001010`, `@owsware`, `@Bud-Open`, **Mitto** (`drawn-pipelines.txt` hot-PSO residency design).
- **AMD RDNA Debugging, Live-Quads Breakthrough & Community Forks:** `@Dyll-Dot`, `@Skilletz-ttv`, `@Spo7ty`, `@iceboerg00` (`larp-amd`), `@Bov3rs` (`larp-amd`), `@Zelbrad` (`VIda-LARP`), `@StormicK` (`larp-amd-linux`), `@MrStuffnStuff` ([`MrStuffnStuff/larp-amd-linux`](https://github.com/MrStuffnStuff/larp-amd-linux)).
- **Linux / SteamOS / Proton:** `@cadae`, `@r32601366`.
- **Controls, Input, Ultrawide, UI & Localisation:** `@greedtv92`, `@IndianStalker`, `@Kassadd`, `@860776819`, `@Logard0`, `@Lynat1k`, `@Wraithstalker90`, `@H-Bole`, `@Magn-coder`, `@SheppardX`, `@Omnicrash`, `@compl3xity1337`.

---

## 5. Third-Party SDKs & Runtimes (External / Not Bundled)

- **[AMD FidelityFX SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK)** (v2.4.0, MIT License) — shader source references fetched at build time for `patches/fsr3-*.patch`.
- **Intel XeSS SDK / XeSS-FG / XeLL** — external runtime DLLs (`libxess.dll`, `libxess_fg.dll`, `libxell.dll`) dynamically loaded by the user.
- **Microsoft DirectX 12 Agility SDK** — external D3D12 runtime (`D3D12Core.dll`).
- **NVIDIA DLSS / Streamline SDK** — external runtime DLLs (`nvngx_dlss.dll`), optionally loaded by the user.
