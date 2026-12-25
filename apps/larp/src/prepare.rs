//! `larp prepare-shaders`: fills the caches a run reads (translated shaders
//! and, in full mode, the pipelines' blobs) without starting the title or
//! opening a window, for a launcher to run hidden and show the progress of.
//!
//! Adapted from VODKA (skuza-oss/VODKA) `apps/larp/src/translate/prepare.rs`
//! and `apps/larp/src/main.rs` (`Command::PrepareShaders`), GPL-3.0-or-later.
//!
//! # What it writes, and why a run reads it
//!
//! It sets up what `larp run` sets up before the title's first pipeline, in
//! the same order and by the same code: the settings menu's start options
//! (`run::menu_choices`, which may set `LARP_*` variables), the console, the
//! shader cache and pipelines folders (`LARP_CACHE_DIR\shaders`, and
//! `run::pipelines_dir`: `LARP_PIPELINE_CACHE_DIR`, else `pipeline_cache_dir`
//! in settings.ini, else `LARP_CACHE_DIR\pipelines`), the shader replacements
//! (`LARP_SHADER_REPLACE`), and the run's host device
//! (`larp_gpu::prepare::open_host`), which sets every host-dependent
//! translation setting. Then:
//!
//! - `translate` phase: every distinct container is translated through the
//!   run's own shader cache (`larp_gpu::prepare::translate`), the entry a
//!   pipeline's first use reads: the same key (translator build, settings,
//!   host wave mode, rules, container bytes) and encoding. The containers
//!   are those the title's creations in earlier runs stored
//!   (`<pipelines>\created-shaders.bin`), then those found in the given
//!   paths (SGD5 records and raw DXBC, as `larp translate` finds them).
//! - `pipelines` phase (full mode): the run's own `LARP_PRELOAD=1` warm-up
//!   with no title (`larp_gpu::pipeline::prepare_listed`): every pipeline of
//!   `<pipelines>\created-pipelines.bin` (and the quad mask variants earlier
//!   draws asked for) is made by the driver for its blob, with the warm
//!   manifest and the list saved as a run saves them.
//!
//! The environment must be the run's: every `LARP_*` and `VKD3D_*` variable
//! the launcher gives `larp run` (the keys hash the translator's switches,
//! and the warm manifest every variable a pipeline may depend on), and the
//! same `larp.exe` (its hash is part of the manifest's identity).
//!
//! # Output (stdout; one line each, flushed)
//!
//! Lines starting with `prepare: ` are for programs; anything else on
//! stdout (and everything on stderr, the log) is for people. Fields are
//! `key=value` with no spaces in the value, except a trailing `path=` or
//! message, which runs to the end of the line.
//!
//! ```text
//! prepare: start mode=<fast|full> console=<series-s|series-x> jobs=<n>
//! prepare: cache shaders=<dir>
//! prepare: cache pipelines=<dir>
//! prepare: phase <device|scan|translate|pipelines>
//! prepare: device amd=<bool> wave32=<bool> mesh_shaders=<bool> mesh_emulation=<bool>
//! prepare: progress <done>/<total>
//! prepare: file containers=<n> new=<n> path=<path>
//! prepare: scanned files=<n> skipped_unchanged=<n> containers=<n> stored=<n> seconds=<s>
//! prepare: translated translated=<n> cached=<n> failed=<n> seconds=<s>
//! prepare: pipelines listed=<n> queued=<n> compiled=<n> from_blob=<n> on_disk=<n> not_made=<n> seconds=<s>
//! prepare: warning <message>
//! prepare: error <message>
//! prepare: done translated=<n> cached=<n> failed=<n> pipelines=<n> seconds=<s>
//! ```
//!
//! `progress` counts within the current `phase`: MiB read in `scan`,
//! containers in `translate`, pipelines in `pipelines`; `total` is known
//! when the phase starts. `translated`: newly translated and written;
//! `cached`: already in the cache; `failed`: containers that do not
//! translate (a run drops their pipelines too; not an error). `pipelines`:
//! listed pipelines whose blob is on disk at the end. The exit code is 0
//! after `done`, else 1 after an `error` line.
//!
//! Stopping it (Ctrl+C, or the launcher killing the process) leaves no
//! damaged entry: shader cache entries and blobs are written to a temporary
//! name and renamed when whole, the warm manifest and the scan index whole
//! to a temporary file; the next preparation goes on from what is there.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use crate::Console;
use crate::shader::MAX_FILE;

