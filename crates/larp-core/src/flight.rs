//! The hitch flight recorder (\`LARP_FLIGHT_RECORDER\`): it keeps the phase
//! records ([\`crate::phase\`]) of the last [\`RING_LEN\`] frames and, when a
//! frame takes \`LARP_FLIGHT_RECORDER_MS\` (100 by default) or more from one
//! present's end to the next, writes them out with a headline that says how
//! the long frame was spent: the update tick, the render thread, the
//! recording threads, the submit thread's wait, its submissions (preparing
//! and waiting for the card) and the present, beside the process's CPU
//! time, page faults and bytes read in it. Every such hitch is counted
//! in a histogram said every minute and at exit, written out or not (two
//! dumps are at least [\`COOLDOWN_US\`] apart, so a burst does not flood the
//! log; a dump holds only the frames no earlier dump had).
//!
//! \`LARP_FLIGHT_RECORDER\`: unset, \`0\` or an off word: off (the default); \`1\`
//! or an on word: the dumps go to the log; a path: the frame tables are
//! appended to that file and the log has each headline.
//!
//! Ported from larp-more-better
//! (https://github.com/larp-more-better/larp-more-better, 5c6340c,
//! crates/larp-core/src/flight.rs), GPL-3.0-or-later. Adapted: the trigger
//! is one threshold that \`LARP_FLIGHT_RECORDER_MS\` sets (theirs, 33.5 ms
//! or 20 ms before the first submission, would trip on every frame of a
//! 14 fps run), the histogram and its summary lines are new, the records
//! are the phase timeline's, and the ring lives under the presenting
//! thread's lock instead of a seqlock per slot (one thread writes it).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::phase::FrameRecord;

/// Frames kept for a dump.
pub const RING_LEN: usize = 64;
/// \`LARP_FLIGHT_RECORDER_MS\` when unset.
pub const DEFAULT_MS: f64 = 100.0;
/// Least time between two dumps, microseconds.
pub const COOLDOWN_US: u64 = 2_000_000;
/// Time between two summary lines, microseconds.
pub const SUMMARY_EVERY_US: u64 = 60_000_000;
/// The histogram's bucket edges, milliseconds: a hitch shorter than the
/// first counts as "under 100 ms" (only with a lower threshold).
pub const EDGES_MS: [u64; 4] = [100, 200, 500, 1000];
/// A frame with this many draws or more is counted in the world too (the
/// menus and loading screens draw far fewer).
pub const WORLD_DRAWS: u64 = 500;

/// Where dumps go (\`LARP_FLIGHT_RECORDER\`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Log,
    File(PathBuf),
}

/// \`LARP_FLIGHT_RECORDER\`'s value as a [\`Mode\`]; anything that is neither a
/// switch word nor looks like a path is off, with a warning.
pub fn parse_mode(raw: Option<&str>) -> Mode {
    let Some(v) = raw.map(str::trim) else {
        return Mode::Log;
    };
    let lower = v.to_ascii_lowercase();
    match lower.as_str() {
        "" | "0" | "off" | "false" | "no" => Mode::Off,
        "1" | "on" | "true" | "yes" => Mode::Log,
        _ if v.contains(['/', '\\', '.']) => Mode::File(PathBuf::from(v)),
        _ => {
            tracing::warn!("LARP_FLIGHT_RECORDER: {v:?} is neither 0, 1 nor a file path; the flight recorder is off");
            Mode::Off
        }
    }
}

/// \`LARP_FLIGHT_RECORDER_MS\`'s value as the hitch threshold in
/// microseconds: [\`DEFAULT_MS\`] when unset, and with a warning when it is
/// not a number of milliseconds above 0.
pub fn parse_threshold_us(raw: Option<&str>) -> u64 {
    let ms = match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None => DEFAULT_MS,
        Some(v) => match v.parse::<f64>() {
            Ok(ms) if ms.is_finite() && ms > 0.0 => ms,
            _ => {
                tracing::warn!("LARP_FLIGHT_RECORDER_MS: {v:?} is not a number of milliseconds above 0; {DEFAULT_MS} is used");
                DEFAULT_MS
            }
        },
    };
    ((ms * 1000.0).round() as u64).max(1)
}

