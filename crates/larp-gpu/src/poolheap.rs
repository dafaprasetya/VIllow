//! The title's alias pool on the host: its resources' host copies share
//! memory where the title has them share physical pages.
//!
//! The title's render targets, the other textures its passes write and its
//! pass-lifetime buffers lie in one reservation, the alias pool, whose
//! address pages show few physical pages: resources whose passes do not
//! overlap are given the same pages.
//! A drive as a Series S had 1,739 MiB of addresses over 360 MiB of pages.
//! A host copy of memory of its own for each resource holds what the
//! addresses come to, not what the pages do: 1,072 MiB for the 530
//! resources used in one run, 1,645 for all 644.
//!
//! Here the pool's resources are placed in one heap, and two of them
//! overlap in it only if the title has them share a physical page. That
//! restriction is what makes the title's own records enough: the title
//! takes a resource into use by a barrier from the undefined layout, with
//! the discard flag or a clear behind it for a texture, and at that barrier
//! puts every resource that shares a page with it back to undefined
//! (`crate::barriers` passes them unchanged), which is what D3D12 asks of
//! resources that share memory. Two resources the title does not have
//! share get no such barriers between them, however far apart their passes
//! are, so they never overlap here. The title's pages cannot be followed
//! page by page: it gives a resource pages that are not next to each
//! other, and a placed resource is one range of its heap. So the layer
//! packs them itself under the restriction, which came to 387 MiB for
//! those 530 resources and 476 for the 644.
//!
//! **The members** are the title's objects at addresses in the pool
//! ([`member`], at `crate::resource` `create_at_address`; [`gone`] at their
//! end). The title places the pool and creates every object of it before
//! any is used, at start-up and again at a frame reset, where it frees the
//! reservation and takes a new one.
//!
//! **The layout** of a reservation is made at the first host copy asked
//! for in it ([`texture`], [`buffer`]): each member's size and alignment
//! from the device, the physical pages under it from `larp_hle`
//! (`crate::regions::pool_pages`), the members packed largest first at the
//! lowest offset where everything they would overlap shares a page with
//! them, and a heap of what that comes to. A host whose heaps hold one kind
//! of resource gets a heap for targets, one for other textures and one for
//! buffers. A member made after the layout, or whose description is not
//! the one laid out, gets memory of its own as before (counted).
//!
//! A placed resource holds its heap (private data), so a layout whose
//! reservation the title freed is dropped here and its heap goes with the
//! last resource in it.
//!
//! Sharing is for a card that has no room for a host copy each
//! (`crate::cardmem::share_pool`); with room, nothing here is used.
//!
//! **Sharing a page is not sharing bytes** (VIllow, 24/12/2026). Pages are
//! 64 KiB: two members whose title memory meets inside one page (one ends
//! where the next begins) "share" it although the console never has them
//! touch the same byte, and the packing above then lets the host place one
//! anywhere over the other, its start over the other's start included. A
//! pass that writes the one then overwrites what the other holds on the
//! host and never on the console. [`strict`] (`LARP_ALIAS_STRICT=1`, off by
//! default) lets two members overlap here only where the title has them
//! share bytes of a physical page ([`touch_same_bytes`]); every layout
//! counts the overlaps that have no byte in common on the console, said at
//! the info level with [`photo_trace`] (`LARP_PHOTO_TRACE=1`) or `strict`.
//! (Members that do share some bytes may still be placed wholly over each
//! other, as before: `LARP_ALIAS_SHARE=0` gives every member memory of its
//! own, the test that says whether the pool is to blame at all.)
//! A hypothesis for the phone gallery's photos with noise over their top
//! part, not proven: see `CHANGELOG-VILLOW.md`, 24/12/2026.
//!
//! Lock order: [`STATE`] is taken under a texture's own lock
//! (`crate::resource` `hosted`); a buffer's copy asks for its place with no
//! lock of `crate::shadow`'s held. Under it only the reservations' lock
//! (`crate::regions`) is taken, and `larp_hle`'s table of pages is
//! asked without waiting for it. A place is fixed per member and nothing
//! is reserved by asking: a copy made and let go unused (another thread's
//! was stored first) leaves nothing behind.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{
    AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_D3D12_OPTIONS, D3D12_FEATURE_DATA_D3D12_OPTIONS, D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES, D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES, D3D12_HEAP_FLAG_NONE,
    D3D12_HEAP_FLAGS, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER,
    D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_HEAP_TIER_2, ID3D12Heap,
    ID3D12Resource,
};

const PAGE: usize = 64 << 10;

/// A title object at an address of the pool.
struct Member {
    /// The object (several may be made at one address; the last is the
    /// member).
    object: usize,
    /// Which placement of the pool it was created under.
    placement: u64,
    /// The end of its title memory.
    end: usize,
    /// Its host copy's description (a buffer's: its bytes on 64 KiB), and
    /// the formats a texture's host copy is made castable to
    /// (`crate::formatviews::casts_for`).
    desc: D3D12_RESOURCE_DESC,
    casts: Box<[u32]>,
}

/// Where a member's host copy lies.
struct Place {
    heap: usize,
    offset: u64,
    desc: D3D12_RESOURCE_DESC,
    /// Its bytes in the heap, and the end of its title memory ([`describe`]).
    size: u64,
    end: usize,
}

