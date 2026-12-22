//! The phase timeline of each presented frame (\`LARP_PHASE_LOG\`): when the
//! title's threads ran their parts of it. It writes a row per frame to the
//! CSV file the variable names, and the hitch flight recorder
//! (\`LARP_FLIGHT_RECORDER\`, [\`crate::flight\`]) keeps the same records. Both
//! are off by default; off, each hook below is one relaxed load of [\`on\`].
//!
//! A frame here is the stretch from one present's end to the next, as the
//! presenting thread sees it. The title runs its threads a frame or two
//! apart (the update thread ticks a frame while the render thread records
//! the one before and the submit thread sends the one before that), so a
//! record says what each thread did during that stretch, not the work of
//! one numbered frame:
//!
//! * update: the in-game ticks that ended in it, without the Reflex sleep
//!   before each (said apart), and a tick still running at its end;
//! * flip: the update thread's frame heap flip, which hands a frame on;
//! * render: the render thread's frame begin (its frame token posted) and
//!   its runs of the render phases, and a run still going at the end;
//! * recording threads: the render phases they ran, busy time per thread
//!   and the longest phase;
//! * submit: the submit thread's wait for its origin event and when that
//!   came, then the host submissions: preparing them and waiting for the
//!   card (the frame line's "preparing" and "on the GPU");
//! * present: the layer's present, and the swap chain's \`Present\` in it;
//! * the process: CPU time, page faults, bytes read and draws in it.
//!
//! The \`*_at_ms\` columns are from the previous present's end; \`-\` is
//! none in the frame.
//!
//! Ported from larp-more-better
//! (https://github.com/larp-more-better/larp-more-better, 5c6340c,
//! crates/larp-core/src/phase.rs), GPL-3.0-or-later. Adapted: the record is
//! kept in atomics with no lock on the title's threads, shared with the
//! flight recorder, has the process's counters, and is written by a thread
//! of its own; the Gantt capture and the lighting parity check are not
//! ported.

use std::cell::Cell;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock, mpsc};
use std::time::{Duration, Instant};

use crate::flight;

/// Recording threads whose busy time is kept apart; later ones share the
/// last slot.
pub const WORKERS: usize = 16;
/// Messages the writing thread may have waiting.
const QUEUE: usize = 256;
/// Rows written between two flushes of the phase log.
const FLUSH_EVERY: u32 = 60;

/// Either the phase log or the flight recorder is on.
static ON: AtomicBool = AtomicBool::new(false);
static EPOCH: OnceLock<Instant> = OnceLock::new();

/// Whether the timeline is kept: the hooks' one check.
#[inline]
pub fn on() -> bool {
    ON.load(Relaxed)
}

/// Microseconds since [\`init\`], plus one: 0 stands for none.
fn now_us() -> u64 {
    EPOCH.get().map_or(0, |t| t.elapsed().as_micros() as u64 + 1)
}

/// The process's counters at a present's end (totals), or their change
/// over a frame (in a [\`FrameRecord\`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Process {
    pub draws: u64,
    /// User and kernel CPU time of every thread, microseconds.
    pub cpu_us: u64,
    pub page_faults: u64,
    pub read_bytes: u64,
}

impl Process {
    /// The change from \`before\` to these totals.
    pub fn since(&self, before: &Process) -> Process {
        Process {
            draws: self.draws.saturating_sub(before.draws),
            cpu_us: self.cpu_us.saturating_sub(before.cpu_us),
            page_faults: self.page_faults.saturating_sub(before.page_faults),
            read_bytes: self.read_bytes.saturating_sub(before.read_bytes),
        }
    }
}

