# VIllow on Larp-Navi

Renamed 21/12/2026: branch `villow-navi` -> `villow` (merged into `main`), `playnavi*.bat` -> `play*.bat`, `build-navi.ps1` -> `build.bat` (the Larp-Navi package folder from an argument or `runtime-dir.txt`), `target\navi` -> `target\villow`, `VIllow-data\navi` -> `VIllow-data\villow`; `play.bat` reads the game folder from `game-dir.txt` (asked once).

VIllow (dafaprasetya/VIllow) on top of [Larp-Navi](https://github.com/kazin1898/Larp-Navi) `rdna1/v16.9`
(`918d089`, LarpCity v1.3.1-amd-rc.4 + larp-nomesh-patch + RDNA 1 work), GPL-3.0-or-later. Aim: GTA VI playable on
low and mid-range PCs; measured on an RX 5700 XT with a Ryzen 5 2600 (6 cores, 12 threads), DDR4-2667, 1366x768.

Why this base (20/12/2026, same save and route, frame generation 2x): in the densest scenes (5,500+ draws a frame)
Larp-Navi v16.7 ran 15.8 fps against 12.4 for VIllow on LumeGX 1.0.9-beta1, rendering 1080p natively (FSR Native AA)
with the card about 94% busy, while LumeGX at 1280x720 left the card about 63% busy and the processor bound.

## 24/12/2026: larpcity processor ports (1.1.2 candidates)
Ported by hand from larpcity (git.larpcity.xyz/larpcity/larp), GPL-3.0-or-later. **The FPS effect is not yet
measured** (no game session yet).
- **Directory reads and stores tracked per recording without per-copy keys** (`1575da1`; `memory::DirectoryUse`,
  `HostList::directory_pass`): each dispatch of a shader that reads title memory by address used to insert a key in
  the list's set under its lock for every numbered copy it looked over (up to 1,023, for reads and again for stores);
  now a recording keeps two numbers (the last refresh epoch it looked over for reads and for stores) and a pass looks
  only at copies stamped after them. Adapted to Larp-Navi's rule that an idle copy left out is looked at again once
  named: each copy carries the epoch it was handed out or last named again after being idle (`Numbered::stamp`), so
  nothing the keys brought up to date or declared written is missed (unit test against the old keys, with copies
  handed out, given back, going idle and named again). Same output; less locking and hashing per dispatch.
- **Pinned upload arena misses coalesced, opt-in** (`e9f4282`; new `uploadgate` module, `pieces::upload`,
  `texevents::upload_then`; `LARP_UPLOAD_SINGLEFLIGHT=1`, **off by default** as upstream until an A/B shows a
  benefit): threads that find the pieces' or the texture events' 32 MiB upload ring full at once make one arena
  instead of one each; the others wait up to 250 ms, then look again before making one themselves. Upstream's gate
  lives next to an upload-ahead worker (`LARP_UPLOAD_AHEAD`) this tree does not have; only the gate is ported. Waits
  and timeouts are on the `host objects made a frame` debug line. Runtime-only (warm manifest unchanged).

## 24/12/2026: VIllow 1.1.1
- **Frame generation starts anew after a fast camera turn or a cut** (`dlssfg::turned_far`, `LARP_FG_TURN_RESET`,
  percent of the picture's width a frame, 1 to 50, default 8, `0` off): at ~12 fps a fast turn moved the whole
  picture by a tenth of its width or more each frame, and FSR's interpolation showed both frames see-through and broken
  where the turn uncovered what neither frame saw (player's video 24/12). Past the limit, or with the camera moved over
  10 m, the generator is reset, and FSR (`FrameIndexSinceLastReset() == 0`) and DLSS show the title's own picture
  there. Counted on the `frame generation shown:` line. Unit tests for the turn rule and the variable.
- **Only VIllow is named in game**: the F9 panel's title row drops "Larp-Navi"; the F10 menu's texts in every
  language say VIllow where they said larp (`larp.exe` and `LARP_*` stay), and the F10 settings export is headed
  "VIllow settings export". Credits stay in README, CREDITS.md and the code.
- **Locales**: the "Lossless Scaling" choice and status keys are in every language and in sorted order (the 23/12
  commit had them in English only, out of order; `larp-core` i18n test).
- **Launcher**: the recommended reset also returns the game's frame-rate cap to its own (30); a 24/12 session had 60
  set. Measured over 20 minutes with the launcher (no `villow.env` locks): 19.2 / 17.1 / 15.9 / 14.5 / 13.9 / 13.3 fps
  (1.5–3.5k / 3.5–4.5k / 4.5–5.5k / 5.5–7k / 7–9k / 9–12k draws), as fast as the `play-uji.bat` session.
- Package: the public launcher is built without the official artwork (`VILLOW_NO_ARTWORK`).

## 23/12/2026 (evening): frame generation fixes actually used, ghost fade, processor ports, Mods
- **FSR 3.1 frame generation fixes were never used in this tree** (`fsrfg::Context::make`): the car, car-shadow and
  edge passes (`fgcar`) were built but the hook that swaps them in while AMD's context is made was never called, so
  every fix since 20/12 ran stock AMD passes. Now the context is made inside `fgcar::swap::creating`, and `play.log`
  says `FSR frame generation: VIllow passes swapped in (car .., edge .., ghost fade ..)`.
- **Ghost and fast motion fade** (`patches/fsr3-fast-fade.patch`, `LARP_FG_FAST_FADE`; **off by default since 24/12**:
  in the player's A/B (`play-uji.bat F B`) the picture without it looked better, and it cost up to 0.5 fps; idea as in Lossless
  Scaling and AMD's own edge fade): where the two real frames disagree along a moving object's path (hands, legs,
  a passing car), the generated picture leans on the newer frame instead of showing both half-transparent; motion
  over 10% of the screen width a frame shows the newer frame. Still background keeps being interpolated.
- **Processor work ported from larpcity (GPL-3.0-or-later)**: directory slots changed per heap instead of scanning
  every copy's id (`memory`, `0f104d9`), a copy's pages inline (`a56e712`), guard removal without temporary lists
  (`watch`, `d1f425d`), copies before the card's work folded into the dirty-range list when they touch other
  resources (`host::card_before`, `08d3ea9`).
- **"Lossless Scaling" frame generator** (`frame_generator=lossless`, `LARP_FRAME_GENERATOR=lossless`, F10 and the
  launcher's Frame generation row): larp's own MVFG with at least two generated to each frame of the title (3x), as
  Lossless Scaling's multi-frame mode; more when `frame_generation` asks more. Player test 24/12: 32–38 pictures a
  second, but the native rate in the dense city fell 13.7 → 10.8 fps and controls felt late (one real frame held back,
  ~90 ms at 11 fps); kept as an option, FSR 2x stays the default.
- **Launcher: villow.env no longer locks a Settings row**: a variable a row sets (resolution, upscaler, frame
  generation, densities, folders, ...) is taken into the row once and its line in villow.env is commented out; such
  a line added again is not given to larp, so the launcher and the F10 menu always change these settings.
- **Launcher: Mods category** (as in VODKA): mods on/off (`LARP_NO_MODS`), open the `mods` folder next to larp.exe,
  refresh, and each `.dll`/`.asi` on or off (renamed to `.off`).
- Measured and not used: `LARP_SKIP_NORT_PROBES=1` with `LARP_OPT_SKIP_UNTOUCHED_LISTS=1` dropped 14 draws and 2
  indirect executions a frame (ghost-looking hands and legs); both stay `0`, `play-uji.bat` no longer offers them.

## Changed (less work for the processor, same output)
- **Convolution reverb skips silent work** (`dsp::convolution`; idea from VODKA, skuza-oss/VODKA, GPL-3.0-or-later):
  an all-zero input block is not transformed, silent history slots and all-zero impulse partitions are not
  multiplied in, an empty sum is written as silence without the inverse transform. A test checks every output value
  against the full sums.
- **Denormals flushed to zero** on title threads and the XMA decoder (`placement::console_float_mode`, from VODKA;
  `LARP_DENORMALS=keep` turns it off).
- **SDL controller scan at most every 8 ms** (`gameinput::sdl`, from larpcity `90f44c1`), or at once when a pad was
  unplugged; the pads' state is still read every millisecond.
- **Stable constant views made once per list** (`draw::Constants::AtCached`, from larpcity `b2234fd`;
  `LARP_CONST_AT_CACHE=off` makes each anew).

## Fixed (stability; ported by hand from larpcity, GPL-3.0-or-later)
- **Freed 4 KiB pager slots rest while a storage read still writes them** (`pager`, larpcity `19bda2e`, after
  skuza-oss/vodka#4232): on a shared small page a released slot was free at once, so a new resource could be placed
  where an old DirectStorage read was still landing. Now only the slots still written rest, checked again before
  another page of their class is taken; a refused map's rollback asks nothing.
- **Small stream categories kept up to 64 MiB** (`pager::category_budgets`, larpcity `6d2d5b5`, after vodka-rdna
  `bdfbcd7a9`): with the native pool (default) the map/phone/interface categories (Series X 64/8/64/1 MiB) keep the
  title's budgets; the world ones are lowered by the pool's ratio and fit the asked budget together. Was 32 MiB.
- **Descriptor slots past the heap take no stripe lock** (`descriptor::host`, larpcity `d8c0d10`, partly: this tree has
  no `AheadSlot`).
- **48-byte draw record pool 20,000 -> 40,000, overflow guarded** (`apps/larp` `record_room`, larpcity `5617766`):
  `LARP_RECORD_POOL` (default 40000, `0` = stock).
- **World-load retention opens during the render-phase build** (`pipeline::make::render_phases_begin`, larpcity
  `4f0dd24`): only with `LARP_KEEP_WORLD_LOAD=1`.

- **Device removal seen at once** (`host` relay worker, larpcity `c5f02f8`): a fence that reads `u64::MAX` lands
  nothing and fails with the full removal report (first unconfirmed submission, queue, fence) instead of counting as
  done.
- **No self-deadlock in task queue termination** (`xasync`, larpcity `3c67d69`): a callback that terminates its own
  queue with wait no longer waits for itself.
- **Dispatches cut to D3D12's 65,535 groups** (`draw::clamp_direct_dispatch`, larpcity `441178b`; three more indirect
  passes in parts, `indirect`, larpcity `66837f4`): larger counts were refused by the driver (work lost).
- **Texture copies across casting families staged through a buffer** (`list::copy_texture_region`, larpcity
  `abffd38`): BC3<->BC7, BC1<->BC4 and the like go through a temporary buffer, as D3D12 requires.
- **Explicitly empty viewport and scissor restored** after a list cut or a foreign pass (`draw`, larpcity `f275d4f`).
- Not ported, the code does not exist here: `b9311cb` (early heap feed), `9d7774d` (manual 2x midframe), `ef27e67`,
  `4807657` (commit-pressure module), `61c32d9` (admission in `Host`), the ray-tracing and subrender fixes.

## Frame generation
- **History started again after long gaps, FSR too** (`dlssfg::frame_reset`, larpcity `0940e32`, which applied it to
  DLSS only): a gap past `LARP_FG_GAP_INTERVALS` usual intervals (default 3, larpcity's; between 100 and 500 ms) starts
  the generator's history again instead of interpolating across it. At a base of ~15 fps, 3 means gaps past ~200 ms;
  `LARP_FG_GAP_INTERVALS=2` (~132 ms) also covers the common 100-150 ms hitches (to be compared in game).
- **Frame-generation present parts timed** with `LARP_CARD_TIMES` (`framewaits`, larpcity `f538fc7`, the parts this
  tree has).
- Checked and found current: the FSR runtime (FSR SDK 2.4.0: frame generation 3.1.6 / DLL 4.0.2, upscaler 4.1.2) and
  XeSS (the 3.0.2 SDK ships the same libxess 2.0.2 / libxess_fg 1.3.1 / libxell 1.3.2). DLSS frame generation is
  NVIDIA RTX only.
- **The XMA decoder runs ahead and keeps a voice that lost its input** (`audio::tuning`, AMER `43caa0d`, default on): `LARP_AUDIO_BUFFER_MS` (default 30, 0-500) decodes that far ahead of the title before writing a block, and `LARP_XMA_REFILL` (default on) makes a voice whose input ran out wait for the title instead of ending, so its tail plays without a gap. The tuning is read once at the first voice; the warm manifest excludes the name, so a change costs a reload, not a shader recompile. The block backing is Arc-held, the output addressing is overflow-safe and the notification write is bounds-checked, so a title freeing a buffer mid-decode cannot use it.
- **The pacer's tail before each picture can be a spin, optional** (`dlssfg::spin_tail`, after
  MorizBrasco/amer `d553490`, not upstream): `LARP_FG_SPIN_TAIL_US` (0 to 5000 µs, default 0 off) sleeps until
  that long before a waiting picture's time and spins the rest without the lock, so the Present is not delayed
  by the timer wake-up's own latency, which can be a millisecond or more on Windows and shows as uneven steps
  at a low base rate. Costs one core for that tail; compare against the `frame generation shown:` line.

## Shader translator (the shader cache is rebuilt once)
- **Unused packed pixel inputs take their row's interpolation** (`emit::lower::match_unused_interpolation`, larpcity
  `f917e45`).
- **Shadow trace `07c93bfb` combines the console wave's two Wave32 halves; `191ecaed` exchange flags and tile word
  updates made atomic** (`shaders/replace`, larpcity `065d677`, partly: 191ecaed by hand on this tree's older listing;
  build output pruning not ported).
- `build.bat` now puts **the replacements this build compiled** (`target\shader-replace`, cleared once of other
  builds' leftovers) beside larp.exe, not the Larp-Navi package's copy: shader fixes in `shaders\replace` reach the game.

## Audit fixes (independent review, verified before fixing)
- Launcher: crowd/traffic density and the window mode were written to `settings.ini` keys the game ignores (it warned
  of each): now `LARP_CROWD_DENSITY` / `LARP_TRAFFIC_DENSITY` / `LARP_DISPLAY_MODE` from villow.ini; stale keys removed.
- Launcher: `settings.ini` changes are read-modify-write of the file as it is (last line of a key wins, inline
  comments cut, nothing written when the file cannot be read, temp file + replace).
- Launcher: larp.exe is started directly with its output redirected to the log (no `cmd.exe`, which expanded `%`/`!`
  in paths); the exit handler is wired before the start; villow.env reads batch-style lines, takes only LARP_/VILLOW_
  names and keeps the folder variables; the pad scan survives `TickCount`'s wrap; `--snapshot` writes nothing.
- Loader: a title thread starting in `placement::title_start` (FTZ/DAZ) was taken for a std thread, so its
  thread-attach notices saved and restored our per-thread state around the title's DllMain calls
  (`larp_loader::set_title_start`).
- Warm manifest: the launcher's runtime switches (`LARP_KBM`, `LARP_XMA_PRIORITY`, `LARP_CONST_AT_CACHE`,
  `LARP_CROWD_DENSITY`, `LARP_TRAFFIC_DENSITY`, `LARP_DISPLAY_MODE`, `LARP_FG_GAP_INTERVALS`) no longer change its
  identity, and `LARP_XESS_PATH` is a place like `LARP_FSR_PATH` (moving the package no longer rebuilds the list).
## Branding
- The game window's title reads `<title> VIllow | <fps> fps ...` (was `| LarpCity dev`), the F9 performance panel has a`r
  `VIllow` title row, and the F10 menu is `VILLOW SETTINGS` in every language.

## Scripts
- `build.bat`: release build (fat LTO, `-C target-cpu=x86-64-v3`) into `target\villow`, FidelityFX SDK files
  fetched once, runtime files (Agility SDK, FSR, XeSS) copied from a Larp-Navi package, shader replacements from this build.
- `play.bat`: daily play. Larp-Navi's "Series S NATIVO - Sem cortes" preset with the v16.9 MeshEmu sizes, FSR
  Quality at 1920x1080 (shown at 1366x768), XeSS-FG 2x + XeLL; cache, data and logs in `..\VIllow-data\villow`, the log
  without colour codes and the last five runs kept.

- `play.bat` back to **FSR Native AA** (20/12/2026): with Quality the card went from about 94% to about 76% busy
  but the frame rate did not rise (dense scenes 14.7 against 15.8 fps with Native): the processor is the limit, so
  Native's smoother picture costs nothing.
- `play-uji.bat F S P`: test switches for the bugs seen 20/12/2026 (also in the Larp-Navi package):
  `F` FSR frame generation with Larp-Navi's FSR-only fixes (`LARP_FG_CAR_FIX`, `LARP_FG_CAR_SHADOW`,
  `LARP_FG_EDGE_FIX`, `LARP_FG_HUDLESS`) instead of XeSS-FG (smeared limbs, cars and minimap); `S`
  `LARP_AMBIENT_SPECULAR=0.35` (wet asphalt reflecting a milky white "sky"); `P` `LARP_ALIAS_CLEAR_UAV=all` (phone
  photo with the top third noise from another pooled texture).

- Results of `play-uji.bat F S P` (20/12/2026, videos `lari.mp4`, `nyetir mobil.mp4`, `galery foto.png`):
  - `F` kept, now the default of `play.bat`: with FSR frame generation and Larp-Navi's FSR fixes the car no longer
    smears into a blob and the runner's limbs only ghost lightly (XeSS-FG: limbs and cars smeared, white streaks by
    the minimap).
  - `P` (`LARP_ALIAS_CLEAR_UAV=all`) did not fix the phone photo (a new photo was broken the same way): not kept.
  - `S` not judged yet (a night run, no wet asphalt): stays a test switch.

## Known
- Phone gallery photos show their top third as coloured noise in which the picture's shapes can still be seen (also
  in the Larp-Navi package); not the alias pool. Under investigation.
- `barriers::tests::compute_list_accepts_sanitized_enhanced_barriers_on_host_gpu` fails on this PC with or without
  these changes (the list's `Close` returns `E_INVALIDARG` in the test process).