/// A reservation's layout.
struct Layout {
    range: (usize, usize),
    /// Which placement of the pool it is of
    /// (`crate::regions::pool_placements`).
    placement: u64,
    heaps: Vec<ID3D12Heap>,
    places: HashMap<usize, Place>,
    /// Expired view keys from released members of this layout, cleared from
    /// shader-visible descriptor slots after a frame reset so superseded heaps drop.
    released: Vec<u64>,
    /// Pairs of members (their addresses, lower first) that overlap on the
    /// host with no byte of title memory in common on the console.
    page_only: HashSet<(usize, usize)>,
}

#[derive(Default)]
struct State {
    /// By address.
    members: BTreeMap<usize, Member>,
    layouts: Vec<Layout>,
    /// Reservations (with their placement) no heap could be made for: not
    /// tried again.
    refused: Vec<(usize, usize, u64)>,
    reset: ResetViews,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keys from superseded placements only. Allow three submit frames for lists
/// recorded before a reset to reach the queues; the host drains queues before
/// nulling any shader-visible slot.
#[derive(Default)]
struct ResetViews {
    after: u64,
    keys: HashSet<u64>,
}

impl ResetViews {
    fn add(&mut self, layout: &mut Layout, placement: u64, frame: u64) {
        if layout.placement < placement && !layout.released.is_empty() {
            self.keys.extend(layout.released.drain(..));
            self.after = self.after.max(frame.saturating_add(3));
        }
    }

    fn take(&mut self, frame: u64, (started, finished): (u64, u64)) -> Option<HashSet<u64>> {
        if self.keys.is_empty() || frame < self.after || started != finished {
            return None;
        }
        Some(std::mem::take(self).keys)
    }
}

/// Fast negative check at each submission. Only written under STATE.
static RESET_AFTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn reset_due() -> bool {
    let after = RESET_AFTER.load(Acquire);
    after != 0 && crate::frame::current() >= after
}

/// Under the submission lock after settling. Rechecks while taking keys.
pub(crate) fn reset_views() -> Option<HashSet<u64>> {
    let mut g = state();
    let keys = g.as_mut()?.reset.take(crate::frame::current(), crate::host::submissions())?;
    RESET_AFTER.store(0, Release);
    Some(keys)
}

// Since the start.
const LAID_OUT: usize = 0;
const PLACED_TEXTURES: usize = 1;
const PLACED_BUFFERS: usize = 2;
/// A host copy asked for at a pool address that the layout does not have
/// (made after it), and one whose description is not the one laid out.
const LATE: usize = 3;
const UNLIKE: usize = 4;
/// The pages could not be asked without waiting; a heap was refused; a
/// placement was refused (the caller then makes the copy on its own).
const BUSY: usize = 5;
const NO_HEAP: usize = 6;
const REFUSED: usize = 7;
const COUNTS: usize = 8;
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
/// Of the layout made last: members, the bytes of a host copy each, the
/// heaps' bytes.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// The title made `object`, of host description `desc`, at `[address,
/// end)` (a buffer's: its bytes on 64 KiB): a member, if the address is in
/// the pool.
/// `casts`: the formats a texture's host copy is made castable to.
pub(crate) fn member(object: usize, address: usize, end: usize, desc: D3D12_RESOURCE_DESC, casts: Box<[u32]>) {
    if crate::regions::pool_range_of(address).is_none() {
        return;
    }
    let placement = crate::regions::pool_placements();
    state().get_or_insert_with(State::default).members.insert(address, Member { object, placement, end, desc, casts });
}

/// `object` at `address` ended.
pub(crate) fn gone(object: usize, address: usize) {
    let mut g = state();
    let Some(s) = g.as_mut() else { return };
    let Some(member) = s.members.get(&address).filter(|m| m.object == object) else { return };
    let placement = member.placement;
    s.members.remove(&address);
    let matches = |l: &Layout| l.placement == placement && l.places.contains_key(&address);
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !s.layouts.iter().any(matches)
        || !crate::perf_flags::env_bool(&ON, "LARP_ALIAS_LET_GO", "clear stale alias-pool descriptor slots after reset")
    {
        return;
    }
    // Resource::drop calls us just before descriptor::forget invalidates the
    // object's views. Never take the view table lock under STATE.
    drop(g);
    let keys = crate::descriptor::pool_view_keys(object);
    if !keys.is_empty()
        && let Some(s) = state().as_mut()
        && let Some(layout) = s.layouts.iter_mut().find(|l| matches(l))
    {
        layout.released.extend(keys);
    }
}

/// Where the host copy of the texture at `address`, of host description
/// `desc`, is placed: the heap and the offset. `None`: it is made with
/// memory of its own.
pub(crate) fn texture(address: usize, desc: &D3D12_RESOURCE_DESC) -> Option<(ID3D12Heap, u64)> {
    let found = place(address, desc);
    if found.is_some() {
        COUNT[PLACED_TEXTURES].fetch_add(1, Relaxed);
    }
    found
}

/// As [`texture`], for the host copy of the buffer at `address` of `size`
/// bytes (on 64 KiB).
pub(crate) fn buffer(address: usize, size: u64) -> Option<(ID3D12Heap, u64)> {
    let found = place(address, &buffer_desc(size));
    if found.is_some() {
        COUNT[PLACED_BUFFERS].fetch_add(1, Relaxed);
    }
    found
}

/// A placement the host refused: the caller made the copy on its own.
pub(crate) fn refused() {
    COUNT[REFUSED].fetch_add(1, Relaxed);
}

/// Whether a default-off switch's value turns it on: `1` or `on`, trimmed
/// (a `.cmd`'s `set X=1 ` keeps the space).
fn switch_on(value: Option<&str>) -> bool {
    value.map(str::trim).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"))
}

/// A default-off switch, read once and said once when on.
fn opt_in(cell: &std::sync::OnceLock<bool>, var: &str, what: &str) -> bool {
    *cell.get_or_init(|| {
        let on = switch_on(std::env::var(var).ok().as_deref());
        if on {
            tracing::info!("{what} ({var}=1)");
        }
        on
    })
}

/// `LARP_ALIAS_STRICT=1`: members of the alias pool overlap on the host only
/// where the title has them share bytes of a physical page, not merely a
/// page ([`touch_same_bytes`]; module comment). Off by default: it costs
/// card memory (the layout line says how much is held) and is not yet
/// shown to change what the player sees.
pub(crate) fn strict() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    opt_in(
        &ON,
        "LARP_ALIAS_STRICT",
        "alias pool: members overlap on the host only where the title has them share bytes of a page, not merely a page",
    )
}