/// The last [\`RING_LEN\`] frame records.
pub struct Ring {
    frames: [FrameRecord; RING_LEN],
    pushed: u64,
}

impl Default for Ring {
    fn default() -> Self {
        Self { frames: [FrameRecord::default(); RING_LEN], pushed: 0 }
    }
}

impl Ring {
    pub fn push(&mut self, frame: &FrameRecord) {
        self.frames[(self.pushed % RING_LEN as u64) as usize] = *frame;
        self.pushed += 1;
    }

    /// The kept records whose frame number is above \`after\`, oldest first.
    pub fn since(&self, after: u64) -> Vec<FrameRecord> {
        let kept = self.pushed.min(RING_LEN as u64);
        (self.pushed - kept..self.pushed)
            .map(|i| self.frames[(i % RING_LEN as u64) as usize])
            .filter(|f| f.frame > after)
            .collect()
    }
}

/// Hitches by length: under the first of [\`EDGES_MS\`], then between each
/// edge and the next, then the last edge and more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buckets([u64; EDGES_MS.len() + 1]);

impl Buckets {
    /// The bucket a hitch of \`us\` falls in.
    pub fn index(us: u64) -> usize {
        EDGES_MS.iter().take_while(|&&edge| us >= edge * 1000).count()
    }

    fn add(&mut self, us: u64) {
        self.0[Self::index(us)] += 1;
    }

    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }

    pub fn counts(&self) -> [u64; EDGES_MS.len() + 1] {
        self.0
    }

    /// "12 of 100-200 ms, 4 of 200-500 ms, ...": the bucket under the
    /// first edge only when it has any.
    fn text(&self) -> String {
        let mut parts = Vec::new();
        if self.0[0] != 0 {
            parts.push(format!("{} under {} ms", self.0[0], EDGES_MS[0]));
        }
        for (i, pair) in EDGES_MS.windows(2).enumerate() {
            parts.push(format!("{} of {}-{} ms", self.0[i + 1], pair[0], pair[1]));
        }
        parts.push(format!("{} of {} ms or more", self.0[EDGES_MS.len()], EDGES_MS[EDGES_MS.len() - 1]));
        parts.join(", ")
    }
}

/// Every hitch counted, in all frames and in the world's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Histogram {
    pub frames: u64,
    pub all: Buckets,
    pub world: Buckets,
    pub longest_us: u64,
}

impl Histogram {
    /// Counts a frame of \`gap_us\` and \`draws\`; whether it is a hitch.
    pub fn count(&mut self, gap_us: u64, draws: u64, threshold_us: u64) -> bool {
        self.frames += 1;
        self.longest_us = self.longest_us.max(gap_us);
        if gap_us < threshold_us {
            return false;
        }
        self.all.add(gap_us);
        if draws >= WORLD_DRAWS {
            self.world.add(gap_us);
        }
        true
    }
}

/// A dump to be written: the hitch's record and the frames up to it.
#[derive(Clone, Debug)]
pub struct Dump {
    pub hitch: FrameRecord,
    pub frames: Vec<FrameRecord>,
    /// The hitch's number since the start.
    pub nth: u64,
    /// Hitches held back by the time limit since the last dump.
    pub held: u64,
}

/// The recorder's state, under the presenting thread's lock
/// ([\`crate::phase\`]).
pub struct Recorder {
    pub threshold_us: u64,
    ring: Ring,
    pub histogram: Histogram,
    last_dump_end: u64,
    last_dumped_frame: u64,
    pub dumps: u64,
    held: u64,
    pub held_total: u64,
    pub dropped: u64,
    last_summary: u64,
}

