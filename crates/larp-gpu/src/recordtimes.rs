//! `LARP_RECORD_TIMES=1`: the CPU time the title's threads spend inside
//! the layer's list commands, summed by kind of command and, for the binds
//! draws and dispatches make, by part (head, tables, title memory, user
//! data, root views and the heap's buffer view pass), and logged once a
//! second as milliseconds a frame (`report`), all threads together.
//!
//! Off by default: then every timed site costs one check of a static flag
//! and reads no clock. On, a command reads the clock twice, and each timed
//! part twice more.
//!
//! Ported from LumeGX-RDNA1 (https://github.com/gabztoo/LumeGX-RDNA1,
//! d9b9e5e, crates/larp-gpu/src/list.rs `record_times`/`SITES`,
//! crates/larp-gpu/src/draw.rs `took_at`/`time_now`, and the report in
//! crates/larp-gpu/src/host.rs), GPL-3.0-or-later. Adapted to this layer's
//! commands and binds (its `mesh_emu` batches and heap pass); without
//! their census (`LARP_CENSUS`) and table shelf.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// Whether `LARP_RECORD_TIMES` is `1` (read once).
#[inline]
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_RECORD_TIMES").is_some_and(|v| v.to_str().is_some_and(|v| v.trim() == "1")))
}

/// Now, if the times are summed.
#[inline]
pub(crate) fn now() -> Option<Instant> {
    on().then(Instant::now)
}

/// The kinds [`took`] sums apart. The first [`PARTS`] are the title's
/// commands, each counted once; the rest are parts of them (or of each
/// other), not added to the total.
pub(crate) const SITES: [&str; SITE_COUNT] = [
    "root arguments, pipeline, heaps, buffers and other setters",
    "draws",
    "indexed draws",
    "dispatches",
    "mesh dispatches",
    "indirect executions",
    "targets, viewports and other states set at once",
    "other commands (list resets, the upscalers' own)",
    "of all those, emulated mesh batches recorded (mesh_emu::flush_batch, also at a list's end)",
    "of all those, binds (State::bind)",
    "of the binds, what comes before the stages (heaps, root signature, pipeline)",
    "of the binds, tables and their lists",
    "of the binds, title memory by address",
    "of the binds, user data",
    "of the binds, root views",
    "of the root views, the heap's buffer views picked by index (State::heap_buffers)",
    "of the root views, the view heap's shifts (State::view_shifts)",
    "of the root views, structure views (crate::rt::structure)",
    "of the heap's buffer views picked by index, the pass once a frame (its lock's wait included)",
    "of the pass, host copies brought up to date",
    "of the heap's buffer views picked by index, waits for a pass another thread ran",
];
pub(crate) const SITE_COUNT: usize = 21;
/// The first of [`SITES`] that is a part of others (not summed).
pub(crate) const PARTS: usize = 8;
pub(crate) const SETTER: usize = 0;
pub(crate) const DRAW: usize = 1;
pub(crate) const INDEXED: usize = 2;
pub(crate) const DISPATCH: usize = 3;
pub(crate) const MESH: usize = 4;
pub(crate) const INDIRECT: usize = 5;
pub(crate) const STATE: usize = 6;
pub(crate) const OTHER: usize = 7;
pub(crate) const MESH_FLUSH: usize = 8;
pub(crate) const BIND: usize = 9;
pub(crate) const BIND_HEAD: usize = 10;
pub(crate) const BIND_TABLES: usize = 11;
pub(crate) const BIND_MEMORY: usize = 12;
pub(crate) const BIND_USER: usize = 13;
pub(crate) const BIND_ROOTS: usize = 14;
pub(crate) const ROOT_HEAP_BUFFERS: usize = 15;
pub(crate) const ROOT_SHIFTS: usize = 16;
pub(crate) const ROOT_STRUCTURES: usize = 17;
pub(crate) const HEAP_PASS: usize = 18;
pub(crate) const HEAP_PASS_REFRESH: usize = 19;
pub(crate) const HEAP_PASS_LOST: usize = 20;

/// By kind: nanoseconds and how many, since the last report.
static SUMS: [[AtomicU64; 2]; SITE_COUNT] = [const { [const { AtomicU64::new(0) }; 2] }; SITE_COUNT];

