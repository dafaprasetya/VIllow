# VIllow on Larp-Navi

Renamed 21/12/2026: branch `villow-navi` -> `villow` (merged into `main`), `playnavi*.bat` -> `play*.bat`, `build-navi.ps1` -> `build.bat` (the Larp-Navi package folder from an argument or `runtime-dir.txt`), `target\navi` -> `target\villow`, `VIllow-data\navi` -> `VIllow-data\villow`; `play.bat` reads the game folder from `game-dir.txt` (asked once).

VIllow (dafaprasetya/VIllow) on top of [Larp-Navi](https://github.com/kazin1898/Larp-Navi) `rdna1/v16.9`
(`918d089`, LarpCity v1.3.1-amd-rc.4 + larp-nomesh-patch + RDNA 1 work), GPL-3.0-or-later. Aim: GTA VI playable on
low and mid-range PCs; measured on an RX 5700 XT with a Ryzen 5 2600 (6 cores, 12 threads), DDR4-2667, 1366x768.

Why this base (20/12/2026, same save and route, frame generation 2x): in the densest scenes (5,500+ draws a frame)
Larp-Navi v16.7 ran 15.8 fps against 12.4 for VIllow on LumeGX 1.0.9-beta1, rendering 1080p natively (FSR Native AA)
with the card about 94% busy, while LumeGX at 1280x720 left the card about 63% busy and the processor bound.

## 25/12/2026: VIllow 1.1.3 — offline shader preparation (tested by the player)
- New command **`larp prepare-shaders [PATH ...] [--prepare-mode fast|full] [--console series-s|series-x] [--jobs N]
  [--rescan]`** (from VODKA, skuza-oss/VODKA `prepare-shaders`, GPL-3.0-or-later): fills the shader cache and, in
  `full` mode (default), the compiled pipelines of everything earlier starts listed, **without starting the game or
  opening its window**, so the launcher's "Prepare shaders" can run it hidden and show only a progress bar (as VODKA's
  launcher does) instead of starting the game with `LARP_PRELOAD=1`.