/// `LARP_PHOTO_TRACE=1`: the alias pool's layouts and their overlaps with
/// no byte in common on the console are said at the info level, and so is
/// each readback item over a texture the card writes (the phone's photos,
/// `crate::copyback::buffers::item_block`), with where its texture lies on
/// the host and what overlaps it there ([`describe`]). Off by default.
pub(crate) fn photo_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    opt_in(
        &ON,
        "LARP_PHOTO_TRACE",
        "photo trace: alias pool overlaps and readback items said at the info level",
    )
}

/// Whether members at `a` and `b` (their title memory, `[start, end)`) touch
/// the same bytes of a physical page they both reach, `a` through the
/// virtual page at `va_a`, `b` through `va_b`: their parts of the page, by
/// offset in it, meet. Two members whose memory meets inside one virtual
/// page (one ends where the next begins) share that page and no byte of it.
fn touch_same_bytes(a: (usize, usize), va_a: usize, b: (usize, usize), va_b: usize) -> bool {
    let part = |(start, end): (usize, usize), va: usize| {
        let from = start.max(va).saturating_sub(va);
        let to = end.min(va.saturating_add(PAGE)).saturating_sub(va);
        (from, to)
    };
    let (a0, a1) = part(a, va_a);
    let (b0, b1) = part(b, va_b);
    a0 < a1 && b0 < b1 && a0 < b1 && b0 < a1
}

/// Which members share title memory through a physical page: by page
/// (`[i][j]`: some physical page is under both) and by bytes (and they
/// touch the same bytes of it, [`touch_same_bytes`]). `groups`: for each
/// physical page, the members under it with the virtual page each reaches
/// it through; `ranges`: each member's title memory.
fn sharing<'a>(
    ranges: &[(usize, usize)],
    groups: impl Iterator<Item = &'a [(usize, usize)]>,
) -> (Vec<Vec<bool>>, Vec<Vec<bool>>) {
    let n = ranges.len();
    let mut page = vec![vec![false; n]; n];
    let mut bytes = vec![vec![false; n]; n];
    for there in groups {
        for &(i, va_i) in there {
            for &(j, va_j) in there {
                if i == j {
                    continue;
                }
                page[i][j] = true;
                if !bytes[i][j] && touch_same_bytes(ranges[i], va_i, ranges[j], va_j) {
                    bytes[i][j] = true;
                }
            }
        }
    }
    (page, bytes)
}

/// One member to pack: its bytes, alignment and heap.
#[derive(Clone, Copy)]
struct Packed {
    size: u64,
    alignment: u64,
    heap: usize,
}

/// The packing (module comment): largest first (then by `keys`, the
/// members' addresses), each at the lowest offset of its heap (0, or the
/// end of one placed) where everything placed that it would overlap shares
/// with it (`shares`). The offsets, and what each heap holds: `(from, to,
/// member)`.
fn pack(ones: &[Packed], keys: &[usize], heaps_n: usize, shares: &[Vec<bool>]) -> (Vec<u64>, Vec<Vec<(u64, u64, usize)>>) {
    let mut order: Vec<usize> = (0..ones.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(ones[i].size), keys[i]));
    let mut placed: Vec<Vec<(u64, u64, usize)>> = vec![Vec::new(); heaps_n];
    let mut ends: Vec<Vec<u64>> = vec![vec![0]; heaps_n];
    let mut offsets = vec![0u64; ones.len()];
    for &i in &order {
        let one = ones[i];
        let there = &mut placed[one.heap];
        let at = ends[one.heap]
            .iter()
            .map(|&end| end.next_multiple_of(one.alignment))
            .find(|&at| there.iter().all(|&(from, to, j)| to <= at || from >= at + one.size || shares[i][j]))
            .unwrap_or(0);
        offsets[i] = at;
        there.push((at, at + one.size, i));
        let end = at + one.size;
        let ends = &mut ends[one.heap];
        if let Err(spot) = ends.binary_search(&end) {
            ends.insert(spot, end);
        }
    }
    (offsets, placed)
}

