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
//!   into `LARP_PHOTO_TRACE_DIR` (default `%TEMP%\villow-photo`).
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
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use crate::host::HostList;
use crate::object::This;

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

/// Ranges watched: 0 with the switch off, so every hook returns at once.
static ARMED: AtomicUsize = AtomicUsize::new(0);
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
    ARMED.store(watched.len(), Relaxed);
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
pub(crate) struct Command(Option<(&'static str, usize)>);

impl Drop for Command {
    fn drop(&mut self) {
        if let Some(was) = self.0 {
            COMMAND.with(|c| c.set(was));
        }
    }
}

/// A command of kind `kind` with title pipeline `pipeline` (`None`: the one
/// of the command around it) is being recorded on this thread. Nothing with
/// no range watched.
#[inline]
pub(crate) fn command(kind: &'static str, pipeline: Option<usize>) -> Command {
    if !armed() {
        return Command(None);
    }
    Command(Some(COMMAND.with(|c| {
        let was = c.get();
        c.replace((kind, pipeline.unwrap_or(was.1)))
    })))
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
/// watched range.
#[inline]
pub(crate) fn access(list: Option<&HostList>, kind: &str, write: bool, from: u64, len: u64, what: impl FnOnce() -> String) {
    if !armed() {
        return;
    }
    let to = from.saturating_add(len.max(1));
    if meets(from, to) {
        access_cold(list, kind, write, from, to, what());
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

/// `list` is about to use title texture `resource` in legacy state
/// `wanted` (`HostList::uses`).
#[inline]
pub(crate) fn texture_use(list: &HostList, resource: This, wanted: u32) {
    if armed() {
        texture_use_cold(list, resource, wanted);
    }
}

#[cold]
fn texture_use_cold(list: &HostList, resource: This, wanted: u32) {
    let Some((address, desc)) = crate::resource::texture_memory(resource) else {
        return;
    };
    let address = address as u64;
    if !below_an_end(address) {
        return;
    }
    let shape = crate::resource::size_key(&desc);
    let size = SIZES.with_borrow_mut(|sizes| {
        if sizes.len() > 4096 {
            sizes.clear();
        }
        *sizes.entry(shape).or_insert_with(|| crate::resource::console_bytes(&desc))
    });
    let Some(size) = size else {
        return;
    };
    let (kind, write) = state_words(wanted);
    access(Some(list), kind, write, address, size, || {
        format!(
            "of texture {:#x} ({}) at {address:#x}+{size:#x}",
            resource as usize,
            crate::resource::desc_words(&desc)
        )
    });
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
    access(Some(list), kind, write, address, len, || {
        format!("of a buffer's host copy, asked at {}:{}", file_name(at.file()), at.line())
    });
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
}

/// The copy of texture subresource `subresource` into the item's block
/// `block` was recorded in title list `list` (`crate::copyback::buffers::item_copy`).
#[inline]
pub(crate) fn block_copy(list: usize, block: usize, subresource: u32) {
    if armed() {
        block_copy_cold(list, block, subresource);
    }
}

#[cold]
fn block_copy_cold(list: usize, block: usize, subresource: u32) {
    let id = crate::list::host_list_id(list as This);
    let frame = crate::frame::current();
    let mut s = state();
    let seq = SEQ.fetch_add(1, Relaxed) + 1;
    let State { watched, events, .. } = &mut *s;
    for w in watched.iter_mut() {
        let nth = w.nth;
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
}

/// The dumps of `w` at `frame`: its block, while the title has not freed
/// it, and its title memory; as many as the budget leaves.
fn dumps_of(w: &Watched, budget: &mut Budget, frame: u64, stages: [&'static str; 2], out: &mut Vec<Dump>) {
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
    };
    if let Some(b) = w.block.as_ref().filter(|b| !b.freed)
        && budget.take()
    {
        out.push(Dump { from: b.data, pitch: b.pitch as usize, row: b.row as usize, rows: b.rows as usize, ..base });
    }
    let row = w.block.as_ref().map_or(w.pitch as usize, |b| b.row as usize);
    if budget.take() {
        out.push(Dump {
            stage: stages[1],
            from: w.start as usize,
            block: false,
            pitch: w.pitch as usize,
            row: row.min(w.pitch as usize),
            rows: (w.height as usize).min(((w.end - w.start) / w.pitch.max(1)) as usize),
            swizzle: w.swizzle,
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
        let State { watched, touched, dumps, events, .. } = &mut *s;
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
                dumps_of(w, dumps, frame, ["ran-block", "ran-title"], &mut jobs);
            }
        }
    }
    write_dumps(jobs);
}

/// A frame began (`crate::frame`): the later dumps due, and the end of an
/// episode said.
#[inline]
pub(crate) fn frame_began(frame: u64) {
    if armed() {
        frame_began_cold(frame);
    }
}

#[cold]
fn frame_began_cold(frame: u64) {
    let mut jobs = Vec::new();
    {
        let mut s = state();
        let State { watched, dumps, .. } = &mut *s;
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
                dumps_of(w, dumps, frame, ["later-block", "later-title"], &mut jobs);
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
        if !read {
            tracing::info!(
                "photo watch: photo {} f{}: dump {} not made: the {} at {:#x} could not be read",
                d.nth,
                d.frame,
                d.stage,
                if d.block { "block (freed meanwhile)" } else { "title memory" },
                d.from
            );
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

    #[test]
    fn file_name_takes_the_last_part() {
        assert_eq!(file_name("crates\\larp-gpu\\src\\draw.rs"), "draw.rs");
        assert_eq!(file_name("crates/larp-gpu/src/list.rs"), "list.rs");
        assert_eq!(file_name("x.rs"), "x.rs");
    }
}