/// One frame of the timeline. Times are microseconds; \`*_at\` fields are
/// moments ([\`now_us\`], 0: none), the others durations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameRecord {
    /// Presents since the start.
    pub frame: u64,
    pub end_us: u64,
    /// Since the previous present's end (0 for the first frame).
    pub gap_us: u64,
    pub ticks: u32,
    pub tick_us: u64,
    pub tick_open_us: u64,
    pub reflex_sleep_us: u64,
    pub flip_at: u64,
    pub posted_at: u64,
    pub render_at: u64,
    pub render_us: u64,
    pub render_open_us: u64,
    pub sub_first_at: u64,
    pub sub_tasks: u32,
    pub sub_busy_us: [u32; WORKERS],
    pub sub_longest_us: u64,
    pub sub_longest_phase: u16,
    pub origin_wait_us: u64,
    pub origin_at: u64,
    pub submits: u32,
    pub preparing_us: u64,
    pub card_wait_us: u64,
    pub submit_max_us: u64,
    pub present_at: u64,
    pub present_us: u64,
    pub present_call_us: u64,
    pub process: Process,
}

impl FrameRecord {
    pub const CSV_HEADER: &'static str = "frame,gap_ms,update_ms,ticks,update_open_ms,reflex_sleep_ms,flip_at_ms,posted_at_ms,\
render_at_ms,render_ms,render_open_ms,sub_first_at_ms,sub_tasks,sub_threads,sub_busy_ms,sub_busiest_ms,sub_longest_ms,\
sub_longest_phase,sub_busy_by_thread_ms,origin_wait_ms,origin_at_ms,submits,preparing_ms,card_wait_ms,submit_longest_ms,\
present_at_ms,present_ms,present_call_ms,draws,cpu_ms,page_faults,read_mb";

    /// The frame as a row of [\`Self::CSV_HEADER\`].
    pub fn csv_row(&self) -> String {
        let start = self.end_us.saturating_sub(self.gap_us);
        let at = |t: u64| {
            if t == 0 { "-".to_owned() } else { format!("{:.2}", (t as i64 - start as i64) as f64 / 1000.0) }
        };
        let ms = |us: u64| us as f64 / 1000.0;
        let used = self.sub_busy_us.iter().rposition(|&us| us != 0).map_or(0, |i| i + 1);
        let by_thread = if used == 0 {
            "-".to_owned()
        } else {
            self.sub_busy_us[..used].iter().map(|&us| format!("{:.1}", f64::from(us) / 1000.0)).collect::<Vec<_>>().join("/")
        };
        let busy: u64 = self.sub_busy_us.iter().map(|&us| u64::from(us)).sum();
        let busiest = self.sub_busy_us.iter().copied().max().unwrap_or(0);
        let threads = self.sub_busy_us.iter().filter(|&&us| us != 0).count();
        format!(
            "{},{:.2},{:.2},{},{:.2},{:.2},{},{},{},{:.2},{:.2},{},{},{},{:.2},{:.2},{:.2},{},{},{:.2},{},{},{:.2},{:.2},{:.2},{},{:.2},{:.2},{},{:.1},{},{:.2}",
            self.frame,
            ms(self.gap_us),
            ms(self.tick_us),
            self.ticks,
            ms(self.tick_open_us),
            ms(self.reflex_sleep_us),
            at(self.flip_at),
            at(self.posted_at),
            at(self.render_at),
            ms(self.render_us),
            ms(self.render_open_us),
            at(self.sub_first_at),
            self.sub_tasks,
            threads,
            ms(busy),
            ms(u64::from(busiest)),
            ms(self.sub_longest_us),
            self.sub_longest_phase,
            by_thread,
            ms(self.origin_wait_us),
            at(self.origin_at),
            self.submits,
            ms(self.preparing_us),
            ms(self.card_wait_us),
            ms(self.submit_max_us),
            at(self.present_at),
            ms(self.present_us),
            ms(self.present_call_us),
            self.process.draws,
            ms(self.process.cpu_us),
            self.process.page_faults,
            self.process.read_bytes as f64 / 1e6,
        )
    }
}