/// The pairs that overlap on the host (`placed`, [`pack`]) with no byte in
/// common on the console (`bytes`, [`sharing`]): `(i, j, bytes overlapped)`,
/// `i < j`; and how many pairs overlap on the host in all.
fn page_only_overlaps(placed: &[Vec<(u64, u64, usize)>], bytes: &[Vec<bool>]) -> (Vec<(usize, usize, u64)>, usize) {
    let mut out = Vec::new();
    let mut all = 0;
    for there in placed {
        for (n, &(f1, t1, i)) in there.iter().enumerate() {
            for &(f2, t2, j) in &there[n + 1..] {
                if f1 < t2 && f2 < t1 {
                    all += 1;
                    if !bytes[i][j] {
                        out.push((i.min(j), i.max(j), t1.min(t2) - f1.max(f2)));
                    }
                }
            }
        }
    }
    (out, all)
}

/// A description's words for the trace: dimension, size, format, flags.
fn words(d: &D3D12_RESOURCE_DESC) -> String {
    if d.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        format!("buffer {:#x}", d.Width)
    } else {
        format!(
            "texture {}x{}x{} mips {} format {} flags {:#x}",
            d.Width, d.Height, d.DepthOrArraySize, d.MipLevels, d.Format.0, d.Flags.0
        )
    }
}

/// Where the host copy of the alias pool's member at `address` lies, and
/// what else the layout puts over it there, each said with whether the
/// console has the two touch the same bytes (for [`photo_trace`]). `None`:
/// not a member of a layout of the pool's current placement (memory of its
/// own: sharing off, made after the layout, or not in the pool).
pub(crate) fn describe(address: usize) -> Option<String> {
    let range = crate::regions::pool_range_of(address)?;
    let placement = crate::regions::pool_placements();
    let g = state();
    let s = g.as_ref()?;
    let layout = s.layouts.iter().find(|l| l.range == range && l.placement == placement)?;
    let p = layout.places.get(&address)?;
    let mut over: Vec<(usize, &Place)> = layout
        .places
        .iter()
        .filter(|&(&a, q)| a != address && q.heap == p.heap && q.offset < p.offset + p.size && p.offset < q.offset + q.size)
        .map(|(&a, q)| (a, q))
        .collect();
    over.sort_by_key(|(_, q)| q.offset);
    let mut out = format!(
        "in heap {} at {:#x}+{:#x} (title {address:#x}..{:#x}); {} member(s) over it on the host",
        p.heap,
        p.offset,
        p.size,
        p.end,
        over.len()
    );
    for (a, q) in over.iter().take(16) {
        let page_only = layout.page_only.contains(&(address.min(*a), address.max(*a)));
        let (from, to) = (q.offset.max(p.offset), (q.offset + q.size).min(p.offset + p.size));
        out.push_str(&format!(
            "; {a:#x}..{:#x} {} at {:#x}+{:#x}, over its bytes {:#x}..{:#x} ({}% of it){}",
            q.end,
            words(&q.desc),
            q.offset,
            q.size,
            from - p.offset,
            to - p.offset,
            (to - from) * 100 / p.size.max(1),
            if page_only { ", NO byte shared on the console" } else { ", shares bytes on the console" }
        ));
    }
    Some(out)
}

/// The title memory (`[address, end)`) of the members the layout puts over
/// the member at `address` on the host (for `LARP_PHOTO_TRACE`'s sources:
/// their writes are said, `crate::photowatch`). Empty where [`describe`]
/// has none.
pub(crate) fn over(address: usize) -> Vec<(usize, usize)> {
    let Some(range) = crate::regions::pool_range_of(address) else { return Vec::new() };
    let placement = crate::regions::pool_placements();
    let g = state();
    let Some(layout) = g.as_ref().and_then(|s| s.layouts.iter().find(|l| l.range == range && l.placement == placement)) else {
        return Vec::new();
    };
    let Some(p) = layout.places.get(&address) else { return Vec::new() };
    let mut out: Vec<(usize, usize)> = layout
        .places
        .iter()
        .filter(|&(&a, q)| a != address && q.heap == p.heap && q.offset < p.offset + p.size && p.offset < q.offset + q.size)
        .map(|(&a, q)| (a, q.end))
        .collect();
    out.sort_unstable();
    out
}

/// The private data under which a placed resource holds its heap ([`hold`]).
// {8E0B2F64-6C1D-4E57-9A33-51D0C7A4E2B9}
const KEY: windows::core::GUID = windows::core::GUID::from_u128(0x8e0b2f64_6c1d_4e57_9a33_51d0c7a4e2b9);

/// Whether host resource `resource` was placed in a pool's heap ([`hold`]):
/// its memory is other members' too, so what it held before the title took
/// it into use again is not what it was left with (`LARP_ALIAS_CLEAR_UAV`,
/// `crate::barriers`; ported from LumeGX-RDNA1, d9b9e5e, which has it from
/// the Imontlaji/larp RDNA 1 line, #4307), GPL-3.0-or-later.
pub(crate) fn pooled(resource: &ID3D12Resource) -> bool {
    let mut size = 0u32;
    // SAFETY: a plain query on a live object; no data is asked for, only its size.
    let asked = unsafe { resource.GetPrivateData(&KEY, &mut size, None) };
    held(&asked, size)
}