mod discovery;

/// How much `prepare-shaders` prepares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum PrepareMode {
    /// Translate every shader into the shader cache.
    Fast,
    /// Also make every pipeline earlier runs listed, for its blob on disk.
    Full,
}

impl PrepareMode {
    fn name(self) -> &'static str {
        match self {
            PrepareMode::Fast => "fast",
            PrepareMode::Full => "full",
        }
    }
}

fn console_name(console: Console) -> &'static str {
    match console {
        Console::SeriesS => "series-s",
        Console::SeriesX => "series-x",
    }
}

/// Prints one machine-readable line (`prepare: ...`) and flushes it.
fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "prepare: {line}");
    let _ = out.flush();
}

/// A message on one line: a launcher reads line by line.
fn one_line(message: &str) -> String {
    message.split(['\r', '\n']).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" | ")
}

fn progress_line(done: u64, total: u64) -> String {
    format!("progress {}/{}", done.min(total), total)
}

fn seconds(d: Duration) -> String {
    format!("{:.1}", d.as_secs_f64())
}

/// The final counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Summary {
    translated: u64,
    cached: u64,
    failed: u64,
    pipelines: u64,
    seconds: f64,
}

fn done_line(s: &Summary) -> String {
    format!(
        "done translated={} cached={} failed={} pipelines={} seconds={:.1}",
        s.translated, s.cached, s.failed, s.pipelines, s.seconds
    )
}

/// Prints `prepare: error <message>` for a failed preparation; `main` then
/// returns the error (exit code 1).
pub fn report_error(error: &anyhow::Error) {
    say(&format!("error {}", one_line(&format!("{error:#}"))));
}

/// Progress lines at most every [`PROGRESS_EVERY`], and always the last.
struct Progress {
    last: Option<(u64, u64)>,
    at: Instant,
}

const PROGRESS_EVERY: Duration = Duration::from_millis(500);

impl Progress {
    fn new() -> Self {
        Progress { last: None, at: Instant::now() }
    }

    fn update(&mut self, done: u64, total: u64) {
        if self.last == Some((done, total)) || (done < total && self.last.is_some() && self.at.elapsed() < PROGRESS_EVERY) {
            return;
        }
        self.last = Some((done, total));
        self.at = Instant::now();
        say(&progress_line(done, total));
    }
}