/// The frame being timed: what the hooks add to, taken at its present's
/// end.
struct Active {
    ticks: AtomicU32,
    tick_us: AtomicU64,
    reflex_sleep_us: AtomicU64,
    flip_at: AtomicU64,
    posted_at: AtomicU64,
    render_at: AtomicU64,
    render_us: AtomicU64,
    sub_first_at: AtomicU64,
    sub_tasks: AtomicU32,
    sub_busy_us: [AtomicU64; WORKERS],
    /// The longest render phase: its microseconds above the low 16 bits,
    /// its number in them.
    sub_longest: AtomicU64,
    origin_wait_us: AtomicU64,
    origin_at: AtomicU64,
    submits: AtomicU32,
    preparing_us: AtomicU64,
    card_wait_us: AtomicU64,
    submit_max_us: AtomicU64,
    present_at: AtomicU64,
    present_call_at: AtomicU64,
    /// Since when a tick, and a run of the render phases, runs (0: none).
    /// Not taken with the frame.
    tick_since: AtomicU64,
    render_since: AtomicU64,
}

impl Active {
    const fn new() -> Self {
        Self {
            ticks: AtomicU32::new(0),
            tick_us: AtomicU64::new(0),
            reflex_sleep_us: AtomicU64::new(0),
            flip_at: AtomicU64::new(0),
            posted_at: AtomicU64::new(0),
            render_at: AtomicU64::new(0),
            render_us: AtomicU64::new(0),
            sub_first_at: AtomicU64::new(0),
            sub_tasks: AtomicU32::new(0),
            sub_busy_us: [const { AtomicU64::new(0) }; WORKERS],
            sub_longest: AtomicU64::new(0),
            origin_wait_us: AtomicU64::new(0),
            origin_at: AtomicU64::new(0),
            submits: AtomicU32::new(0),
            preparing_us: AtomicU64::new(0),
            card_wait_us: AtomicU64::new(0),
            submit_max_us: AtomicU64::new(0),
            present_at: AtomicU64::new(0),
            present_call_at: AtomicU64::new(0),
            tick_since: AtomicU64::new(0),
            render_since: AtomicU64::new(0),
        }
    }

    fn tick_begin(&self, now: u64) {
        self.tick_since.store(now, Relaxed);
    }

    fn tick_end(&self, now: u64) {
        let since = self.tick_since.swap(0, Relaxed);
        if since != 0 {
            self.ticks.fetch_add(1, Relaxed);
            self.tick_us.fetch_add(now.saturating_sub(since), Relaxed);
        }
    }

    fn render_begin(&self, now: u64) {
        first(&self.render_at, now);
        self.render_since.store(now, Relaxed);
    }

    fn render_end(&self, now: u64) {
        let since = self.render_since.swap(0, Relaxed);
        if since != 0 {
            self.render_us.fetch_add(now.saturating_sub(since), Relaxed);
        }
    }

    fn task(&self, start: u64, end: u64, phase: u32, slot: usize) {
        let us = end.saturating_sub(start);
        first(&self.sub_first_at, start);
        self.sub_tasks.fetch_add(1, Relaxed);
        self.sub_busy_us[slot.min(WORKERS - 1)].fetch_add(us, Relaxed);
        self.sub_longest.fetch_max(us << 16 | u64::from(phase & 0xFFFF), Relaxed);
    }

    fn submission(&self, preparing_us: u64, card_wait_us: u64) {
        self.submits.fetch_add(1, Relaxed);
        self.preparing_us.fetch_add(preparing_us, Relaxed);
        self.card_wait_us.fetch_add(card_wait_us, Relaxed);
        self.submit_max_us.fetch_max(preparing_us + card_wait_us, Relaxed);
    }