impl Recorder {
    pub fn new(threshold_us: u64) -> Self {
        Self {
            threshold_us,
            ring: Ring::default(),
            histogram: Histogram::default(),
            last_dump_end: 0,
            last_dumped_frame: 0,
            dumps: 0,
            held: 0,
            held_total: 0,
            dropped: 0,
            last_summary: 0,
        }
    }

    /// A frame has ended: kept and counted; the dump to write when it is a
    /// hitch and the last dump is [\`COOLDOWN_US\`] or more behind.
    pub fn frame(&mut self, f: &FrameRecord) -> Option<Dump> {
        self.ring.push(f);
        // The first frame has no previous present to be long after.
        if f.gap_us == 0 || !self.histogram.count(f.gap_us, f.process.draws, self.threshold_us) {
            return None;
        }
        if self.last_dump_end != 0 && f.end_us.saturating_sub(self.last_dump_end) < COOLDOWN_US {
            self.held += 1;
            self.held_total += 1;
            return None;
        }
        self.last_dump_end = f.end_us;
        let frames = self.ring.since(self.last_dumped_frame);
        self.last_dumped_frame = f.frame;
        self.dumps += 1;
        Some(Dump { hitch: *f, frames, nth: self.histogram.all.total(), held: std::mem::take(&mut self.held) })
    }

    /// Whether a summary line is due at \`now_us\` (the first a minute after
    /// the first frame).
    pub fn summary_due(&mut self, now_us: u64) -> bool {
        if self.last_summary == 0 {
            self.last_summary = now_us;
            return false;
        }
        if now_us.saturating_sub(self.last_summary) < SUMMARY_EVERY_US {
            return false;
        }
        self.last_summary = now_us;
        true
    }

    /// The summary line of every hitch counted so far.
    pub fn summary(&self) -> String {
        let h = &self.histogram;
        format!(
            "flight recorder: {} hitches of {} ms or more in {} frames since the start ({}), in the world ({} draws or more) {} ({}); the longest frame {:.1} ms; {} written out, {} held back by the {} s limit, {} dropped",
            h.all.total(),
            ms(self.threshold_us),
            h.frames,
            h.all.text(),
            WORLD_DRAWS,
            h.world.total(),
            h.world.text(),
            ms(h.longest_us),
            self.dumps,
            self.held_total,
            COOLDOWN_US / 1_000_000,
            self.dropped,
        )
    }
}

fn ms(us: u64) -> f64 {
    us as f64 / 1000.0
}

/// What the log says of a frame's time, phase by phase.
pub fn breakdown(f: &FrameRecord) -> String {
    let open = |us: u64| if us != 0 { format!(", one still running for {:.1} ms at the present", ms(us)) } else { String::new() };
    let (busiest, workers) = f.sub_busy_us.iter().fold((0u32, 0usize), |(most, n), &us| (most.max(us), n + usize::from(us != 0)));
    format!(
        "update {:.1} ms in {} ticks (Reflex sleep before them {:.1} ms){}; render thread {:.1} ms in its render phases{}; \
         recording threads {:.1} ms busy on {} of them, the busiest {:.1} ms, the longest phase {:.1} ms (phase {}); \
         submit thread: {:.1} ms waiting for its origin event, {} submissions {:.1} ms preparing and {:.1} ms waiting for the card (the longest {:.1} ms); \
         present {:.1} ms, of it the swap chain's Present {:.1} ms; {} draws; the process: {:.1} ms of CPU time, {} page faults, {:.1} MB read",
        ms(f.tick_us),
        f.ticks,
        ms(f.reflex_sleep_us),
        open(f.tick_open_us),
        ms(f.render_us),
        open(f.render_open_us),
        ms(f.sub_busy_us.iter().map(|&us| u64::from(us)).sum()),
        workers,
        ms(u64::from(busiest)),
        ms(f.sub_longest_us),
        f.sub_longest_phase,
        ms(f.origin_wait_us),
        f.submits,
        ms(f.preparing_us),
        ms(f.card_wait_us),
        ms(f.submit_max_us),
        ms(f.present_us),
        ms(f.present_call_us),
        f.process.draws,
        ms(f.process.cpu_us),
        f.process.page_faults,
        f.process.read_bytes as f64 / 1e6,
    )
}

