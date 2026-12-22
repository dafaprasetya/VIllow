//! Host copies of memory the GPU owns outside the title's alias pool
//! (`crate::shadow`'s owned copies), placed in heaps shared by many.
//!
//! Each such copy was a committed buffer of its own. Making one is a call
//! into the kernel, 1 to 3 ms on an RTX 5060, on the title's render thread
//! that binds the view asking for it. A frame reset made about 210 of them
//! in one frame (190 to 370 ms of the reset's stall), and the world's entry
//! 2,320 (640 ms). Placing a buffer in a heap made already takes
//! microseconds.
//!
//! A copy is placed at the next free offset of the heap made last, and a
//! range is never placed twice: a heap is zeroed when it is made, so a copy
//! starts with zeroed bytes, as a committed buffer did. When a copy does not
//! fit, a new heap is made and the last one is let go here: each placed copy
//! holds its heap (`crate::poolheap::hold`), so a heap goes with the last
//! copy in it, after the card is done with that copy. A copy larger than
//! [`LARGEST`] is committed as before, and so is one whose heap or placement
//! the host refuses.
//!
//! **What heaps keep.** A copy that lives on keeps its whole heap, with the
//! ranges of copies gone before it. So the bytes of the copies alive
//! (`Counts::live`) and of the heaps they keep (`Counts::kept`) are
//! counted, and a heap is made only while the heaps kept, with it, stay
//! within twice the copies alive and [`SLACK`] ([`may_grow`]). Past that a
//! copy is committed on its own until copies are let go. So the heaps
//! kept never pass twice the most bytes of copies alive at once, the slack
//! and the heap being filled; a committed buffer each kept the bytes alive.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, ID3D12Heap,
};

/// The bytes of a heap (default, large-VRAM cards).
const HEAP: u64 = 16 << 20;
/// Smaller slab size on compact-copy cards (AMD < 10 GiB on Windows) so a single
/// surviving copy pins at most 2 MiB instead of 16 MiB (both VRAM and shared RAM).
const COMPACT_HEAP: u64 = 2 << 20;
/// The largest copy placed: one heap holds 16 of them at least (or 2 on compact).
const LARGEST: u64 = 1 << 20;
/// A buffer's placement alignment.
const ALIGN: u64 = 1 << 16;
/// What the heaps kept may hold past twice the copies alive.
const SLACK: u64 = 64 << 20;
const COMPACT_SLACK: u64 = 16 << 20;

fn slab_limits() -> (u64, u64) {
    if crate::cardmem::pack_copies() {
        (COMPACT_HEAP, COMPACT_SLACK)
    } else {
        (HEAP, SLACK)
    }
}

/// The bytes of copies placed and alive, of the heaps that hold them
/// (with the one placed in now), and of heaps being made outside the lock
/// (counted so concurrent misses cannot all pass the budget).
#[derive(Default)]
struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
    reserved: AtomicU64,
}

static COUNTS: Counts = Counts {
    live: AtomicU64::new(0),
    kept: AtomicU64::new(0),
    reserved: AtomicU64::new(0),
};

