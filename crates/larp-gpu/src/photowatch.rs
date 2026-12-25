//! `LARP_PHOTO_TRACE=1` (`crate::poolheap::photo_trace`), VIllow 24/12/2026:
//! a watch over the memory of the phone's photos, for the broken photos.
//! Every saved photo (an "ASAV" PHOTO container: a 960x536 JPEG) has rows 0
//! to 40 black, rows 40 to 255 holding the photo's 8x8 DCT coefficients shown
//! as pixels (a few coloured pixels at each cell's top-left corner, the
//! subject's silhouette visible) and rows 255 to 536 right: what the title's
//! own encoder took in already held them. Diagnostics only: nothing here
//! changes what the layer records, waits for, copies or flushes; with the
//! switch off no range is ever watched and every hook returns at one load.
//!
//! - A readback item of [`LEAST`] bytes or more over a texture the card
//!   writes (`crate::copyback::buffers::item_block`: the photos and their
//!   thumbnails) puts its texture's console memory under watch ([`item`]),
//!   [`RANGES`] ranges at most; each new item over a range starts an episode
//!   of [`WINDOW`] frames.
//! - Every GPU access the layer sees over a watched range is said at the
//!   info level (`photo watch: ...`), the first [`LINES`] of an episode
//!   ([`ALL_LINES`] in all): texture uses (`crate::host::HostList::uses`:
//!   render and depth targets, shader reads and unordered access through
//!   tables, copies, resolves, clears, alias copies), buffer ranges brought
//!   up to date for the GPU or declared written by it (`crate::shadow`),
//!   copies made in title memory at submission, read backs into title
//!   memory, what shaders wrote landing in title memory. Outside an episode
//!   they go into a ring of the last [`RING`], said when the next item over
//!   the range comes (`before the item`).
//! - The copy of the item's level into its block (what the title's CPU
//!   reads): where it is recorded, the submission that sends it and when its
//!   list has run; when every other list that touched the range was sent and
//!   has run; when the title frees the block.
//! - Raw dumps ([`DUMPS`] at most): the block and the texture's title memory
//!   when the copy has run, and every [`EVERY`] frames for [`LATER`] frames,
//!   into `LARP_PHOTO_TRACE_DIR` (default `%TEMP%\villow-photo`). A dump
//!   whose memory cannot be read is said once per photo and not tried again.
//! - From the start (the first frame with the switch on, VIllow 25/12/2026):
//!   two rings of fixed size keep what happened before any item, since the
//!   damage is in the host texture before the block's copy runs. [`MARKS`]
//!   entries of candidates ([`candidate`]: texture uses of a 960x536 2D
//!   texture, or of the title object or host copy of an earlier photo, or
//!   over an earlier photo's memory; host copies made, title objects made and
//!   released, `crate::resource`), and [`WRITES`] entries of GPU writes by
//!   address of [`LARGE`] bytes or more (texture writes, buffers declared
//!   written, what lands after a submission, title-memory copies, read
//!   backs). At each item, the entries of the last [`BACK`] frames that used
//!   its host copy or title object, lie over its memory or wrote over it are
//!   said, oldest first ([`EARLIER_LINES`] at most, writes kept first:
//!   `photo watch: photo N earlier: ...`). A readback of a candidate before
//!   the item is not made: it would need a barrier or another list on the
//!   queue between the title's.
//!
//! - The sources of the draw that wrote a photo (VIllow 25/12/2026: the draw
//!   of pixel program `618a9eb51df0501d`, which only samples one texture at
//!   an explicit level and multiplies it by two colours, writes the broken
//!   rows; what it reads holds them). Every command's views (`draw.rs`
//!   `readable`: shader, unordered and constant views, a placed view with
//!   what the layer makes of it) and texture uses are held on the recording
//!   thread ([`RECENT`]); when a draw or dispatch writes a 960x536 2D
//!   texture they go into a third ring ([`FEEDS`]), with the list's uses
//!   before it, and the command's further uses follow. At each item, the
//!   photo's draw's views and uses are said (`photo N draw: ...`, `photo N
//!   before its draw: ...`), each texture or placed view it read becomes a
//!   source ([`SOURCES`] at most): its host placement in the alias pool
//!   (`crate::poolheap::describe`), the entries over its memory, object or
//!   host copy of the last [`BACK`] frames (`photo N source K earlier:
//!   ...`), and a raw dump of its title memory at the item and when the
//!   copy has run (`photo-N-fF-item-source-K.bin` with a `.txt`). Sources
//!   are candidates from then on ([`Why::Source`]), and title memory read
//!   or written over them is kept (`crate::texevents`' reads of a placed
//!   view's levels say so).
//!
//! - The barriers (VIllow 25/12/2026, `crate::itemcopy`: the broken rows are
//!   the photo texture's own compressed blocks read raw, proven on the
//!   card). Each title barrier entry of a 960x536 2D host texture or of a
//!   photo's or source's host copy, and each global entry in the list of
//!   the last command that drew a 960x536 2D texture, as the host records
//!   it ([`barriers`]). At the copy into the block: the photo's host layout
//!   there, whether `LARP_ITEM_COPY_BARRIER` put a barrier before it, and
//!   its uses and barriers and its list's global barriers of that frame and
//!   the one before (`photo N at its copy: ...`, [`block_copy`]).
//! - The members the alias pool's layout puts over a source on the host
//!   (`crate::poolheap::over`): their writes of the last [`OVER_FRAMES`]
//!   frames with the source's own uses, by seq (`photo N source K over:
//!   ...`).
//!
//! Not seen: textures and buffers a shader reaches by index in the view heap
//! without a table (`draw.rs` `heap_buffers` brings buffer spans up to date,
//! said; a texture read so is not), uses a draw repeats in one list with the
//! same bindings (the list's first use is said: `HostList::uses` notes only
//! a change, `draw.rs`'s steady views and noted targets skip the rest), a
//! mesh batch flushed later (said with no draw around it), and the title's
//! CPU reads of the block (a readback buffer: no guard, no fault).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::panic::Location;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::core::Interface;

use crate::host::HostList;
use crate::object::This;
use crate::resource::ResourceDesc;

/// Ranges watched at once.
pub(crate) const RANGES: usize = 4;
/// Frames an episode lasts from its item.
pub(crate) const WINDOW: u64 = 600;
/// Lines said per episode.
pub(crate) const LINES: u32 = 400;
/// Lines said in all.
pub(crate) const ALL_LINES: u32 = 4000;
/// Accesses kept outside an episode, said at the next item.
pub(crate) const RING: usize = 128;
/// Dumps written in all.
pub(crate) const DUMPS: u32 = 24;
/// Frames between two later dumps.
pub(crate) const EVERY: u64 = 30;
/// Frames the later dumps go on for.
pub(crate) const LATER: u64 = 150;
/// The least item that is watched (the thumbnails are 536x536x4).
pub(crate) const LEAST: u64 = 1 << 20;
/// List numbers kept for the send and run lines.
const LISTS: usize = 256;
/// Send, run and copy lines said in all.
const EVENTS: u32 = 2000;
/// Entries kept from the start of candidates' uses, host copies made and
/// title objects made or released.
pub(crate) const MARKS: usize = 16_384;
/// Entries kept from the start of GPU writes by address of [`LARGE`] bytes
/// or more.
pub(crate) const WRITES: usize = 65_536;
/// The least write by address kept.
pub(crate) const LARGE: u64 = 64 << 10;
/// Frames before an item whose entries are looked at.
pub(crate) const BACK: u64 = 120;
/// Earlier entries said per photo.
pub(crate) const EARLIER_LINES: usize = 600;
/// Earlier photos remembered for the candidate test.
pub(crate) const PAST: usize = 16;
/// The phone photo's width and height.
pub(crate) const PHOTO_WIDTH: u64 = 960;
pub(crate) const PHOTO_HEIGHT: u32 = 536;
/// Title objects and host copies remembered with the address each was last
/// at.
const KNOWN: usize = 4096;
/// Entries kept from the start of the views and uses of the commands that
/// wrote a 960x536 2D texture, and of their lists before them.
pub(crate) const FEEDS: usize = 16_384;
/// Views and uses held on a recording thread until a command writes a
/// 960x536 2D texture.
pub(crate) const RECENT_HELD: usize = 96;
/// Sources remembered (textures and placed views photos' draws read).
pub(crate) const SOURCES: usize = 16;
/// Sources taken per photo.
pub(crate) const SOURCES_PER_PHOTO: usize = 6;
/// Earlier entries said per source.
pub(crate) const SOURCE_LINES: usize = 300;
/// Entries said of a photo's draw and of its list before it.
pub(crate) const DRAW_LINES: usize = 64;
/// The most bytes of a source's title memory dumped.
pub(crate) const SOURCE_BYTES: u64 = 16 << 20;
/// Source dumps written in all.
pub(crate) const SOURCE_DUMPS: u32 = 32;

/// Ranges watched, and [`FROM_START`] once the switch is seen on: 0 with the
/// switch off, so every hook returns at once.
static ARMED: AtomicUsize = AtomicUsize::new(0);
/// [`ARMED`]'s bit for the rings kept from the start.
const FROM_START: usize = 1 << (usize::BITS - 1);
/// Whether the switch was looked at (the first frame).
static CHECKED: AtomicBool = AtomicBool::new(false);
/// Earlier photos, for the hooks' candidate test without a lock: slots
/// filled, title objects, host copies, console ranges.
static PAST_COUNT: AtomicUsize = AtomicUsize::new(0);
static PAST_OBJECTS: [AtomicUsize; PAST] = [const { AtomicUsize::new(0) }; PAST];
static PAST_HOSTS: [AtomicUsize; PAST] = [const { AtomicUsize::new(0) }; PAST];
static PAST_RANGES: [[AtomicU64; 2]; PAST] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; PAST];
/// The sources of photos' draws, likewise: slots filled (the next slot
/// is the count's rest), title objects, host copies, console ranges.
static SOURCE_COUNT: AtomicUsize = AtomicUsize::new(0);
static SOURCE_NEXT: AtomicUsize = AtomicUsize::new(0);
static SOURCE_OBJECTS: [AtomicUsize; SOURCES] = [const { AtomicUsize::new(0) }; SOURCES];
static SOURCE_HOSTS: [AtomicUsize; SOURCES] = [const { AtomicUsize::new(0) }; SOURCES];
static SOURCE_RANGES: [[AtomicU64; 2]; SOURCES] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; SOURCES];
/// The commands recorded, numbered across threads (a draw, dispatch,
/// clear or execution: [`command`] with a pipeline).
static SERIAL: AtomicU64 = AtomicU64::new(0);
/// The rings kept from the start (none with the switch off).
static EARLY: Mutex<Option<Early>> = Mutex::new(None);
/// The ranges' bounds, start and end (equal: free), for the hooks' test
/// without the lock.
static BOUNDS: [[AtomicU64; 2]; RANGES] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; RANGES];
/// The order of the accesses said, across threads.
static SEQ: AtomicU64 = AtomicU64::new(0);
static STATE: Mutex<State> = Mutex::new(State::new());

/// Whether a range is watched: the hooks' first and, with the switch off,
/// only test.
#[inline]
pub(crate) fn armed() -> bool {
    ARMED.load(Relaxed) != 0
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the rings are kept from the start.
#[inline]
fn from_start() -> bool {
    ARMED.load(Relaxed) & FROM_START != 0
}

fn early() -> std::sync::MutexGuard<'static, Option<Early>> {
    EARLY.lock().unwrap_or_else(|e| e.into_inner())
}

/// The switch looked at once: on, the rings are kept from now on.
#[cold]
fn check_switch() {
    if !CHECKED.swap(true, Relaxed) && crate::poolheap::photo_trace() {
        start();
    }
}

/// The rings made and kept from now on.
#[cold]
fn start() {
    {
        let mut e = early();
        if e.is_none() {
            *e = Some(Early::new());
        }
    }
    // Under the state's lock, as `publish` stores the ranges' count.
    let s = state();
    let was = ARMED.fetch_or(FROM_START, Relaxed);
    drop(s);
    if was & FROM_START == 0 {
        tracing::info!(
            "photo watch: kept from the start: the last {MARKS} uses of candidates (960x536 2D textures, the title \
             objects and host copies of earlier photos, textures over their memory), host copies and title objects \
             made or released, and the last {WRITES} GPU writes by address of {LARGE} bytes or more; said for the \
             last {BACK} frames at each photo's item (`photo watch: photo N earlier: ...`)"
        );
    }
}

// ----- Pure helpers -----

/// Of the bytes `[from, to)`, those inside `[start, end)` (a texture's rows of
/// `pitch` bytes from `start`): their offsets from `start` and the rows they
/// touch, first and last. `None` if they do not meet.
pub(crate) fn rows_of(start: u64, end: u64, pitch: u64, from: u64, to: u64) -> Option<(u64, u64, u64, u64)> {
    let (a, b) = (from.max(start), to.min(end));
    if a >= b || pitch == 0 {
        return None;
    }
    let (a, b) = (a - start, b - start);
    Some((a, b, a / pitch, (b - 1) / pitch))
}

/// A dump's file name without its extension: the photo's number, the frame
/// and the stage.
pub(crate) fn dump_name(nth: u32, frame: u64, stage: &str) -> String {
    format!("photo-{nth}-f{frame}-{stage}")
}

/// What is left of a cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Budget(pub(crate) u32);

impl Budget {
    /// One taken, if one is left.
    pub(crate) fn take(&mut self) -> bool {
        let left = self.0 > 0;
        self.0 = self.0.saturating_sub(left.into());
        left
    }
}

/// `rows` rows of `row` bytes, each at `pitch` bytes in `bytes`, packed one
/// after the other (a row cut where `bytes` ends; nothing past it).
pub(crate) fn pack_rows(bytes: &[u8], pitch: usize, row: usize, rows: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(row * rows);
    for r in 0..rows {
        let at = r * pitch;
        if at >= bytes.len() {
            break;
        }
        out.extend_from_slice(&bytes[at..(at + row).min(bytes.len())]);
    }
    out
}

