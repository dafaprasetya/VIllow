//! Single-maker coalescing for misses of the pinned upload rings: the
//! pieces' upload memory (`crate::pieces`, 32 MiB) and the texture events'
//! upload arenas (`crate::texevents`, 32 MiB).
//!
//! From larpcity (git.larpcity.xyz/larpcity/larp) e9f4282,
//! GPL-3.0-or-later: "coalesce pinned upload arena misses" (#435). Upstream
//! the gate lives in `ahead.rs` (adapted there from `ka1qux/clancy-larp`
//! `51d5e554`, GPL-3.0-or-later), next to a background worker that makes
//! upload memory ahead (`LARP_UPLOAD_AHEAD`); VIllow (Larp-Navi) has no such
//! worker, so only the gate is taken over, without the worker's priority
//! boost.
//!
//! When several threads find a ring full at once, each used to create its
//! own 32 MiB buffer with no lock held, and all but one were let go again.
//! With `LARP_UPLOAD_SINGLEFLIGHT=1` (opt-in, off by default, as upstream
//! until an A/B shows a benefit) the first gets a ticket and makes the
//! arena; the others wait up to [`WAIT_MOST`] for it, then look at the ring
//! again before making one themselves. The ticket is a marker, not a held
//! mutex: no lock is held across the D3D12 allocation.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long a thread that runs out waits for another's making.
pub(crate) const WAIT_MOST: Duration = Duration::from_millis(250);

/// Single-maker coalescing gate per upload memory kind.
///
/// Never held across D3D12 allocations.
pub(crate) struct Gate {
    state: Mutex<GateState>,
    moved: Condvar,
    #[cfg(test)]
    waiting_cv: Condvar,
    waits: AtomicU64,
    timeouts: AtomicU64,
}

struct GateState {
    /// The kinds being made now.
    making: Vec<&'static str>,
    /// Threads currently waiting for an active maker.
    waiting: usize,
}

/// Exclusive right to create upload memory for `kind`.
///
/// Dropping the ticket releases `kind` and wakes all coalesced waiters (also
/// when the maker unwinds); callers drop it after installing the created
/// memory and releasing the pool's lock.
pub(crate) struct Ticket<'a> {
    gate: &'a Gate,
    kind: &'static str,
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        let mut g = self.gate.state.lock().unwrap_or_else(|e| e.into_inner());
        g.making.retain(|&k| k != self.kind);
        drop(g);
        self.gate.moved.notify_all();
    }
}

/// Decision returned by [`Gate::turn_with`] for a thread that hit exhaustion.
pub(crate) enum Turn<'a> {
    /// This thread allocates now: with a [`Ticket`] if it became the single
    /// maker, or `None` if coalescing is off or the bounded wait expired.
    Make(Option<Ticket<'a>>),
    /// Another maker finished meanwhile: re-check the pool before allocating.
    Again,
}

impl Gate {
    pub(crate) const fn new() -> Self {
        Self {
            state: Mutex::new(GateState { making: Vec::new(), waiting: 0 }),
            moved: Condvar::new(),
            #[cfg(test)]
            waiting_cv: Condvar::new(),
            waits: AtomicU64::new(0),
            timeouts: AtomicU64::new(0),
        }
    }

    pub(crate) fn waits(&self) -> u64 {
        self.waits.load(Ordering::Relaxed)
    }

    pub(crate) fn timeouts(&self) -> u64 {
        self.timeouts.load(Ordering::Relaxed)
    }