/// Whether a size query of private data ([`pooled`]) found some: the runtime
/// answers it with S_OK and the size; an answer of DXGI_ERROR_MORE_DATA (the
/// contract of a buffer too small) with a size is taken as found too.
fn held(asked: &windows::core::Result<()>, size: u32) -> bool {
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_MORE_DATA;
    size != 0 && asked.as_ref().map_or_else(|e| e.code() == DXGI_ERROR_MORE_DATA, |()| true)
}

#[cfg(test)]
#[test]
fn pooled_is_found_by_either_answer_with_a_size() {
    use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_MORE_DATA, DXGI_ERROR_NOT_FOUND};
    assert!(held(&Ok(()), 8));
    assert!(held(&Err(DXGI_ERROR_MORE_DATA.into()), 8));
    assert!(!held(&Ok(()), 0));
    assert!(!held(&Err(DXGI_ERROR_NOT_FOUND.into()), 0));
    assert!(!held(&Err(DXGI_ERROR_NOT_FOUND.into()), 8));
}

/// `resource`, placed in `heap`, holds it until the host destroys it.
/// `false` where it cannot be made to (said once): the caller lets the
/// resource go and makes the copy on its own.
pub(crate) fn hold(resource: &ID3D12Resource, heap: &ID3D12Heap) -> bool {
    // SAFETY: a plain call on a live object; the host takes a reference of
    // its own to the heap and releases it when it destroys the resource.
    match unsafe { resource.SetPrivateDataInterface(&KEY, heap) } {
        Ok(()) => true,
        Err(e) => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!(error = %e, "alias pool: a resource placed in its heap could not be made to hold the heap: made on its own (said once)"));
            false
        }
    }
}

/// The description of a host buffer of `size` bytes, as
/// `Host::uav_buffer_from` makes it.
pub(crate) fn buffer_desc(size: u64) -> D3D12_RESOURCE_DESC {
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_TEXTURE_LAYOUT_ROW_MAJOR};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    }
}

fn same(a: &D3D12_RESOURCE_DESC, b: &D3D12_RESOURCE_DESC) -> bool {
    (a.Dimension, a.Width, a.Height, a.DepthOrArraySize, a.MipLevels, a.Format, a.SampleDesc.Count, a.SampleDesc.Quality, a.Flags)
        == (b.Dimension, b.Width, b.Height, b.DepthOrArraySize, b.MipLevels, b.Format, b.SampleDesc.Count, b.SampleDesc.Quality, b.Flags)
}

fn place(address: usize, desc: &D3D12_RESOURCE_DESC) -> Option<(ID3D12Heap, u64)> {
    let range = crate::regions::pool_range_of(address)?;
    if !crate::cardmem::share_pool() {
        return None;
    }
    let placement = crate::regions::pool_placements();
    let mut g = state();
    let s = g.as_mut()?;
    if !s.layouts.iter().any(|l| l.range == range && l.placement == placement) {
        // The layouts of placements before this one go, and of reservations
        // the title freed: their heaps stay with what is still placed in
        // them.
        let live = crate::regions::pool_ranges();
        let frame = crate::frame::current();
        s.layouts.retain_mut(|l| {
            s.reset.add(l, placement, frame);
            l.placement == placement && live.contains(&l.range)
        });
        RESET_AFTER.store(s.reset.after, Release);
        s.refused.retain(|r| r.2 == placement && live.contains(&(r.0, r.1)));
        if s.refused.contains(&(range.0, range.1, placement)) {
            return None;
        }
        match lay_out(&s.members, range, placement) {
            Ok(layout) => s.layouts.push(layout),
            Err(Why::Busy) => {
                COUNT[BUSY].fetch_add(1, Relaxed);
                return None;
            }
            Err(Why::NoHeap) => {
                COUNT[NO_HEAP].fetch_add(1, Relaxed);
                s.refused.push((range.0, range.1, placement));
                return None;
            }
        }
    }
    let layout = s.layouts.iter().find(|l| l.range == range && l.placement == placement)?;
    let Some(place) = layout.places.get(&address) else {
        COUNT[LATE].fetch_add(1, Relaxed);
        return None;
    };
    if !same(&place.desc, desc) {
        COUNT[UNLIKE].fetch_add(1, Relaxed);
        return None;
    }
    Some((layout.heaps[place.heap].clone(), place.offset))
}

enum Why {
    Busy,
    NoHeap,
}

/// Which heap a resource of `desc` goes in on a host whose heaps hold one
/// kind: targets, other textures, buffers.
fn kind(desc: &D3D12_RESOURCE_DESC) -> usize {
    if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        2
    } else if (desc.Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)).0 != 0 {
        0
    } else {
        1
    }
}

