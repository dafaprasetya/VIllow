# AGENTS.md — Rules for contributors and AI agents working on VIllow

VIllow (`dafaprasetya/VIllow`) is a community fork of [Larp-Navi](https://github.com/kazin1898/Larp-Navi)
(`rdna1/v16.9`, itself on [LarpCity](https://github.com/larpcity/larp) + larp-nomesh-patch), GPL-3.0-or-later. These
rules apply to every agent (Claude Code, Codex, Cursor, Copilot, custom harnesses) and every contributor. Work meant
for upstream LarpCity follows upstream's own `AGENTS.md` and `CONTRIBUTING.md` there, not this file.

## 1. Goal
Make GTA VI (the player's own Xbox Series copy, through larp) playable on low and mid-range PCs:
- a **stable native frame rate** (no collapse in rain, police chases or the dense city), then FSR 2x frame
  generation for a smooth screen;
- **no picture-quality cuts**: NPCs, traffic, draw distance, textures, shadows and lighting stay as the game has them;
- changes that are proven to help are kept so they help everyone with a similar PC.

Reference PC: Ryzen 5 2600 (Zen+, 6 cores / 12 threads, the main limit: the game is CPU-bound), RX 5700 XT 8 GB
(RDNA 1: no mesh shaders, no ray tracing, no Resizable BAR), 16 GB DDR4-2667, 1366x768 at 60 Hz, Windows 11.

## 2. Hard rules
- **No game files, binaries or official artwork in git**: no `.exe`, `.dll`, `.pdb`, `.zip`, game dumps, proprietary
  SDKs, `launcher/assets/background.png` or `launcher/assets/logo-gta6.png`. Public release packages are built with
  `VILLOW_NO_ARTWORK=1` (`package.bat` sets it).
- **No push, tag or release without the maintainer's explicit permission.** Commits on `main` are fine.
- **The game must be closed while building** (`build.bat` overwrites `target\villow\release\larp.exe`).
- **In-game text names only VIllow** (F9 panel, F10 menu, window title). Credits to LarpCity, Larp-Navi, VODKA, AMER,
  larpcity and SDK vendors belong in `README.md`, `CREDITS.md`, `CHANGELOG-VILLOW.md` and code comments.
- **Ported code keeps its source**: name the project and commit in a comment and in `CHANGELOG-VILLOW.md`; keep it
  GPL-3.0-or-later compatible.
- **Locales** (`locales/*.json`): valid UTF-8 JSON, keys sorted, every English key present in every language
  (`cargo test -p larp-core --lib` checks it). A new key goes into all eleven files.
- **FidelityFX patches** (`patches/*.patch`) are CRLF and applied byte-exact by `crates/larp-gpu/build/patch.rs`
  (no fuzz); make them with `git diff` in a scratch copy of the patched SDK file.
- **`crates/larp-shader/src/**` stays LF** (`.gitattributes`). Touching shader translation means the next session
  recompiles the whole shader cache: say so in the change.

## 3. How a change lands
1. **Evidence first**: a log (`VIllow-data\villow\logs\play.log`), a video or screenshot in `SCREENSHOT\`, or a
   measured hotspot. No blind "optimize CPU" or "fix stutter" changes.
2. **Behind a switch when risky** (`LARP_*`), with a default that was measured. A new variable that does not change
   the compiled pipelines goes into `RUNTIME_ONLY` in `crates/larp-gpu/src/pipeline/manifest.rs`, otherwise changing
   it invalidates the pipeline warm manifest.
3. **Tests**: add a unit test for the rule you changed. Before handing over, run at least
   `cargo test -p larp-gpu --lib`, `-p larp-hle --lib`, `-p larp-core --lib`, `-p larp-game --lib`,
   `-p larp --bins` (with `LARP_FFX_DIR` set to the absolute path of `target\ffx-sdk-v2.4.0`). Known failures that
   predate VIllow: `barriers::tests::compute_list_accepts_sanitized_enhanced_barriers_on_host_gpu` (larp-gpu), two
   in larp-shader (`bary_gs` PSV, `med3` NaN). Report every other failure.
4. **The player tests in game, the agent does not.** Build (`build.bat`, fat LTO), install into the launcher folder
   (`Villow-Launcher\bin`), and hand over with what to try (route, about five minutes, what to look at). Do not
   start game sessions yourself or send input to the game window.
5. **Measure from the log**, never from impressions: native FPS per draw-count group from
   `larp_gpu::host: <fps> fps, ... <n> draws/frame ... (<n> being made) ... <n>% busy` lines (strip ANSI colours,
   only windows with `0 being made`), plus `frame generation shown:`, `hitch of`, `dropped per frame` and
   `larp_gpu::regions`. Compare against an earlier session in the same draw-count groups.
6. **Keep only what is proven**; record what was measured and dropped (with numbers) so it is not tried again.
7. **Write it down**: `CHANGELOG-VILLOW.md`, `docs/environment-variables.md` for every variable, and `README.md`.

## 4. Documentation
- `README.md` is bilingual: **English first, then Bahasa Indonesia**, same content in both. Update it when the build,
  how to play, a feature or the measured results change. Release notes follow the same order.
- Measured numbers are reported as measured, including when a target (25 native fps) is not reached.

## 5. Builds and packages
- `build.bat`: release build into `target\villow`, runtime files from the Larp-Navi package, shader replacements from
  this build.
- **The launcher is private**: `launcher/` (VIllowLauncher.cs, build-launcher.bat, icon, assets) stays out of git
  and out of any public place; only `launcher/villow.env.example` is tracked, and `VIllow.exe` ships in release
  packages only. Never commit, paste or upload the launcher's source. `launcher\build-launcher.bat <folder>` builds it
  locally. `villow.env` never locks a Settings row: a value it sets for a row is taken into the row once.
- `package.bat <version>`: `dist\VIllow-<version>\` and `dist\VIllow-<version>.zip` plus `dist\SHA256SUMS.txt`.
- `play.bat` (daily play from source), `play-uji.bat` (A/B switches), `warmup.bat`.