pub fn run(paths: Vec<PathBuf>, console: Console, mode: PrepareMode, jobs: Option<usize>, rescan: bool) -> Result<()> {
    let began = Instant::now();
    let paths = crate::default_paths(paths)?;
    let cfg = larp_core::Config::load()?;
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let threads = jobs.unwrap_or(logical).max(1);
    say(&format!("start mode={} console={} jobs={threads}", mode.name(), console_name(console)));

    // As `larp run`, before anything reads the environment on another thread:
    // the settings menu's start options set the variables the environment
    // leaves unset (the warm manifest's identity hashes them).
    let title_dir = title_dir(&paths, &cfg);
    let title_exe = match &title_dir {
        Some(dir) => dir.join("game_scarlett_master.exe"),
        None => {
            say("warning no MicrosoftGame.config found in the paths given or LARP_GAME_DIR: the settings menu's choices are not read");
            PathBuf::from("game_scarlett_master.exe")
        }
    };
    let _ = crate::run::menu_choices(&title_exe, None, None);
    larp_hle::console::set(match console {
        Console::SeriesX => larp_hle::console::Console::SeriesX,
        Console::SeriesS => larp_hle::console::Console::SeriesS,
    });
    let manifest = title_dir
        .as_ref()
        .and_then(|dir| std::fs::read_to_string(dir.join("MicrosoftGame.config")).ok())
        .unwrap_or_default();
    let title = larp_hle::runtime::Title::from_manifest(&manifest);
    let settings = cfg.data_dir.join(format!("{:08X}", title.id)).join("settings.ini");

    let shaders = cfg.cache_subdir("shaders")?;
    let pipelines = crate::run::pipelines_dir(&cfg, &settings)?;
    writable(&shaders)?;
    writable(&pipelines)?;
    say(&format!("cache shaders={}", shaders.display()));
    say(&format!("cache pipelines={}", pipelines.display()));
    larp_hle::modules::d3d12x::use_shader_cache(shaders.clone(), pipelines.clone());
    larp_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;

    say("phase device");
    let host = larp_gpu::prepare::open_host().map_err(anyhow::Error::msg)?;
    say(&format!(
        "device amd={} wave32={} mesh_shaders={} mesh_emulation={}",
        host.amd, host.wave32, host.mesh_shaders, host.mesh_emulation
    ));

    say("phase scan");
    let found = scan(&paths, &cfg, rescan)?;
    if found.containers.is_empty() {
        bail!(
            "no shader containers found in {} (give the game folder) and no {} from an earlier run",
            paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "),
            pipelines.join("created-shaders.bin").display()
        );
    }

    say("phase translate");
    let translated = translate_all(&found.containers, threads)?;
    drop(found);
    let mut summary = Summary {
        translated: translated.translated,
        cached: translated.cached,
        failed: translated.failed,
        ..Summary::default()
    };

    if mode == PrepareMode::Full {
        say("phase pipelines");
        if !pipelines.join("created-pipelines.bin").is_file() {
            say(
                "warning no list of pipelines from an earlier run yet (created-pipelines.bin): the pipelines are made at the first start",
            );
        }
        let started = Instant::now();
        let (hits_before, misses_before) = larp_gpu::prepare::cache_counts();
        let mut progress = Progress::new();
        let workers = jobs.map(|j| j.clamp(1, 32));
        let made = larp_gpu::pipeline::prepare_listed(workers, &mut |done, total| progress.update(done, total))
            .map_err(anyhow::Error::msg)?;
        let (hits, misses) = larp_gpu::prepare::cache_counts();
        println!(
            "pipelines    translations the pipelines read: {} from the cache, {} made (quad mask variants and replacements \
             are translated here)",
            hits - hits_before,
            misses - misses_before
        );
        say(&format!(
            "pipelines listed={} queued={} compiled={} from_blob={} on_disk={} not_made={} seconds={}",
            made.listed,
            made.queued + made.variants,
            made.compiled,
            made.loaded,
            made.on_disk,
            made.not_made,
            seconds(started.elapsed())
        ));
        if made.without_shader > 0 {
            say(&format!(
                "warning {} listed pipelines name a shader that was not stored, they are made at their first use",
                made.without_shader
            ));
        }
        if made.blob_write_failures > 0 {
            bail!(
                "{} pipeline blobs could not be written to {}: check free space and write access",
                made.blob_write_failures,
                pipelines.display()
            );
        }
        if made.blobs_not_written > 0 {
            bail!(
                "{} pipeline blobs were still queued for the disk when the wait ended (LARP_PRELOAD_FLUSH_S): run it again",
                made.blobs_not_written
            );
        }
        summary.pipelines = made.compiled + made.loaded + made.on_disk;
    }
    summary.seconds = began.elapsed().as_secs_f64();
    say(&done_line(&summary));
    Ok(())
}

/// The title's folder: the first path that is one (it has
/// `MicrosoftGame.config`), or holds the file given, else `LARP_GAME_DIR`.
fn title_dir(paths: &[PathBuf], cfg: &larp_core::Config) -> Option<PathBuf> {
    let is_title = |dir: &Path| dir.join("MicrosoftGame.config").is_file();
    paths
        .iter()
        .filter_map(|p| if p.is_dir() { Some(p.as_path()) } else { p.parent() })
        .chain(cfg.game_dir.as_deref())
        .find(|dir| is_title(dir))
        .map(Path::to_path_buf)
}