    /// Blocks up to `timeout` until at least `expected` callers are parked in
    /// [`Self::turn_with`], enabling deterministic concurrency tests without sleeps.
    #[cfg(test)]
    pub(crate) fn wait_until_waiting(&self, expected: usize, timeout: Duration) -> bool {
        let until = Instant::now() + timeout;
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while g.waiting < expected {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else {
                return false;
            };
            g = self.waiting_cv.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }

    /// A maker ticket for `kind` without waiting, or `None` if another thread
    /// is already making `kind`.
    #[cfg(test)]
    pub(crate) fn try_ticket(&self, kind: &'static str) -> Option<Ticket<'_>> {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if g.making.contains(&kind) {
            return None;
        }
        g.making.push(kind);
        Some(Ticket { gate: self, kind })
    }

    /// Coalesces a thread that hit exhaustion for `kind`:
    /// - If no maker is active, grants `Turn::Make(Some(ticket))`.
    /// - If another thread is making `kind`, waits up to `most` and returns
    ///   `Turn::Again` when the maker finishes or `Turn::Make(None)` on
    ///   timeout.
    pub(crate) fn turn_with(&self, kind: &'static str, most: Duration) -> Turn<'_> {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !g.making.contains(&kind) {
            g.making.push(kind);
            return Turn::Make(Some(Ticket { gate: self, kind }));
        }
        self.waits.fetch_add(1, Ordering::Relaxed);
        let until = Instant::now() + most;
        g.waiting += 1;
        #[cfg(test)]
        self.waiting_cv.notify_all();
        let turn = loop {
            if !g.making.contains(&kind) {
                break Turn::Again;
            }
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else {
                self.timeouts.fetch_add(1, Ordering::Relaxed);
                break Turn::Make(None);
            };
            g = self.moved.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        };
        g.waiting -= 1;
        turn
    }
}

static GATE: Gate = Gate::new();

fn turn_pinned_with<'a>(gate: &'a Gate, kind: &'static str, singleflight: bool, most: Duration) -> Turn<'a> {
    if singleflight { gate.turn_with(kind, most) } else { Turn::Make(None) }
}

/// Coalesces an exhausted pinned upload-ring caller for `kind` when
/// `LARP_UPLOAD_SINGLEFLIGHT` is on; otherwise falls back to inline creation
/// with no ticket.
pub(crate) fn turn_pinned(kind: &'static str) -> Turn<'static> {
    turn_pinned_with(&GATE, kind, crate::perf_flags::upload_singleflight(), WAIT_MOST)
}

/// For `crate::made`'s periodic log line: waits for another's making, and
/// of them those that timed out, since the start.
pub(crate) fn counts() -> [u64; 2] {
    [GATE.waits(), GATE.timeouts()]
}

/// Rechecks a pinned upload ring after taking its per-kind maker turn. The
/// ticket is a marker, not a held mutex: callers keep it across allocation,
/// then release it after installing the arena and dropping the ring lock.
pub(crate) fn recheck_after_upload_turn<'a, C, W>(
    want: W,
    turn: impl FnOnce() -> Turn<'a>,
    mut cut: impl FnMut() -> Result<C, W>,
) -> (W, Option<C>, Option<Ticket<'a>>) {
    let ticket = match turn() {
        Turn::Again => None,
        Turn::Make(ticket) => ticket,
    };
    match cut() {
        Ok(cut) => {
            drop(ticket);
            (want, Some(cut), None)
        }
        Err(want) => (want, None, ticket),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn pinned_ring_singleflight_waits_behind_one_maker_and_is_off_by_default() {
        let gate = Arc::new(Gate::new());
        let Turn::Make(Some(ticket)) = turn_pinned_with(&gate, "pieces upload arenas", true, Duration::from_secs(10))
        else {
            panic!("explicitly enabled pinned singleflight must acquire a maker ticket");
        };

        let waiter_gate = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || {
            matches!(
                turn_pinned_with(&waiter_gate, "pieces upload arenas", true, Duration::from_secs(10)),
                Turn::Again
            )
        });
        assert!(
            gate.wait_until_waiting(1, Duration::from_secs(5)),
            "pinned-ring sibling must wait behind the active maker"
        );
        drop(ticket);
        assert!(waiter.join().unwrap());
        assert_eq!(gate.waits(), 1);
        assert_eq!(gate.timeouts(), 0);

        let disabled = Gate::new();
        assert!(
            matches!(
                turn_pinned_with(&disabled, "pieces upload arenas", false, Duration::from_secs(1)),
                Turn::Make(None)
            ),
            "singleflight off must fall back inline"
        );
        // Another kind is not held up by this one's maker.
        let _pieces = disabled.try_ticket("pieces upload arenas").unwrap();
        assert!(matches!(
            turn_pinned_with(&disabled, "texture events' upload arenas", true, Duration::from_secs(1)),
            Turn::Make(Some(_))
        ));
    }

    #[test]
    fn gate_wakes_a_parked_sibling_when_the_ticket_holder_panics() {
        let gate = Arc::new(Gate::new());
        let Turn::Make(Some(ticket)) = gate.turn_with("panicking maker", Duration::from_secs(30)) else {
            panic!("first caller must own the maker ticket");
        };

        let waiter_gate = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || {
            matches!(waiter_gate.turn_with("panicking maker", Duration::from_secs(30)), Turn::Again)
        });
        assert!(
            gate.wait_until_waiting(1, Duration::from_secs(5)),
            "the sibling must be parked before the maker unwinds"
        );

        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _ticket = ticket;
            panic!("simulated panic while holding the maker ticket");
        }));
        assert!(panic.is_err());
        assert!(waiter.join().unwrap(), "dropping the ticket during unwind must wake the sibling with Turn::Again");
        assert_eq!(gate.timeouts(), 0, "the wakeup must not depend on the wait timeout");
    }

    #[test]
    fn gate_falls_back_inline_after_the_bounded_wait() {
        let gate = Gate::new();
        let ticket = gate.try_ticket("slow maker").unwrap();
        assert!(matches!(gate.turn_with("slow maker", Duration::from_millis(20)), Turn::Make(None)));
        assert_eq!(gate.timeouts(), 1, "the bounded inline wait is reported as a timeout");
        drop(ticket);
        assert!(gate.try_ticket("slow maker").is_some());
    }

    #[test]
    fn upload_miss_rechecks_ring_after_another_maker_finishes() {
        let (want, cut, ticket) = recheck_after_upload_turn("arena", || Turn::Again, || Ok::<_, &str>(42));
        assert_eq!(want, "arena");
        assert_eq!(cut, Some(42));
        assert!(ticket.is_none());

        let (want, cut, ticket) = recheck_after_upload_turn("arena", || Turn::Make(None), || Ok::<_, &str>(43));
        assert_eq!(want, "arena");
        assert_eq!(cut, Some(43), "a timed-out caller still rechecks before allocating");
        assert!(ticket.is_none());
    }

    #[test]
    fn upload_miss_after_turn_again_recheck_falls_back_to_inline_arena() {
        struct Want(Arc<std::sync::atomic::AtomicUsize>);
        impl Want {
            fn make(self) -> Option<u32> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Some(42)
            }
        }

        let inline_makes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let make_want = || Want(Arc::clone(&inline_makes));
        let (want, cut, ticket) = recheck_after_upload_turn(make_want(), || Turn::Again, || Err::<u32, Want>(make_want()));

        assert!(cut.is_none());
        assert!(ticket.is_none(), "Turn::Again carries no maker ticket");
        assert_eq!(want.make(), Some(42), "the caller creates its arena inline");
        assert_eq!(inline_makes.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn upload_miss_keeps_maker_ticket_when_recheck_still_misses() {
        let gate = Gate::new();
        let Turn::Make(Some(ticket)) = gate.turn_with("pieces upload test", Duration::from_secs(1)) else {
            panic!("test must acquire the maker ticket");
        };
        let (want, cut, ticket) = recheck_after_upload_turn(
            "arena",
            || Turn::Make(Some(ticket)),
            || Err::<u32, &str>("still needs an arena"),
        );
        assert_eq!(want, "still needs an arena");
        assert!(cut.is_none());
        let ticket = ticket.expect("maker ticket must stay alive across allocation");
        assert!(
            gate.try_ticket("pieces upload test").is_none(),
            "a second maker must not enter while the first allocation is in flight"
        );
        drop(ticket);
        assert!(gate.try_ticket("pieces upload test").is_some(), "the gate must release after the first allocation completes");
    }
}
