//! Shared plumbing for every larp crate and tool.
//!
//! * [`config`]: where the user's files live (never inside the repository).
//! * [`policy`]: the runtime half of rule #1, refusing to write
//!   game-derived data into the source tree.
//! * [`logging`]: one tracing setup for all binaries.
//! * [`runinfo`]: facts about the run that the log's summaries repeat.
//! * [`phase`] and [`flight`]: the per-frame phase timeline
//!   (`LARP_PHASE_LOG`) and the hitch flight recorder
//!   (`LARP_FLIGHT_RECORDER`), both off by default.

pub mod config;
pub mod flight;
pub mod i18n;
pub mod logging;
pub mod pad;
pub mod phase;
pub mod policy;
pub mod runinfo;
pub mod switch;

pub use config::Config;
pub use policy::{PolicyError, ensure_outside_repo};

/// Native ultrawide output selected and verified by the runner before GPU startup.
pub static NATIVE_OUTPUT: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();
