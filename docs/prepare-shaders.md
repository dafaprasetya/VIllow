# Preparing shaders offline (`larp prepare-shaders`)

`larp.exe prepare-shaders` fills the caches a game start reads, **without starting the game or opening its window**,
so a launcher can run it hidden (`CREATE_NO_WINDOW`) and show only a progress bar. Ported from VODKA
(skuza-oss/VODKA, `prepare-shaders`), GPL-3.0-or-later.

```text
larp.exe prepare-shaders [PATH ...] [--prepare-mode fast|full] [--console series-s|series-x] [--jobs N] [--rescan]
```

- `PATH`: the game folder (the one with `MicrosoftGame.config` and `shaders.rpf`); default `LARP_GAME_DIR`. Files
  and folders are scanned for shader containers (SGD5 records and raw DXBC), as `larp translate` scans them; files
  over 2 GiB are skipped. In the retail game the shaders are in `shaders.rpf`, `game_scarlett_master.exe`,
  `amd_fidelityfx_upscaler_xbox.dll` and `XboxBvhBuilder.dll`.
- `--prepare-mode`: `full` (default) or `fast`, see below.
- `--console`: default `series-s` (VIllow plays as Series S). Neither cache depends on it.
- `--jobs N`: translation threads (default: every logical processor) and, in full mode, pipeline workers (default:
  as a game start, `LARP_PRELOAD_THREADS` or the memory-based count).
- `--rescan`: scan every file again. Otherwise a file that held no shader at the last scan, with the same size and
  modification time, is passed over (`<LARP_CACHE_DIR>\prepare-scan-v1.txt`).

## What it prepares

| Phase | Mode | What | Written to |
|---|---|---|---|
| `device` | both | Makes the host D3D12 device exactly as a game start does (no swap chain, no window). This sets every GPU-dependent translation setting (wave size, vendor, mesh shader and barycentrics fallbacks, ray-tracing fallback, view heap limits). | nothing |
| `scan` | both | Collects every distinct container: first those earlier game starts stored (`<pipelines>\created-shaders.bin`, the exact bytes the game passes), then those found in `PATH`. | `<LARP_CACHE_DIR>\prepare-scan-v1.txt` |
| `translate` | both | Translates every container through the game's own shader cache code (`larp_gpu::shader_cache::host_shader`): same entry, same key, same encoding as a pipeline's first translation in the game. | `<LARP_CACHE_DIR>\shaders\` |
| `pipelines` | full | The game's own `LARP_PRELOAD=1` warm-up with no title (`larp_gpu::pipeline::prepare_listed`): every pipeline in `<pipelines>\created-pipelines.bin` (and the quad mask variants earlier draws asked for, `quad-pipelines.txt`) is compiled by the driver for its blob, released, and the warm manifest and lists saved as a game start saves them. A pipeline whose blob is already on disk is passed over. | `<pipelines>\blobs-windows-v1-...\`, `warm-manifest-v1.bin` |

`<pipelines>` is the game's pipelines folder: `LARP_PIPELINE_CACHE_DIR`, else `pipeline_cache_dir` in the title's
`settings.ini`, else `<LARP_CACHE_DIR>\pipelines`.

What still happens at the first game start afterwards:

- On a **new install** there is no `created-pipelines.bin` yet: `full` then only translates (a `warning` line says
  so). The game's first start still compiles the pipelines the title creates (from already translated shaders, so
  faster), and writes the list; a `full` preparation after that start prepares all of them.
- Pipelines the title creates that no earlier start listed (new areas, a game update), and quad mask variants of
  pipelines no draw asked for yet, are made in the game as before.
- At every start the game still loads (not compiles) the listed pipelines from their blobs while its menu is held;
  that is fast, and with an up-to-date warm manifest it skips even the translation.
- Containers that do not translate (`failed=`) are the ones the game drops too; not an error.

## Requirements: the same environment as the game

The cache keys hash the translator's switches and, for the pipelines' warm manifest, every `LARP_*` / `VKD3D_*`
variable that is not runtime-only, the `larp.exe` file itself, the D3D12 runtime, the driver and the shader
replacements. So run it with **the same `larp.exe` and the same environment the launcher gives `larp run`**:
`LARP_CACHE_DIR`, `LARP_DATA_DIR`, `LARP_GAME_DIR`, `LARP_SHADER_REPLACE`, `LARP_FSR_PATH`, `LARP_XESS_PATH`,
`LARP_DLSS_PATH`, the settings' `LARP_*` lines, and so on. `LARP_CACHE_DIR`, `LARP_DATA_DIR`, `LARP_FSR_PATH`,
`LARP_XESS_PATH` and `LARP_DLSS_PATH` are not part of the manifest's identity (they only choose folders);
`LARP_GAME_DIR` and `LARP_SHADER_REPLACE` are, so give them the same value as for `larp run` (or leave them unset in
both). Runtime-only variables (`LARP_PRELOAD*`, `LARP_LOG`, `LARP_KEEP_*`, ...) do not matter. The settings menu's start options are read from the
title's `settings.ini` exactly as `larp run` reads them. Do not run it while the game runs: both would write the
same caches.

## Output for a launcher (stdout)

Each line is flushed as it is written. Lines starting with `prepare: ` are machine-readable; any other line on
stdout, and everything on stderr (the log), is for people. Values have no spaces, except a trailing `path=` or a
message, which runs to the end of the line.

```text
prepare: start mode=<fast|full> console=<series-s|series-x> jobs=<n>
prepare: cache shaders=<dir>
prepare: cache pipelines=<dir>
prepare: phase <device|scan|translate|pipelines>
prepare: device amd=<bool> wave32=<bool> mesh_shaders=<bool> mesh_emulation=<bool>
prepare: progress <done>/<total>
prepare: file containers=<n> new=<n> path=<path>
prepare: scanned files=<n> skipped_unchanged=<n> containers=<n> stored=<n> seconds=<s>
prepare: translated translated=<n> cached=<n> failed=<n> seconds=<s>
prepare: pipelines listed=<n> queued=<n> compiled=<n> from_blob=<n> on_disk=<n> not_made=<n> seconds=<s>
prepare: warning <message>
prepare: error <message>
prepare: done translated=<n> cached=<n> failed=<n> pipelines=<n> seconds=<s>
```

- `progress` counts within the current `phase`, and `total` is fixed for the phase: MiB read in `scan`, containers
  in `translate`, pipelines in `pipelines`. Lines come at most every 0.5 s, and the last (`total/total`) always.
- `translated`: newly translated and written; `cached`: already in the cache; `failed`: does not translate.
- `pipelines` (in `done`): listed pipelines whose blob is on disk at the end (compiled now, made from a blob, or
  passed over for one); 0 in fast mode.
- Exit code 0 after `done`; 1 after an `error` line (no GPU, a cache folder that cannot be written, cache or blob
  writes that failed, no shader found at all, a blob writer that did not finish).

A launcher can draw one bar from the phases, for example `scan` 0-10 %, `translate` 10-50 % (fast: 10-100 %),
`pipelines` 50-100 %, each phase's share filled by its `progress` line.

## Stopping it

Closing it (Ctrl+C, or killing the process) is safe: shader cache entries and pipeline blobs are written to a
temporary file and renamed when whole, and the warm manifest and the scan index are written whole to a temporary
file and renamed. The next preparation goes on from what is on disk (translated shaders are hits, compiled pipelines
are passed over). In full mode the lists and the manifest are also saved every 20 s while pipelines are made.