/// Fails unless a file can be made in `dir`: a preparation that cannot
/// write its cache prepares nothing a run finds.
fn writable(dir: &Path) -> Result<()> {
    let probe = dir.join(format!(".prepare-probe-{}", std::process::id()));
    std::fs::write(&probe, b"probe").with_context(|| format!("the cache folder {} cannot be written", dir.display()))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// Every distinct container to translate.
struct Found {
    containers: Vec<Box<[u8]>>,
}

/// The scan index: files that held no container when last scanned, by
/// size and time, are passed over (`--rescan` reads them all).
const SCAN_INDEX: &str = "prepare-scan-v1.txt";

fn modified_ns(meta: &std::fs::Metadata) -> u128 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos())
}

/// `size \t modified-ns \t path` per line.
fn parse_index(text: &str) -> HashMap<String, (u64, u128)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let size = parts.next()?.parse().ok()?;
            let modified = parts.next()?.parse().ok()?;
            Some((parts.next()?.to_owned(), (size, modified)))
        })
        .collect()
}

fn format_index(entries: &BTreeMap<String, (u64, u128)>) -> String {
    entries.iter().map(|(path, (size, modified))| format!("{size}\t{modified}\t{path}\n")).collect()
}

/// Writes `text` to `path` whole: to a temporary name, renamed over it.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let written = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// The files under `paths` (a file, or a folder walked; the cache and data
/// folders left out), with their metadata.
fn input_files(paths: &[PathBuf], cfg: &larp_core::Config) -> Vec<(PathBuf, std::fs::Metadata)> {
    let skip: Vec<PathBuf> = [&cfg.cache_dir, &cfg.data_dir].iter().filter_map(|d| d.canonicalize().ok()).collect();
    let mut files = Vec::new();
    for root in paths {
        let walk = walkdir::WalkDir::new(root).into_iter().filter_entry(|entry| {
            entry.depth() == 0
                || !entry.file_type().is_dir()
                || entry.path().canonicalize().map_or(true, |p| !skip.contains(&p))
        });
        for entry in walk.filter_map(Result::ok) {
            if entry.file_type().is_file()
                && let Ok(meta) = entry.metadata()
            {
                files.push((entry.into_path(), meta));
            }
        }
    }
    files
}

fn scan(paths: &[PathBuf], cfg: &larp_core::Config, rescan: bool) -> Result<Found> {
    let began = Instant::now();
    let mut seen = HashSet::new();
    let mut containers: Vec<Box<[u8]>> = Vec::new();
    // First the containers the title's creations named in earlier runs: the
    // very bytes a run translates.
    let stored = larp_gpu::pipeline::visit_stored_containers(&mut |hash, bytes| {
        if seen.insert(*hash.as_bytes()) {
            containers.push(bytes.into());
        }
    })
    .context("reading the stored shaders of earlier runs (created-shaders.bin)")?;
    let index_path = cfg.cache_dir.join(SCAN_INDEX);
    let previous = if rescan {
        HashMap::new()
    } else {
        std::fs::read_to_string(&index_path).map(|t| parse_index(&t)).unwrap_or_default()
    };
    let files = input_files(paths, cfg);
    let (big, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|(_, meta)| meta.len() > MAX_FILE);
    for (path, _) in &big {
        println!("scan         {}: over 2 GiB, not scanned", path.display());
    }
    let mib = |bytes: u64| bytes.div_ceil(1 << 20);
    let total: u64 = files.iter().map(|(_, meta)| meta.len()).sum();
    let mut read = 0u64;
    let mut skipped = 0usize;
    let mut empty = BTreeMap::new();
    let mut progress = Progress::new();
    progress.update(0, mib(total));
    for (path, meta) in &files {
        let key = path.display().to_string();
        let stamp = (meta.len(), modified_ns(meta));
        if previous.get(&key) == Some(&stamp) {
            skipped += 1;
            empty.insert(key, stamp);
        } else {
            let (mut count, mut new) = (0usize, 0usize);
            let visited = discovery::visit(path, |bytes| {
                count += 1;
                if seen.insert(*blake3::hash(&bytes).as_bytes()) {
                    new += 1;
                    containers.push(bytes.into_owned().into_boxed_slice());
                }
                true
            });
            match visited {
                Ok(()) if count == 0 => {
                    empty.insert(key, stamp);
                }
                Ok(()) => say(&format!("file containers={count} new={new} path={}", path.display())),
                Err(e) if e.kind() == std::io::ErrorKind::OutOfMemory => {
                    return Err(anyhow::Error::new(e).context(format!("out of memory scanning {}", path.display())));
                }
                Err(e) => println!("scan         {}: not read ({e})", path.display()),
            }
        }
        read += meta.len();
        progress.update(mib(read), mib(total));
    }
    progress.update(mib(total), mib(total));
    if let Err(e) = write_whole(&index_path, &format_index(&empty)) {
        println!("scan         the scan index {} is not written ({e})", index_path.display());
    }
    say(&format!(
        "scanned files={} skipped_unchanged={skipped} containers={} stored={stored} seconds={}",
        files.len(),
        containers.len(),
        seconds(began.elapsed())
    ));
    Ok(Found { containers })
}

