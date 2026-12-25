# VIllow

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
[![Base: Larp-Navi rdna1/v16.9](https://img.shields.io/badge/base-Larp--Navi%20rdna1%2Fv16.9-informational)](https://github.com/kazin1898/Larp-Navi)
[![Target: low and mid-range PCs](https://img.shields.io/badge/target-PC%20kentang%20%2F%20mid--range-red)](#english)

**English** · [Bahasa Indonesia](#bahasa-indonesia)

> **Disclaimer:** this repository contains **no game files, code, or assets**. You need your own copy of the game.
> This project is not affiliated with or endorsed by the game's developer or publisher.
>
> **Disclaimer:** repositori ini **tidak berisi file, kode, atau aset game apa pun**. Anda butuh salinan game Anda
> sendiri. Proyek ini tidak berafiliasi dengan, atau didukung oleh, pengembang maupun penerbit game.

---

## English

### What is VIllow?
VIllow is a community fork of [Larp-Navi](https://github.com/kazin1898/Larp-Navi) (built on top of
[LarpCity](https://github.com/larpcity/larp) + [larp-nomesh-patch](https://github.com/cgz12345/larp-nomesh-patch))
with one goal: **make GTA VI (your own Xbox Series copy) playable on low and mid-range PCs**:
- **Stable** native game FPS, then 2× frame generation for smooth display;
- **No quality sacrifices**: NPCs, traffic, draw distance, shadows and lighting kept as-is;
- every change **measured first** (A/B from `play.log`) and only kept if proven to help.

Reference PC: **Ryzen 5 2600** (6 core / 12 thread), **RX 5700 XT 8 GB** (RDNA 1: no mesh shaders, no ray tracing),
16 GB DDR4-2667, 1366x768 display. On such PCs the game is **CPU-bound**.

### Measured results (FSR 2× frame generation, FSR Native AA 1080p, Series S preset without cuts)
Native game FPS (generated frames not counted), grouped by objects drawn per frame, only windows after all pipelines
finished compiling. The 20/12 columns are the same city route; the 24/12 column is a 20-minute play session through
the launcher (VIllow 1.1.1 settings: FSR 2x, game frame-rate cap at its own 30).

| Objects per frame | Old VIllow (LumeGX 1.0.9), 20/12 | Larp-Navi v16.7, 20/12 | **VIllow 24/12** |
|---|---|---|---|
| 1,500–3,500 (light) | 19.0 fps | 20.0 fps | **19.2 fps** |
| 3,500–4,500 | 14.7 fps | 16.9 fps | **17.1 fps** |
| 4,500–5,500 | 13.5 fps | 16.1 fps | **15.9 fps** |
| 5,500–7,000 | 12.4 fps (5,500+) | 15.8 fps (5,500+) | **14.5 fps** |
| 7,000–9,000 | – | – | **13.9 fps** |
| 9,000–12,000 | – | – | **13.3 fps** |

On screen (2× FG) 27–28 pictures a second in the dense city, none late and left out, no draws dropped. Freeing the
launcher's settings from `villow.env` does not cost frames: the same settings reach the game, through `settings.ini`.
**The 25 fps native target is not reached**: the card is 82–88% busy and the Ryzen 5 2600 limits.

### What VIllow adds and fixes (as of 23/12/2026)

**Frame Generation**
- History reset after long gap for FSR too (larpcity `0940e32`, GPL-3.0-or-later): a gap past `LARP_FG_GAP_INTERVALS` usual intervals (default 3, try 2 for 100–150 ms hitches) restarts the generator's history instead of interpolating across the gap.
- Frame-gen present parts timed with `LARP_CARD_TIMES` (larpcity `f538fc7`).
- **Optional pacer spin tail** before each picture (`LARP_FG_SPIN_TAIL_US`, default 0 = off; AMER `d553490`): the pacer can spin without its lock for the last microseconds before a waiting picture's time, so the Present lands on time instead of a timer wake-up late (often 1 ms or more on Windows). Try `1500` only with a core to spare; compare against the `frame generation shown:` line (95th/99th percentile). Not used by XeSS-FG.

**Audio XMA (AMER `43caa0d`, GPL-3.0-or-later)**
- Decoder decodes `LARP_AUDIO_BUFFER_MS` (default 30 ms, 0–500) ahead of the title's reads before writing a block, so a starved decoder still has a block ready.
- `LARP_XMA_REFILL` (default on): a voice whose input ran out waits for the title to refill it instead of ending, so its tail keeps playing without a gap.
- Tuning read once at first voice; warm manifest excludes the name, so a change costs a reload, not a shader recompile.
- Block backing Arc-held, output addressing overflow-safe, notification write bounds-checked.

**XMA Decoder Two Workers (larpcity `a5bb04c`, GPL-3.0-or-later)**
- `LARP_XMA_WORKERS` (1|2, default 1 production, 2 in tests): two workers partition slots by index (`index % workers`), overlapping decode on a second core for busy scenes. Warm manifest excludes the name. Wake uses per-worker flags on separate cache lines; park protocol SeqCst paired with waker.
- `LARP_SOUND_THREADS` (default on): joins MMCSS "Pro Audio" + `AVRT_PRIORITY_HIGH` (fallback `ABOVE_NORMAL`). `0` disables.

**Stability (ported from larpcity, GPL-3.0-or-later)**
- `pager`: 4 KiB slots reused while a storage read still writes them — candidate for phone photo / texture corruption (`19bda2e`).
- Small stream categories (map/phone/UI) keep native budgets 64/8/64/1 MiB (`6d2d5b5`).
- Descriptor slots past the heap take no stripe lock (`d8c0d10`).
- Dispatches clamped to D3D12's 65,535 groups (`441178b`, `66837f4`).
- Texture copies across format families staged through a buffer (`abffd38`).
- Explicitly empty viewport and scissor restored (`f275d4f`).
- 48-byte draw record pool 20k → 40k, overflow guarded (`LARP_RECORD_POOL`).
- World-load retention opened during render-phase build (`4f0dd24`).
- Device removal seen immediately: fence `u64::MAX` fails with full report instead of counting as done (`c5f02f8`).
- XAsync no self-deadlock (`3c67d69`).

**Sampler Second LOD Bias (larpcity `5467467`)**
- The second bias word (where an upscaler puts its negative mip bias) is summed into the host bias instead of dropped. NaN ignored, sum clamped to D3D12 range.

**Independent audit (verified before fixing)**
- Launcher: crowd/traffic density and window mode written to `settings.ini` keys the game ignores (now via `LARP_CROWD_DENSITY`/`LARP_TRAFFIC_DENSITY`/`LARP_DISPLAY_MODE` from `villow.ini`); stale keys removed.
- `settings.ini` read-modify-write safe (last line of a key wins, inline comments cut, temp file + replace).
- `larp.exe` started directly, output redirected to log (no `cmd.exe`, no `%`/`!` expansion); exit handler wired before start; `villow.env` reads batch-style lines, only `LARP_`/`VILLOW_` names kept.
- Loader: a title thread in `placement::title_start` (FTZ/DAZ) was mistaken for a std thread; its thread-attach state no longer saved/restored around the title's `DllMain` calls (`larp_loader::set_title_start`).
- Warm manifest: launcher runtime switches (`LARP_KBM`, `LARP_XMA_PRIORITY`, `LARP_CONST_AT_CACHE`, `LARP_CROWD_DENSITY`, `LARP_TRAFFIC_DENSITY`, `LARP_DISPLAY_MODE`, `LARP_FG_GAP_INTERVALS`) no longer change its identity; `LARP_XESS_PATH` is a place like `LARP_FSR_PATH`.

**Branding**
- Window title: `<title> VIllow | <fps> fps ...` (was `| LarpCity dev`).
- F9 panel: `VIllow` title row (pink of game logo).
- F10 menu: `VILLOW SETTINGS` in every language.

**VIllow 1.1.3 (in progress)**
- **Prepare shaders in the background.** The launcher's *Prepare shaders* no longer starts the game: it runs
  `larp.exe prepare-shaders <game folder>` (ported from VODKA) with no window and shows a progress bar (reading the
  game files, translating shaders, building the pipelines earlier sessions listed). Press it again to cancel; what
  was finished is kept. It writes exactly the caches the game reads (same keys and folders). First run on the
  reference PC: about 9 minutes to translate every shader; later runs a few seconds. See `docs/prepare-shaders.md`.

**VIllow 1.1.2 (25/12)**
- **Phone photos fixed.** The top third of every photo taken with the in-game phone came out as a band of 8x8 blocks
  (also in Larp-Navi and LarpCity). Cause, proven on the RX 5700 XT with a driver probe: the photo is a render target
  the AMD driver compresses (DCC), and larp copied it for the game's JPEG encoder without waiting for the draw that
  made it, so the copy read compressed blocks raw. A barrier before that copy fixes it (`LARP_ITEM_COPY_BARRIER`, on
  by default, one barrier per photo). New photos are clean; photos saved before stay broken.
- Processor: larpcity `1575da1` (directory passes without per-copy keys) on by default; opt-in
  `LARP_UPLOAD_SINGLEFLIGHT=1` (part of larpcity `e9f4282`).
- Diagnostics for future bugs: `LARP_PHOTO_TRACE=1` (`play-uji.bat T`) traces what the GPU does to the phone's photos.

**VIllow 1.1.1 (24/12)**
- **No broken picture after a fast camera turn** (`LARP_FG_TURN_RESET`, default 8): at ~12 fps a fast turn moves the
  whole picture by a tenth of its width or more each frame, and FSR's interpolation showed both frames see-through and
  broken (SCREENSHOT 24/12). A turn past 8% of the width per frame, or a camera cut (moved over 10 m), now starts the
  generation anew, so FSR shows the game's own picture there. `play.log`'s `frame generation shown:` line counts them.
- **In game only VIllow is named**: the F9 panel's title row no longer says Larp-Navi, and the F10 menu's texts say
  VIllow where they said larp (`larp.exe` stays the file's name). Credits stay in this README, `CREDITS.md` and the
  code.
- Launcher: the recommended reset also returns the game's frame-rate cap to its own 30.

**Frame generation fixes now used (23/12 evening)**
- FSR 3.1's car, car-shadow and screen-edge passes (`fgcar`) were built since 20/12 but never swapped in when the FSR
  context was made, so AMD's stock passes ran. `play.log` now says `FSR frame generation: VIllow passes swapped in`.
- **Ghost and fast motion fade** (`LARP_FG_FAST_FADE=1`; **off by default since 24/12**: in the player's A/B the picture
  without it looked better, and it cost up to 0.5 fps; idea as in Lossless Scaling): where the two real
  frames disagree along the motion (hands, legs, a passing car) the generated picture takes the newer frame instead of
  both half-transparent; motion over 10% of the screen width a frame shows the newer frame.
- **"Lossless Scaling" choice** in Frame generation (launcher and F10, `LARP_FRAME_GENERATOR=lossless`): MVFG (larp's
  own generator) at least 3x, like Lossless Scaling's multi-frame mode. Player test 24/12: 32–38 pictures a second on
  screen, but native FPS in the dense city drops 13.7 → 10.8 fps and controls feel late and choppy (interpolation
  always holds one real frame back, ~90 ms at 11 fps). Comfortable from ~30 native FPS up; kept as an option, FSR 2x
  stays the default.

**Processor (larpcity ports, GPL-3.0-or-later, same output)**
- Directory slots marked per heap (`0f104d9`), copy pages inline (`a56e712`), guard removal without temporary lists
  (`d1f425d`), copies before the card's work folded into the dirty-range list (`08d3ea9`).
- Measured and **not used**: `LARP_SKIP_NORT_PROBES=1` with `LARP_OPT_SKIP_UNTOUCHED_LISTS=1` dropped 14 draws and 2
  indirect executions a frame (ghost-looking hands and legs); both stay `0`.

**Launcher without villow.env locks (23/12)**
- Settings rows are no longer locked by `villow.env`: a variable a launcher row sets (resolution, upscaler, frame
  generation, densities, folders, ...) is taken into the row once and its `villow.env` line is commented out; from
  then on the launcher and the F10 menu always change it.

**Mods (as in VODKA, new 23/12)**
- **Mods** category in the launcher's Settings: all mods on/off (`LARP_NO_MODS`), open the `mods` folder (next to
  `larp.exe`, i.e. `bin\mods`), refresh, and each `.dll`/`.asi` on or off (off = renamed with `.off`). larp also reads
  `%LOCALAPPDATA%\larp\mods`.

**Scripts**
- `build.bat`: release build (fat LTO, `-C target-cpu=x86-64-v3`) into `target\villow`, FidelityFX SDK fetched once, runtime files (Agility SDK, FSR, XeSS) copied from a Larp-Navi package, shader replacements from this build.
- `play.bat`: daily play. Larp-Navi's "Series S NATIVO - Sem cortes" preset with v16.9 MeshEmu sizes, FSR Native AA at 1920x1080 (shown at 1366x768), FG 2x; cache, data and logs in `..\VIllow-data\villow`, log without colour codes and last five runs kept.
- `play.bat` back to **FSR Native AA** (20/12/2026): with Quality the card went from ~94% to ~76% busy but frame rate did not rise (dense scenes 14.7 vs 15.8 fps Native): the processor is the limit, so Native's smoother picture costs nothing.
- `play-uji.bat F S P I B T A N U R`: test switches for the bugs seen 20/12/2026 (also in the Larp-Navi package):
  `F` FSR frame generation with Larp-Navi's FSR-only fixes (`LARP_FG_CAR_FIX`, `LARP_FG_CAR_SHADOW`, `LARP_FG_EDGE_FIX`, `LARP_FG_HUDLESS`) instead of XeSS-FG (smeared limbs, cars and minimap);
  `S` `LARP_AMBIENT_SPECULAR=0.35` (wet asphalt reflecting a milky white "sky");
  `P` `LARP_ALIAS_CLEAR_UAV=all` (phone photo with the top third noise from another pooled texture);
  `I` `LARP_FG_SPIN_TAIL_US=1500` (pacer spin, optional, AMER `d553490`);
  `B` `LARP_FG_FAST_FADE=1` (compare with the ghost/fast motion fade; off by default);
  `T` `LARP_PHOTO_TRACE=1`, `A` `LARP_ALIAS_STRICT=1`, `N` `LARP_ALIAS_SHARE=0` (phone photo investigation);
  `U` `LARP_UPLOAD_SINGLEFLIGHT=1` (larpcity `e9f4282`, opt-in);
  `R` `LARP_ITEM_COPY_BARRIER=0` (turns the phone photo fix off, for comparison only; the fix is on by default since 25/12).

**Results of `play-uji.bat F S P` (20/12/2026, videos `lari.mp4`, `nyetir mobil.mp4`, `galery foto.png`):**
- `F` kept, now the default of `play.bat`: with FSR frame generation and Larp-Navi's FSR fixes the car no longer smears into a blob and the runner's limbs only ghost lightly (XeSS-FG: limbs and cars smeared, white streaks by the minimap).
- `P` (`LARP_ALIAS_CLEAR_UAV=all`) did not fix the phone photo (a new photo was broken the same way): not kept.
- `S` not judged yet (a night run, no wet asphalt): stays a test switch.

### Requirements
- Windows 11 (Windows 10 untested).
- Rust (rustup; version from `rust-toolchain.toml`).
- Visual Studio 2022 Build Tools (C++ and Windows 10/11 SDK, providing `dxc.exe`).
- Internet once for FidelityFX SDK v2.4.0 files (MIT).
- Your own Xbox Series game copy (folder with `game_scarlett_master.exe`).
- **Close the game before building** (exe locked while game runs).

### How to build
```cmd
build.bat                          REM build, runtime from Larp-Navi package (runtime-dir.txt or ..\Larp-Navi\Larp-Navi-v16.7-RDNA1)
build.bat "D:\Larp-Navi-v16.7-RDNA1"   REM same, with that Larp-Navi package folder (saved to runtime-dir.txt)
```
Output: `target\villow\release\larp.exe` + runtime folders (D3D12, fsr, xess, shader-replace, dxil.dll).

The VIllow launcher (`VIllow.exe`) is not part of this repository: it ships as a program in the
[releases](https://github.com/dafaprasetya/VIllow/releases). From source, play with `play.bat`.

### How to play (release package, no build)
1. Download `VIllow-<version>.zip` from GitHub Releases, extract.
2. Run `VIllow.exe` (PS5-style launcher): **Play**, **Prepare shaders**, **Settings**.
3. Set game folder once (pick folder containing `game_scarlett_master.exe`).
3. **Prepare shaders** once (compiles pipelines from previous sessions, then exits by itself).
4. **Play** — FSR Native AA, FG 2x, log in `VIllow-data\villow\logs\play.log`.

### How to play (from source)
```cmd
build.bat
play.bat
```

### Making a release package (for GitHub Releases)
```cmd
package.bat [version]      REM default 1.0
```
Output: `dist\VIllow-<version>\` + zip + `SHA256SUMS.txt`.

### Frame generation and upscalers: status
| Card | Frame generator | Multiplier | Notes |
|---|---|---|---|
| RTX 50 | DLSS | 2x–6x |  |
| RTX 40 | DLSS | 2x; 3x–6x with MFG Unlocker (F10 → Frames → Compatibility mods) | Needs DLSS-G 310.1+ |
| RTX 20/30, GTX | FSR, or MVFG | FSR 2x; MVFG up to 6x | DLSS-FG does not start (needs RTX 40+) |
| AMD, Intel | FSR, or MVFG | FSR 2x; MVFG up to 6x |  |

**RTX 20/30: OptiScaler + MFG Unlocker (2x–6x)** — needs OptiScaler ≥0.9.5 (rename `OptiScaler.dll` → `dxgi.dll`), MFG Unlocker ≥1.7.3 (rename `MFGUnlocker.dll` → `winmm.dll`), Streamline ≥2.14 in `bin\streamline\`. `OptiScaler.ini` set `Dx12Upscaler=dlss`, `Enabled=true`, `FGInput=dlssg`, `FGOutput=xefg`, `InterpolationCount=1` (2x). From this build on, larp auto-detects the file versions of `winmm.dll`/`dxgi.dll` and picks the Streamline backend; F10 then offers up to 6x. Disable with `LARP_MFG_UNLOCKER=0`, `LARP_FG_BACKEND=ngx`.

**AMD/Intel:** FSR FG (2x) and MVFG (up to 6x) are built in. OptiScaler route untested.

**Lossless Scaling vs VIllow:** Lossless Scaling (Steam) generates frames from pictures captured off the screen
(without the game's motion vectors and depth), 2x–20x with an adaptive mode to the display's refresh. No frame
generation raises native FPS, Lossless Scaling included. VIllow uses its idea for fast motion (`LARP_FG_FAST_FADE`);
in-process FSR FG uses the game's motion vectors and depth, more accurate and lighter than a screen-capture overlay.
More than 2x on AMD cards through MVFG (larp's own generator, up to 6x): the **Lossless Scaling** choice (3x) in the
launcher and F10.

### Known issues
- Phone photos saved before 1.1.2 keep their broken top third (the damage is in the saved file); new photos are clean.
- `barriers::tests::compute_list_accepts_sanitized_enhanced_barriers_on_host_gpu` fails on this PC with or without these changes (the list's `Close` returns `E_INVALIDARG` in the test process).
- **First warmup session** after this build is slow (full shader recompile due to 23/12 `shaders\replace` fixes: `07c93bfb` Wave32 halves + `191ecaed` atomic flags, `f917e45` unused input interpolation).

### Branches
- `main` = `villow` (VIllow on top of Larp-Navi `rdna1/v16.9`, **main branch**).
- `villow-1.0.9` = VIllow on top of LumeGX 1.0.9-beta.1 (backup, `playrxme*.bat`).

### Credits and license
- LarpCity (github.com/larpcity/larp) — GPL-3.0-or-later.
- Larp-Navi (github.com/kazin1898/Larp-Navi) — GPL-3.0-or-later.
- VODKA (skuza-oss/VODKA) — GPL-3.0-or-later: FTZ/DAZ, silent-skip reverb.
- AMER (github.com/MorizBrasco/amer) — GPL-3.0-or-later: FG pacer spin-tail, audio worker pools, XMA decoder tuning, XMA dual-worker, clzero loops, MFG Unlocker integration, XeSS FG fix, XeFG, XeLL, No-RT fixes, Reflex/Streamline audit.
- larpcity commits: `0940e32`, `f538fc7`, `d553490`, `5467467`, `a5bb04c`, `19bda2e`, `6d2d5b5`, `d8c0d10`, `abffd38`, `f275d4f`, `441178b`, `66837f4`, `5617766`, `4f0dd24`, `c5f02f8`, `3c67d69`, `b2234fd`, `90f44c1`, `0f104d9`, `a56e712`, `d1f425d`, `08d3ea9` — GPL-3-0-or-later.
- Larp-Navi built-in: FastMesh, fat LTO, Opus buffer reuse, flight recorder, `LARP_SAMPLE`, `LARP_RECORD_TIMES`, `LARP_FED_MAPPED`, `LARP_TWIN_KEEP`, MeshEmu v16.9.
- FidelityFX SDK v2.4.0 (MIT): FSR 3.1.6 FG / 4.0.2 DLL / 4.1.2 upscaler.
- Intel XeSS SDK 3.0.2: `libxess` 2.0.2, `libxess_fg` 1.3.1, `libxell` 1.3.2.
- OptiScaler (github.com/optiscaler/OptiScaler) — GPL-3.0.
- MFG Unlocker (github.com/dashdogy/MFG-Unlocker).
- NVIDIA Streamline (github.com/NVIDIA-RTX/Streamline).
- All VIllow code in this repository: **GPL-3.0-or-later**. The launcher (`VIllow.exe`) is a separate program,
  distributed in the releases only.

---

## Bahasa Indonesia

### Apa itu VIllow?
VIllow adalah fork komunitas dari [Larp-Navi](https://github.com/kazin1898/Larp-Navi) (yang dibangun di atas
[LarpCity](https://github.com/larpcity/larp) + [larp-nomesh-patch](https://github.com/cgz12345/larp-nomesh-patch))
dengan satu tujuan: **membuat GTA VI (salinan Xbox Series milik Anda) playable di PC kentang dan mid-range**:
- FPS asli game yang **stabil**, lalu frame generation 2x supaya terasa lancar di layar;
- **kualitas tidak dikorbankan**: NPC, lalu lintas, jarak pandang, bayangan dan pencahayaan tetap seperti aslinya;
- setiap perubahan **diukur dulu** (A/B dari `play.log`) dan hanya dipertahankan kalau terbukti membantu.

PC acuan: **Ryzen 5 2600** (6 core / 12 thread), **RX 5700 XT 8 GB** (RDNA 1: tanpa mesh shader, tanpa ray tracing),
RAM 16 GB DDR4-2667, layar 1366x768. Di PC seperti ini game dibatasi oleh **CPU**.

### Hasil terukur (frame generation FSR 2x, FSR Native AA 1080p, preset Series S tanpa pengurangan)
FPS asli game (frame hasil frame generation tidak dihitung), dikelompokkan menurut jumlah objek yang digambar per
frame, hanya jendela setelah semua pipeline selesai dikompilasi. Kolom 20-12 = rute kota yang sama; kolom 24-12 =
sesi main 20 menit lewat launcher (setelan VIllow 1.1.1: FSR 2x, batas FPS game bawaan 30).

| Objek per frame | VIllow lama (LumeGX 1.0.9), 20-12 | Larp-Navi v16.7, 20-12 | **VIllow 24-12** |
|---|---|---|---|
| 1.500–3.500 (ringan) | 19,0 fps | 20,0 fps | **19,2 fps** |
| 3.500–4.500 | 14,7 fps | 16,9 fps | **17,1 fps** |
| 4.500–5.500 | 13,5 fps | 16,1 fps | **15,9 fps** |
| 5.500–7.000 | 12,4 fps (5.500+) | 15,8 fps (5.500+) | **14,5 fps** |
| 7.000–9.000 | – | – | **13,9 fps** |
| 9.000–12.000 | – | – | **13,3 fps** |

Di layar (FG 2x) 27–28 gambar/detik di kota padat, 0 gambar telat dibuang, 0 draw hilang. Melepas Pengaturan launcher
dari `villow.env` tidak mengurangi FPS: setelan yang sampai ke game sama, lewat `settings.ini`. **Target 25 fps asli
belum tercapai**: kartu 82–88% sibuk, Ryzen 5 2600 yang membatasi.

### Yang ditambahkan dan diperbaiki VIllow (per 23-12-2026)

**VIllow 1.1.3 (dalam pengerjaan)**
- **Siapkan shader di latar belakang.** Tombol *Siapkan shader* di launcher tidak lagi menjalankan game: ia memanggil
  `larp.exe prepare-shaders <folder game>` (port dari VODKA) tanpa jendela dan menampilkan progress bar (membaca file
  game, menerjemahkan shader, menyiapkan pipeline dari sesi sebelumnya). Tekan lagi untuk membatalkan; yang sudah
  selesai tetap tersimpan. Yang ditulis persis cache yang dibaca game (kunci dan folder sama). Run pertama di PC acuan:
  sekitar 9 menit untuk menerjemahkan semua shader; berikutnya beberapa detik. Lihat `docs/prepare-shaders.md`.

**VIllow 1.1.2 (25-12)**
- **Foto HP sudah benar.** Sepertiga atas setiap foto dari HP dalam game dulu berupa pita kotak-kotak 8x8 (juga di
  Larp-Navi dan LarpCity). Penyebab, terbukti di RX 5700 XT lewat probe driver: foto adalah render target yang
  dikompres driver AMD (DCC), dan larp menyalinnya untuk encoder JPEG game tanpa menunggu draw yang membuatnya, jadi
  salinan membaca blok terkompresi mentah. Barrier sebelum salinan itu memperbaikinya (`LARP_ITEM_COPY_BARRIER`, nyala
  default, satu barrier per foto). Foto baru bersih; foto yang sudah tersimpan tetap rusak.
- CPU: larpcity `1575da1` (pass direktori tanpa kunci per salinan) nyala default; opsional
  `LARP_UPLOAD_SINGLEFLIGHT=1` (sebagian larpcity `e9f4282`).
- Diagnostik untuk bug berikutnya: `LARP_PHOTO_TRACE=1` (`play-uji.bat T`) melacak kerja GPU pada foto HP.

**VIllow 1.1.1 (24-12)**
- **Tidak ada gambar rusak setelah kamera berputar cepat** (`LARP_FG_TURN_RESET`, default 8): di ±12 fps putaran cepat
  menggeser seluruh gambar sepersepuluh lebar layar atau lebih tiap frame, dan interpolasi FSR menampilkan dua frame
  tembus pandang dan rusak (SCREENSHOT 24-12). Putaran lebih dari 8% lebar layar per frame, atau potongan kamera
  (pindah lebih dari 10 m), sekarang memulai generasi dari awal, jadi FSR menampilkan gambar asli game di situ. Baris
  `frame generation shown:` di `play.log` menghitungnya.
- **Di dalam game hanya nama VIllow**: baris judul panel F9 tidak lagi menulis Larp-Navi, dan teks menu F10 menulis
  VIllow di tempat yang tadinya larp (`larp.exe` tetap nama filenya). Kredit tetap di README ini, `CREDITS.md` dan
  kode.
- Launcher: reset rekomendasi juga mengembalikan batas FPS game ke bawaan 30.

**Frame Generation**
- **Perbaikan FG FSR 3.1 akhirnya benar-benar dipakai** (23-12 malam): pass mobil, bayangan mobil dan tepi layar
  (`fgcar`) sudah di-build sejak 20-12 tapi tidak pernah dipasang saat konteks FSR dibuat, jadi selama ini pass asli
  AMD yang jalan. `play.log` sekarang menulis `FSR frame generation: VIllow passes swapped in (car true, edge true,
  ghost fade true)`.
- **Fade bayangan dan gerak cepat** (`LARP_FG_FAST_FADE=1`; **default mati sejak 24-12**: di uji A/B user gambar tanpa
  fade lebih enak dilihat, dan fade memakan sampai 0,5 fps; ide seperti Lossless Scaling): bagian yang
  beda di dua frame asli sepanjang arah gerak (tangan, kaki, mobil lewat) diambil dari frame terbaru, bukan dua-duanya
  setengah transparan; gerak lebih dari 10% lebar layar per frame memakai frame terbaru. Latar diam tetap
  diinterpolasi.
- **Pilihan "Lossless Scaling"** di Frame generation (launcher dan F10, `LARP_FRAME_GENERATOR=lossless`): MVFG
  (generator larp sendiri) minimal 3x, seperti mode multi-frame Lossless Scaling. Uji user 24-12: layar 32–38
  gambar/detik, tapi FPS asli di kota padat turun 13,7 → 10,8 fps dan kontrol terasa telat/patah (interpolasi selalu
  menahan satu frame asli, ±90 ms di 11 fps). Nyaman bila FPS asli ±30 ke atas; dibiarkan sebagai opsi, default tetap
  FSR 2x.
- History reset setelah gap panjang untuk FSR juga (larpcity `0940e32`, GPL-3.0-or-later): gap melewati `LARP_FG_GAP_INTERVALS` interval biasa (default 3, coba 2 untuk hitch 100–150 ms) memulai history generator lagi, tidak interpolasi melintasi gap.
- Present parts FG diukur dengan `LARP_CARD_TIMES` (larpcity `f538fc7`).
- **Pacer spin tail** opsional sebelum tiap gambar (`LARP_FG_SPIN_TAIL_US`, default 0 = mati; AMER `d553490`): pacer bisa *spin* tanpa kunci microseconds terakhir sebelum present, jadi present tidak telat oleh latency timer Windows (sering 1 ms atau lebih). Bisa `1500` uji jika ada core sisa; bandingkan baris `frame generation shown:`. Tidak dipakai XeSS-FG.

**Audio XMA (AMER `43caa0d`, GPL-3.0-or-later)**
- Decoder decode-ahead `LARP_AUDIO_BUFFER_MS` (default 30 ms, 0–500) sebelum menulis blok, jadi decoder yang kelaparan tetap punya blok siap.
- `LARP_XMA_REFILL` (default on): suara yang kehabisan input menunggu title refill, bukan berakhir, sehingga tail-nya tetap main tanpa gap.
- Tuning dibaca sekali di suara pertama; warm manifest exclude nama → ganti = reload tanpa shader recompile.

**XMA Decoder Dua-Worker (larpcity `a5bb04c`, GPL-3.0-or-later)**
- `LARP_XMA_WORKERS` (1|2, default 1 produksi, 2 test): dua worker partisi slot `index % workers`, wake per-worker flags cache-line terpisah, park protocol SeqCst.
- `LARP_SOUND_THREADS` (default on): MMCSS "Pro Audio" + `AVRT_PRIORITY_HIGH` (fallback `ABOVE_NORMAL`). `0` mematikan.

**Stabilitas (port larpcity, GPL-3.0-or-later)**
- `pager`: slot 4 KiB dipakai ulang saat baca storage masih jalan — kandidat foto HP / tekstur rusak (`19bda2e`).
- Kategori stream kecil (map/phone/UI) pertahankan budget native 64/8/64/1 MiB (`6d2d5b5`).
- Slot descriptor pasti heap tidak ambil stripe lock (`d8c0d10`).
- Dispatch dibatasi 65.535 grup D3D12 (`441178b`, `66837f4`).
- Copy texture cross-family lewat buffer perantara (`abffd38`).
- Viewport/scissor kosong eksplisit (`f275d4f`).
- Pool record draw 48-byte 20k → 40k + guard overflow (`LARP_RECORD_POOL`).
- World-load retention dibuka saat render-phase build (`4f0dd24`).
- Device removal dilihat segera: fence `u64::MAX` gagal dengan laporan penuh, bukan dihitung selesai (`c5f02f8`).
- XAsync no self-deadlock (`3c67d69`).

**Sampler LOD Bias Kedua (larpcity `5467467`)**
- Kata bias kedua dijumlahkan ke bias host, NaN dihiraukan, sum clamp D3D12 range.

**Audit mandiri (diverifikasi sebelum perbaiki)**
- Launcher: crowd/traffic density + mode layar ditulis ke `settings.ini` kunci yg game baca (via `LARP_CROWD_DENSITY`/ `LARP_TRAFFIC_DENSITY`/ `LARP_DISPLAY_MODE` dari `villow.ini`); kunci usang dihapus.
- `settings.ini` read-modify-write aman (line terakhir menang, komentar inline dipotong, temp file + replace).
- `larp.exe` start langsung, output redirect ke log (tanpa `cmd.exe`, no `%`/`!` expansion); exit handler wired before start; `villow.env` baca batch-style, cuma `LARP_`/`VILLOW_` names.
- Loader: thread title `placement::title_start` (FTZ/DAZ) bukan diambil untuk std thread, jadi thread-attach state tidak ikut save/restore di `DllMain` title (`larp_loader::set_title_start`).
- Warm manifest: switch runtime launcher (`LARP_KBM`, `LARP_XMA_PRIORITY`, `LARP_CONST_AT_CACHE`, `LARP_CROWD_DENSITY`, `LARP_TRAFFIC_DENSITY`, `LARP_DISPLAY_MODE`, `LARP_FG_GAP_INTERVALS`) tidak lagi ubah identitas; `LARP_XESS_PATH` place seperti `LARP_FSR_PATH`.

**Branding**
- Window title: `<title> VIllow | <fps> fps ...` (dulu `| LarpCity dev`).
- Panel F9: baris judul `VIllow` (pink logo GTA VI).
- Menu F10: `VILLOW SETTINGS` di semua bahasa.

**CPU (port larpcity, GPL-3.0-or-later, gambar sama)**
- Slot descriptor direktori ditandai per heap, bukan scan id tiap copy (`0f104d9`); halaman copy inline (`a56e712`);
  hapus guard tanpa list sementara (`d1f425d`); copy sebelum kerja kartu digabung ke list dirty-range (`08d3ea9`).
- Diukur dan **tidak dipakai**: `LARP_SKIP_NORT_PROBES=1` + `LARP_OPT_SKIP_UNTOUCHED_LISTS=1` membuang 14 draw dan 2
  indirect per frame (tangan/kaki seperti hantu); keduanya tetap `0`.

**Launcher tanpa kunci villow.env (23-12)**
- Baris Pengaturan tidak lagi dikunci `villow.env`: variabel yang punya baris di launcher (resolusi, upscaler, frame
  generation, kepadatan, folder, dll.) diambil sekali ke Pengaturan, lalu barisnya di `villow.env` dijadikan komentar.
  Setelah itu launcher dan menu F10 selalu bisa mengubahnya.

**Mods (seperti VODKA, baru 23-12)**
- Kategori **Mods** di Settings launcher: semua mod nyala/mati (`LARP_NO_MODS`), buka folder `mods` (di samping
  `larp.exe`, yaitu `bin\mods`), refresh daftar, dan tiap file `.dll`/`.asi` nyala/mati (dimatikan = diberi akhiran
  `.off`). larp juga membaca `%LOCALAPPDATA%\larp\mods`.

**Skrip**
- `build.bat`: release build (fat LTO, `-C target-cpu=x86-64-v3`) ke `target\villow`, FidelityFX SDK diambil sekali, runtime (Agility SDK, FSR, XeSS) salin dari paket Larp-Navi, shader-replace dari build ini.
- `play.bat`: main harian. Preset "Series S NATIVO - Sem cortes" Larp-Navi dgn ukuran MeshEmu v16.9, FSR Native AA 1920x1080 (ditampilkan di 1366x768), FG 2x; cache, data, log di `..\VIllow-data\villow`, log tanpa warna, 5 run terakhir disimpan.
- `play.bat` kembali ke **FSR Native AA** (20/12/2026): Quality menurunkan kartu ~94% → ~76% sibuk tapi FPS tidak naik (adegan padat 14.7 vs 15.8 fps Native): CPU yang membatasi, Native lebih halus gratis.
- `play-uji.bat F S P I B T A N U R`: switch uji bug 20/12/2026 (juga di paket Larp-Navi):
  `F` FSR FG + perbaikan Larp-Navi (`LARP_FG_CAR_FIX`, `LARP_FG_CAR_SHADOW`, `LARP_FG_EDGE_FIX`, `LARP_FG_HUDLESS`) instead of XeSS-FG (smeared limbs, cars, minimap);
  `S` `LARP_AMBIENT_SPECULAR=0.35` (aspal basah pantulan milky white "sky");
  `P` `LARP_ALIAS_CLEAR_UAV=all` (foto HP atas noise dari texture pooled lain);
  `I` `LARP_FG_SPIN_TAIL_US=1500` (pacer spin, opsional, AMER `d553490`);
  `B` `LARP_FG_FAST_FADE=1` (bandingkan dengan fade bayangan/gerak cepat; default mati);
  `T` `LARP_PHOTO_TRACE=1`, `A` `LARP_ALIAS_STRICT=1`, `N` `LARP_ALIAS_SHARE=0` (investigasi foto HP);
  `U` `LARP_UPLOAD_SINGLEFLIGHT=1` (larpcity `e9f4282`, opsional);
  `R` `LARP_ITEM_COPY_BARRIER=0` (mematikan perbaikan foto HP, hanya untuk membandingkan; perbaikan nyala default sejak 25-12).

**Hasil `play-uji.bat F S P` (20/12/2026, video `lari.mp4`, `nyetir mobil.mp4`, `galery foto.png`):**
- `F` kept, now default `play.bat`: dengan FSR FG + perbaikan Larp-Navi mobil tidak lagi smear jadi blob dan limb runner hanya ghost ringan (XeSS-FG: limbs/cars smeared, white streaks by minimap).
- `P` (`LARP_ALIAS_CLEAR_UAV=all`) tidak memperbaiki foto HP (foto baru rusak sama): tidak kept.
- `S` belum dinilai (malam, tanpa aspal basah): tetap switch uji.

### Syarat
- Windows 11 (Windows 10 untested).
- Rust (rustup; versi dari `rust-toolchain.toml`).
- Visual Studio 2022 Build Tools (C++ dan Windows 10/11 SDK, membawa `dxc.exe`).
- Internet sekali untuk file FidelityFX SDK v2.4.0 (MIT).
- Salinan game Xbox Series (folder berisi `game_scarlett_master.exe`).
- **Tutup game sebelum build** (exe dikunci saat game jalan).

### Cara build
```cmd
build.bat                          REM build, runtime dari paket Larp-Navi (runtime-dir.txt atau ..\Larp-Navi\Larp-Navi-v16.7-RDNA1)
build.bat "D:\Larp-Navi-v16.7-RDNA1"   REM sama, dengan folder paket Larp-Navi itu (disimpan ke runtime-dir.txt)
```
Output: `target\villow\release\larp.exe` + folder runtime (D3D12, fsr, xess, shader-replace, dxil.dll).

Launcher VIllow (`VIllow.exe`) tidak ada di repositori ini: dibagikan sebagai program di
[release](https://github.com/dafaprasetya/VIllow/releases). Dari source, main dengan `play.bat`.

### Cara main (paket rilis, tanpa build)
1. Unduh rilis `VIllow-<versi>.zip` dari GitHub Releases, ekstrak.
2. Jalankan `VIllow.exe` (launcher PS5-style): **Main**, **Siapkan shader**, **Pengaturan**.
3. Atur folder game sekali (pilih folder berisi `game_scarlett_master.exe`).
4. **Siapkan shader** sekali (kompilasi pipeline dari sesi sebelumnya, lalu keluar sendiri).
5. **Main** — FSR Native AA, FG 2x, log di `VIllow-data\villow\logs\play.log`.

### Cara main (dari source)
```cmd
build.bat
play.bat
```

### Membuat paket rilis (untuk GitHub Releases)
```cmd
package.bat [versi]      REM default 1.0
```
Output: `dist\VIllow-<versi>\` + zip + `SHA256SUMS.txt`.

### Frame generation dan upscaler: status
| Kartu | Frame generator | Multiplier | Catatan |
|---|---|---|---|
| RTX 50 | DLSS | 2x–6x |  |
| RTX 40 | DLSS | 2x; 3x–6x dgn MFG Unlocker (F10 → Frames → Compatibility mods) | Butuh DLSS-G 310.1+ |
| RTX 20/30, GTX | FSR, atau MVFG | FSR 2x; MVFG up to 6x | DLSS-FG tidak start (butuh RTX 40+) |
| AMD, Intel | FSR, atau MVFG | FSR 2x; MVFG up to 6x |  |

**RTX 20/30: OptiScaler + MFG Unlocker (2x–6x)** — butuh OptiScaler ≥0.9.5 (rename `OptiScaler.dll` → `dxgi.dll`), MFG Unlocker ≥1.7.3 (rename `MFGUnlocker.dll` → `winmm.dll`), Streamline ≥2.14 di `bin\streamline\`. `OptiScaler.ini` set `Dx12Upscaler=dlss`, `Enabled=true`, `FGInput=dlssg`, `FGOutput=xefg`, `InterpolationCount=1` (2x). Dari build ini, larp otomatis deteksi versi file `winmm.dll`/`dxgi.dll` dan pilih backend Streamline; F10 menawarkan hingga 6x. Matikan dgn `LARP_MFG_UNLOCKER=0`, `LARP_FG_BACKEND=ngx`.

**AMD/Intel:** FSR FG (2x) + MVFG (up to 6x) built-in. OptiScaler route untested.

**Lossless Scaling vs VIllow:** Lossless Scaling (Steam) membuat frame dari gambar yang ditangkap dari layar (tanpa
motion vector dan depth game), dengan multiplier 2x–20x dan mode adaptif ke refresh layar. Frame generation tidak
menaikkan FPS asli, termasuk Lossless Scaling. VIllow sudah memakai idenya untuk gerak cepat (`LARP_FG_FAST_FADE`);
FSR FG di dalam proses memakai motion vector dan depth game, jadi lebih akurat dan lebih ringan daripada overlay
tangkapan layar. Multiplier >2x di kartu AMD lewat MVFG (generator larp sendiri, sampai 6x): pilihan **Lossless
Scaling** (3x) di launcher dan F10.

### Masalah yang diketahui
- Foto HP yang tersimpan sebelum 1.1.2 tetap rusak di sepertiga atas (rusaknya ada di file); foto baru bersih.
- `barriers::tests::compute_list_accepts_sanitized_enhanced_barriers_on_host_gpu` gagal di PC ini dgn/tanpa perubahan ini (list `Close` return `E_INVALIDARG` di proses test).
- **Warmup sesi pertama** setelah build ini lama (shader recompile penuh karena perbaikan `shaders\replace` 23/12: `07c93bfb` Wave32 halves + `191ecaed` atomic flags, `f917e45` unused input interpolation).

### Branch
- `main` = `villow` (VIllow di atas Larp-Navi `rdna1/v16.9`, **branch utama**).
- `villow-1.0.9` = VIllow di atas LumeGX 1.0.9-beta.1 (cadangan, `playrxme*.bat`).

### Kredit dan lisensi
- LarpCity (github.com/larpcity/larp) — GPL-3.0-or-later.
- Larp-Navi (github.com/kazin1898/Larp-Navi) — GPL-3.0-or-later.
- VODKA (skuza-oss/VODKA) — GPL-3.0-or-later: FTZ/DAZ, silent-skip reverb.
- AMER (github.com/MorizBrasco/amer) — GPL-3.0-or-later: FG pacer spin-tail, audio worker pools, XMA decoder tuning, XMA dual-worker, clzero loops, MFG Unlocker integration, XeSS FG fix, XeFG, XeLL, No-RT fixes, Reflex/Streamline audit.
- larpcity commits: `0940e32`, `f538fc7`, `d553490`, `5467467`, `a5bb04c`, `19bda2e`, `6d2d5b5`, `d8c0d10`, `abffd38`, `f275d4f`, `441178b`, `66837f4`, `5617766`, `4f0dd24`, `c5f02f8`, `3c67d69`, `b2234fd`, `90f44c1`, `0f104d9`, `a56e712`, `d1f425d`, `08d3ea9` — GPL-3-0-or-later.
- Larp-Navi built-in: FastMesh, fat LTO, Opus buffer reuse, flight recorder, `LARP_SAMPLE`, `LARP_RECORD_TIMES`, `LARP_FED_MAPPED`, `LARP_TWIN_KEEP`, MeshEmu v16.9.
- FidelityFX SDK v2.4.0 (MIT): FSR 3.1.6 FG / 4.0.2 DLL / 4.1.2 upscaler.
- Intel XeSS SDK 3.0.2: `libxess` 2.0.2, `libxess_fg` 1.3.1, `libxell` 1.3.2.
- OptiScaler (github.com/optiscaler/OptiScaler) — GPL-3.0.
- MFG Unlocker (github.com/dashdogy/MFG-Unlocker).
- NVIDIA Streamline (github.com/NVIDIA-RTX/Streamline).
- Semua kode VIllow di repositori ini: **GPL-3.0-or-later**. Launcher (`VIllow.exe`) adalah program terpisah,
  hanya dibagikan lewat release.