/// Adds the time since `started` to kind `site`.
#[inline]
pub(crate) fn add(site: usize, started: Instant) {
    let nanos = started.elapsed().as_nanos() as u64;
    SUMS[site][0].fetch_add(nanos, Relaxed);
    SUMS[site][1].fetch_add(1, Relaxed);
}

/// [`add`], if `started` was taken ([`now`]).
#[inline]
pub(crate) fn took(site: usize, started: Option<Instant>) {
    if let Some(started) = started {
        add(site, started);
    }
}

/// Runs `f`, timed under `site` when the times are summed.
#[inline]
pub(crate) fn timed<R>(site: usize, f: impl FnOnce() -> R) -> R {
    match now() {
        None => f(),
        Some(started) => {
            let r = f();
            add(site, started);
            r
        }
    }
}

/// The report line of `sums` (by kind, nanoseconds and counts) over
/// `frames` frames in `seconds`; None if nothing was timed.
fn line(sums: &[(u64, u64); SITE_COUNT], frames: f64, seconds: f64) -> Option<String> {
    if sums.iter().all(|s| s.1 == 0) {
        return None;
    }
    let frames = frames.max(1.0);
    let (all, commands) = sums[..PARTS].iter().fold((0u64, 0u64), |(t, n), s| (t + s.0, n + s.1));
    let parts: Vec<String> = sums
        .iter()
        .enumerate()
        .filter(|(_, s)| s.1 > 0)
        .map(|(k, (ns, n))| {
            format!(
                "{} {:.2} ms ({:.0} a frame, {:.1} us each)",
                SITES[k],
                *ns as f64 / 1e6 / frames,
                *n as f64 / frames,
                *ns as f64 / 1e3 / *n as f64
            )
        })
        .collect();
    Some(format!(
        "the title's threads in the layer's commands (LARP_RECORD_TIMES): {:.1} ms a frame over {:.0} commands a frame ({:.0} ms in {seconds:.1} s, {frames:.0} frames), all threads together: {}",
        all as f64 / 1e6 / frames,
        commands as f64 / frames,
        all as f64 / 1e6,
        parts.join("; ")
    ))
}

/// Logs the sums since the last report, over `frames` frames in
/// `seconds`, and zeroes them (nothing when off).
pub(crate) fn report(frames: f64, seconds: f64) {
    if !on() {
        return;
    }
    let sums: [(u64, u64); SITE_COUNT] = std::array::from_fn(|k| (SUMS[k][0].swap(0, Relaxed), SUMS[k][1].swap(0, Relaxed)));
    if let Some(line) = line(&sums, frames, seconds) {
        tracing::info!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_named_once_each() {
        let mut names = SITES.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SITE_COUNT);
        assert_eq!(SITES[MESH_FLUSH], SITES[PARTS]);
        assert!(SITES[HEAP_PASS_LOST].starts_with("of the heap's"));
    }

    #[test]
    fn nothing_timed_is_no_line() {
        assert_eq!(line(&[(0, 0); SITE_COUNT], 60.0, 1.0), None);
    }

    /// Commands are summed; parts are listed but not added to the total.
    #[test]
    fn the_line_sums_commands_and_lists_parts() {
        let mut sums = [(0u64, 0u64); SITE_COUNT];
        sums[DRAW] = (20_000_000, 4_000);
        sums[SETTER] = (10_000_000, 20_000);
        sums[BIND] = (16_000_000, 4_000);
        let text = line(&sums, 10.0, 1.0).unwrap();
        assert!(text.contains(": 3.0 ms a frame over 2400 commands a frame (30 ms in 1.0 s, 10 frames)"), "{text}");
        assert!(text.contains("draws 2.00 ms (400 a frame, 5.0 us each)"), "{text}");
        assert!(text.contains("of all those, binds (State::bind) 1.60 ms (400 a frame, 4.0 us each)"), "{text}");
        assert!(!text.contains("indexed draws"), "{text}");
    }

    #[test]
    fn timed_returns_what_it_ran() {
        assert_eq!(timed(OTHER, || 7), 7);
    }
}