/// A legacy state a texture use needs, in words, and whether it writes.
pub(crate) fn state_words(wanted: u32) -> (&'static str, bool) {
    match wanted {
        0x4 => ("render target", true),
        0x8 => ("unordered access", true),
        0x10 => ("depth write", true),
        0x20 => ("depth read", false),
        0x40 | 0x80 | 0xC0 => ("shader read", false),
        0x400 => ("copy destination", true),
        0x800 => ("copy source", false),
        0x1000 => ("resolve destination", true),
        0x2000 => ("resolve source", false),
        w if w & (0x4 | 0x8 | 0x10 | 0x400 | 0x1000) != 0 => ("a use that writes", true),
        _ => ("a use that reads", false),
    }
}

/// A source path's file name.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Why a texture is a candidate ([`candidate`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// A 2D texture of the photo's size, any format.
    Shape,
    /// The title object of an earlier photo.
    Object,
    /// The host copy of an earlier photo.
    Host,
    /// Its console memory meets an earlier photo's.
    Range,
    /// A source of an earlier photo's draw: its title object, host copy,
    /// or over its memory.
    Source,
    /// A view or use of a command that wrote a 960x536 2D texture, or of
    /// its list before it.
    Feeds,
}

impl Why {
    fn words(self) -> &'static str {
        match self {
            Why::Shape => "a 960x536 2D texture",
            Why::Object => "the title object of an earlier photo",
            Why::Host => "the host copy of an earlier photo",
            Why::Range => "over an earlier photo's memory",
            Why::Source => "a source of an earlier photo's draw, or over its memory",
            Why::Feeds => "a view or use of a command that wrote a 960x536 2D texture",
        }
    }
}

/// Earlier photos, as the candidate test takes them.
pub(crate) struct Past<'a> {
    pub(crate) objects: &'a [usize],
    pub(crate) hosts: &'a [usize],
    pub(crate) ranges: &'a [(u64, u64)],
}

/// Whether a texture is a candidate, and why: a 2D texture (`two_d`) of
/// `width` x `height` the photo's size, or title object `object` or host
/// copy `host` one of an earlier photo's, or console memory `range` meeting
/// an earlier photo's.
pub(crate) fn candidate(
    two_d: bool,
    width: u64,
    height: u32,
    object: usize,
    host: usize,
    range: Option<(u64, u64)>,
    past: &Past<'_>,
) -> Option<Why> {
    if two_d && width == PHOTO_WIDTH && height == PHOTO_HEIGHT {
        return Some(Why::Shape);
    }
    if object != 0 && past.objects.contains(&object) {
        return Some(Why::Object);
    }
    if host != 0 && past.hosts.contains(&host) {
        return Some(Why::Host);
    }
    let (from, to) = range?;
    past.ranges.iter().any(|&(s, e)| s < e && from < e && s < to).then_some(Why::Range)
}

/// Why an earlier entry is said at an item over `[start, end)` with title
/// object `object` and host copy `host` (0: none), if it is: one from frame
/// `since` on that used the host copy or the object, or lies over the
/// memory.
pub(crate) fn chosen(e: &Entry, start: u64, end: u64, object: usize, host: usize, since: u64) -> Option<&'static str> {
    if e.frame < since {
        return None;
    }
    if host != 0 && e.host == host {
        return Some("its host copy");
    }
    if object != 0 && e.object == object {
        return Some("its title object");
    }
    if e.from < e.to && e.from < end && start < e.to {
        return Some(if e.write { "wrote over its memory" } else { "lies over its memory" });
    }
    None
}

/// Of entries in order whose `important` flags are given, the indexes said
/// with a cap of `cap`, in order: every important one (the last `cap` of
/// them if more), then the last others the cap leaves room for.
pub(crate) fn pick(important: &[bool], cap: usize) -> Vec<usize> {
    if important.len() <= cap {
        return (0..important.len()).collect();
    }
    let firsts: Vec<usize> = (0..important.len()).filter(|&i| important[i]).collect();
    let mut out: Vec<usize> = firsts[firsts.len().saturating_sub(cap)..].to_vec();
    let room = cap - out.len();
    let others: Vec<usize> = (0..important.len()).filter(|&i| !important[i]).collect();
    out.extend_from_slice(&others[others.len().saturating_sub(room)..]);
    out.sort_unstable();
    out
}

/// `item` at the end of `ring`, the oldest going when it holds `cap`.
pub(crate) fn keep<T>(ring: &mut VecDeque<T>, cap: usize, item: T) {
    while ring.len() >= cap.max(1) {
        ring.pop_front();
    }
    ring.push_back(item);
}

/// Notes that `key` (0: none) is at `address`: the other address it was at
/// before, if any. Forgets all when [`KNOWN`] are held.
pub(crate) fn remember(map: &mut HashMap<usize, u64>, key: usize, address: u64) -> Option<u64> {
    if key == 0 || address == 0 {
        return None;
    }
    if map.len() >= KNOWN && !map.contains_key(&key) {
        map.clear();
    }
    map.insert(key, address).filter(|&was| was != address)
}

/// The command around an entry, in words.
fn context_of(kind: &str, pipeline: usize, programs: Option<&str>) -> String {
    if kind.is_empty() {
        "outside a draw or dispatch".to_owned()
    } else if pipeline == 0 {
        format!("in a {kind} with no pipeline")
    } else {
        format!("in a {kind} of pipeline {pipeline:#x} ({})", programs.unwrap_or("?"))
    }
}

// ----- The state -----

/// The item's block, as the watch knows it.
struct Block {
    /// Where it is mapped (its address, the title's CPU source).
    data: usize,
    pitch: u32,
    rows: u32,
    /// Bytes of a row of texels.
    row: u32,
    /// The lists its copy is recorded in, not yet run: number, frame.
    lists: Vec<(u64, u64)>,
    freed: bool,
}

/// A watched range.
struct Watched {
    start: u64,
    end: u64,
    /// Console bytes a row (the plain layout's row pitch).
    pitch: u64,
    swizzle: u32,
    width: u32,
    height: u32,
    format: u32,
    texture: usize,
    /// The photo's number (items over watched ranges since the start).
    nth: u32,
    /// The frame its episode ends after.
    live_until: u64,
    lines: u32,
    ended_said: bool,
    /// Accesses outside an episode, oldest first.
    ring: VecDeque<String>,
    block: Option<Block>,
    /// The later dumps count from this frame (the item's, then its copy's
    /// run).
    later_from: u64,
    later_done: u32,
    ran_seen: bool,
    /// The sources of its draw, dumped again when the copy has run.
    sources: Vec<SourceDump>,
}

/// A source's title memory to dump: its number for the photo, where, how
/// many bytes, and the words of its sidecar.
#[derive(Clone)]
struct SourceDump {
    k: usize,
    from: u64,
    len: u64,
    words: String,
}

struct State {
    watched: Vec<Watched>,
    photos: u32,
    lines: u32,
    /// Lists that touched a watched range in an episode, not yet run:
    /// number, frame.
    touched: Vec<(u64, u64)>,
    dumps: Budget,
    /// Send, run and copy lines left to say.
    events: Budget,
    /// Dumps whose memory could not be read, said once: photo, block (else
    /// title memory). Not tried again.
    unread: Vec<(u32, bool)>,
    /// Source dumps left to write.
    source_dumps: Budget,
}

impl State {
    const fn new() -> State {
        State {
            watched: Vec::new(),
            photos: 0,
            lines: 0,
            touched: Vec::new(),
            dumps: Budget(DUMPS),
            events: Budget(EVENTS),
            unread: Vec::new(),
            source_dumps: Budget(SOURCE_DUMPS),
        }
    }
}

/// Notes list `id` in `lists` (number, frame), forgetting entries older than
/// an episode when full (a list given back without running).
fn note_list(lists: &mut Vec<(u64, u64)>, id: u64, frame: u64) {
    if lists.iter().any(|&(l, _)| l == id) {
        return;
    }
    if lists.len() >= LISTS {
        lists.retain(|&(_, f)| frame.saturating_sub(f) < WINDOW);
    }
    if lists.len() < LISTS {
        lists.push((id, frame));
    }
}

/// Publishes the ranges' bounds for the hooks.
fn publish(watched: &[Watched]) {
    for (i, [start, end]) in BOUNDS.iter().enumerate() {
        let (s, e) = watched.get(i).map_or((0, 0), |w| (w.start, w.end));
        start.store(s, Relaxed);
        end.store(e, Relaxed);
    }
    ARMED.store(watched.len() | (ARMED.load(Relaxed) & FROM_START), Relaxed);
}

/// Whether `[from, to)` meets a watched range.
fn meets(from: u64, to: u64) -> bool {
    BOUNDS.iter().any(|[s, e]| {
        let (s, e) = (s.load(Relaxed), e.load(Relaxed));
        s < e && from < e && s < to
    })
}

/// Whether something starting at `from` could reach a watched range.
fn below_an_end(from: u64) -> bool {
    BOUNDS.iter().any(|[s, e]| {
        let (s, e) = (s.load(Relaxed), e.load(Relaxed));
        s < e && from < e
    })
}

// ----- The rings kept from the start -----

/// What an entry kept from the start is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// A texture use (`HostList::uses`).
    Use,
    /// A GPU write by address (`access` with a write).
    Write,
    /// A title texture object made (`crate::resource` `hand_out_resource`).
    ObjectMade,
    /// A title texture's host copy made (`crate::resource` `hosted`): the
    /// D3D12 resource, and whether it is placed in the alias pool's heap.
    HostMade { d3d: usize, pooled: bool },
    /// A title texture object released.
    ObjectGone,
    /// A view a command reads or writes through (`draw.rs` `readable`).
    View,
    /// A title barrier entry as the host records it (`crate::barriers`
    /// `title_groups`): of a candidate's host copy, or a global one in a
    /// list that just drew a 960x536 2D texture ([`barriers`]).
    Barrier,
}

/// An entry kept from the start.
#[derive(Clone)]
pub(crate) struct Entry {
    seq: u64,
    frame: u64,
    /// The host list's recording number (0: none, the layer after a
    /// submission).
    list: u64,
    event: Event,
    kind: &'static str,
    write: bool,
    /// The title range, `[from, to)` (equal: none).
    from: u64,
    to: u64,
    /// The title texture object and its host copy (0: none).
    object: usize,
    host: usize,
    desc: Option<ResourceDesc>,
    /// The command recorded around it, its title pipeline and programs.
    command: &'static str,
    pipeline: usize,
    programs: Option<Arc<str>>,
    /// Where the layer asked.
    at: Option<&'static Location<'static>>,
    /// Why a candidate (none: a large write).
    why: Option<Why>,
    /// The other title address its title object and its host copy were at
    /// before, if any.
    was: Option<u64>,
    host_was: Option<u64>,
    /// The command it was made in ([`SERIAL`]; 0: outside one).
    serial: u64,
    /// More words: a view's, said after the texture.
    note: Option<Arc<str>>,
    /// A view as the command had it, until its words are made ([`feed`]).
    view: Option<Arc<(larp_shader::ResourceType, crate::descriptor::View, Option<crate::descriptor::View>)>>,
}

impl Entry {
    /// An entry with nothing but its place and what it touched.
    fn bare(frame: u64, list: u64, event: Event, kind: &'static str, write: bool, from: u64, to: u64) -> Entry {
        Entry {
            seq: 0,
            frame,
            list,
            event,
            kind,
            write,
            from,
            to,
            object: 0,
            host: 0,
            desc: None,
            command: "",
            pipeline: 0,
            programs: None,
            at: None,
            why: None,
            was: None,
            host_was: None,
            serial: 0,
            note: None,
            view: None,
        }
    }

    /// Whether it is said before others when the cap is reached ([`pick`]):
    /// a write, or an object's or host copy's making or end.
    fn important(&self) -> bool {
        self.write || !matches!(self.event, Event::Use | Event::View)
    }
}

/// An earlier photo.
struct PastPhoto {
    nth: u32,
    object: usize,
    host: usize,
    start: u64,
    end: u64,
}

/// The rings kept from the start.
struct Early {
    marks: VecDeque<Entry>,
    writes: VecDeque<Entry>,
    /// Candidates' title objects and host copies: the address each was last
    /// at.
    objects: HashMap<usize, u64>,
    hosts: HashMap<usize, u64>,
    photos: VecDeque<PastPhoto>,
    /// Views and uses of the commands that wrote a 960x536 2D texture, and
    /// of their lists before them ([`feed`]).
    feeds: VecDeque<Entry>,
}

impl Early {
    fn new() -> Early {
        Early {
            marks: VecDeque::with_capacity(MARKS),
            writes: VecDeque::with_capacity(WRITES),
            objects: HashMap::new(),
            hosts: HashMap::new(),
            photos: VecDeque::with_capacity(PAST),
            feeds: VecDeque::with_capacity(FEEDS),
        }
    }
}

/// Which ring an entry goes into.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ring {
    Marks,
    Writes,
    Feeds,
}

const _: () = assert!(SOURCES <= PAST);

/// The earlier photos as the hooks read them, without a lock.
struct PastNow {
    n: usize,
    objects: [usize; PAST],
    hosts: [usize; PAST],
    ranges: [(u64, u64); PAST],
}

impl PastNow {
    fn none() -> PastNow {
        PastNow { n: 0, objects: [0; PAST], hosts: [0; PAST], ranges: [(0, 0); PAST] }
    }

    fn load() -> PastNow {
        PastNow::load_from(PAST_COUNT.load(Relaxed), &PAST_OBJECTS, &PAST_HOSTS, &PAST_RANGES)
    }