/// Accounts for a heap being made outside the slab mutex, including unwinding.
struct Reservation(&'static Counts, u64);

impl Drop for Reservation {
    fn drop(&mut self) {
        self.0.reserved.fetch_sub(self.1, Relaxed);
    }
}

/// A heap's share of `Counts::kept`, given back when the last copy in it
/// and the heap's turn as the one placed in are over.
struct Book {
    counts: &'static Counts,
    heap_bytes: u64,
}

impl Drop for Book {
    fn drop(&mut self) {
        self.counts.kept.fetch_sub(self.heap_bytes, Relaxed);
    }
}

/// A copy's place: kept with the copy, it counts the copy's bytes as alive
/// and its heap as kept until the copy is let go.
pub(crate) struct Placed {
    book: Arc<Book>,
    bytes: u64,
}

impl Drop for Placed {
    fn drop(&mut self) {
        self.book.counts.live.fetch_sub(self.bytes, Relaxed);
    }
}

fn fit_in(next: u64, size: u64, heap_bytes: u64) -> Option<(u64, u64)> {
    let at = next.checked_next_multiple_of(ALIGN)?;
    let end = at.checked_add(size.checked_next_multiple_of(ALIGN)?)?;
    (end <= heap_bytes).then_some((at, end))
}

fn fit(next: u64, size: u64) -> Option<(u64, u64)> {
    fit_in(next, size, HEAP)
}

fn may_grow_with(live: u64, kept: u64, size: u64, heap_bytes: u64, slack: u64) -> bool {
    kept.saturating_add(heap_bytes)
        <= live
            .saturating_add(size)
            .saturating_mul(2)
            .saturating_add(slack)
}

/// Whether one more heap may be made for a copy of `size` bytes, with
/// `live` bytes of copies alive and `kept` bytes of heaps kept.
#[cfg(test)]
fn may_grow(live: u64, kept: u64, size: u64) -> bool {
    may_grow_with(live, kept, size, HEAP, SLACK)
}

/// Whether one more heap may be made for a copy of `size` bytes, with `live` bytes of copies alive, `kept` bytes of heaps kept and
/// `reserved` bytes of heaps in flight outside the lock.

/// The heap placed in now, and its next free offset.
struct Now<H> {
    heap: H,
    next: u64,
    heap_bytes: u64,
    book: Arc<Book>,
}

/// The heaps copies are placed in, of `H` (a host heap; a stand-in in the
/// tests).
struct Slabs<H> {
    counts: &'static Counts,
    now: Option<Now<H>>,
}

impl<H: Clone> Slabs<H> {
    /// Tries to place `bytes` (already aligned to [`ALIGN`]) in the current heap without making a
    /// new one.
    fn try_fit(&mut self, bytes: u64) -> Option<(H, u64, Placed)> {
        let counts = self.counts;
        let n = self.now.as_mut()?;
        let (at, end) = fit_in(n.next, bytes, n.heap_bytes)?;
        n.next = end;
        counts.live.fetch_add(bytes, Relaxed);
        let placed = Placed {
            book: n.book.clone(),
            bytes,
        };
        Some((n.heap.clone(), at, placed))
    }

    #[cfg(test)]
    fn place(&mut self, size: u64, make: impl FnOnce() -> Option<H>) -> Option<(H, u64, Placed)> {
        self.place_with(size, HEAP, SLACK, |_| make())
    }

    /// A heap and an offset in it, never placed before, for a buffer of
    /// `size` bytes, made by `make` if the last does not hold it; `None`
    /// for a copy to commit on its own.
    #[cfg(test)]
    fn place_with(
        &mut self,
        size: u64,
        heap_bytes: u64,
        slack: u64,
        make: impl FnOnce(u64) -> Option<H>,
    ) -> Option<(H, u64, Placed)> {
        if size == 0 || size > LARGEST {
            return None;
        }
        let bytes = size.next_multiple_of(ALIGN);
        if let Some(hit) = self.try_fit(bytes) {
            return Some(hit);
        }
        // The last heap is let go here: the copies in it hold it.
        self.now = None;
        if !may_grow_with(self.counts.live.load(Relaxed), self.counts.kept.load(Relaxed), bytes, heap_bytes, slack) {
            return None;
        }
        let heap = make(heap_bytes)?;
        self.counts.kept.fetch_add(heap_bytes, Relaxed);
        let book = Arc::new(Book { counts: self.counts, heap_bytes });
        let (at, end) = fit_in(0, bytes, heap_bytes)?;
        self.counts.live.fetch_add(bytes, Relaxed);
        let placed = Placed {
            book: book.clone(),
            bytes,
        };
        self.now = Some(Now {
            heap: heap.clone(),
            next: end,
            heap_bytes,
            book,
        });
        Some((heap, at, placed))
    }
}

/// Places a copy of `size` bytes in `slabs`, releasing the mutex across `make` (`device.CreateHeap`)
/// and across any retired/unused heap drop so concurrent recording threads are never stalled by a
/// 16 MiB kernel heap creation. Concurrent misses reserve the candidate heap's bytes under the mutex,
/// counted with the heaps kept, before releasing it, so a burst of misses cannot all pass [`may_grow`]
/// and commit heaps at once past the budget.
/// From AMER (github.com/MorizBrasco/amer) 59235df / larpcity PR #5400, GPL-3.0-or-later.
fn place_in<H: Clone>(
    slabs: &Mutex<Slabs<H>>,
    size: u64,
    heap_bytes: u64,
    slack: u64,
    make: impl FnOnce(u64) -> Option<H>,
) -> Option<(H, u64, Placed)> {
    if size == 0 || size > LARGEST {
        return None;
    }
    let bytes = size.next_multiple_of(ALIGN);
    // Retired heap objects are always dropped after the slab mutex is released.
    // Both retirement sites below can fire in one call (a drained current heap
    // before `make`, then another thread's installed heap after it), so they
    // accumulate here rather than overwrite: an overwrite would drop the first
    // retired heap at the assignment, under the mutex.
    let mut retired: Vec<H> = Vec::new();
    let (counts, reservation) = {
        let mut s = slabs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = s.try_fit(bytes) {
            return Some(hit);
        }
        // A drained current heap cannot serve this copy and must stop pinning its
        // budget before the pre-make check. Drop its Book under the lock so the
        // kept count reflects the freed heap, but defer the potentially expensive
        // heap drop until after the mutex is released.
        if s.now
            .as_ref()
            .is_some_and(|n| Arc::strong_count(&n.book) == 1)
        {
            if let Some(now) = s.now.take() {
                let Now { heap, book, .. } = now;
                drop(book);
                retired.push(heap);
            }
        }
        // Reserve the candidate under the mutex so concurrent misses cannot all
        // pass the budget check with nothing counted as in flight.
        let pressure = s
            .counts
            .kept
            .load(Relaxed)
            .saturating_add(s.counts.reserved.load(Relaxed));
        if !may_grow_with(s.counts.live.load(Relaxed), pressure, bytes, heap_bytes, slack) {
            return None;
        }
        s.counts.reserved.fetch_add(heap_bytes, Relaxed);
        (s.counts, Reservation(s.counts, heap_bytes))
    };
    // make runs unlocked; the reservation is released even if the factory panics.
    let heap = make(heap_bytes);
    let mut s = slabs.lock().unwrap_or_else(|e| e.into_inner());
    drop(reservation);
    if let Some(hit) = s.try_fit(bytes) {
        return Some(hit);
    }
    // The heap placed in now does not fit this copy. If its copies are all gone, retire it: its book
    // goes now (an atomic, so `kept` drops at once and the budget below sees the truth, not a heap
    // pinning bytes that serve nothing); only the heap waits for the lock. It joins any heap the
    // pre-make check retired - both drop after the lock is let go, never under it.
    if s.now
        .as_ref()
        .is_some_and(|n| Arc::strong_count(&n.book) == 1)
    {
        if let Some(now) = s.now.take() {
            retired.push(now.heap);
        }
    }
    if !may_grow_with(counts.live.load(Relaxed), counts.kept.load(Relaxed), bytes, heap_bytes, slack) {
        return None;
    }
    let Some(heap) = heap else {
        return None;
    };
    counts.kept.fetch_add(heap_bytes, Relaxed);
    // The replaced heap (if any) joins `retired` below: it is dropped after the lock
    // is let go, never under it.
    let replaced = s.now.replace(Now {
        heap,
        next: 0,
        heap_bytes,
        book: Arc::new(Book { counts, heap_bytes }),
    });
    let result = s.try_fit(bytes);
    drop(s);
    if let Some(now) = replaced {
        drop(now);
    }
    drop(retired);
    result
}

static SHARED_COUNTS: Counts = Counts {
    live: AtomicU64::new(0),
    kept: AtomicU64::new(0),
    reserved: AtomicU64::new(0),
};
static SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs {
    counts: &COUNTS,
    now: None,
});
static SHARED: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs {
    counts: &SHARED_COUNTS,
    now: None,
});