- Same caches the game reads, by the game's own code: the host device is made as at a game start (every
  GPU-dependent translation setting follows from it), shaders go through `shader_cache::host_shader` (same key and
  entry as a pipeline's first translation), and the pipelines through the game's own preload path
  (`pipeline::prepare_listed`: the `created-pipelines.bin` list, quad mask variants, blobs, warm manifest), released
  after making as nothing draws. The settings menu's start options and the pipelines folder are read as `larp run`
  reads them. Run it with the same `larp.exe` and environment as the game.
- Shaders come from `created-shaders.bin` (the exact bytes the game passed in earlier starts) and from a scan of the
  game folder (VODKA's windowed scanner, `apps/larp/src/prepare/discovery.rs`, with `sgd5::record_headers`); files
  that held no shader are remembered by size and time (`prepare-scan-v1.txt`) and skipped next time.
- Progress for the launcher on stdout: `prepare: phase <device|scan|translate|pipelines>`,
  `prepare: progress <done>/<total>`, `prepare: done translated=.. cached=.. failed=.. pipelines=.. seconds=..`,
  `prepare: error <message>` (exit code 1). Stopping it is safe (atomic writes; the next run goes on). Details in
  `docs/prepare-shaders.md`.
- A new install has no pipeline list yet: then only the translation is prepared, and the first start still compiles
  the pipelines the title creates.

## 25/12/2026: VIllow 1.1.2 — phone photos fixed
- **Confirmed in game**: with `LARP_ITEM_COPY_BARRIER` the player's new phone photos are clean (no band of 8x8
  blocks), and the trace shows the barrier before each copy. It is now **on by default** (`0` turns it off;
  `play-uji.bat R` now means off, for comparison). Photos saved before stay broken: the damage is in their files.
- Also in 1.1.2: larpcity `1575da1` (directory passes without per-copy keys), opt-in `LARP_UPLOAD_SINGLEFLIGHT`
  (part of larpcity `e9f4282`), and the `LARP_PHOTO_TRACE` diagnostics below (off unless asked).

## 25/12/2026: phone photo: the broken band is the photo texture's own compressed blocks read raw (proven); fix switch
**Proven on the player's card** (RX 5700 XT, its driver, without the game: `cargo test -p larp-gpu --lib
itemcopy::probe -- --ignored --nocapture`, `crates/larp-gpu/src/itemcopy/probe.rs`):
- The photo's host texture (960x536 R8G8B8A8, render target, no unordered access, committed) is compressed by the
  driver (DCC): it takes 0x290000 bytes, 0x280000 with `ALLOW_SIMULTANEOUS_ACCESS` (no compression), the difference
  being its metadata. The same holds for the thumbnail (536x536) and for render targets without unordered access
  (1920x1080 R10G10B10A2, 1920x1072 B8G8R8A8). The photo draw's source (1920x1080 R10G10B10A2 with unordered access)
  and the alias pool member over it (1920x1072 B5G5R5A1, unordered access) have no metadata: they are not
  compressed.
- What a compressed target of the photo's shape leaves in its memory, read as plain texels, is the saved photos'
  broken band exactly: in each 8x8 cell (one 256-byte block) data in the left four columns only, fewer rows of it
  the better the block packs, the right half zero (probe: 3136 of 3360 cells; the player's dump: each right-half texel non-zero
  in at most 89 of 2760 cells, same falloff by row). The 8x8 cells are the photo's own blocks (they line up with the
  photo's 256-byte blocks over all 960 columns and 220 rows, which a resampled 1920x1080 source could not do), and
  the band ends where the photo's host memory passes 1 MiB.
- A copy into a buffer reads those raw bytes when nothing orders it after the draw: with no barrier between the
  two, or a texture barrier whose sync before is none, 3264 of 3360 cells came out that way. With a barrier that
  waits for the draw (a texture barrier from any layout, or a global barrier of all work) every pixel was right, in
  every layout tried (RENDER_TARGET, COMMON, GENERIC_READ, the direct queue's, made in COMMON, recycled memory,
  from UNDEFINED with or without discard). The photo's draw and the title's copy into the block are recorded one
  after the other in one list; on the console the photo is a linear texture, never compressed.
- Not the alias pool: the photo texture is not in it, `LARP_ALIAS_SHARE=0` gives every member memory of its own
  (`poolheap::place` returns none) and that session's photo was broken the same way.

**Not yet seen** (hypothesis): which barrier, if any, the title's stream has between the photo's draw and its copy
on the host. `LARP_PHOTO_TRACE=1` now says it (below).

**Fix switch, off by default until the player's test:** `LARP_ITEM_COPY_BARRIER=1` (`play-uji.bat R`): a global
barrier (all work before, all after, any access) recorded just before each copy of a readback item's level into its
block (`crate::itemcopy`, `list::copy_into_block`). It names no texture or layout, so it cannot disagree with the
title's barriers; one barrier per photo or thumbnail. Runtime only.

**Diagnostics** (`LARP_PHOTO_TRACE=1`, nothing else changes): each title barrier entry of a 960x536 2D host texture or
of a photo's or source's host copy, and every global entry in the list that just drew one, as the host records it;
at the copy into the block the photo's host layout there and those barriers and uses (`photo N at its copy: ...`);
per source, the writes of the alias pool members over it on the host of the last 4 frames by seq (`photo N source K
over: ...`).

Not done, on the evidence: `ALLOW_SIMULTANEOUS_ACCESS` for alias pool members (the source and the member over it
are not compressed, and a simultaneous-access texture must be made in COMMON and takes no layout change: the probe's
list was refused at Close, so every title barrier on it would need rewriting); following the source's writers
further (the damage is born in the photo texture, not in what it reads).

## 25/12/2026: phone photo: the draw that writes it only copies a texture; what it reads holds the damage
What the player's trace showed (`LARP_PHOTO_TRACE=1`, 4 of 4 photos): the photo's texture (960x536 RGBA8, a host
copy of its own, not in the alias pool) is written by one draw only, of pixel program `618a9eb51df0501d` (vertex
`0299da0c995b17be`), then copied into the block the title's CPU encodes. Found offline (the hashes are the first 8
bytes of the BLAKE3 of the container, as `larp translate --list` and the cache's `created-shaders.bin` give them):
- The program (384 bytes of native code) samples one 2D texture (`image_sample_l`, a table SRV, a sampler of the
  shader's own: wrap, anisotropic bilinear) at a level from its constants, multiplies it by the vertex colour and a constant colour
  (`v_mul_legacy_f32`) and exports it packed (`v_cvt_pkrtz_f16_f32`, `compr`). No branch, no position, no
  derivative, wave, LDS, `med3` or barycentric op; its DXIL (`larp translate --validate`, `LARP_EMIT_DUMP`) is the
  same operations and validates. Not the translator: the broken rows are in the texture it reads.
- The broken band read as bytes: rows 0-31 zero, then in each 8x8 cell the first 16 bytes of up to 5 rows and 4 of
  the 6th (about 84 bytes, alpha not 255), rest zero, up to row 255; rows 256-535 right. That is how a 256-byte
  record per 8x8 block (an encoder's per-block output, about 84 bytes used) shows when it is detiled with a 32 bpp
  display swizzle (each 256-byte micro tile is an 8x8 cell, filled 4 texels wide down the left half first), and for
  a 960-wide 32 bpp source in 64 KiB tiles the band is its first 1 MiB (16 tiles, two rows of 128x128). So the
  source's memory held 1 MiB of such records, from its start, when its host texture was filled or written: an
  aliasing of the source with an encoder's output (on the host or in title memory), or a fill of the source from
  title memory after the title's encoder wrote over it. Which one is not proven yet.

Diagnostics added, off by default (nothing is waited for, flushed or recorded differently):
- With `LARP_PHOTO_TRACE=1` every command's views (`draw.rs` `readable`: shader, unordered, constant and placed
  views, with what the layer makes of a placed one) and texture uses are held on the recording thread and kept when a
  draw, dispatch or clear writes a 960x536 2D texture. At each item the photo's draw is said (`photo N draw: ...`,
  `before its draw: ...`), and each texture or placed view it read becomes a source: its alias pool placement and
  the members over it on the host, what of the last 120 frames lay over its memory, title object or host copy
  (`photo N source K earlier: ...`), and raw dumps of its title memory at the item and when the copy has run
  (`photo-N-fF-item-source-K.bin`, `ran-source-K.bin`). Sources stay watched for the next photos, with title memory
  read for a host texture's levels (`crate::texevents`) or written over them kept whatever its size.
- To test: `play-uji.bat F T`, take 2-3 photos, send `play.log` and the `logs\photo` folder.

## 24/12/2026: phone photo diagnostics (GPU passes over the photo, raw dumps)
What is proven: the damage is in the saved photo itself, not in the gallery's display. Every one of 13 saved photos
(`data\7952987A\storage\GA4xx_<id>`, an "ASAV" PHOTO container holding a 960x536 JPEG from byte 396, plus the
536x536 `GA8xx_<id>` thumbnail), from different days and builds, is broken the same way: rows 0-40 black, rows about
40-255 a regular 8x8 grid in which each cell has a few coloured pixels in its top-left corner and black elsewhere (the
look of the current image's 8x8 DCT coefficients shown as pixels; the subject's silhouette is visible in it), rows
255-536 a perfect photo. The layer has no JPEG or DCT code, so the bytes the title's own encoder took in already held
that data in the top part. Ruled out before: the alias pool (the texture is not in it), a wrong row pitch,
`LARP_ALIAS_CLEAR_UAV=all`, `LARP_ALIAS_SHARE=0`.

This build only adds diagnostics, off by default (nothing is waited for, flushed or recorded differently):
- **`LARP_PHOTO_TRACE=1`** now also watches the console memory of each readback item of 1 MiB or more over a texture
  the card writes (`crates/larp-gpu/src/photowatch.rs`, up to 4 ranges, 600 frames from each item) and says every GPU
  access the layer sees over it (`photo watch: ...`: frame, order, list, kind, read or write, the photo's rows touched,
  the texture or buffer, the draw or dispatch and its programs' hashes); accesses outside that window are kept and
  said at the next item (`before the item`). It says where the copy into the item's block (what the title's CPU reads)
  is recorded, the submission that sends it, when it has run, and when the title frees the block.
- Raw dumps (`photo-<n>-f<frame>-<stage>.rgba` with a `.txt`, 24 at most): the block and the texture's title memory
  when the copy has run and every 30 frames for 150 frames, into **`LARP_PHOTO_TRACE_DIR`** (default
  `%TEMP%\villow-photo`; `play-uji.bat T` puts them in `..\VIllow-data\villow\logs\photo`).
- Not seen by the watch (said in `photowatch.rs`): textures and buffers a shader reaches by index in the view heap
  without a table, uses a draw repeats with the same bindings in one list (the first is said), and the title's CPU
  reads of the block.
- 25/12: the player's dumps showed the host texture already broken when the block's copy runs, with nothing seen
  writing it (the watch began at the item). With `LARP_PHOTO_TRACE=1` the watch now keeps fixed rings from the first
  frame (uses of 960x536 textures and of earlier photos' objects, host copies and memory; host copies and title
  objects made or released; GPU writes by address of 64 KiB or more) and says, at each item, what of the last 120
  frames touched its host copy, title object or memory (`photo watch: photo N earlier: ...`, 600 lines at most), and
  whether an earlier photo had the same title object or host copy; an unreadable dump is said once per photo.

## 24/12/2026: phone photo / regions investigation (1.1.2 candidate)
Two open bugs, also in the original Larp-Navi package: the phone gallery's photos show coloured noise over their top
part with the photo's shapes still seen through it (`SCREENSHOT\galery foto.png`, `foto terlihat aneh.png`), and
every session logs about 20 `larp_gpu::regions` errors. Nothing is changed by default; two switches, off by default:
- **`LARP_PHOTO_TRACE=1`** (diagnostics): the readback items the title makes over textures the card writes (the
  phone's photos and thumbnails go through `xmem_readback_item_alloc_dest_q` -> `copyback::buffers::item_block`) are
  said with their console layout, host description, row pitches, and where the texture lies in the alias pool's
  shared heap and what is placed over it there; each alias pool layout says how many of its overlaps on the host have
  no byte in common on the console.
- **`LARP_ALIAS_STRICT=1`** (A/B): the alias pool's members overlap on the host only where the title has them share
  bytes of a physical page, not merely a 64 KiB page (`poolheap::touch_same_bytes`, `sharing`, `pack`; unit tests).
  Costs card memory.
- `play-uji.bat T` sets `LARP_PHOTO_TRACE=1`, `A` sets `LARP_ALIAS_STRICT=1`, `N` sets the existing
  `LARP_ALIAS_SHARE=0` (no sharing at all, about 1 GB more on the card; now documented); they combine (`F T N`).

What is proven:
- The noise is in the picture the phone shows: a band of fine colour dots with the photo's shapes behind it, ending
  in a ramp of about 15 screen rows at roughly 40-45% of the photo's height (screen rows 261-372 of 255-505 in
  `galery foto.png`, taken on a LarpCity dev build); the rest of the photo is right.
  A wrong row pitch (simulated) shears the whole picture instead, so the photo is not read with wrong rows.
- The phone's readback items over card-written textures get a block of the layer's rows at the item's pitch
  (`apps/larp/src/hooks.rs` `readback_dest`); the warning for a pitch the host cannot write and the one for a layout
  whose rows differ from the pitch were never logged in any of the 12 logs kept (whether the gallery was opened in
  those sessions is not known).
- On this card (budget 7.1-7.4 GB, under 10 GB) the alias pool shares memory (`cardmem::share_pool`), and the packing
  lets two members overlap wherever the title's memory of both reaches one physical page, even when their parts of
  the page do not meet (`poolheap::lay_out` before this change). `LARP_ALIAS_CLEAR_UAV=all` (tried 20/12) only clears
  what a member is left with when it is taken into use; it cannot help a member overwritten while still in use.
- The `regions` errors come in one burst within a second at the first frames of a world load, right after the
  write-combined heap's buffers are taken (`taken in frame 3001` in a burst at frames 3003-3011; the same at frames
  2602, 3530, 3500, 4377, 28868 in the other logs), from the page directory's copy lookup (`memory.rs:397`) and from
  refreshes of a window's copy (`shadow.rs:3322` `Shadow::copy` -> `host::copy_mapped`), over 0x95b250000-0x95d3c0000.
  They come as the world's first frames are drawn (the 5 s line before has 12 draws a frame, the one after 2,018),
  so the burst is not the phone; play.log of 24/12 has one more, at frame 4430 (`memory.rs:397`, a buffer taken in
  frame 2555), not tied to anything the log names.

Hypothesis (not proven): the photo, or a target it is drawn from, is a member of the alias pool that another member
is placed over on the host, so a later pass overwrites its top part there. On the console two members that share a
page touch only the bytes they share (none, for members that only meet inside a page); on the host the packing puts
one over as much of the other as it fits. The title's barrier that puts page sharers back to undefined does not
mean it stops reading the other one. The band of noise with the photo's own shapes behind it fits another target of
the same scene written over part of the photo. Test order for the player: `play-uji.bat F T` (take a new photo,
open it in the gallery), then `F T N`: a clean new photo with `N` proves the shared pool; then `F T A` says whether
the strict rule is enough. The `photo trace` lines name what is over the photo's texture on the host.
Considered and not used: VODKA `0baee1c` (non-16:9 phone photo pitch, RDNA #118, GPL-3.0-or-later) hooks the three
`LinearLayout` readers of the photo export and JPEG paths; its issue is a photo with rows at another pitch than the
item's, which shears the whole photo, not its top part, and VIllow's item blocks already take the item's pitch.
larpcity `add8d78` (readback upload snapshots under a seqlock) is for `copyback::readbacks`, which these items do
not use. larpcity `19bda2e` (ported 22/12) is not yet checked against the photos.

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