    /// The sources of earlier photos' draws, as [`PastNow::load`] takes the
    /// photos.
    fn sources() -> PastNow {
        PastNow::load_from(SOURCE_COUNT.load(Relaxed), &SOURCE_OBJECTS, &SOURCE_HOSTS, &SOURCE_RANGES)
    }

    fn load_from(count: usize, objects: &[AtomicUsize], hosts: &[AtomicUsize], ranges: &[[AtomicU64; 2]]) -> PastNow {
        let n = count.min(PAST).min(objects.len());
        let mut p = PastNow { n, ..PastNow::none() };
        for i in 0..n {
            p.objects[i] = objects[i].load(Relaxed);
            p.hosts[i] = hosts[i].load(Relaxed);
            p.ranges[i] = (ranges[i][0].load(Relaxed), ranges[i][1].load(Relaxed));
        }
        p
    }

    /// Whether `[from, to)` meets one of the ranges.
    fn meets(&self, from: u64, to: u64) -> bool {
        self.view().ranges.iter().any(|&(s, e)| s < e && from < e && s < to)
    }

    fn view(&self) -> Past<'_> {
        Past { objects: &self.objects[..self.n], hosts: &self.hosts[..self.n], ranges: &self.ranges[..self.n] }
    }

    /// Whether title object `object` or host copy `host` is an earlier
    /// photo's.
    fn knows(&self, object: usize, host: usize) -> bool {
        let v = self.view();
        (object != 0 && v.objects.contains(&object)) || (host != 0 && v.hosts.contains(&host))
    }

    /// Whether something starting at `from` could reach an earlier photo's
    /// memory.
    fn below_an_end(&self, from: u64) -> bool {
        self.view().ranges.iter().any(|&(s, e)| s < e && from < e)
    }
}

thread_local! {
    /// The programs of the last title pipeline an entry named on this
    /// thread, and the frame: the pipeline is live while a command of it is
    /// recorded.
    static PROGRAMS: RefCell<(usize, u64, Option<Arc<str>>)> = const { RefCell::new((0, 0, None)) };
    /// The command being recorded on this thread ([`SERIAL`]; 0: none).
    static NOW: Cell<u64> = const { Cell::new(0) };
    /// Views and uses of the commands recorded on this thread, held until
    /// one writes a 960x536 2D texture ([`feed`]).
    static RECENT: RefCell<Recent> = const { RefCell::new(Recent { photo: 0, photo_list: 0, held: VecDeque::new() }) };
}

/// What a recording thread holds for [`feed`].
struct Recent {
    /// The last command that wrote a 960x536 2D texture: its views and uses
    /// go into the ring as they come.
    photo: u64,
    /// The host list it was recorded in: that list's global barriers are
    /// kept from then on ([`barriers`]).
    photo_list: u64,
    /// The last [`RECENT_HELD`] views and uses, oldest first.
    held: VecDeque<Entry>,
}

/// A view or use `e` of the command recorded on this thread: held, or into
/// the ring if the command wrote a 960x536 2D texture. `photo_write`: this
/// is that write; the command's views and uses held so far, and those of
/// its list before it, go into the ring with it.
fn feed(e: &Entry, photo_write: bool) {
    if e.serial == 0 {
        return;
    }
    let out: Vec<Entry> = RECENT.with_borrow_mut(|r| feed_step(r, e, photo_write));
    for mut e in out {
        e.why = e.why.or(Some(Why::Feeds));
        if let Some(view) = e.view.take() {
            e.note = Some(Arc::from(view_note(&view)));
        }
        put(e, Ring::Feeds);
    }
}

/// [`feed`]'s step on what a thread holds: the entries that go into the
/// ring now, oldest first.
fn feed_step(r: &mut Recent, e: &Entry, photo_write: bool) -> Vec<Entry> {
    if r.photo == e.serial {
        return vec![e.clone()];
    }
    if photo_write {
        r.photo = e.serial;
        r.photo_list = e.list;
        let (mine, rest): (VecDeque<Entry>, VecDeque<Entry>) =
            std::mem::take(&mut r.held).into_iter().partition(|h| h.list == e.list);
        r.held = rest;
        let mut out: Vec<Entry> = mine.into_iter().collect();
        out.push(e.clone());
        return out;
    }
    keep(&mut r.held, RECENT_HELD, e.clone());
    Vec::new()
}

/// Title pipeline `pipeline`'s programs in words, while a command of it is
/// recorded (`None`: no pipeline).
fn programs_of(pipeline: usize, frame: u64) -> Option<Arc<str>> {
    if pipeline == 0 {
        return None;
    }
    PROGRAMS.with_borrow_mut(|c| {
        if c.0 != pipeline || c.1 != frame || c.2.is_none() {
            *c = (pipeline, frame, Some(Arc::from(crate::pipeline::programs_words(pipeline as This))));
        }
        c.2.clone()
    })
}

/// An entry made now on this thread: its frame, list and the command around
/// it.
fn new_entry(
    list: Option<&HostList>,
    event: Event,
    kind: &'static str,
    write: bool,
    from: u64,
    to: u64,
    at: Option<&'static Location<'static>>,
) -> Entry {
    let frame = crate::frame::current();
    let (command, pipeline) = COMMAND.with(Cell::get);
    Entry {
        command,
        pipeline,
        programs: programs_of(pipeline, frame),
        at,
        serial: if command.is_empty() { 0 } else { NOW.get() },
        ..Entry::bare(frame, list.map_or(0, HostList::id), event, kind, write, from, to)
    }
}

/// `e` numbered and kept in `ring`; a candidate's title object and host
/// copy remembered at its address.
fn put(mut e: Entry, ring: Ring) {
    let mut g = early();
    let Some(early) = g.as_mut() else {
        return;
    };
    e.seq = SEQ.fetch_add(1, Relaxed) + 1;
    if ring == Ring::Marks {
        e.was = remember(&mut early.objects, e.object, e.from);
        e.host_was = remember(&mut early.hosts, e.host, e.from);
    }
    match ring {
        Ring::Marks => keep(&mut early.marks, MARKS, e),
        Ring::Writes => keep(&mut early.writes, WRITES, e),
        Ring::Feeds => keep(&mut early.feeds, FEEDS, e),
    }
}

/// A texture's bytes in console memory, by its description (cached on this
/// thread).
fn console_size(desc: &ResourceDesc) -> Option<u64> {
    let shape = crate::resource::size_key(desc);
    SIZES.with_borrow_mut(|sizes| {
        if sizes.len() > 4096 {
            sizes.clear();
        }
        *sizes.entry(shape).or_insert_with(|| crate::resource::console_bytes(desc))
    })
}

/// Whether title texture `object` (host copy `host`, 0: none) at title
/// `address` described by `desc` is a candidate: why, and its title range.
fn candidate_of(object: usize, host: usize, address: u64, desc: &ResourceDesc) -> Option<(Why, u64, u64)> {
    let (two_d, width, height) = crate::resource::plane(desc);
    let past = PastNow::load();
    let sources = PastNow::sources();
    let shape = two_d && width == PHOTO_WIDTH && height == PHOTO_HEIGHT;
    if !shape && past.n == 0 && sources.n == 0 {
        return None;
    }
    let range = console_size(desc).map(|size| (address, address.saturating_add(size.max(1))));
    let why = candidate(two_d, width, height, object, host, range, &past.view())
        .or_else(|| source_of(object, host, range, &sources))?;
    let (from, to) = range.unwrap_or((address, address));
    Some((why, from, to))
}

/// [`Why::Source`] if title object `object`, host copy `host` or console
/// memory `range` is a source's of an earlier photo's draw.
fn source_of(object: usize, host: usize, range: Option<(u64, u64)>, sources: &PastNow) -> Option<Why> {
    if sources.n == 0 {
        return None;
    }
    candidate(false, 0, 0, object, host, range, &sources.view()).map(|_| Why::Source)
}

/// Title texture object `object` at title `address`, described by `desc`,
/// was made (`crate::resource` `hand_out_resource`): kept if a candidate.
#[inline]
pub(crate) fn object_made(object: usize, address: u64, desc: &ResourceDesc) {
    if from_start() {
        object_event(object, address, desc, Event::ObjectMade);
    }
}

/// Title texture object `object` at title `address` is released
/// (`crate::resource`'s `Drop`): kept if a candidate.
#[inline]
pub(crate) fn object_gone(object: usize, address: u64, desc: &ResourceDesc) {
    if from_start() {
        object_event(object, address, desc, Event::ObjectGone);
    }
}

#[cold]
fn object_event(object: usize, address: u64, desc: &ResourceDesc, event: Event) {
    let Some((why, from, to)) = candidate_of(object, 0, address, desc) else {
        return;
    };
    let mut e = new_entry(None, event, "", false, from, to, None);
    e.object = object;
    e.desc = Some(*desc);
    e.why = Some(why);
    put(e, Ring::Marks);
}

/// Title texture `object` at title `address`, described by `desc`, got its
/// host copy `host` (the `Arc` a list holds), D3D12 resource `texture`
/// (`crate::resource` `hosted`): kept if a candidate. Every host copy is
/// made anew (committed, or placed in the alias pool's heap); a title object
/// made at the address another had, or at another address than its own
/// before, is said by the entries' `was`.
#[inline]
pub(crate) fn host_made(
    object: usize,
    address: u64,
    desc: &ResourceDesc,
    host: usize,
    texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
) {
    if from_start() {
        host_made_cold(object, address, desc, host, texture);
    }
}

#[cold]
fn host_made_cold(
    object: usize,
    address: u64,
    desc: &ResourceDesc,
    host: usize,
    texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
) {
    let Some((why, from, to)) = candidate_of(object, host, address, desc) else {
        return;
    };
    let event = Event::HostMade { d3d: texture.as_raw() as usize, pooled: crate::poolheap::pooled(texture) };
    let mut e = new_entry(None, event, "", false, from, to, None);
    e.object = object;
    e.host = host;
    e.desc = Some(*desc);
    e.why = Some(why);
    put(e, Ring::Marks);
}

/// A GPU write by address of [`LARGE`] bytes or more, kept.
#[cold]
fn large_write(list: Option<&HostList>, kind: &'static str, from: u64, to: u64, at: &'static Location<'static>) {
    put(new_entry(list, Event::Write, kind, true, from, to, Some(at)), Ring::Writes);
}

/// An earlier entry in words, for an item over `[start, end)` of rows of
/// `pitch` bytes; `why`: why it is said.
fn entry_words(e: &Entry, start: u64, end: u64, pitch: u64, why: &str) -> String {
    entry_words_of(e, (start, end, pitch), why, "the photo's")
}

/// [`entry_words`] over the memory of `whose` (the photo's, a source's).
fn entry_words_of(e: &Entry, (start, end, pitch): (u64, u64, u64), why: &str, whose: &str) -> String {
    let rw = if e.write { "WRITE" } else { "read" };
    let what = match e.event {
        Event::Use => format!("{} {rw}", e.kind),
        Event::Write => format!("{} {rw} by address", e.kind),
        Event::ObjectMade => "title texture object made".to_owned(),
        Event::HostMade { d3d, pooled } => format!(
            "host copy made (D3D12 resource {d3d:#x}, {})",
            if pooled { "placed in the alias pool's heap" } else { "memory of its own" }
        ),
        Event::ObjectGone => "title texture object released".to_owned(),
        Event::View => format!("{} ({})", e.kind, if e.write { "unordered, WRITES" } else { "read" }),
        Event::Barrier => e.kind.to_owned(),
    };
    let place = match rows_of(start, end, pitch, e.from, e.to) {
        Some((a, b, first, last)) => format!(
            " rows {first}..{last} (bytes {a:#x}..{b:#x} of {whose} memory, title {:#x}..{:#x})",
            e.from, e.to
        ),
        None if e.from < e.to => format!(" title {:#x}..{:#x} (not over {whose} memory)", e.from, e.to),
        None => String::new(),
    };
    let texture = if e.object != 0 || e.host != 0 {
        format!(
            " of texture {:#x} host copy {:#x}{}",
            e.object,
            e.host,
            e.desc.as_ref().map(|d| format!(" ({})", crate::resource::desc_words(d))).unwrap_or_default()
        )
    } else {
        String::new()
    };
    let mut was = String::new();
    if let Some(a) = e.was {
        was.push_str(&format!(" (its title object was at {a:#x} before)"));
    }
    if let Some(a) = e.host_was {
        was.push_str(&format!(" (its host copy was at {a:#x} before)"));
    }
    let kept = e.why.map(|w| format!(" [kept as {}]", w.words())).unwrap_or_default();
    let note = e.note.as_deref().map(|n| format!(" {{{n}}}")).unwrap_or_default();
    let context = context_of(e.command, e.pipeline, e.programs.as_deref());
    let at = e.at.map(|l| format!(", asked at {}:{}", file_name(l.file()), l.line())).unwrap_or_default();
    let command = if e.serial != 0 { format!(" command {}", e.serial) } else { String::new() };
    format!(
        "f{} seq {} list {}{command} {what}{place}{texture}{note}{was}{kept}: {why}; {context}{at}",
        e.frame, e.seq, e.list
    )
}