/// A heap and an offset in it, never placed before, for a buffer of
/// `size` bytes, and the place to keep with the copy; `None` for a copy to
/// commit on its own. A heap is made outside the slab mutex (see
/// [`place_in`]), so concurrent recorders are never stalled on a 1-3 ms
/// `CreateHeap`.
pub(crate) fn place(size: u64) -> Option<(ID3D12Heap, u64, Placed)> {
    if !on() {
        return None;
    }
    let (heap_bytes, slack) = slab_limits();
    place_in(&SLABS, size, heap_bytes, slack, |hb| make(false, hb))
}

/// Pool small `uploaded_copy` (VRAM) and `mirrored` (shared L0) shadow buffers
/// in shared slabs (`LARP_SHADOW_SLABS`, default ON; `0` disables).
/// Retains the slab heap on the resource itself before publishing.
pub(crate) fn shadow_buffer(
    size: u64,
    shared: bool,
) -> Option<(windows::Win32::Graphics::Direct3D12::ID3D12Resource, Placed)> {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if size == 0
        || size > LARGEST
        || !crate::perf_flags::env_bool(&ON, "LARP_SHADOW_SLABS", "pool small shadow buffers")
    {
        return None;
    }
    let (heap, offset, placed) = if shared {
        let (heap_bytes, slack) = slab_limits();
        place_in(&SHARED, size, heap_bytes, slack, |hb| make(true, hb))?
    } else {
        place(size)?
    };
    let buffer = crate::host::host()?.uav_buffer_from(&heap, offset, size)?;
    if !crate::poolheap::hold(&buffer, &heap) {
        return None;
    }
    crate::host::note_buffer(if shared { "shared" } else { "unordered access" }, &buffer, size);
    Some((buffer, placed))
}