/// The layout of reservation `range`, the pool's `placement`th, for
/// `members` (module comment).
fn lay_out(members: &BTreeMap<usize, Member>, range: (usize, usize), placement: u64) -> Result<Layout, Why> {
    let host = crate::host::host().ok_or(Why::NoHeap)?;
    let pages = crate::regions::pool_pages(range.0, range.1).ok_or(Why::Busy)?;
    // (The pages come in address order.)
    let under = |from: usize, to: usize| {
        let first = pages.partition_point(|p| p.0 < from & !(PAGE - 1));
        pages[first..].iter().take_while(move |p| p.0 < to).copied()
    };
    struct One {
        address: usize,
        end: usize,
        desc: D3D12_RESOURCE_DESC,
        size: u64,
        alignment: u64,
        heap: usize,
    }
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    // SAFETY: a plain query into a structure of the size given.
    let one_heap = unsafe {
        host.device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS,
            (&raw mut options).cast(),
            size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS>() as u32,
        )
    }
    .is_ok()
        && options.ResourceHeapTier.0 >= D3D12_RESOURCE_HEAP_TIER_2.0;
    let mut ones: Vec<One> = Vec::new();
    // By physical page: the members under it, each with the virtual page it
    // reaches it through.
    let mut by_page: HashMap<[usize; 2], Vec<(usize, usize)>> = HashMap::new();
    for (&address, m) in members.range(range.0..range.1) {
        // One the title gave no pages has no memory of the pool's.
        let mut any = false;
        for (va, page) in under(address, m.end) {
            by_page.entry(page).or_default().push((ones.len(), va));
            any = true;
        }
        if !any {
            continue;
        }
        let (size, alignment) = if m.desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
            (m.desc.Width.next_multiple_of(PAGE as u64), PAGE as u64)
        } else {
            // SAFETY: a plain query on a live device.
            let info = unsafe { host.device.GetResourceAllocationInfo(0, &[m.desc]) };
            if info.SizeInBytes == u64::MAX || info.Alignment == 0 {
                by_page.values_mut().for_each(|v| v.retain(|&(i, _)| i != ones.len()));
                continue;
            }
            // What it takes made castable, where the host says: no less
            // than that.
            let castable = castable_info(host, &m.desc, &m.casts);
            (
                info.SizeInBytes.max(castable.map_or(0, |c| c.0)),
                info.Alignment.max(castable.map_or(0, |c| c.1)).max(PAGE as u64),
            )
        };
        ones.push(One {
            address,
            end: m.end,
            desc: m.desc,
            size,
            alignment,
            heap: if one_heap { 0 } else { kind(&m.desc) },
        });
    }
    let ranges: Vec<(usize, usize)> = ones.iter().map(|o| (o.address, o.end)).collect();
    let (page_shares, byte_shares) = sharing(&ranges, by_page.values().map(Vec::as_slice));
    // Largest first, each at the lowest offset (0, or the end of one
    // placed) where everything placed that it would overlap shares a page
    // with it (with `strict`: shares bytes of a page with it).
    let strict = strict();
    let heaps_n = if one_heap { 1 } else { 3 };
    let packed: Vec<Packed> = ones.iter().map(|o| Packed { size: o.size, alignment: o.alignment, heap: o.heap }).collect();
    let keys: Vec<usize> = ones.iter().map(|o| o.address).collect();
    let (offsets, placed) = pack(&packed, &keys, heaps_n, if strict { &byte_shares } else { &page_shares });
    let (page_only, host_pairs) = page_only_overlaps(&placed, &byte_shares);
    let flags: [D3D12_HEAP_FLAGS; 3] = if one_heap {
        [D3D12_HEAP_FLAG_NONE; 3]
    } else {
        [D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES, D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS]
    };
    let mut heaps: Vec<ID3D12Heap> = Vec::new();
    let mut held = 0u64;
    for (n, there) in placed.iter().enumerate() {
        let top = there.iter().map(|p| p.1).max().unwrap_or(0).max(PAGE as u64).next_multiple_of(PAGE as u64);
        let alignment = there.iter().map(|p| ones[p.2].alignment).max().unwrap_or(PAGE as u64);
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: top.next_multiple_of(alignment),
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: alignment,
            Flags: flags[n],
        };
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: plain creation.
        let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
        let Some(heap) = made.as_ref().ok().and(heap) else {
            tracing::warn!(
                error = ?made.err(),
                bytes = desc.SizeInBytes,
                "alias pool: no heap for its host copies: each gets memory of its own"
            );
            return Err(Why::NoHeap);
        };
        crate::hostmem::heap(crate::hostmem::Pool::AliasPool, &heap);
        // The pool's members are the title's render targets and depth
        // buffers; with a host copy each they are committed and tagged by
        // `crate::resource` (`residency::for_texture_flags`), placed here
        // they take their heap's priority, which is theirs (high) unless
        // turned off (`residency::alias_pool`, LARP_RESIDENCY_ALIAS_POOL=0).
        if crate::residency::alias_pool() {
            crate::residency::set_heap(&host.device, &heap, crate::residency::Priority::Critical);
        }
        crate::host::name(&heap, || format!("the alias pool {:#x}+{:#x}, heap {n}", range.0, range.1 - range.0));
        held += desc.SizeInBytes;
        heaps.push(heap);
    }
    let own: u64 = ones.iter().map(|o| o.size).sum();
    COUNT[LAID_OUT].fetch_add(1, Relaxed);
    LAST[0].store(ones.len() as u64, Relaxed);
    LAST[1].store(own, Relaxed);
    LAST[2].store(held, Relaxed);
    tracing::debug!(
        "alias pool: {:#x}+{:#x} laid out on the host: {} members of {} with pages under them, {} MB with memory of its \
         own each, {} MB in {} heap(s), members overlapping only where the title has them share a page",
        range.0,
        range.1 - range.0,
        ones.len(),
        members.range(range.0..range.1).count(),
        own >> 20,
        held >> 20,
        heaps.len(),
    );
    // What the packing made of the title's sharing: pairs that share a page,
    // of them bytes of one; pairs over each other on the host, of them with
    // no byte in common on the console (a pass writing the one overwrites
    // the other here and never on the console).
    let pairs = |m: &[Vec<bool>]| m.iter().enumerate().map(|(i, row)| row[i + 1..].iter().filter(|&&s| s).count()).sum::<usize>();
    let only_bytes: u64 = page_only.iter().map(|o| o.2).sum();
    let trace = photo_trace();
    if trace || strict {
        tracing::info!(
            strict,
            "alias pool: {:#x}+{:#x} laid out on the host: {} members, {} MB with memory of its own each, {} MB in {} \
             heap(s); pairs whose title memory shares a physical page {}, of them touching the same bytes {}; pairs \
             over each other on the host {}, of them with no byte in common on the console {} ({} MB over each other)",
            range.0,
            range.1 - range.0,
            ones.len(),
            own >> 20,
            held >> 20,
            heaps.len(),
            pairs(&page_shares),
            pairs(&byte_shares),
            host_pairs,
            page_only.len(),
            only_bytes >> 20,
        );
    } else {
        tracing::debug!(
            "alias pool: pairs whose title memory shares a page {}, of them bytes {}; over each other on the host {}, of \
             them with no byte in common on the console {} ({} MB)",
            pairs(&page_shares),
            pairs(&byte_shares),
            host_pairs,
            page_only.len(),
            only_bytes >> 20,
        );
    }
    if trace {
        let mut largest = page_only.clone();
        largest.sort_by_key(|o| std::cmp::Reverse(o.2));
        for &(i, j, bytes) in largest.iter().take(24) {
            let (a, b) = (&ones[i], &ones[j]);
            tracing::info!(
                "alias pool: over each other on the host with no byte in common on the console: {:#x}..{:#x} {} at \
                 {:#x}+{:#x} and {:#x}..{:#x} {} at {:#x}+{:#x}, {:#x} bytes over each other",
                a.address,
                a.end,
                words(&a.desc),
                offsets[i],
                a.size,
                b.address,
                b.end,
                words(&b.desc),
                offsets[j],
                b.size,
                bytes,
            );
        }
    }
    let page_only: HashSet<(usize, usize)> = page_only
        .iter()
        .map(|&(i, j, _)| {
            let (a, b) = (ones[i].address, ones[j].address);
            (a.min(b), a.max(b))
        })
        .collect();
    let places = ones
        .iter()
        .enumerate()
        .map(|(i, o)| (o.address, Place { heap: o.heap, offset: offsets[i], desc: o.desc, size: o.size, end: o.end }))
        .collect();
    Ok(Layout { range, placement, heaps, places, released: Vec::new(), page_only })
}