/// What the translate phase did.
#[derive(Debug, Default, PartialEq, Eq)]
struct Translated {
    translated: u64,
    cached: u64,
    failed: u64,
}

/// A translation's error as a reason that groups: digits as `#`, its first
/// line, at most 160 characters (from VODKA's `Skipped`, adapted from
/// readmet3xt-lab/Beer-by-Foxhound 3a862ed, GPL-3.0-or-later).
fn reason(error: &str) -> String {
    let error = error.strip_prefix("converter shader.dxil v2: ").unwrap_or(error);
    error
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(160)
        .map(|c| if c.is_ascii_digit() { '#' } else { c })
        .collect()
}

/// Whether a translation's error is the cache's (a write that failed), not
/// the translator's: the shader cache wraps the translator's errors as
/// `converter <name> v<version>: ...` (`larp_pipeline::Cache::get_or_convert`).
fn cache_error(error: &str) -> bool {
    !error.starts_with("converter ")
}

fn translate_all(containers: &[Box<[u8]>], threads: usize) -> Result<Translated> {
    let began = Instant::now();
    let (hits_before, misses_before) = larp_gpu::prepare::cache_counts();
    let total = containers.len() as u64;
    let next = AtomicUsize::new(0);
    let done = AtomicU64::new(0);
    let failed = AtomicU64::new(0);
    let reasons: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());
    let cache_errors: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let threads = threads.min(containers.len()).max(1);
    std::thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for n in 0..threads {
            let worker = std::thread::Builder::new()
                .name(format!("larp-prepare-{n}"))
                // The translator recurses on large programs.
                .stack_size(16 << 20)
                .spawn_scoped(scope, || {
                    while let Some(container) = containers.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            larp_gpu::prepare::translate(container)
                        }))
                        .unwrap_or_else(|_| Err("converter shader.dxil v2: the translator panicked".to_owned()));
                        if let Err(e) = result {
                            if cache_error(&e) {
                                cache_errors.lock().unwrap_or_else(|p| p.into_inner()).push(e);
                            } else {
                                failed.fetch_add(1, Ordering::Relaxed);
                                *reasons.lock().unwrap_or_else(|p| p.into_inner()).entry(reason(&e)).or_default() += 1;
                            }
                        }
                        done.fetch_add(1, Ordering::Relaxed);
                    }
                })
                .context("starting a translation thread")?;
            workers.push(worker);
        }
        let mut progress = Progress::new();
        while workers.iter().any(|w| !w.is_finished()) {
            progress.update(done.load(Ordering::Relaxed), total);
            std::thread::sleep(Duration::from_millis(100));
        }
        progress.update(done.load(Ordering::Relaxed), total);
        Ok(())
    })?;
    let (hits, misses) = larp_gpu::prepare::cache_counts();
    let out = Translated { translated: misses - misses_before, cached: hits - hits_before, failed: failed.into_inner() };
    let mut reasons: Vec<_> = reasons.into_inner().unwrap_or_else(|p| p.into_inner()).into_iter().collect();
    reasons.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for (why, n) in reasons.iter().take(12) {
        println!("not translated {n:>6} x {why}");
    }
    say(&format!(
        "translated translated={} cached={} failed={} seconds={}",
        out.translated,
        out.cached,
        out.failed,
        seconds(began.elapsed())
    ));
    let cache_errors = cache_errors.into_inner().unwrap_or_else(|p| p.into_inner());
    if let Some(first) = cache_errors.first() {
        bail!("{} shader cache entries could not be written ({first}): check free space and write access", cache_errors.len());
    }
    if out.translated + out.cached == 0 && total > out.failed {
        bail!("the shader cache is not in use (see the log): nothing was written");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_done_lines_have_a_fixed_form() {
        assert_eq!(progress_line(3, 10), "progress 3/10");
        assert_eq!(progress_line(12, 10), "progress 10/10");
        assert_eq!(progress_line(0, 0), "progress 0/0");
        let s = Summary { translated: 5, cached: 7, failed: 1, pipelines: 42, seconds: 12.345 };
        assert_eq!(done_line(&s), "done translated=5 cached=7 failed=1 pipelines=42 seconds=12.3");
        assert_eq!(seconds(Duration::from_millis(1250)), "1.2");
    }

    #[test]
    fn an_error_is_said_on_one_line() {
        assert_eq!(one_line("first\r\nsecond\n\n third "), "first | second | third");
        let error = anyhow::anyhow!("inner\ndetail").context("outer");
        assert_eq!(one_line(&format!("{error:#}")), "outer: inner | detail");
    }

    #[test]
    fn progress_is_throttled_but_says_the_end() {
        let mut p = Progress::new();
        p.update(0, 10);
        assert_eq!(p.last, Some((0, 10)));
        p.update(1, 10);
        assert_eq!(p.last, Some((0, 10)), "within the interval");
        p.update(10, 10);
        assert_eq!(p.last, Some((10, 10)), "the last is always said");
        p.at -= PROGRESS_EVERY;
        p.update(10, 12);
        assert_eq!(p.last, Some((10, 12)));
    }

    #[test]
    fn reasons_group_by_shape_and_cache_errors_are_told_apart() {
        assert_eq!(reason("converter shader.dxil v2: emit: opcode 12 at 0x40\nmore"), "emit: opcode ## at #x##");
        assert!(!cache_error("converter shader.dxil v2: emit: x"));
        assert!(cache_error("Access is denied. (os error 5)"));
        assert!(cache_error("There is not enough space on the disk. (os error 112)"));
    }

    #[test]
    fn the_scan_index_reads_back_what_it_wrote() {
        let mut entries = BTreeMap::new();
        entries.insert(r"E:\game\a b.rpf".to_owned(), (12u64, 345u128));
        entries.insert(r"E:\game\c.rpf".to_owned(), (0, 0));
        let text = format_index(&entries);
        let back = parse_index(&text);
        assert_eq!(back.len(), 2);
        assert_eq!(back[r"E:\game\a b.rpf"], (12, 345));
        assert!(parse_index("junk\n1\t2\n\tx\ty\n").is_empty());
    }

    #[test]
    fn the_title_folder_is_the_one_with_a_manifest() {
        let nonce = UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("villow-prepare-title-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("MicrosoftGame.config"), "<Game/>").unwrap();
        std::fs::write(dir.join("shaders.rpf"), b"x").unwrap();
        let cfg = larp_core::Config { game_dir: None, cache_dir: dir.join("c"), data_dir: dir.join("d") };
        assert_eq!(title_dir(std::slice::from_ref(&dir), &cfg).as_deref(), Some(dir.as_path()));
        assert_eq!(title_dir(&[dir.join("shaders.rpf")], &cfg).as_deref(), Some(dir.as_path()));
        assert_eq!(title_dir(&[dir.join("sub")], &cfg), None);
        let cfg = larp_core::Config { game_dir: Some(dir.clone()), ..cfg };
        assert_eq!(title_dir(&[dir.join("sub")], &cfg).as_deref(), Some(dir.as_path()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