/// `LARP_OWNED_SLAB=0` (or `off`/`false`/`no`): every such copy committed
/// on its own, as before (rdna2-hybrid valve for A/B; read once).
fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("LARP_OWNED_SLAB").is_ok_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
        });
        tracing::info!(on, "owned copies: small ones placed in shared heaps (LARP_OWNED_SLAB)");
        on
    })
}

fn properties(shared: bool) -> D3D12_HEAP_PROPERTIES {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_CPU_PAGE_PROPERTY_WRITE_BACK, D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_L0,
    };
    if shared {
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        }
    } else {
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        }
    }
}

fn make(shared: bool, heap_bytes: u64) -> Option<ID3D12Heap> {
    let host = crate::host::host()?;
    let counts = if shared { &SHARED_COUNTS } else { &COUNTS };
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: heap_bytes,
        Properties: properties(shared),
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: [std::sync::Once; 2] = [const { std::sync::Once::new() }; 2];
        SAID[usize::from(shared)].call_once(|| {
            tracing::warn!(error = ?made.err(), shared, "host copies: no heap to place them in: each is made on its own (said once)")
        });
        return None;
    };
    crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
    crate::host::name(&heap, || {
        if shared {
            "shared buffer copies".to_owned()
        } else {
            "host copies of memory the GPU owns".to_owned()
        }
    });
    tracing::debug!(
        shared,
        heap_mb = heap_bytes >> 20,
        live_mb = counts.live.load(Relaxed) >> 20,
        kept_mb = (counts.kept.load(Relaxed) + heap_bytes) >> 20,
        "host copies: a heap made for buffer copies"
    );
    Some(heap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn counts() -> &'static Counts {
        Box::leak(Box::default())
    }

    #[test]
    fn copies_are_placed_one_after_another_on_64_kib() {
        assert_eq!(fit(0, 1), Some((0, ALIGN)));
        assert_eq!(fit(ALIGN, 3 * ALIGN), Some((ALIGN, 4 * ALIGN)));
        assert_eq!(fit(ALIGN + 1, ALIGN), Some((2 * ALIGN, 3 * ALIGN)));
    }

    #[test]
    fn a_copy_that_does_not_fit_asks_for_a_new_heap() {
        assert_eq!(fit(HEAP - ALIGN, ALIGN), Some((HEAP - ALIGN, HEAP)));
        assert_eq!(fit(HEAP - ALIGN, ALIGN + 1), None);
        assert_eq!(fit(HEAP, 1), None);
        assert_eq!(fit(u64::MAX - 1, ALIGN), None);
    }

    #[test]
    fn the_largest_copy_fits_a_fresh_heap_many_times() {
        const { assert!(LARGEST <= HEAP / 16) };
        assert_eq!(fit(0, LARGEST), Some((0, LARGEST)));
    }

    #[test]
    fn copies_and_heaps_are_counted_until_let_go() {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            counts: c,
            now: None,
        };
        let a = slabs.place(1, || Some(1)).unwrap();
        let b = slabs.place(ALIGN + 1, || unreachable!()).unwrap();
        assert_eq!((a.0, a.1, b.0, b.1), (1, 0, 1, ALIGN));
        assert_eq!(
            (c.live.load(Relaxed), c.kept.load(Relaxed)),
            (3 * ALIGN, HEAP)
        );
        assert!(slabs.place(LARGEST + 1, || unreachable!()).is_none());
        drop((a, b));
        assert_eq!(c.live.load(Relaxed), 0);
        // The heap placed in now is still kept.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        slabs.now = None;
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// Places 200,000 copies of 64 KiB, the `n`th let go `life(n)` copies
    /// later (never for `None`), and checks after each that the heaps kept
    /// stay within twice the most copies alive so far, the slack and the
    /// heap being filled. Returns the copies placed, those left to commit,
    /// and the bytes of copies alive and of heaps kept at the end.
    fn churn(life: impl Fn(u32) -> Option<u32>) -> (u32, u32, u64, u64) {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            counts: c,
            now: None,
        };
        let mut alive: std::collections::BTreeMap<u32, Vec<Placed>> = Default::default();
        let mut forever = Vec::new();
        let (mut placed, mut committed, mut most) = (0, 0, 0);
        for n in 0..200_000u32 {
            alive.remove(&n);
            match slabs.place(ALIGN, || Some(n)) {
                Some((_, _, p)) => {
                    placed += 1;
                    match life(n) {
                        Some(l) => alive.entry(n + l.max(1)).or_default().push(p),
                        None => forever.push(p),
                    }
                }
                None => committed += 1,
            }
            let (live, kept) = (c.live.load(Relaxed), c.kept.load(Relaxed));
            most = most.max(live);
            assert!(
                kept <= 2 * most + SLACK + HEAP,
                "kept {kept} most alive {most} at {n}"
            );
        }
        (
            placed,
            committed,
            c.live.load(Relaxed),
            c.kept.load(Relaxed),
        )
    }

    /// Copies let go after a few hundred others, as a frame's are: all are
    /// placed.
    #[test]
    fn short_lived_copies_are_all_placed() {
        let (placed, committed, _, kept) = churn(|n| Some(200 + n % 300));
        assert_eq!((placed, committed), (200_000, 0));
        // The copies of about two heaps alive at the end.
        assert!(kept <= 3 * HEAP, "kept {kept}");
    }

    /// Lifetimes from one copy to about 100,000, spread: the heaps kept stay
    /// within the bound, and every copy is placed or committed.
    #[test]
    fn staggered_lifetimes_stay_within_the_bound() {
        let (placed, committed, _, _) = churn(|n| Some(n.wrapping_mul(2_654_435_761) % 100_000));
        assert_eq!(placed + committed, 200_000);
    }

    /// One copy in seven kept for good pins every heap: past the bound the
    /// rest are committed on their own, and the heaps kept stay within it.
    #[test]
    fn copies_kept_for_good_fall_back_to_their_own_buffers() {
        let (placed, committed, _, _) = churn(|n| (n % 7 != 0).then_some(300));
        assert!(
            placed > 0 && committed > 0,
            "placed {placed} committed {committed}"
        );
    }

    /// Near the budget, concurrent misses reserve under the mutex: only the
    /// headroom for one heap is in flight and the rest fall back to their own
    /// buffers, so the heaps kept never pass the cap. From AMER (github.com/MorizBrasco/amer)
    /// 59235df / larpcity PR #558, GPL-3.0-or-later.
    #[test]
    fn concurrent_misses_near_the_budget_create_at_most_one_heap() {
        const THREADS: usize = 5;
        let c = counts();
        c.kept.store(3 * HEAP, Relaxed);
        let slabs = Arc::new(Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        }));
        let creators = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(std::sync::Barrier::new(THREADS));
        let mut handles = Vec::with_capacity(THREADS);

        for id in 0..THREADS {
            let slabs = Arc::clone(&slabs);
            let creators = Arc::clone(&creators);
            let peak = Arc::clone(&peak);
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                place_in(&slabs, ALIGN, HEAP, SLACK, |_| {
                    creators.fetch_add(1, Relaxed);
                    let in_flight = (c.kept.load(Relaxed) + c.reserved.load(Relaxed)) as usize;
                    peak.fetch_max(in_flight, Relaxed);
                    Some(id as u32 + 1)
                })
            }));
        }
        let results: Vec<Option<(u32, u64, Placed)>> =
            handles.into_iter().map(|h| h.join().unwrap()).collect();

        assert!(
            creators.load(Relaxed) <= 1,
            "creators {}",
            creators.load(Relaxed)
        );
        assert!(
            peak.load(Relaxed) <= 4 * HEAP as usize,
            "peak {}",
            peak.load(Relaxed)
        );
        let placed = results.iter().filter(|r| r.is_some()).count();
        assert!(placed >= 1, "the creating miss is placed");
        assert_eq!(c.reserved.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 4 * HEAP);
        assert_eq!(c.live.load(Relaxed), placed as u64 * ALIGN);

        drop(results);
        let old = slabs.lock().unwrap().now.take();
        drop(old);
    }
}