/// The size and alignment of a texture of `desc` made castable to `casts`,
/// where there are any and the host has the call that says.
fn castable_info(host: &crate::host::Host, desc: &D3D12_RESOURCE_DESC, casts: &[u32]) -> Option<(u64, u64)> {
    use windows::Win32::Graphics::Direct3D12::{D3D12_MIP_REGION, D3D12_RESOURCE_DESC1, ID3D12Device12};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
    use windows::core::Interface;
    if casts.is_empty() {
        return None;
    }
    let device: ID3D12Device12 = host.device.cast().ok()?;
    let desc1 = D3D12_RESOURCE_DESC1 {
        Dimension: desc.Dimension,
        Alignment: desc.Alignment,
        Width: desc.Width,
        Height: desc.Height,
        DepthOrArraySize: desc.DepthOrArraySize,
        MipLevels: desc.MipLevels,
        Format: desc.Format,
        SampleDesc: desc.SampleDesc,
        Layout: desc.Layout,
        Flags: desc.Flags,
        SamplerFeedbackMipRegion: D3D12_MIP_REGION::default(),
    };
    let formats: Vec<DXGI_FORMAT> = casts.iter().map(|&f| DXGI_FORMAT(f as i32)).collect();
    let (count, list) = (formats.len() as u32, formats.as_ptr());
    // SAFETY: one description, its one list of `count` formats.
    let info = unsafe { device.GetResourceAllocationInfo3(0, 1, &desc1, Some(&count), Some(&list), None) };
    (info.SizeInBytes != u64::MAX && info.Alignment != 0).then_some((info.SizeInBytes, info.Alignment))
}

/// The diagnostics report's line.
#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].load(Relaxed));
    let members = state().as_ref().map_or(0, |s| s.members.len());
    tracing::debug!(
        "memory of the alias pool, shared on the host (on: {}): {members} title objects in it now; layouts made {}, the last \
         of {} members, {} MB with memory of its own each, {} MB in its heaps; host copies placed in a heap since the start: \
         {} textures, {} buffers; made with memory of their own: {} not in the layout (made after it), {} of another \
         description than laid out, {} whose placement the host refused (each expected 0); layouts put off because the \
         pages' table was busy {}, heaps refused {}",
        u8::from(crate::cardmem::share_pool()),
        c[LAID_OUT],
        LAST[0].load(Relaxed),
        LAST[1].load(Relaxed) >> 20,
        LAST[2].load(Relaxed) >> 20,
        c[PLACED_TEXTURES],
        c[PLACED_BUFFERS],
        c[LATE],
        c[UNLIKE],
        c[REFUSED],
        c[BUSY],
        c[NO_HEAP],
    );
}