    /// The frame ending at \`end\`, the counts set back to none. A moment
    /// after \`end\` (another thread is already in the next frame) stays for
    /// the next.
    fn take(&self, end: u64) -> FrameRecord {
        let take = |a: &AtomicU64| a.swap(0, Relaxed);
        let take_before = |a: &AtomicU64| {
            let at = a.swap(0, Relaxed);
            if at > end {
                let _ = a.compare_exchange(0, at, Relaxed, Relaxed);
                0
            } else {
                at
            }
        };
        let open = |a: &AtomicU64| {
            let since = a.load(Relaxed);
            if since != 0 && since <= end { end - since } else { 0 }
        };
        let longest = take(&self.sub_longest);
        let present_at = take_before(&self.present_at);
        let present_call_at = take_before(&self.present_call_at);
        FrameRecord {
            end_us: end,
            ticks: self.ticks.swap(0, Relaxed),
            tick_us: take(&self.tick_us),
            tick_open_us: open(&self.tick_since),
            reflex_sleep_us: take(&self.reflex_sleep_us),
            flip_at: take_before(&self.flip_at),
            posted_at: take_before(&self.posted_at),
            render_at: take_before(&self.render_at),
            render_us: take(&self.render_us),
            render_open_us: open(&self.render_since),
            sub_first_at: take_before(&self.sub_first_at),
            sub_tasks: self.sub_tasks.swap(0, Relaxed),
            sub_busy_us: std::array::from_fn(|i| take(&self.sub_busy_us[i]).min(u64::from(u32::MAX)) as u32),
            sub_longest_us: longest >> 16,
            sub_longest_phase: (longest & 0xFFFF) as u16,
            origin_wait_us: take(&self.origin_wait_us),
            origin_at: take_before(&self.origin_at),
            submits: self.submits.swap(0, Relaxed),
            preparing_us: take(&self.preparing_us),
            card_wait_us: take(&self.card_wait_us),
            submit_max_us: take(&self.submit_max_us),
            present_at,
            present_us: if present_at != 0 { end - present_at } else { 0 },
            present_call_us: if present_call_at != 0 { end - present_call_at } else { 0 },
            ..FrameRecord::default()
        }
    }
}

/// Sets \`a\` to \`now\` if it is none yet.
fn first(a: &AtomicU64, now: u64) {
    if a.load(Relaxed) == 0 {
        let _ = a.compare_exchange(0, now, Relaxed, Relaxed);
    }
}

static NOW: Active = Active::new();

/// The update thread begins an in-game tick (after the Reflex sleep).
#[inline]
pub fn tick_begin() {
    if on() {
        NOW.tick_begin(now_us());
    }
}

/// The in-game tick [\`tick_begin\`] opened has returned.
#[inline]
pub fn tick_end() {
    if on() {
        NOW.tick_end(now_us());
    }
}

/// The driver's Reflex sleep before a tick took \`us\` microseconds.
#[inline]
pub fn reflex_slept(us: u64) {
    if on() {
        NOW.reflex_sleep_us.fetch_add(us, Relaxed);
    }
}

/// The update thread flips the frame heaps.
#[inline]
pub fn flip() {
    if on() {
        first(&NOW.flip_at, now_us());
    }
}

/// The render thread begins a frame (posts its frame token).
#[inline]
pub fn frame_posted() {
    if on() {
        first(&NOW.posted_at, now_us());
    }
}

/// The render thread begins running the render phases.
#[inline]
pub fn render_begin() {
    if on() {
        NOW.render_begin(now_us());
    }
}

/// The run [\`render_begin\`] opened has returned.
#[inline]
pub fn render_end() {
    if on() {
        NOW.render_end(now_us());
    }
}

/// A render phase begins on this thread: the moment to give
/// [\`task_end\`] (0 when the timeline is off).
#[inline]
pub fn task_begin() -> u64 {
    if on() { now_us() } else { 0 }
}

/// The render phase number \`phase\` begun at \`start\` ([\`task_begin\`]) has
/// returned.
#[inline]
pub fn task_end(start: u64, phase: u32) {
    if start != 0 {
        task_done(start, phase);
    }
}

fn task_done(start: u64, phase: u32) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static SLOT: Cell<usize> = const { Cell::new(usize::MAX) };
    }
    let slot = SLOT.with(|s| {
        if s.get() == usize::MAX {
            s.set(NEXT.fetch_add(1, Relaxed).min(WORKERS - 1));
        }
        s.get()
    });
    NOW.task(start, now_us(), phase, slot);
}

/// The submit thread waited \`us\` microseconds for its origin event.
#[inline]
pub fn origin_waited(us: u64) {
    if on() {
        NOW.origin_wait_us.fetch_add(us, Relaxed);
    }
}

/// The submit thread's origin event: it begins sending a frame.
#[inline]
pub fn origin() {
    if on() {
        first(&NOW.origin_at, now_us());
    }
}