/// The headline of a dump, for the log.
pub fn headline(d: &Dump) -> String {
    let held = if d.held != 0 { format!(", {} more held back since the last dump", d.held) } else { String::new() };
    format!(
        "flight recorder: hitch of {:.1} ms at present {} (hitch {} since the start{held}): {}",
        ms(d.hitch.gap_us),
        d.hitch.frame,
        d.nth,
        breakdown(&d.hitch),
    )
}

/// The frames of a dump as the phase log's CSV, with its header.
pub fn table(d: &Dump) -> String {
    let mut out = String::with_capacity((d.frames.len() + 1) * 256);
    out.push_str(FrameRecord::CSV_HEADER);
    for f in &d.frames {
        out.push('\n');
        out.push_str(&f.csv_row());
    }
    out
}

/// What else a dump says, read when it is written (off the presenting
/// thread): the GPU crate's memory figures.
static EXTRA: OnceLock<fn() -> String> = OnceLock::new();

/// Sets what a dump's headline ends with.
pub fn set_dump_extra(extra: fn() -> String) {
    let _ = EXTRA.set(extra);
}

/// Writes a dump where \`mode\` says (on the phase log's writing thread).
pub(crate) fn write(d: &Dump, mode: &Mode) {
    let mut headline = headline(d);
    if let Some(extra) = EXTRA.get() {
        headline.push_str("; ");
        headline.push_str(&extra());
    }
    let n = d.frames.len();
    let first = d.frames.first().map_or(d.hitch.frame, |f| f.frame);
    match mode {
        Mode::Off => {}
        Mode::Log => tracing::info!(
            "{headline}\nflight recorder: frames {first} to {} (ms; the *_at columns from the previous present's end), oldest first:\n{}",
            d.hitch.frame,
            table(d)
        ),
        Mode::File(path) => {
            let written = OpenOptions::new().create(true).append(true).open(path).and_then(|mut file| {
                writeln!(file, "# {headline}")?;
                writeln!(file, "{}", table(d))?;
                file.flush()
            });
            match written {
                Ok(()) => tracing::info!("{headline}; its {n} frames ({first} to {}) are in {}", d.hitch.frame, path.display()),
                Err(e) => tracing::warn!(
                    "{headline}\nflight recorder: {} could not be written ({e}); frames {first} to {}:\n{}",
                    path.display(),
                    d.hitch.frame,
                    table(d)
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase::Process;

    fn frame(n: u64, gap_ms: u64, at_ms: u64) -> FrameRecord {
        FrameRecord {
            frame: n,
            end_us: at_ms * 1000,
            gap_us: gap_ms * 1000,
            process: Process { draws: 5000, ..Process::default() },
            ..FrameRecord::default()
        }
    }

    #[test]
    fn mode_and_threshold_parse() {
        assert_eq!(parse_mode(None), Mode::Log);
        assert_eq!(parse_mode(Some("")), Mode::Off);
        assert_eq!(parse_mode(Some(" 0 ")), Mode::Off);
        assert_eq!(parse_mode(Some("OFF")), Mode::Off);
        assert_eq!(parse_mode(Some("1")), Mode::Log);
        assert_eq!(parse_mode(Some("Yes")), Mode::Log);
        assert_eq!(parse_mode(Some("2")), Mode::Off);
        assert_eq!(parse_mode(Some("C:\\temp\\flight.csv")), Mode::File(PathBuf::from("C:\\temp\\flight.csv")));
        assert_eq!(parse_mode(Some("flight.txt")), Mode::File(PathBuf::from("flight.txt")));

        assert_eq!(parse_threshold_us(None), 100_000);
        assert_eq!(parse_threshold_us(Some(" ")), 100_000);
        assert_eq!(parse_threshold_us(Some("250")), 250_000);
        assert_eq!(parse_threshold_us(Some("33.5")), 33_500);
        assert_eq!(parse_threshold_us(Some("0")), 100_000);
        assert_eq!(parse_threshold_us(Some("-5")), 100_000);
        assert_eq!(parse_threshold_us(Some("fast")), 100_000);
    }

    #[test]
    fn ring_keeps_the_last_64_oldest_first_and_only_new_frames() {
        let mut ring = Ring::default();
        assert!(ring.since(0).is_empty());
        for n in 1..=10 {
            ring.push(&frame(n, 70, n * 70));
        }
        let kept: Vec<u64> = ring.since(0).iter().map(|f| f.frame).collect();
        assert_eq!(kept, (1..=10).collect::<Vec<_>>());
        for n in 11..=100 {
            ring.push(&frame(n, 70, n * 70));
        }
        let kept: Vec<u64> = ring.since(0).iter().map(|f| f.frame).collect();
        assert_eq!(kept, (37..=100).collect::<Vec<_>>());
        let newer: Vec<u64> = ring.since(90).iter().map(|f| f.frame).collect();
        assert_eq!(newer, (91..=100).collect::<Vec<_>>());
        assert!(ring.since(100).is_empty());
    }

    #[test]
    fn buckets_split_at_the_edges() {
        assert_eq!(Buckets::index(99_999), 0);
        assert_eq!(Buckets::index(100_000), 1);
        assert_eq!(Buckets::index(199_999), 1);
        assert_eq!(Buckets::index(200_000), 2);
        assert_eq!(Buckets::index(499_999), 2);
        assert_eq!(Buckets::index(500_000), 3);
        assert_eq!(Buckets::index(999_999), 3);
        assert_eq!(Buckets::index(1_000_000), 4);
        assert_eq!(Buckets::index(60_000_000), 4);
    }

    #[test]
    fn steady_slow_frames_never_trip_the_default_threshold() {
        // A GPU-bound 14 fps run: 72 ms frames, now and then 99.9 ms.
        let mut r = Recorder::new(parse_threshold_us(None));
        for n in 1..=1000u64 {
            let gap = if n % 50 == 0 { 99_900 } else { 72_000 };
            let mut f = frame(n, 0, n * 72);
            f.gap_us = if n == 1 { 0 } else { gap };
            assert!(r.frame(&f).is_none(), "frame {n}");
        }
        assert_eq!(r.histogram.all.total(), 0);
        // The first frame has no time from a previous present.
        assert_eq!(r.histogram.frames, 999);
        assert_eq!(r.histogram.longest_us, 99_900);
        assert_eq!(r.dumps, 0);
    }

    #[test]
    fn hitches_are_all_counted_and_dumps_are_rate_limited_without_overlap() {
        let mut r = Recorder::new(100_000);
        let mut at = 0;
        let mut n = 0;
        let mut step = |r: &mut Recorder, gap_ms: u64| {
            n += 1;
            at += gap_ms;
            r.frame(&frame(n, gap_ms, at))
        };
        for _ in 0..100 {
            assert!(step(&mut r, 72).is_none());
        }
        // The first hitch is dumped with the 64 frames up to it.
        let d = step(&mut r, 135).expect("first hitch dumped");
        assert_eq!(d.hitch.frame, 101);
        assert_eq!(d.frames.len(), RING_LEN);
        assert_eq!(d.frames.last().map(|f| f.frame), Some(101));
        assert_eq!((d.nth, d.held), (1, 0));
        // A burst within 2 s: counted, held back.
        assert!(step(&mut r, 693).is_none());
        assert!(step(&mut r, 72).is_none());
        assert!(step(&mut r, 250).is_none());
        // 2 s after the first dump: the next one holds only the frames since.
        for _ in 0..13 {
            assert!(step(&mut r, 72).is_none());
        }
        let d = step(&mut r, 1500).expect("hitch after the limit dumped");
        assert_eq!(d.frames.first().map(|f| f.frame), Some(102));
        assert_eq!(d.frames.len(), 17);
        assert_eq!((d.nth, d.held), (4, 2));
        assert_eq!(r.histogram.all.counts(), [0, 1, 1, 1, 1]);
        assert_eq!(r.histogram.world.counts(), [0, 1, 1, 1, 1]);
        assert_eq!((r.dumps, r.held_total), (2, 2));
        assert_eq!(r.histogram.longest_us, 1_500_000);
        let line = r.summary();
        assert!(line.contains("4 hitches of 100 ms or more in 118 frames"), "{line}");
        assert!(line.contains("1 of 100-200 ms, 1 of 200-500 ms, 1 of 500-1000 ms, 1 of 1000 ms or more"), "{line}");
        assert!(line.contains("2 written out, 2 held back by the 2 s limit, 0 dropped"), "{line}");
    }

    #[test]
    fn the_first_frame_and_frames_out_of_the_world_are_told_apart() {
        let mut r = Recorder::new(50_000);
        let mut first = frame(1, 0, 5000);
        first.gap_us = 0;
        assert!(r.frame(&first).is_none());
        let mut loading = frame(2, 60, 5060);
        loading.process.draws = 12;
        assert!(r.frame(&loading).is_some());
        assert_eq!(r.histogram.all.counts(), [1, 0, 0, 0, 0]);
        assert_eq!(r.histogram.world.total(), 0);
        assert!(r.summary().contains("1 under 100 ms"));
    }

    #[test]
    fn summary_is_due_once_a_minute() {
        let mut r = Recorder::new(100_000);
        assert!(!r.summary_due(1_000_000));
        assert!(!r.summary_due(60_000_000));
        assert!(r.summary_due(61_000_000));
        assert!(!r.summary_due(61_500_000));
        assert!(r.summary_due(121_000_000));
    }

    #[test]
    fn a_dump_says_where_the_hitch_went() {
        let mut f = frame(7, 482, 10_000);
        f.ticks = 1;
        f.tick_us = 430_200;
        f.render_us = 12_100;
        f.sub_busy_us[0] = 9_000;
        f.sub_busy_us[3] = 4_000;
        f.sub_longest_us = 3_500;
        f.sub_longest_phase = 22;
        f.submits = 12;
        f.preparing_us = 6_100;
        f.card_wait_us = 20_300;
        f.present_us = 3_200;
        f.present_call_us = 1_100;
        f.process = Process { draws: 9603, cpu_us: 520_000, page_faults: 12345, read_bytes: 45_200_000 };
        let d = Dump { hitch: f, frames: vec![frame(6, 72, 9_518), f], nth: 3, held: 1 };
        let line = headline(&d);
        assert!(line.starts_with("flight recorder: hitch of 482.0 ms at present 7 (hitch 3 since the start, 1 more held back"), "{line}");
        assert!(line.contains("update 430.2 ms in 1 ticks"), "{line}");
        assert!(line.contains("recording threads 13.0 ms busy on 2 of them, the busiest 9.0 ms, the longest phase 3.5 ms (phase 22)"), "{line}");
        assert!(line.contains("12 submissions 6.1 ms preparing and 20.3 ms waiting for the card"), "{line}");
        assert!(line.contains("9603 draws; the process: 520.0 ms of CPU time, 12345 page faults, 45.2 MB read"), "{line}");
        let t = table(&d);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], FrameRecord::CSV_HEADER);
        assert_eq!(lines[0].split(',').count(), lines[2].split(',').count());
        assert!(lines[2].starts_with("7,482.00,"), "{}", lines[2]);
    }
}