#[cfg(test)]
mod reset_views_tests {
    use super::*;

    fn layout(placement: u64, released: &[u64]) -> Layout {
        Layout {
            range: (0x1000, 0x2000),
            placement,
            heaps: Vec::new(),
            places: HashMap::new(),
            released: released.to_vec(),
            page_only: HashSet::new(),
        }
    }

    const K: usize = PAGE;

    #[test]
    fn members_that_meet_inside_a_page_share_it_and_no_byte() {
        // A ends 0x8000 into the page at `va`, B begins there.
        let va = 0x10_0000;
        let (a, b) = ((va - K, va + 0x8000), (va + 0x8000, va + 3 * K));
        assert!(!touch_same_bytes(a, va, b, va));
        // Overlapping parts of the page do.
        assert!(touch_same_bytes((va, va + 0x9000), va, (va + 0x8000, va + K), va));
        // The same physical page under two virtual pages, the same offsets.
        assert!(touch_same_bytes((va, va + K), va, (5 * K, 6 * K), 5 * K));
        // Through two virtual pages, parts that do not meet by offset.
        assert!(!touch_same_bytes((va, va + 0x4000), va, (5 * K + 0x4000, 6 * K), 5 * K));
        // A range that does not reach the page.
        assert!(!touch_same_bytes((0, 0x10), va, (va, va + K), va));
    }

    #[test]
    fn sharing_tells_a_page_from_its_bytes() {
        let va = 0x20_0000;
        let ranges = [(va - K, va + 0x8000), (va + 0x8000, va + 2 * K), (va, va + K)];
        // One physical page under va, every member reaching it there.
        let group = [(0, va), (1, va), (2, va)];
        let (page, bytes) = sharing(&ranges, std::iter::once(&group[..]));
        assert!(page[0][1] && page[1][0] && page[0][2] && page[1][2]);
        assert!(!bytes[0][1] && !bytes[1][0], "meeting inside the page is no byte shared");
        assert!(bytes[0][2] && bytes[2][1]);
        assert!(!page[0][0] && !bytes[1][1]);
    }

    #[test]
    fn strict_packing_keeps_members_with_no_byte_in_common_apart() {
        // Two 1 MiB members meeting inside one page, and a third over both
        // pages' bytes.
        let ones = [Packed { size: 1 << 20, alignment: K as u64, heap: 0 }; 2];
        let keys = [0x100, 0x200];
        let page = vec![vec![false, true], vec![true, false]];
        let bytes = vec![vec![false; 2]; 2];
        let (loose, placed) = pack(&ones, &keys, 1, &page);
        assert_eq!(loose, vec![0, 0], "sharing a page lets the second go over the first");
        let (over, all) = page_only_overlaps(&placed, &bytes);
        assert_eq!((over, all), (vec![(0, 1, 1 << 20)], 1));
        let (strict, placed) = pack(&ones, &keys, 1, &bytes);
        assert_eq!(strict, vec![0, 1 << 20]);
        assert_eq!(page_only_overlaps(&placed, &bytes), (Vec::new(), 0));
        // Members that share bytes still overlap when strict.
        let (shared, placed) = pack(&ones, &keys, 1, &page);
        assert_eq!(shared, vec![0, 0]);
        assert_eq!(page_only_overlaps(&placed, &page).0, Vec::new());
    }

    #[test]
    fn the_switches_are_off_unless_one_or_on() {
        assert!(!switch_on(None));
        assert!(!switch_on(Some("0")));
        assert!(!switch_on(Some("")));
        assert!(!switch_on(Some("off")));
        assert!(switch_on(Some("1")));
        assert!(switch_on(Some(" 1 ")));
        assert!(switch_on(Some("ON")));
    }

    #[test]
    fn reset_views_require_grace_frames_and_settled_submissions() {
        let mut r = ResetViews::default();
        let mut old = layout(1, &[11, 22]);
        r.add(&mut old, 2, 100);
        assert!(old.released.is_empty());
        assert_eq!(r.after, 103);
        assert!(r.take(102, (5, 5)).is_none(), "grace period not reached");
        assert!(r.take(103, (5, 4)).is_none(), "submission still in flight");
        let keys = r.take(103, (5, 5)).expect("should release after grace + settle");
        assert_eq!(keys, HashSet::from([11, 22]));
        assert!(r.take(104, (5, 5)).is_none(), "keys already drained");
    }

    #[test]
    fn reset_views_ignore_current_placement_and_extend_on_successive_resets() {
        let mut r = ResetViews::default();
        let mut cur = layout(2, &[99]);
        r.add(&mut cur, 2, 10);
        assert_eq!(cur.released, vec![99]);
        assert_eq!(r.after, 0);

        let mut old1 = layout(1, &[1]);
        r.add(&mut old1, 2, 10);
        assert_eq!(r.after, 13);
        let mut old2 = layout(2, &[2]);
        r.add(&mut old2, 3, 12);
        assert_eq!(r.after, 15);
        assert!(r.take(14, (1, 1)).is_none());
        assert_eq!(r.take(15, (1, 1)), Some(HashSet::from([1, 2])));
    }
}