/// A host submission: \`preparing_us\` microseconds preparing it on the CPU,
/// then \`card_wait_us\` waiting for the card to run it (0 when sent ahead).
#[inline]
pub fn submission(preparing_us: u64, card_wait_us: u64) {
    if on() {
        NOW.submission(preparing_us, card_wait_us);
    }
}

/// The layer's present of the title's frame begins.
#[inline]
pub fn present_begin() {
    if on() {
        NOW.present_at.store(now_us(), Relaxed);
    }
}

/// The swap chain's \`Present\` is called.
#[inline]
pub fn present_call() {
    if on() {
        NOW.present_call_at.store(now_us(), Relaxed);
    }
}

/// The present has ended: the frame is recorded with the process's
/// counters \`process\` (totals).
#[inline]
pub fn present_end(process: Process) {
    if on() {
        frame_ended(process);
    }
}

/// What the presenting thread keeps from frame to frame.
struct State {
    frame: u64,
    last_end: u64,
    last_process: Option<Process>,
    rows: bool,
    rows_dropped: u64,
    recorder: Option<flight::Recorder>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

enum Msg {
    Row(FrameRecord),
    Dump(flight::Dump),
    Flush(mpsc::SyncSender<()>),
}

static WRITER: OnceLock<mpsc::SyncSender<Msg>> = OnceLock::new();

fn frame_ended(process: Process) {
    let end = now_us();
    let mut f = NOW.take(end);
    let mut summary = None;
    {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = guard.as_mut() else { return };
        s.frame += 1;
        f.frame = s.frame;
        f.gap_us = if s.last_end != 0 { end.saturating_sub(s.last_end) } else { 0 };
        s.last_end = end;
        f.process = s.last_process.map_or_else(Process::default, |before| process.since(&before));
        s.last_process = Some(process);
        let writer = WRITER.get();
        if s.rows && writer.is_none_or(|w| w.try_send(Msg::Row(f)).is_err()) {
            s.rows_dropped += 1;
        }
        if let Some(r) = s.recorder.as_mut() {
            if let Some(dump) = r.frame(&f)
                && writer.is_none_or(|w| w.try_send(Msg::Dump(dump)).is_err())
            {
                r.dropped += 1;
            }
            if r.summary_due(end) {
                summary = Some(r.summary());
            }
        }
    }
    if let Some(line) = summary {
        tracing::info!("{line}");
    }
}

/// The writing thread: the phase log's rows and the flight recorder's
/// dumps, off the title's threads.
fn write_loop(messages: mpsc::Receiver<Msg>, mut csv: Option<(BufWriter<File>, PathBuf)>, mode: flight::Mode) {
    let mut unflushed = 0;
    let mut failed = false;
    let mut flush = |csv: &mut Option<(BufWriter<File>, PathBuf)>, unflushed: &mut u32| {
        if let Some((w, path)) = csv.as_mut()
            && let Err(e) = w.flush()
            && !std::mem::replace(&mut failed, true)
        {
            tracing::warn!("phase log: {} could not be written ({e})", path.display());
        }
        *unflushed = 0;
    };
    for message in messages {
        match message {
            Msg::Row(f) => {
                if let Some((w, _)) = csv.as_mut() {
                    let _ = writeln!(w, "{}", f.csv_row());
                    unflushed += 1;
                    if unflushed >= FLUSH_EVERY {
                        flush(&mut csv, &mut unflushed);
                    }
                }
            }
            Msg::Dump(d) => {
                flush(&mut csv, &mut unflushed);
                flight::write(&d, &mode);
            }
            Msg::Flush(done) => {
                flush(&mut csv, &mut unflushed);
                let _ = done.send(());
            }
        }
    }
}

/// Reads \`LARP_PHASE_LOG\`, \`LARP_FLIGHT_RECORDER\` and
/// \`LARP_FLIGHT_RECORDER_MS\`, and with either of the first two set starts
/// the timeline. Call once before the hooks are placed (later calls do
/// nothing).
pub fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(start);
}