/// At photo `nth`'s item at `frame` over `[start, end)` (rows of `pitch`
/// bytes), title object `object` and host copy `host`: the earlier entries
/// said, and the photo remembered for the candidate test. Then its draw's
/// views and uses and their sources ([`draw_sources`]), returned for the
/// dumps.
fn earlier(
    nth: u32,
    frame: u64,
    (start, end, pitch): (u64, u64, u64),
    object: usize,
    host: usize,
    d3d: usize,
    pooled: bool,
) -> Vec<SourceDump> {
    let since = frame.saturating_sub(BACK);
    let (lines, chosen_n, marks, writes, same) = {
        let mut g = early();
        let Some(early) = g.as_mut() else {
            return Vec::new();
        };
        let mut picked: Vec<(&Entry, &'static str)> = early
            .marks
            .iter()
            .chain(early.writes.iter())
            .filter_map(|e| chosen(e, start, end, object, host, since).map(|why| (e, why)))
            .collect();
        picked.sort_by_key(|(e, _)| e.seq);
        let important: Vec<bool> = picked.iter().map(|(e, _)| e.important()).collect();
        let lines: Vec<String> = pick(&important, EARLIER_LINES)
            .into_iter()
            .map(|i| entry_words(picked[i].0, start, end, pitch, picked[i].1))
            .collect();
        let chosen_n = picked.len();
        let same: Vec<String> = early
            .photos
            .iter()
            .filter_map(|p| {
                let what = match (object != 0 && p.object == object, host != 0 && p.host == host) {
                    (true, true) => "its title object and host copy",
                    (true, false) => "its title object",
                    (false, true) => "its host copy",
                    (false, false) => return None,
                };
                Some(format!("photo {} at {:#x}..{:#x} had {what}", p.nth, p.start, p.end))
            })
            .collect();
        let (marks, writes) = (early.marks.len(), early.writes.len());
        // Remembered for the candidate test.
        let slot = (nth as usize).wrapping_sub(1) % PAST;
        PAST_OBJECTS[slot].store(object, Relaxed);
        PAST_HOSTS[slot].store(host, Relaxed);
        PAST_RANGES[slot][0].store(start, Relaxed);
        PAST_RANGES[slot][1].store(end, Relaxed);
        PAST_COUNT.fetch_max((slot + 1).min(PAST), Relaxed);
        keep(&mut early.photos, PAST, PastPhoto { nth, object, host, start, end });
        (lines, chosen_n, marks, writes, same)
    };
    tracing::info!(
        "photo watch: photo {nth}: title object {object:#x}, host copy {host:#x} (D3D12 resource {d3d:#x}, {}); {}",
        if pooled { "placed in the alias pool's heap" } else { "memory of its own" },
        if same.is_empty() { "no earlier photo had the same title object or host copy".to_owned() } else { same.join("; ") }
    );
    tracing::info!(
        "photo watch: photo {nth}: {chosen_n} entries kept from f{since} (the last {BACK} frames; {marks} candidate \
         entries and {writes} large writes kept in all) used its host copy or title object, lie over its memory or \
         wrote over it; {} said, oldest first{}",
        lines.len(),
        if lines.len() < chosen_n { " (writes, makings and releases first, then the latest reads)" } else { "" }
    );
    for line in lines {
        tracing::info!("photo watch: photo {nth} earlier: {line}");
    }
    draw_sources(nth, since, (start, end, pitch), object, host)
}

/// Frames back whose writes of members over a source are said.
pub(crate) const OVER_FRAMES: u64 = 4;
/// Lines said of them per source.
pub(crate) const OVER_LINES: usize = 120;

/// The current frame (the trace's).
fn frame_now() -> u64 {
    crate::frame::current()
}

/// For a source over `[from, to)` (title object `object`, host copy `host`)
/// with the members `members` over it on the host (title ranges): the range
/// an entry touches if it is said among their writes: a write over a
/// member's title memory, or any use of the source itself.
pub(crate) fn over_member(
    e: &Entry,
    members: &[(usize, usize)],
    (from, to): (u64, u64),
    object: usize,
    host: usize,
) -> Option<(u64, u64)> {
    let ours = (host != 0 && e.host == host) || (object != 0 && e.object == object);
    if ours && matches!(e.event, Event::Use | Event::Barrier) {
        return Some((from, to));
    }
    if !e.write || e.from >= e.to {
        return None;
    }
    members
        .iter()
        .map(|&(a, b)| (a as u64, b as u64))
        .find(|&(a, b)| e.from < b && a < e.to)
}

/// A texture or placed view a photo's draw read: what it is, its title
/// range and the console bytes of its rows.
struct Found {
    object: usize,
    host: usize,
    from: u64,
    to: u64,
    pitch: u64,
    words: String,
}

/// The commands that wrote photo `nth` (over `[start, end)`, rows of
/// `pitch` bytes, title object `object`, host copy `host`) from frame
/// `since` on, the last two: their
/// views and uses, the views and uses of their lists before them, and the
/// textures and placed views they read (sources): each said with its host
/// placement and the entries over it, and remembered as a candidate. The
/// sources' title memory to dump.
fn draw_sources(
    nth: u32,
    since: u64,
    (start, end, pitch): (u64, u64, u64),
    object: usize,
    host: usize,
) -> Vec<SourceDump> {
    let (draw, before, found, serials) = {
        let mut g = early();
        let Some(early) = g.as_mut() else {
            return Vec::new();
        };
        let ours = |e: &Entry| (host != 0 && e.host == host) || (object != 0 && e.object == object);
        // The photo's writes in a command: (command, list, seq).
        let mut writes: Vec<(u64, u64, u64)> = early
            .marks
            .iter()
            .chain(early.feeds.iter())
            .filter(|e| e.frame >= since && e.serial != 0 && e.write && e.event == Event::Use && ours(e))
            .map(|e| (e.serial, e.list, e.seq))
            .collect();
        writes.sort_by_key(|w| w.2);
        writes.dedup_by_key(|w| w.0);
        let writes = writes[writes.len().saturating_sub(2)..].to_vec();
        let serials: Vec<u64> = writes.iter().map(|w| w.0).collect();
        let mut draw: Vec<&Entry> = early.feeds.iter().filter(|e| serials.contains(&e.serial)).collect();
        draw.sort_by_key(|e| e.seq);
        draw.dedup_by_key(|e| e.seq);
        let mut before: Vec<&Entry> = early
            .feeds
            .iter()
            .filter(|e| {
                e.frame >= since
                    && !serials.contains(&e.serial)
                    && writes.iter().any(|&(_, list, seq)| list != 0 && e.list == list && e.seq < seq)
            })
            .collect();
        before.sort_by_key(|e| e.seq);
        before.dedup_by_key(|e| e.seq);
        let before = before[before.len().saturating_sub(DRAW_LINES)..].to_vec();
        // Its sources: what the draw read, else what its list read before
        // it (a view a draw repeats with the same bindings is noted once).
        let read = |e: &&Entry| !ours(e) && e.from < e.to && !e.write && e.kind != "constant buffer view";
        let mut candidates: Vec<&Entry> = draw.iter().copied().filter(read).collect();
        if candidates.is_empty() {
            candidates = before.iter().rev().copied().filter(read).collect();
        }
        let mut found: Vec<Found> = Vec::new();
        for e in candidates {
            if found.len() >= SOURCES_PER_PHOTO {
                break;
            }
            if found.iter().any(|f| f.from == e.from && f.to == e.to && f.object == e.object) {
                continue;
            }
            let pitch = e
                .desc
                .as_ref()
                .and_then(crate::resource::swizzle_and_pitch)
                .map_or(0, |(_, pitch)| pitch);
            let swizzle = e.desc.as_ref().and_then(crate::resource::swizzle_and_pitch).map(|(s, _)| s);
            found.push(Found {
                object: e.object,
                host: e.host,
                from: e.from,
                to: e.to,
                pitch,
                words: format!(
                    "{}{}{}{}{}",
                    e.kind,
                    if e.object != 0 || e.host != 0 {
                        format!(" of texture {:#x} host copy {:#x}", e.object, e.host)
                    } else {
                        String::new()
                    },
                    e.desc.as_ref().map(|d| format!(" ({})", crate::resource::desc_words(d))).unwrap_or_default(),
                    swizzle.map(|s| format!(" console swizzle {s}, rows of {pitch} bytes")).unwrap_or_default(),
                    e.note.as_deref().map(|n| format!(" {{{n}}}")).unwrap_or_default()
                ),
            });
        }
        let words = |e: &&Entry, why: &str| entry_words_of(e, (start, end, pitch), why, "the photo's");
        let draw: Vec<String> = draw.iter().take(DRAW_LINES).map(|e| words(e, "its draw")).collect();
        let before: Vec<String> = before.iter().map(|e| words(e, "before its draw in its list")).collect();
        (draw, before, found, serials)
    };
    tracing::info!(
        "photo watch: photo {nth}: the commands that wrote it (the last two from f{since}): {serials:?}; {} of their \
         views and uses kept, {} of their lists' before them; {} source(s) (textures and placed views read)",
        draw.len(),
        before.len(),
        found.len()
    );
    for line in draw {
        tracing::info!("photo watch: photo {nth} draw: {line}");
    }
    for line in before {
        tracing::info!("photo watch: photo {nth} before its draw: {line}");
    }
    let mut dumps = Vec::new();
    for (k, f) in found.iter().enumerate() {
        // Remembered for the candidate test, in turn.
        let slot = SOURCE_NEXT.fetch_add(1, Relaxed) % SOURCES;
        SOURCE_OBJECTS[slot].store(f.object, Relaxed);
        SOURCE_HOSTS[slot].store(f.host, Relaxed);
        SOURCE_RANGES[slot][0].store(f.from, Relaxed);
        SOURCE_RANGES[slot][1].store(f.to, Relaxed);
        SOURCE_COUNT.fetch_max(slot + 1, Relaxed);
        let placement = crate::poolheap::describe(f.from as usize)
            .unwrap_or_else(|| "not a member of the alias pool's shared layout (memory of its own)".to_owned());
        tracing::info!(
            "photo watch: photo {nth} source {k}: {} at title {:#x}..{:#x}; host: {placement}",
            f.words,
            f.from,
            f.to
        );
        let lines: Vec<String> = {
            let g = early();
            let Some(early) = g.as_ref() else {
                break;
            };
            let mut picked: Vec<(&Entry, &'static str)> = early
                .marks
                .iter()
                .chain(early.writes.iter())
                .chain(early.feeds.iter().filter(|e| !serials.contains(&e.serial)))
                .filter_map(|e| chosen(e, f.from, f.to, f.object, f.host, since).map(|why| (e, why)))
                .collect();
            picked.sort_by_key(|(e, _)| e.seq);
            picked.dedup_by_key(|(e, _)| e.seq);
            let important: Vec<bool> = picked.iter().map(|(e, _)| e.important()).collect();
            pick(&important, SOURCE_LINES)
                .into_iter()
                .map(|i| entry_words_of(picked[i].0, (f.from, f.to, f.pitch), picked[i].1, "the source's"))
                .collect()
        };
        tracing::info!(
            "photo watch: photo {nth} source {k}: {} entries kept from f{since} over its memory, title object or host \
             copy, oldest first",
            lines.len()
        );
        for line in lines {
            tracing::info!("photo watch: photo {nth} source {k} earlier: {line}");
        }
        // The members over it on the host (the alias pool's layout): their
        // writes of the last [`OVER_FRAMES`] frames, with the source's own
        // uses, by seq, so a member written between the source's write and
        // its read shows (VIllow 25/12/2026).
        let members = crate::poolheap::over(f.from as usize);
        if !members.is_empty() {
            let lines: Vec<String> = {
                let g = early();
                let Some(early) = g.as_ref() else {
                    break;
                };
                let recent = frame_now().saturating_sub(OVER_FRAMES);
                let mut picked: Vec<(&Entry, String)> = early
                    .marks
                    .iter()
                    .chain(early.writes.iter())
                    .chain(early.feeds.iter())
                    .filter(|e| e.frame >= recent)
                    .filter_map(|e| {
                        over_member(e, &members, (f.from, f.to), f.object, f.host).map(|(a, b)| {
                            let whose = if (a, b) == (f.from, f.to) { "the source" } else { "a member over it" };
                            (e, entry_words_of(e, (a, b, 0), "on the host over the source", whose))
                        })
                    })
                    .collect();
                picked.sort_by_key(|(e, _)| e.seq);
                picked.dedup_by_key(|(e, _)| e.seq);
                let from = picked.len().saturating_sub(OVER_LINES);
                picked.drain(from..).map(|(_, w)| w).collect()
            };
            tracing::info!(
                "photo watch: photo {nth} source {k}: {} member(s) over it on the host; their writes and the source's \
                 uses of the last {OVER_FRAMES} frames, {} said, oldest first",
                members.len(),
                lines.len()
            );
            for line in lines {
                tracing::info!("photo watch: photo {nth} source {k} over: {line}");
            }
        }
        let len = (f.to - f.from).min(SOURCE_BYTES);
        dumps.push(SourceDump {
            k,
            from: f.from,
            len,
            words: format!("{}\r\nhost={placement}\r\ntitle_range={:#x}..{:#x}\r\n", f.words, f.from, f.to),
        });
    }
    dumps
}

// ----- What the recording thread is doing -----

thread_local! {
    /// The command being recorded on this thread: its kind and title
    /// pipeline ("" outside one).
    static COMMAND: Cell<(&'static str, usize)> = const { Cell::new(("", 0)) };
    /// The console bytes of texture descriptions (`crate::resource::size_key`).
    static SIZES: RefCell<HashMap<[u64; 4], Option<u64>>> = RefCell::new(HashMap::new());
}

/// The command a list records on this thread, for the lines said meanwhile
/// ([`command`]); the one before it comes back when it goes.
pub(crate) struct Command(Option<((&'static str, usize), u64)>);

impl Drop for Command {
    fn drop(&mut self) {
        if let Some((was, serial)) = self.0 {
            COMMAND.with(|c| c.set(was));
            NOW.set(serial);
        }
    }
}

/// A command of kind `kind` with title pipeline `pipeline` (`None`: the one
/// of the command around it) is being recorded on this thread. Nothing with
/// no range watched. One with a pipeline (or `Some(0)`) is numbered anew
/// ([`SERIAL`]); one inside it is its part.
#[inline]
pub(crate) fn command(kind: &'static str, pipeline: Option<usize>) -> Command {
    if !armed() {
        return Command(None);
    }
    let serial = NOW.get();
    if pipeline.is_some() {
        NOW.set(SERIAL.fetch_add(1, Relaxed) + 1);
    }
    Command(Some((
        COMMAND.with(|c| {
            let was = c.get();
            c.replace((kind, pipeline.unwrap_or(was.1)))
        }),
        serial,
    )))
}

/// The command around a line, in words.
fn context_words() -> String {
    let (kind, pipeline) = COMMAND.with(Cell::get);
    if kind.is_empty() {
        return "outside a draw or dispatch".to_owned();
    }
    if pipeline == 0 {
        return format!("in a {kind} with no pipeline");
    }
    format!(
        "in a {kind} of pipeline {pipeline:#x} ({})",
        crate::pipeline::programs_words(pipeline as This)
    )
}

// ----- The hooks -----

/// A GPU access the layer sees: `len` bytes at title address `from`,
/// written or read, by `list` (none: the layer after a submission), of kind
/// `kind`, `what` saying more. Said or kept in the ring where it meets a
/// watched range; a write of [`LARGE`] bytes or more is kept from the start
/// with where it was asked (the caller).
#[inline]
#[track_caller]
pub(crate) fn access(
    list: Option<&HostList>,
    kind: &'static str,
    write: bool,
    from: u64,
    len: u64,
    what: impl FnOnce() -> String,
) {
    if armed() {
        access_at(list, kind, write, from, len, Location::caller(), what);
    }
}

/// [`access`], asked at `at`.
#[inline]
fn access_at(
    list: Option<&HostList>,
    kind: &'static str,
    write: bool,
    from: u64,
    len: u64,
    at: &'static Location<'static>,
    what: impl FnOnce() -> String,
) {
    let to = from.saturating_add(len.max(1));
    if meets(from, to) {
        access_cold(list, kind, write, from, to, what());
    }
    if write && len >= LARGE && from_start() {
        large_write(list, kind, from, to, at);
    } else if from_start() && SOURCE_COUNT.load(Relaxed) != 0 && PastNow::sources().meets(from, to) {
        // Over a source of an earlier photo's draw: kept whatever its size.
        let mut e = new_entry(list, Event::Write, kind, write, from, to, Some(at));
        e.why = Some(Why::Source);
        put(e, Ring::Marks);
    }
}

#[cold]
fn access_cold(list: Option<&HostList>, kind: &str, write: bool, from: u64, to: u64, what: String) {
    let frame = crate::frame::current();
    let id = list.map_or(0, HostList::id);
    let context = context_words();
    let rw = if write { "WRITE" } else { "read" };
    let mut s = state();
    let seq = SEQ.fetch_add(1, Relaxed) + 1;
    let State { watched, lines, touched, .. } = &mut *s;
    let mut live = false;
    for w in watched.iter_mut() {
        let Some((a, b, first, last)) = rows_of(w.start, w.end, w.pitch, from, to) else {
            continue;
        };
        let line = format!(
            "f{frame} seq {seq} list {id} {kind} {rw} rows {first}..{last} (bytes {a:#x}..{b:#x} of the photo's \
             memory, title {from:#x}..{to:#x}) {what}; {context}"
        );
        if frame <= w.live_until {
            live = true;
            if w.lines < LINES && *lines < ALL_LINES {
                w.lines += 1;
                *lines += 1;
                tracing::info!("photo watch: photo {} {line}", w.nth);
                if w.lines == LINES || *lines == ALL_LINES {
                    tracing::info!(
                        "photo watch: photo {}: {} lines said in this episode, {} in all; the rest are left out",
                        w.nth,
                        w.lines,
                        *lines
                    );
                }
            }
        } else {
            if w.ring.len() == RING {
                w.ring.pop_front();
            }
            w.ring.push_back(line);
        }
    }
    if live && id != 0 {
        note_list(touched, id, frame);
    }
}

/// `list` is about to use title texture `resource`, whose host copy is
/// `host` (the `Arc`'s address), in legacy state `wanted`
/// (`HostList::uses`).
#[inline]
pub(crate) fn texture_use(list: &HostList, resource: This, host: usize, wanted: u32) {
    if armed() {
        texture_use_cold(list, resource, host, wanted);
    }
}

#[cold]
fn texture_use_cold(list: &HostList, resource: This, host: usize, wanted: u32) {
    let Some((address, desc)) = crate::resource::texture_memory(resource) else {
        return;
    };
    let address = address as u64;
    let (kind, write) = state_words(wanted);
    // The tests that need no size first.
    let early = from_start();
    let (two_d, width, height) = crate::resource::plane(&desc);
    let shape = two_d && width == PHOTO_WIDTH && height == PHOTO_HEIGHT;
    let past = if early { PastNow::load() } else { PastNow::none() };
    let sources = if early { PastNow::sources() } else { PastNow::none() };
    // In a command: held for [`feed`] whatever it is.
    let feeding = early && NOW.get() != 0 && !COMMAND.with(Cell::get).0.is_empty();
    let kept = early
        && (write
            || shape
            || feeding
            || past.knows(resource as usize, host)
            || past.below_an_end(address)
            || sources.knows(resource as usize, host)
            || sources.below_an_end(address));
    if !below_an_end(address) && !kept {
        return;
    }
    let Some(size) = console_size(&desc) else {
        return;
    };
    let to = address.saturating_add(size.max(1));
    if meets(address, to) {
        let what = format!(
            "of texture {:#x} ({}) at {address:#x}+{size:#x}",
            resource as usize,
            crate::resource::desc_words(&desc)
        );
        access_cold(Some(list), kind, write, address, to, what);
    }
    if !early {
        return;
    }
    let why = candidate(two_d, width, height, resource as usize, host, Some((address, to)), &past.view())
        .or_else(|| source_of(resource as usize, host, Some((address, to)), &sources));
    let ring = match why {
        Some(_) => Some(Ring::Marks),
        None if write && size >= LARGE => Some(Ring::Writes),
        None => None,
    };
    if ring.is_none() && !feeding {
        return;
    }
    let mut e = new_entry(Some(list), Event::Use, kind, write, address, to, None);
    e.object = resource as usize;
    e.host = host;
    e.desc = Some(desc);
    e.why = why;
    if feeding {
        feed(&e, write && shape);
    }
    if let Some(ring) = ring {
        put(e, ring);
    }
}

/// A view `view` a command reads or writes through (`kind` its range's, as
/// the program declares it), and `placed`, the view of a texture object a
/// placed view stands for, if any (`draw.rs` `readable`): held for the
/// sources of a photo's draw ([`feed`]).
#[inline]
pub(crate) fn view_read(
    list: &HostList,
    kind: larp_shader::ResourceType,
    view: &crate::descriptor::View,
    placed: Option<&crate::descriptor::View>,
) {
    if from_start() && NOW.get() != 0 {
        view_cold(list, kind, view, placed);
    }
}

#[cold]
fn view_cold(
    list: &HostList,
    kind: larp_shader::ResourceType,
    view: &crate::descriptor::View,
    placed: Option<&crate::descriptor::View>,
) {
    use crate::descriptor::View;
    if COMMAND.with(Cell::get).0.is_empty() {
        return;
    }
    let (what, write, from, to, resource, desc) = match view {
        View::Constant(address, size) => {
            ("constant buffer view", false, *address, address.saturating_add(u64::from(*size).max(1)), 0, None)
        }
        View::Shader(resource, _) | View::Unordered(resource, _, _) => {
            let write = matches!(view, View::Unordered(..));
            let what = if write { "unordered access view" } else { "shader resource view" };
            match object_range(*resource) {
                Some((from, to, desc)) => (what, write, from, to, *resource, Some(desc)),
                None => (what, write, 0, 0, *resource, None),
            }
        }
        View::Placed(unordered, resource, words) => {
            let address = u64::from(words[10]) | u64::from(words[11]) << 32;
            let (desc, buffer) = crate::resource::desc_of_words(resource);
            let size = if buffer { desc_width(resource) } else { console_size(&desc).unwrap_or(0) };
            let what = if *unordered { "placed unordered access view" } else { "placed shader resource view" };
            (what, *unordered, address, address.saturating_add(size.max(1)), 0, (!buffer).then_some(desc))
        }
        View::Sampler(_) | View::ConsoleSampler(_) => return,
    };
    let mut e = new_entry(Some(list), Event::View, what, write, from, to, None);
    e.object = resource;
    e.desc = desc;
    e.view = Some(Arc::new((kind, view.clone(), placed.cloned())));
    feed(&e, false);
}

/// A title barrier's texture entry as the host records it
/// (`crate::barriers` `title_groups`): the host copy it names and its
/// layouts, syncs and accesses before and after, its flags (1: discard).
pub(crate) struct BarrierSeen<'a> {
    pub(crate) copy: &'a Arc<crate::resource::HostTexture>,
    pub(crate) layout: [u32; 2],
    pub(crate) sync: [u32; 2],
    pub(crate) access: [u32; 2],
    pub(crate) flags: u32,
}

/// A title `Barrier` call on `list` as the host records it: its global
/// entries `globals` (sync, access) and texture entries `textures`. Kept
/// (VIllow 25/12/2026, for the copy of a photo's level into its block,
/// `crate::itemcopy`): each texture entry of a 960x536 2D host texture or
/// of an earlier photo's or source's host copy, and every entry of a call
/// in the list of the last command on this thread that drew a 960x536 2D
/// texture. Said at the copy into the block ([`block_copy`]).
#[inline]
pub(crate) fn barriers(list: &HostList, globals: &[([u32; 2], [u32; 2])], textures: &[BarrierSeen<'_>]) {
    if from_start() {
        barriers_cold(list, globals, textures);
    }
}

/// A barrier entry's words: layouts, syncs, accesses and the discard flag.
pub(crate) fn barrier_words(layout: Option<[u32; 2]>, sync: [u32; 2], access: [u32; 2], flags: u32) -> String {
    let layouts = layout.map_or(String::new(), |[a, b]| {
        format!("layout {} -> {}, ", crate::itemcopy::layout_name(a), crate::itemcopy::layout_name(b))
    });
    format!(
        "{layouts}sync {:#x} -> {:#x}, access {:#x} -> {:#x}{}",
        sync[0],
        sync[1],
        access[0],
        access[1],
        if flags & 1 != 0 { ", DISCARD" } else { "" }
    )
}

#[cold]
fn barriers_cold(list: &HostList, globals: &[([u32; 2], [u32; 2])], textures: &[BarrierSeen<'_>]) {
    use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    let id = list.id();
    let photo_list = id != 0 && RECENT.with_borrow(|r| r.photo_list) == id;
    let (past, sources) = (PastNow::load(), PastNow::sources());
    for t in textures {
        let host = Arc::as_ptr(t.copy) as usize;
        // SAFETY: a plain query on a live texture.
        let d = unsafe { t.copy.texture.GetDesc() };
        let why = if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D && d.Width == PHOTO_WIDTH && d.Height == PHOTO_HEIGHT {
            Some(Why::Shape)
        } else if past.knows(0, host) {
            Some(Why::Host)
        } else if sources.knows(0, host) {
            Some(Why::Source)
        } else {
            None
        };
        if why.is_none() && !photo_list {
            continue;
        }
        let mut e = new_entry(Some(list), Event::Barrier, "texture barrier", false, 0, 0, None);
        e.host = host;
        e.why = why;
        e.note = Some(Arc::from(format!(
            "{} of {}x{} format {} flags {:#x}",
            barrier_words(Some(t.layout), t.sync, t.access, t.flags),
            d.Width,
            d.Height,
            d.Format.0,
            d.Flags.0
        )));
        put(e, Ring::Marks);
    }
    if photo_list {
        for &(sync, access) in globals {
            let mut e = new_entry(Some(list), Event::Barrier, "global barrier", false, 0, 0, None);
            e.note = Some(Arc::from(barrier_words(None, sync, access, 0)));
            put(e, Ring::Marks);
        }
    }
}

/// A texture object's console memory, `[from, to)`, and description.
fn object_range(resource: usize) -> Option<(u64, u64, ResourceDesc)> {
    crate::resource::texture_memory(resource as This).map(|(at, desc)| {
        let from = at as u64;
        (from, from.saturating_add(console_size(&desc).unwrap_or(0).max(1)), desc)
    })
}

/// A view's words for the ring ([`feed`], while the command is recorded):
/// the range's kind, the view's words, and for a placed view what the layer
/// makes of it.
fn view_note(
    (kind, view, placed): &(larp_shader::ResourceType, crate::descriptor::View, Option<crate::descriptor::View>),
) -> String {
    use crate::descriptor::View;
    let note = match view {
        View::Constant(..) => String::new(),
        View::Shader(_, words) | View::Unordered(_, _, words) => {
            let words = format!("view words {:x?}", words.as_ref().map(|w| &w[..]));
            match view {
                View::Shader(resource, _) | View::Unordered(resource, _, _) if object_range(*resource).is_none() => {
                    format!("{words}, no texture memory (a buffer or a handle's)")
                }
                _ => words,
            }
        }
        View::Placed(_, resource, words) => {
            let address = u64::from(words[10]) | u64::from(words[11]) << 32;
            let (desc, buffer) = crate::resource::desc_of_words(resource);
            let at = crate::resource::object_at(address);
            let stands = match placed {
                Some(View::Shader(r, _)) => match object_range(*r) {
                    Some((f, t, d)) => format!(
                        "stands for texture object {r:#x} at {f:#x}..{t:#x} ({})",
                        crate::resource::desc_words(&d)
                    ),
                    None => format!("stands for texture object {r:#x}"),
                },
                Some(other) => format!("stands for {other:?}"),
                None if crate::texevents::takes(view) => {
                    "the texture events' registry's: its levels read from title memory at its event".to_owned()
                }
                None => "no texture object stands for it".to_owned(),
            };
            format!(
                "a view the title placed in memory{}, {stands}; object at its address: {at:?}; console swizzle {}; \
                 resource words {resource:x?}; view words {words:x?}",
                if buffer { " (a buffer's)" } else { "" },
                crate::resource::swizzle_and_pitch(&desc)
                    .map_or("?".to_owned(), |(s, p)| format!("{s}, rows of {p} bytes")),
            )
        }
        View::Sampler(_) | View::ConsoleSampler(_) => String::new(),
    };
    format!("{kind:?} range{}{note}", if note.is_empty() { "" } else { ": " })
}

/// A buffer's bytes by its description's words (the width).
fn desc_width(resource: &[u32; 14]) -> u64 {
    // The width follows the dimension and the alignment (u32, u64 aligned).
    u64::from(resource[4]) | u64::from(resource[5]) << 32
}

/// `list` brings `len` bytes at title address `address` of a buffer's host
/// copy up to date for the GPU (read) or declares them written by it
/// (`crate::shadow`); `at`: where the layer asked.
#[inline]
pub(crate) fn buffer_use(
    list: &HostList,
    kind: &'static str,
    write: bool,
    address: u64,
    len: u64,
    at: &'static std::panic::Location<'static>,
) {
    if armed() {
        access_at(Some(list), kind, write, address, len, at, || {
            format!("of a buffer's host copy, asked at {}:{}", file_name(at.file()), at.line())
        });
    }
}

/// A readback item over card-written texture `this` gets its block at
/// `block` (`crate::copyback::buffers::item_block`): `footprint` its rows
/// (at the item's pitch), `rows` of them. Watched if the texture's console
/// memory is [`LEAST`] bytes or more.
pub(crate) fn item(
    this: This,
    block: usize,
    footprint: &windows::Win32::Graphics::Direct3D12::D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    rows: u32,
) {
    let Some((address, desc)) = crate::resource::texture_memory(this) else {
        return;
    };
    let start = address as u64;
    let layout = crate::resource::texture_layout(&desc);
    let (swizzle, pitch, console) = layout
        .as_ref()
        .and_then(|t| {
            let plane = t.planes.first()?;
            let mip = plane.layout.mips.first()?;
            Some((plane.layout.desc.swizzle.0, u64::from(mip.pitch) * u64::from(plane.layout.desc.element_bytes), t.size))
        })
        .unwrap_or((u32::MAX, u64::from(footprint.Footprint.RowPitch), 0));
    let f = footprint.Footprint;
    let element = crate::resource::element(f.Format.0 as u32).map_or(4, |(bytes, wide)| bytes / wide.max(1));
    let row = (u64::from(f.Width) * element) as u32;
    let bytes = console.max(u64::from(f.RowPitch) * u64::from(rows));
    if bytes < LEAST {
        return;
    }
    let end = start + bytes;
    let frame = crate::frame::current();
    // (An item before the first frame: the rings from now on.)
    if !from_start() {
        self::start();
    }
    // Its host copy, asked without counting as a use, before the locks.
    let copy = crate::resource::host_copy_made(this);
    let host = copy.as_ref().map_or(0, |c| Arc::as_ptr(c) as usize);
    let d3d = copy.as_ref().map_or(0, |c| c.texture.as_raw() as usize);
    let pooled = copy.as_ref().is_some_and(|c| crate::poolheap::pooled(&c.texture));
    drop(copy);
    let mut s = state();
    s.photos += 1;
    let nth = s.photos;
    let at = match s.watched.iter().position(|w| w.start < end && start < w.end) {
        Some(i) => i,
        None if s.watched.len() < RANGES => {
            s.watched.push(Watched {
                start,
                end,
                pitch,
                swizzle,
                width: f.Width,
                height: f.Height,
                format: f.Format.0 as u32,
                texture: this as usize,
                nth,
                live_until: 0,
                lines: 0,
                ended_said: false,
                ring: VecDeque::new(),
                block: None,
                later_from: frame,
                later_done: 0,
                ran_seen: false,
                sources: Vec::new(),
            });
            s.watched.len() - 1
        }
        None => {
            let oldest = s.watched.iter().enumerate().min_by_key(|(_, w)| w.live_until).map_or(0, |(i, _)| i);
            s.watched[oldest].ring.clear();
            oldest
        }
    };
    let w = &mut s.watched[at];
    let before: Vec<String> = w.ring.drain(..).collect();
    *w = Watched {
        start,
        end,
        pitch,
        swizzle,
        width: f.Width,
        height: f.Height,
        format: f.Format.0 as u32,
        texture: this as usize,
        nth,
        live_until: frame + WINDOW,
        lines: 0,
        ended_said: false,
        ring: VecDeque::new(),
        block: Some(Block { data: block, pitch: f.RowPitch, rows, row, lists: Vec::new(), freed: false }),
        later_from: frame,
        later_done: 0,
        ran_seen: false,
        sources: Vec::new(),
    };
    publish(&s.watched);
    drop(s);
    tracing::info!(
        "photo watch: photo {nth} f{frame}: watching title memory {start:#x}..{end:#x} ({bytes:#x} bytes, rows of {pitch} \
         bytes, console swizzle {swizzle}) of texture {:#x} ({}) for {WINDOW} frames; its item's block {block:#x}: {rows} \
         rows of {row} bytes at {} bytes ({}x{} format {}); {} accesses kept before the item follow",
        this as usize,
        crate::resource::desc_words(&desc),
        f.RowPitch,
        f.Width,
        f.Height,
        f.Format.0,
        before.len()
    );
    for line in before {
        tracing::info!("photo watch: photo {nth} before the item: {line}");
    }
    // What the rings kept from the start saw of it before the item, then
    // its draw's sources, dumped now and when the copy has run.
    let sources = earlier(nth, frame, (start, end, pitch), this as usize, host, d3d, pooled);
    if !sources.is_empty() {
        let jobs = {
            let mut s = state();
            let jobs = source_dumps(&sources, nth, frame, "item-source", &mut s.source_dumps);
            if let Some(w) = s.watched.iter_mut().find(|w| w.nth == nth) {
                w.sources = sources;
            }
            jobs
        };
        write_dumps(jobs);
    }
}

/// The copy of texture subresource `subresource` into the item's block
/// `block` was recorded in title list `list` (`crate::copyback::buffers::item_copy`);
/// `before`: where the texture stood and whether `LARP_ITEM_COPY_BARRIER`
/// put a barrier ahead of it (`crate::itemcopy`).
#[inline]
pub(crate) fn block_copy(list: usize, block: usize, subresource: u32, before: &crate::itemcopy::Before) {
    if armed() {
        block_copy_cold(list, block, subresource, before);
    }
}

/// The most entries said at a copy into a block ([`block_copy`]).
pub(crate) const AT_COPY_LINES: usize = 48;

/// Whether an entry kept from the start is said at the copy into a block in
/// host list `list` of host copy `host` at frame `frame`: from this frame or
/// the one before, the host copy's uses and barriers, and the list's global
/// barriers.
pub(crate) fn at_copy(e: &Entry, list: u64, host: usize, frame: u64) -> bool {
    e.frame + 1 >= frame
        && ((host != 0 && e.host == host && matches!(e.event, Event::Use | Event::Barrier | Event::HostMade { .. }))
            || (e.event == Event::Barrier && e.host == 0 && list != 0 && e.list == list))
}

#[cold]
fn block_copy_cold(list: usize, block: usize, subresource: u32, before: &crate::itemcopy::Before) {
    let id = crate::list::host_list_id(list as This);
    let frame = crate::frame::current();
    let mut said: Vec<(u32, (u64, u64, u64))> = Vec::new();
    {
        let mut s = state();
        let seq = SEQ.fetch_add(1, Relaxed) + 1;
        let State { watched, events, .. } = &mut *s;
        for w in watched.iter_mut() {
            let nth = w.nth;
            let (start, end, pitch) = (w.start, w.end, w.pitch);
            if let Some(b) = w.block.as_mut().filter(|b| b.data == block) {
                note_list(&mut b.lists, id, frame);
                if !events.take() {
                    continue;
                }
                tracing::info!(
                    "photo watch: photo {nth} f{frame} seq {seq} list {id}: the copy of the photo's host texture \
                     (subresource {subresource}) into the item's block {block:#x} recorded, rows 0..{} of {} bytes at {} \
                     (it lands when the list has run; the title's CPU reads the block)",
                    b.rows.saturating_sub(1),
                    b.row,
                    b.pitch
                );
                said.push((nth, (start, end, pitch)));
            }
        }
    }
    if said.is_empty() {
        return;
    }
    let layout = match before.layout {
        Some((l, true)) => format!("{} (this list's own barrier said it)", crate::itemcopy::layout_name(l)),
        Some((l, false)) => format!("{} (as the lists submitted so far left it)", crate::itemcopy::layout_name(l)),
        None => "not known (more than one subresource)".to_owned(),
    };
    let holds = before.layout.map_or("?", |(l, _)| if crate::itemcopy::holds_copy_read(l) { "yes" } else { "NO" });
    let lines: Vec<String> = {
        let g = early();
        let Some(early) = g.as_ref() else { return };
        let mut picked: Vec<&Entry> =
            early.marks.iter().chain(early.feeds.iter()).filter(|e| at_copy(e, id, before.host, frame)).collect();
        picked.sort_by_key(|e| e.seq);
        picked.dedup_by_key(|e| e.seq);
        let from = picked.len().saturating_sub(AT_COPY_LINES);
        let (start, end, pitch) = said[0].1;
        picked[from..].iter().map(|e| entry_words(e, start, end, pitch, "at the copy into the block")).collect()
    };
    for (nth, _) in &said {
        tracing::info!(
            "photo watch: photo {nth} f{frame} list {id}: at the copy the photo's host texture (host copy {:#x}) is in \
             layout {layout}, which holds a copy's read: {holds}; LARP_ITEM_COPY_BARRIER: {}; the last {} uses and \
             barriers of it and the global barriers of its list from f{} follow, oldest first (no barrier between its \
             draw and the copy: the copy may read the draw's compressed blocks)",
            before.host,
            if before.barrier {
                "a global barrier (all work before, any access) recorded just before the copy"
            } else {
                "off, nothing added"
            },
            lines.len(),
            frame.saturating_sub(1)
        );
        for line in &lines {
            tracing::info!("photo watch: photo {nth} at its copy: {line}");
        }
    }
}

/// The title freed the item's block `block` (`crate::copyback::buffers::item_free`).
#[inline]
pub(crate) fn block_freed(block: usize) {
    if armed() {
        let frame = crate::frame::current();
        let mut s = state();
        for w in &mut s.watched {
            let nth = w.nth;
            if let Some(b) = w.block.as_mut().filter(|b| b.data == block && !b.freed) {
                b.freed = true;
                tracing::info!(
                    "photo watch: photo {nth} f{frame}: the title freed the item's block {block:#x} (its CPU is done \
                     reading it; copies not yet run: {})",
                    b.lists.len()
                );
            }
        }
    }
}

/// A submission numbered `number` sends `runs` (`crate::host`).
#[inline]
pub(crate) fn submitted(runs: &[&HostList], number: u64) {
    if armed() {
        submitted_cold(runs, number);
    }
}

#[cold]
fn submitted_cold(runs: &[&HostList], number: u64) {
    let mut s = state();
    let ids: Vec<String> = runs
        .iter()
        .map(|l| l.id())
        .filter(|id| {
            s.touched.iter().any(|&(t, _)| t == *id)
                || s.watched.iter().any(|w| w.block.as_ref().is_some_and(|b| b.lists.iter().any(|&(l, _)| l == *id)))
        })
        .map(|id| id.to_string())
        .collect();
    let say = !ids.is_empty() && s.events.take();
    drop(s);
    if say {
        tracing::info!(
            "photo watch: f{} submission {number} sends lists [{}] (of {}) that touched a watched photo or copy an item's \
             block",
            crate::frame::current(),
            ids.join(", "),
            runs.len()
        );
    }
}

/// A dump to make: where the bytes are, and what they are.
struct Dump {
    nth: u32,
    frame: u64,
    stage: &'static str,
    /// The block's address, or title memory's.
    from: usize,
    block: bool,
    pitch: usize,
    row: usize,
    rows: usize,
    width: u32,
    height: u32,
    format: u32,
    swizzle: u32,
    /// A source's raw title memory (`rows` 1 of `row` bytes): its number
    /// and its sidecar's words.
    source: Option<(usize, String)>,
}

/// The dumps of sources `sources` of photo `nth` at `frame`, stage `stage`,
/// as many as `budget` leaves.
fn source_dumps(sources: &[SourceDump], nth: u32, frame: u64, stage: &'static str, budget: &mut Budget) -> Vec<Dump> {
    sources
        .iter()
        .filter(|_| budget.take())
        .map(|s| Dump {
            nth,
            frame,
            stage,
            from: s.from as usize,
            block: false,
            pitch: s.len as usize,
            row: s.len as usize,
            rows: 1,
            width: 0,
            height: 0,
            format: 0,
            swizzle: 0,
            source: Some((s.k, s.words.clone())),
        })
        .collect()
}

/// The dumps of `w` at `frame`: its block, while the title has not freed
/// it, and its title memory; as many as the budget leaves, none of a kind
/// already found unreadable for the photo (`unread`: photo, block).
fn dumps_of(
    w: &Watched,
    budget: &mut Budget,
    unread: &[(u32, bool)],
    frame: u64,
    stages: [&'static str; 2],
    out: &mut Vec<Dump>,
) {
    let base = Dump {
        nth: w.nth,
        frame,
        stage: stages[0],
        from: 0,
        block: true,
        pitch: 0,
        row: 0,
        rows: 0,
        width: w.width,
        height: w.height,
        format: w.format,
        swizzle: 0,
        source: None,
    };
    if let Some(b) = w.block.as_ref().filter(|b| !b.freed)
        && !unread.contains(&(w.nth, true))
        && budget.take()
    {
        out.push(Dump {
            from: b.data,
            pitch: b.pitch as usize,
            row: b.row as usize,
            rows: b.rows as usize,
            source: None,
            ..base
        });
    }
    let row = w.block.as_ref().map_or(w.pitch as usize, |b| b.row as usize);
    if !unread.contains(&(w.nth, false)) && budget.take() {
        out.push(Dump {
            stage: stages[1],
            from: w.start as usize,
            block: false,
            pitch: w.pitch as usize,
            row: row.min(w.pitch as usize),
            rows: (w.height as usize).min(((w.end - w.start) / w.pitch.max(1)) as usize),
            swizzle: w.swizzle,
            source: None,
            ..base
        });
    }
}

/// `list` has run (`crate::host` `read_backs`): the copies into item blocks
/// it holds have landed.
#[inline]
pub(crate) fn list_ran(list: &HostList) {
    if armed() {
        list_ran_cold(list);
    }
}

#[cold]
fn list_ran_cold(list: &HostList) {
    let id = list.id();
    let frame = crate::frame::current();
    let mut jobs = Vec::new();
    {
        let mut s = state();
        let State { watched, touched, dumps, events, unread, source_dumps: source_dumps_left, .. } = &mut *s;
        if let Some(i) = touched.iter().position(|&(t, _)| t == id) {
            let (_, recorded) = touched.swap_remove(i);
            if events.take() {
                tracing::info!(
                    "photo watch: f{frame} list {id} (recorded f{recorded}) has run: what it did to a watched photo is \
                     done"
                );
            }
        }
        for w in watched.iter_mut() {
            let Some(b) = w.block.as_mut() else {
                continue;
            };
            let Some(i) = b.lists.iter().position(|&(l, _)| l == id) else {
                continue;
            };
            let (_, recorded) = b.lists.swap_remove(i);
            tracing::info!(
                "photo watch: photo {} f{frame} list {id} (recorded f{recorded}) has run: the item's block {:#x} holds \
                 the copy of the photo's host texture ({} frames after its recording)",
                w.nth,
                b.data,
                frame.saturating_sub(recorded)
            );
            if !w.ran_seen {
                w.ran_seen = true;
                w.later_from = frame;
                w.later_done = 0;
                dumps_of(w, dumps, unread, frame, ["ran-block", "ran-title"], &mut jobs);
                jobs.extend(source_dumps(&w.sources, w.nth, frame, "ran-source", source_dumps_left));
            }
        }
    }
    write_dumps(jobs);
}

/// A frame began (`crate::frame`): the later dumps due, and the end of an
/// episode said. The first frame looks at the switch (the rings kept from
/// the start).
#[inline]
pub(crate) fn frame_began(frame: u64) {
    if armed() {
        frame_began_cold(frame);
    } else if !CHECKED.load(Relaxed) {
        check_switch();
    }
}

#[cold]
fn frame_began_cold(frame: u64) {
    let mut jobs = Vec::new();
    {
        let mut s = state();
        let State { watched, dumps, unread, .. } = &mut *s;
        for w in watched.iter_mut() {
            if !w.ended_said && frame > w.live_until {
                w.ended_said = true;
                tracing::info!(
                    "photo watch: photo {} f{frame}: its episode of {WINDOW} frames ended ({} lines said) for texture \
                     {:#x}; accesses go into the ring until the next item",
                    w.nth,
                    w.lines,
                    w.texture
                );
            }
            if u64::from(w.later_done) < LATER / EVERY && frame >= w.later_from + EVERY * (u64::from(w.later_done) + 1) {
                w.later_done += 1;
                dumps_of(w, dumps, unread, frame, ["later-block", "later-title"], &mut jobs);
            }
        }
    }
    write_dumps(jobs);
}

// ----- The dumps -----

/// Where the dumps go: `LARP_PHOTO_TRACE_DIR`, else `%TEMP%\villow-photo`.
fn dump_dir() -> &'static std::path::Path {
    static DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
    DIR.get_or_init(|| match std::env::var_os("LARP_PHOTO_TRACE_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => dir.into(),
        None => std::env::temp_dir().join("villow-photo"),
    })
}

/// Reads the dumps' bytes here (what they hold now) and writes the files on
/// a thread of their own. An error is said once and the dump dropped.
fn write_dumps(jobs: Vec<Dump>) {
    for d in jobs {
        let len = d.pitch * d.rows.saturating_sub(1) + d.row;
        let mut bytes = vec![0u8; len];
        let read = if d.block {
            crate::copyback::buffers::read_item_block(d.from, &mut bytes)
        } else {
            crate::host::read_title(d.from as *const u8, &mut bytes)
        };
        if let Some((k, words)) = &d.source {
            write_source(&d, *k, words, read.then_some(bytes));
            continue;
        }
        if !read {
            // Said once per photo and kind; its later dumps of it are not
            // tried ([`dumps_of`]).
            let first = {
                let mut s = state();
                let first = !s.unread.contains(&(d.nth, d.block));
                if first {
                    s.unread.push((d.nth, d.block));
                }
                first
            };
            if first {
                tracing::info!(
                    "photo watch: photo {} f{}: dump {} not made: the {} at {:#x} could not be read (said once for \
                     this photo; its later dumps of the {} are left out)",
                    d.nth,
                    d.frame,
                    d.stage,
                    if d.block { "block (freed meanwhile)" } else { "title memory" },
                    d.from,
                    if d.block { "block" } else { "title memory" }
                );
            }
            continue;
        }
        let packed = pack_rows(&bytes, d.pitch, d.row, d.rows);
        let name = dump_name(d.nth, d.frame, d.stage);
        let dir = dump_dir().to_path_buf();
        let source = if d.block {
            "the item's block (the readback buffer the title's CPU reads)".to_owned()
        } else {
            format!("title memory at the texture's console address (console swizzle {})", d.swizzle)
        };
        let sidecar = format!(
            "width={}\r\nheight={}\r\npitch={}\r\nsource_pitch={}\r\nrows={}\r\nformat={} (DXGI)\r\nbytes={}\r\n\
             source={source}\r\naddress={:#x}\r\nphoto={}\r\nframe={}\r\nstage={}\r\n",
            d.width,
            d.height,
            d.row,
            d.pitch,
            d.rows,
            d.format,
            packed.len(),
            d.from,
            d.nth,
            d.frame,
            d.stage
        );
        tracing::info!(
            "photo watch: photo {} f{}: dump {}.rgba ({} rows of {} bytes, {}x{} format {}) of {source} into {}",
            d.nth,
            d.frame,
            name,
            d.rows,
            d.row,
            d.width,
            d.height,
            d.format,
            dir.display()
        );
        let spawned = std::thread::Builder::new().name("photo watch dump".into()).spawn(move || {
            let written = std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(dir.join(format!("{name}.rgba")), &packed))
                .and_then(|()| std::fs::write(dir.join(format!("{name}.txt")), sidecar));
            if let Err(e) = written {
                io_error(&dir, &e);
            }
        });
        if let Err(e) = spawned {
            io_error(dump_dir(), &e);
        }
    }
}

/// A source's raw dump `d` (number `k`, sidecar `words`): its bytes
/// (`None`: its title memory could not be read, said) into a `.bin` file.
fn write_source(d: &Dump, k: usize, words: &str, bytes: Option<Vec<u8>>) {
    let name = format!("{}-{k}", dump_name(d.nth, d.frame, d.stage));
    let Some(bytes) = bytes else {
        tracing::info!(
            "photo watch: photo {} f{}: dump {name} not made: the source's title memory at {:#x} could not be read",
            d.nth,
            d.frame,
            d.from
        );
        return;
    };
    let dir = dump_dir().to_path_buf();
    let sidecar = format!(
        "source={words}\r\naddress={:#x}\r\nbytes={}\r\nphoto={}\r\nframe={}\r\nstage={}\r\nnote=raw title memory from \
         the address (console layout, not detiled)\r\n",
        d.from,
        bytes.len(),
        d.nth,
        d.frame,
        d.stage
    );
    tracing::info!(
        "photo watch: photo {} f{}: dump {name}.bin ({} bytes of title memory at {:#x}, raw) into {}",
        d.nth,
        d.frame,
        bytes.len(),
        d.from,
        dir.display()
    );
    let spawned = std::thread::Builder::new().name("photo watch dump".into()).spawn(move || {
        let written = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(dir.join(format!("{name}.bin")), &bytes))
            .and_then(|()| std::fs::write(dir.join(format!("{name}.txt")), sidecar));
        if let Err(e) = written {
            io_error(&dir, &e);
        }
    });
    if let Err(e) = spawned {
        io_error(dump_dir(), &e);
    }
}

/// A dump could not be written: said once.
fn io_error(dir: &std::path::Path, e: &std::io::Error) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::warn!(dir = %dir.display(), error = %e, "photo watch: a dump could not be written (said once)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_clips_to_the_range_and_names_rows() {
        let (start, end, pitch) = (0x1000_0000u64, 0x1000_0000 + 3840 * 536, 3840u64);
        // Rows 40 to 255 exactly.
        assert_eq!(
            rows_of(start, end, pitch, start + 40 * 3840, start + 256 * 3840),
            Some((40 * 3840, 256 * 3840, 40, 255))
        );
        // Starting before the range, ending inside row 0.
        assert_eq!(rows_of(start, end, pitch, start - 100, start + 1), Some((0, 1, 0, 0)));
        // Past the end: clipped to the last row.
        assert_eq!(rows_of(start, end, pitch, end - 1, end + 4096), Some((end - 1 - start, end - start, 535, 535)));
        // Not meeting, touching the edges, or no pitch.
        assert_eq!(rows_of(start, end, pitch, end, end + 10), None);
        assert_eq!(rows_of(start, end, pitch, start - 10, start), None);
        assert_eq!(rows_of(start, end, 0, start, end), None);
    }

    #[test]
    fn dump_names_carry_photo_frame_and_stage() {
        assert_eq!(dump_name(1, 1234, "ran-block"), "photo-1-f1234-ran-block");
        assert_eq!(dump_name(12, 0, "later-title"), "photo-12-f0-later-title");
    }

    #[test]
    fn budget_gives_what_is_left_and_no_more() {
        let mut b = Budget(2);
        assert!(b.take());
        assert!(b.take());
        assert!(!b.take());
        assert_eq!(b, Budget(0));
        let mut none = Budget(0);
        assert!(!none.take());
    }

    #[test]
    fn pack_rows_drops_the_padding_and_stops_at_the_end() {
        // Two rows of 3 bytes at a pitch of 4, the second cut short.
        assert_eq!(pack_rows(&[1, 2, 3, 0, 4, 5], 4, 3, 2), vec![1, 2, 3, 4, 5]);
        assert_eq!(pack_rows(&[1, 2, 3, 0, 4, 5, 6, 0], 4, 3, 2), vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(pack_rows(&[1, 2], 4, 3, 3), vec![1, 2]);
        // The photo's dump: 960x536 RGBA at 3840 is the whole.
        let photo = vec![7u8; 3840 * 536];
        assert_eq!(pack_rows(&photo, 3840, 3840, 536).len(), 2_058_240);
    }

    #[test]
    fn state_words_tell_writes_from_reads() {
        assert_eq!(state_words(0x4), ("render target", true));
        assert_eq!(state_words(0x8), ("unordered access", true));
        assert_eq!(state_words(0xC0), ("shader read", false));
        assert_eq!(state_words(0x400), ("copy destination", true));
        assert_eq!(state_words(0x800), ("copy source", false));
        assert_eq!(state_words(0x1000), ("resolve destination", true));
        assert_eq!(state_words(0x2000), ("resolve source", false));
        assert!(state_words(0x8 | 0x40).1);
        assert!(!state_words(0).1);
    }

    #[test]
    fn nothing_is_armed_with_no_item() {
        // No item made in the tests: every hook returns at its first test.
        assert!(!armed());
        assert!(!meets(0, u64::MAX));
    }

    #[test]
    fn note_list_keeps_one_entry_per_list_and_forgets_old_ones_when_full() {
        let mut lists = Vec::new();
        note_list(&mut lists, 7, 10);
        note_list(&mut lists, 7, 11);
        assert_eq!(lists, vec![(7, 10)]);
        let mut full: Vec<(u64, u64)> = (0..LISTS as u64).map(|i| (i + 100, 0)).collect();
        // Full of entries an episode old: they go, the new one comes in.
        note_list(&mut full, 1, WINDOW + 5);
        assert_eq!(full, vec![(1, WINDOW + 5)]);
        // Full of fresh entries: nothing comes in.
        let mut fresh: Vec<(u64, u64)> = (0..LISTS as u64).map(|i| (i + 100, 50)).collect();
        note_list(&mut fresh, 1, 60);
        assert_eq!(fresh.len(), LISTS);
        assert!(!fresh.iter().any(|&(l, _)| l == 1));
    }

    const NONE: Past<'static> = Past { objects: &[], hosts: &[], ranges: &[] };

    #[test]
    fn candidates_are_the_photo_size_or_an_earlier_photo_s_object_copy_or_memory() {
        // A 960x536 2D texture of any format, with nothing earlier.
        assert_eq!(candidate(true, 960, 536, 1, 2, None, &NONE), Some(Why::Shape));
        assert_eq!(candidate(true, 960, 536, 0, 0, Some((0x10, 0x20)), &NONE), Some(Why::Shape));
        // Not 2D, or another size: not by its shape.
        assert_eq!(candidate(false, 960, 536, 1, 2, None, &NONE), None);
        assert_eq!(candidate(true, 536, 536, 1, 2, None, &NONE), None);
        assert_eq!(candidate(true, 1920, 1080, 1, 2, Some((0x10, 0x20)), &NONE), None);
        let past = Past { objects: &[0x2062a8208c0], hosts: &[0x5000], ranges: &[(0xaeca10000, 0xaecc06800)] };
        // The title object or host copy of an earlier photo, whatever its size.
        assert_eq!(candidate(true, 1920, 1080, 0x2062a8208c0, 0, None, &past), Some(Why::Object));
        assert_eq!(candidate(false, 64, 64, 7, 0x5000, None, &past), Some(Why::Host));
        // Over an earlier photo's memory, by a byte; touching its ends is not.
        assert_eq!(candidate(true, 64, 64, 7, 8, Some((0xaecc067ff, 0xaecc06900)), &past), Some(Why::Range));
        assert_eq!(candidate(true, 64, 64, 7, 8, Some((0xaecc06800, 0xaecc06900)), &past), None);
        assert_eq!(candidate(true, 64, 64, 7, 8, Some((0xaec000000, 0xaeca10000)), &past), None);
        // No object or host copy (0) never matches a remembered 0.
        let zeros = Past { objects: &[0], hosts: &[0], ranges: &[(0, 0)] };
        assert_eq!(candidate(true, 64, 64, 0, 0, Some((0, 0x100)), &zeros), None);
    }

    fn at(frame: u64, write: bool, from: u64, to: u64, object: usize, host: usize) -> Entry {
        Entry { object, host, ..Entry::bare(frame, 1, Event::Use, "shader read", write, from, to) }
    }

    #[test]
    fn earlier_entries_are_chosen_by_host_copy_object_or_memory_within_the_frames() {
        let (start, end) = (0xadee10000u64, 0xadf006800u64);
        let since = 3759 - BACK;
        // Its host copy, then its title object, before the memory.
        assert_eq!(chosen(&at(3700, false, 0, 0, 9, 0x5000), start, end, 0x2062a8208c0, 0x5000, since), Some("its host copy"));
        assert_eq!(
            chosen(&at(3700, true, start, end, 0x2062a8208c0, 0), start, end, 0x2062a8208c0, 0x5000, since),
            Some("its title object")
        );
        // Over its memory: a write, a read.
        assert_eq!(chosen(&at(3700, true, start - 0x100, start + 1, 9, 8), start, end, 1, 2, since), Some("wrote over its memory"));
        assert_eq!(chosen(&at(3700, false, end - 1, end + 0x100, 9, 8), start, end, 1, 2, since), Some("lies over its memory"));
        // Too old, elsewhere, or touching an end only.
        assert_eq!(chosen(&at(since - 1, true, start, end, 1, 2), start, end, 1, 2, since), None);
        assert_eq!(chosen(&at(3700, true, end, end + 0x100, 9, 8), start, end, 1, 2, since), None);
        assert_eq!(chosen(&at(3700, true, start - 0x100, start, 9, 8), start, end, 1, 2, since), None);
        // An item with no host copy (0) does not take entries with none.
        assert_eq!(chosen(&at(3700, false, 0, 0, 9, 0), start, end, 1, 0, since), None);
    }

    #[test]
    fn pick_keeps_every_write_first_then_the_latest_reads_in_order() {
        // Under the cap: all.
        assert_eq!(pick(&[false, true, false], 5), vec![0, 1, 2]);
        // Over it: the writes (1, 4), then the latest read (5).
        assert_eq!(pick(&[false, true, false, false, true, false], 3), vec![1, 4, 5]);
        // More writes than the cap: the latest writes only.
        assert_eq!(pick(&[true, true, false, true, true], 2), vec![3, 4]);
        // Reads only: the latest.
        assert_eq!(pick(&[false; 6], 2), vec![4, 5]);
        assert!(pick(&[], 3).is_empty());
        assert_eq!(pick(&[true; 1000], EARLIER_LINES).len(), EARLIER_LINES);
    }

    #[test]
    fn keep_holds_at_most_the_cap_dropping_the_oldest() {
        let mut ring = VecDeque::new();
        for i in 0..10 {
            keep(&mut ring, 4, i);
        }
        assert_eq!(ring.iter().copied().collect::<Vec<_>>(), vec![6, 7, 8, 9]);
        let mut one = VecDeque::new();
        keep(&mut one, 0, 1);
        keep(&mut one, 0, 2);
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn remember_says_another_address_a_key_had() {
        let mut map = HashMap::new();
        // Photo 1 then photo 2: one title object at two addresses.
        assert_eq!(remember(&mut map, 0x2062a8208c0, 0xaeca10000), None);
        assert_eq!(remember(&mut map, 0x2062a8208c0, 0xaeca10000), None);
        assert_eq!(remember(&mut map, 0x2062a8208c0, 0xadee10000), Some(0xaeca10000));
        assert_eq!(remember(&mut map, 0, 0x1000), None);
        assert_eq!(remember(&mut map, 5, 0), None);
        // Full: forgotten, then counted anew.
        for k in 1..=KNOWN {
            remember(&mut map, k + 0x1_0000, 0x1000);
        }
        assert!(map.len() <= KNOWN);
    }

    #[test]
    fn entry_words_give_the_rows_of_the_photo() {
        let (start, pitch) = (0xaeca10000u64, 3840u64);
        let end = start + pitch * 536;
        let mut e = at(3650, true, start + 40 * pitch, start + 256 * pitch, 0x2062a8208c0, 0x5000);
        e.seq = 12;
        e.kind = "unordered access";
        e.why = Some(Why::Shape);
        let s = entry_words(&e, start, end, pitch, "its host copy");
        assert!(s.starts_with("f3650 seq 12 list 1 unordered access WRITE rows 40..255 "), "{s}");
        assert!(s.contains("of texture 0x2062a8208c0 host copy 0x5000"), "{s}");
        assert!(s.contains("[kept as a 960x536 2D texture]: its host copy; outside a draw or dispatch"), "{s}");
        // A write elsewhere: no rows.
        let mut w = Entry::bare(3651, 0, Event::Write, "buffer write (declared written by the GPU)", true, 0x1000, 0x20000);
        w.command = "dispatch";
        w.pipeline = 0xabc;
        w.programs = Some(Arc::from("compute 0123abcd"));
        let s = entry_words(&w, start, end, pitch, "wrote over its memory");
        assert!(s.contains("WRITE by address title 0x1000..0x20000 (not over the photo's memory)"), "{s}");
        assert!(s.ends_with("in a dispatch of pipeline 0xabc (compute 0123abcd)"), "{s}");
        // A host copy made.
        let mut h = Entry::bare(3600, 0, Event::HostMade { d3d: 0x77, pooled: false }, "", false, start, end);
        h.was = Some(0xaeca10000);
        let s = entry_words(&h, start, end, pitch, "its title object");
        assert!(s.contains("host copy made (D3D12 resource 0x77, memory of its own) rows 0..535"), "{s}");
        assert!(s.contains("(its title object was at 0xaeca10000 before)"), "{s}");
    }

    #[test]
    fn important_entries_are_writes_and_object_events() {
        assert!(!at(1, false, 0, 0, 1, 1).important());
        assert!(at(1, true, 0, 0, 1, 1).important());
        assert!(Entry::bare(1, 0, Event::ObjectGone, "", false, 0, 0).important());
        assert!(Entry::bare(1, 0, Event::HostMade { d3d: 1, pooled: true }, "", false, 0, 0).important());
    }

    #[test]
    fn a_command_that_writes_the_photo_s_size_takes_its_list_s_held_views_and_uses_with_it() {
        let mut r = Recent { photo: 0, photo_list: 0, held: VecDeque::new() };
        let entry = |serial: u64, list: u64, kind: &'static str| Entry {
            serial,
            ..Entry::bare(1, list, Event::View, kind, false, 0x1000, 0x2000)
        };
        // Held: a view of list 7 (command 1), one of list 8, the photo
        // draw's view (command 2, list 7).
        assert!(feed_step(&mut r, &entry(1, 7, "a"), false).is_empty());
        assert!(feed_step(&mut r, &entry(5, 8, "b"), false).is_empty());
        assert!(feed_step(&mut r, &entry(2, 7, "c"), false).is_empty());
        // Command 2 writes the photo: list 7's held go with it, in order.
        let out = feed_step(&mut r, &entry(2, 7, "write"), true);
        assert_eq!(out.iter().map(|e| e.kind).collect::<Vec<_>>(), vec!["a", "c", "write"]);
        assert_eq!(r.held.iter().map(|e| e.kind).collect::<Vec<_>>(), vec!["b"]);
        // Its list's global barriers are kept from now on.
        assert_eq!(r.photo_list, 7);
        // The command's further views go at once; another command is held.
        assert_eq!(feed_step(&mut r, &entry(2, 7, "d"), false).len(), 1);
        assert!(feed_step(&mut r, &entry(3, 7, "e"), false).is_empty());
        // Held at most RECENT_HELD.
        for _ in 0..RECENT_HELD * 2 {
            feed_step(&mut r, &entry(4, 9, "f"), false);
        }
        assert_eq!(r.held.len(), RECENT_HELD);
    }

    #[test]
    fn barriers_are_said_in_words() {
        assert_eq!(
            barrier_words(Some([u32::MAX, 2]), [0, 0x40], [0x8000_0000, 0x4], 1),
            "layout UNDEFINED -> RENDER_TARGET, sync 0x0 -> 0x40, access 0x80000000 -> 0x4, DISCARD"
        );
        assert_eq!(barrier_words(None, [1, 1], [0, 0], 0), "sync 0x1 -> 0x1, access 0x0 -> 0x0");
    }

    #[test]
    fn at_the_copy_the_photo_s_uses_and_barriers_and_its_list_s_global_barriers_are_said() {
        let mut uses = Entry::bare(10, 7, Event::Use, "render target", true, 0, 0);
        uses.host = 0x5000;
        assert!(at_copy(&uses, 7, 0x5000, 10));
        assert!(at_copy(&uses, 7, 0x5000, 11), "the frame before");
        assert!(!at_copy(&uses, 7, 0x5000, 12), "older");
        assert!(!at_copy(&uses, 7, 0x6000, 10), "another host copy");
        let mut tb = Entry::bare(10, 9, Event::Barrier, "texture barrier", false, 0, 0);
        tb.host = 0x5000;
        assert!(at_copy(&tb, 7, 0x5000, 10), "the photo's barrier in any list");
        let global = Entry::bare(10, 7, Event::Barrier, "global barrier", false, 0, 0);
        assert!(at_copy(&global, 7, 0x5000, 10));
        assert!(!at_copy(&global, 8, 0x5000, 10), "another list's");
        let view = Entry::bare(10, 7, Event::View, "shader resource view", false, 0, 0);
        assert!(!at_copy(&view, 7, 0x5000, 10));
    }

    #[test]
    fn over_a_source_members_writes_and_the_source_s_uses_are_said() {
        let members = [(0x1000usize, 0x2000usize), (0x5000, 0x6000)];
        let source = (0x10_0000u64, 0x18_0000u64);
        let write = |from, to| Entry::bare(1, 1, Event::Write, "unordered access", true, from, to);
        assert_eq!(over_member(&write(0x1800, 0x1900), &members, source, 0xa, 0xb), Some((0x1000, 0x2000)));
        assert_eq!(over_member(&write(0x5fff, 0x7000), &members, source, 0xa, 0xb), Some((0x5000, 0x6000)));
        assert_eq!(over_member(&write(0x3000, 0x4000), &members, source, 0xa, 0xb), None);
        let read = Entry::bare(1, 1, Event::Use, "shader read", false, 0x1000, 0x2000);
        assert_eq!(over_member(&read, &members, source, 0xa, 0xb), None, "a read of a member is not said");
        let mut own = Entry::bare(1, 1, Event::Use, "shader read", false, 0, 0);
        own.host = 0xb;
        assert_eq!(over_member(&own, &members, source, 0xa, 0xb), Some(source));
    }

    #[test]
    fn sources_are_kept_by_object_host_copy_or_memory() {
        let none = PastNow::none();
        assert_eq!(source_of(1, 2, Some((0x10, 0x20)), &none), None);
        let mut s = PastNow::none();
        s.n = 1;
        s.objects[0] = 0x2b0c5cb1ea0;
        s.hosts[0] = 0x5000;
        s.ranges[0] = (0xae000000, 0xae1f6800);
        assert_eq!(source_of(0x2b0c5cb1ea0, 0, None, &s), Some(Why::Source));
        assert_eq!(source_of(9, 0x5000, None, &s), Some(Why::Source));
        // Over its memory by a byte; touching its end is not.
        assert_eq!(source_of(9, 8, Some((0xae1f67ff, 0xae200000)), &s), Some(Why::Source));
        assert_eq!(source_of(9, 8, Some((0xae1f6800, 0xae200000)), &s), None);
        assert!(s.meets(0xae100000, 0xae100001));
        assert!(!s.meets(0xad000000, 0xae000000));
        // Not by its shape: a 960x536 texture elsewhere is not a source.
        assert_eq!(source_of(9, 8, Some((0x10, 0x20)), &s), None);
    }

    #[test]
    fn entry_words_say_whose_memory_and_the_command() {
        let (start, pitch) = (0xae000000u64, 3840u64);
        let end = start + pitch * 536;
        let mut e = Entry::bare(3337, 177269, Event::View, "placed shader resource view", false, start, start + 0xf0000);
        e.serial = 42;
        e.note = Some(Arc::from("Srv range: a view the title placed in memory"));
        let s = entry_words_of(&e, (start, end, pitch), "its draw", "the source's");
        assert!(s.starts_with("f3337 seq 0 list 177269 command 42 placed shader resource view (read) rows 0..255 "), "{s}");
        assert!(s.contains("of the source's memory"), "{s}");
        assert!(s.contains("{Srv range: a view the title placed in memory}"), "{s}");
        assert!(!at(1, false, 0, 0, 1, 1).important());
        assert!(!e.important());
    }

    #[test]
    fn desc_width_reads_a_buffer_s_width_words() {
        let mut words = [0u32; 14];
        words[4] = 0x1234_5678;
        words[5] = 0x9;
        assert_eq!(desc_width(&words), 0x9_1234_5678);
    }

    #[test]
    fn file_name_takes_the_last_part() {
        assert_eq!(file_name("crates\\larp-gpu\\src\\draw.rs"), "draw.rs");
        assert_eq!(file_name("crates/larp-gpu/src/list.rs"), "list.rs");
        assert_eq!(file_name("x.rs"), "x.rs");
    }
}