fn start() {
    let log = std::env::var_os("LARP_PHASE_LOG")
        .map(|v| v.to_string_lossy().trim().to_owned())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let mode = flight::parse_mode(std::env::var("LARP_FLIGHT_RECORDER").ok().as_deref());
    if log.is_none() && mode == flight::Mode::Off {
        return;
    }
    let csv = log.and_then(|path| match File::create(&path) {
        Ok(file) => {
            let mut w = BufWriter::new(file);
            let _ = writeln!(w, "{}", FrameRecord::CSV_HEADER);
            Some((w, path))
        }
        Err(e) => {
            tracing::warn!("phase log: {} cannot be made ({e}); LARP_PHASE_LOG is off", path.display());
            None
        }
    });
    let recorder = (mode != flight::Mode::Off)
        .then(|| flight::Recorder::new(flight::parse_threshold_us(std::env::var("LARP_FLIGHT_RECORDER_MS").ok().as_deref())));
    if csv.is_none() && recorder.is_none() {
        return;
    }
    let csv_path = csv.as_ref().map(|(_, path)| path.clone());
    let (sender, messages) = mpsc::sync_channel(QUEUE);
    let thread_mode = mode.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("larp-phase-log".into())
        .spawn(move || write_loop(messages, csv, thread_mode))
    {
        tracing::warn!("phase log: its writing thread could not start ({e}); LARP_PHASE_LOG and LARP_FLIGHT_RECORDER are off");
        return;
    }
    if let Some(path) = &csv_path {
        tracing::info!("phase log: a row per presented frame in {} (LARP_PHASE_LOG)", path.display());
    }
    if let Some(r) = &recorder {
        let to = match &mode {
            flight::Mode::File(path) => format!("the frames to {}, the headline to the log", path.display()),
            _ => "to the log".to_owned(),
        };
        tracing::info!(
            "flight recorder: on, a frame of {:.1} ms or more (LARP_FLIGHT_RECORDER_MS) writes the last {} frames {to}, one dump per {} s at most; every such hitch is counted, the counts said every minute and at exit",
            r.threshold_us as f64 / 1000.0,
            flight::RING_LEN,
            flight::COOLDOWN_US / 1_000_000,
        );
    }
    let _ = WRITER.set(sender);
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(State { frame: 0, last_end: 0, last_process: None, rows: csv_path.is_some(), rows_dropped: 0, recorder });
    let _ = EPOCH.set(Instant::now());
    ON.store(true, Relaxed);
}

/// The run ends: the flight recorder's counts are said and what waits is
/// written (a second at most). Once; nothing when the timeline is off.
pub fn finish() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !on() || DONE.swap(true, Relaxed) {
        return;
    }
    let said = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| {
        (s.recorder.as_ref().map(flight::Recorder::summary), s.rows.then_some(s.rows_dropped))
    });
    if let Some((summary, rows_dropped)) = said {
        if let Some(line) = summary {
            tracing::info!("{line} (at exit)");
        }
        if let Some(n) = rows_dropped.filter(|&n| n != 0) {
            tracing::info!("phase log: {n} rows dropped (its writing thread fell behind)");
        }
    }
    if let Some(writer) = WRITER.get() {
        let (done, flushed) = mpsc::sync_channel(1);
        if writer.try_send(Msg::Flush(done)).is_ok() {
            let _ = flushed.recv_timeout(Duration::from_secs(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_taken_with_its_phases_and_set_back() {
        let a = Active::new();
        a.tick_begin(1_000);
        a.tick_end(31_000);
        a.reflex_sleep_us.fetch_add(2_000, Relaxed);
        first(&a.flip_at, 30_500);
        first(&a.posted_at, 31_500);
        first(&a.posted_at, 40_000);
        a.render_begin(32_000);
        a.task(33_000, 38_000, 22, 0);
        a.task(33_500, 35_000, 9, 1);
        a.task(36_000, 37_000, 9, 20);
        a.render_end(40_000);
        a.origin_wait_us.fetch_add(1_500, Relaxed);
        first(&a.origin_at, 41_000);
        a.submission(3_000, 10_000);
        a.submission(1_000, 0);
        a.present_at.store(60_000, Relaxed);
        a.present_call_at.store(61_000, Relaxed);
        // The update thread is in its next tick already.
        a.tick_begin(50_000);

        let f = a.take(62_000);
        assert_eq!((f.ticks, f.tick_us, f.tick_open_us, f.reflex_sleep_us), (1, 30_000, 12_000, 2_000));
        assert_eq!((f.flip_at, f.posted_at, f.render_at), (30_500, 31_500, 32_000));
        assert_eq!((f.render_us, f.render_open_us), (8_000, 0));
        assert_eq!((f.sub_first_at, f.sub_tasks), (33_000, 3));
        assert_eq!(f.sub_busy_us[..2], [5_000, 1_500]);
        assert_eq!(f.sub_busy_us[WORKERS - 1], 1_000);
        assert_eq!((f.sub_longest_us, f.sub_longest_phase), (5_000, 22));
        assert_eq!((f.origin_wait_us, f.origin_at), (1_500, 41_000));
        assert_eq!((f.submits, f.preparing_us, f.card_wait_us, f.submit_max_us), (2, 4_000, 10_000, 13_000));
        assert_eq!((f.present_at, f.present_us, f.present_call_us), (60_000, 2_000, 1_000));

        // Everything is set back, but the tick still runs.
        let next = a.take(70_000);
        assert_eq!(next, FrameRecord { end_us: 70_000, tick_open_us: 20_000, ..FrameRecord::default() });
        a.tick_end(72_000);
        assert_eq!(a.take(80_000).tick_us, 22_000);
    }

    #[test]
    fn a_moment_after_the_frame_end_stays_for_the_next_frame() {
        let a = Active::new();
        first(&a.origin_at, 105_000);
        first(&a.posted_at, 99_000);
        let f = a.take(100_000);
        assert_eq!((f.origin_at, f.posted_at), (0, 99_000));
        let next = a.take(130_000);
        assert_eq!((next.origin_at, next.posted_at), (105_000, 0));
    }

    #[test]
    fn process_counters_are_differences() {
        let before = Process { draws: 100, cpu_us: 5_000, page_faults: 70, read_bytes: 1 << 20 };
        let after = Process { draws: 5_100, cpu_us: 75_000, page_faults: 1_070, read_bytes: 3 << 20 };
        assert_eq!(after.since(&before), Process { draws: 5_000, cpu_us: 70_000, page_faults: 1_000, read_bytes: 2 << 20 });
        assert_eq!(before.since(&after), Process::default());
    }

    #[test]
    fn a_row_has_every_column_and_times_from_the_previous_present() {
        let mut f = FrameRecord { frame: 3, end_us: 200_000, gap_us: 100_000, origin_at: 125_500, ..FrameRecord::default() };
        f.sub_busy_us[0] = 2_000;
        f.sub_busy_us[2] = 1_500;
        let row = f.csv_row();
        let cells: Vec<&str> = row.split(',').collect();
        let names: Vec<&str> = FrameRecord::CSV_HEADER.split(',').collect();
        assert_eq!(cells.len(), names.len());
        let cell = |name: &str| cells[names.iter().position(|&n| n == name).unwrap()];
        assert_eq!(cell("frame"), "3");
        assert_eq!(cell("gap_ms"), "100.00");
        assert_eq!(cell("origin_at_ms"), "25.50");
        assert_eq!(cell("flip_at_ms"), "-");
        assert_eq!(cell("sub_threads"), "2");
        assert_eq!(cell("sub_busy_ms"), "3.50");
        assert_eq!(cell("sub_busy_by_thread_ms"), "2.0/0.0/1.5");
        assert_eq!(FrameRecord::default().csv_row().split(',').count(), names.len());
    }

    #[test]
    fn off_the_hooks_record_nothing() {
        // Nothing here turns the timeline on: the hooks only check.
        assert!(!on());
        assert_eq!(task_begin(), 0);
        tick_begin();
        submission(5, 5);
        present_end(Process::default());
        assert_eq!(NOW.submits.load(Relaxed), 0);
        assert_eq!(NOW.tick_since.load(Relaxed), 0);
    }
}
