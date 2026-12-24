//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Every optimization defaults to ON; set `<FLAG>=0` or `<FLAG>=off` to
//! disable it for A/B testing without rebuilding. `LARP_UPLOAD_SINGLEFLIGHT`
//! is opt-in and defaults OFF.

use std::sync::OnceLock;

#[inline]
pub(crate) fn env_bool(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = flag_on(std::env::var_os(var).as_deref());
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

/// Whether a flag's value leaves its optimization on: unset, or anything but
/// `0` / `off`. The value is trimmed first: `set LARP_OPT_COPY_BATCH=0 ` in a
/// `.cmd` keeps the space, and the switch must still turn the path off.
fn flag_on(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(|v| v.to_str())
        .map(str::trim)
        .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"))
}

#[inline]
pub(crate) fn fast_heap_tables() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_FAST_HEAP_TABLES", "fast heap table cache")
}

#[inline]
pub(crate) fn opt_copy_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_COPY_BATCH", "copy-upload batching & coalescing")
}

#[inline]
pub(crate) fn opt_view_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_VIEW_MIRROR", "descriptor view mirror fast path")
}

#[inline]
pub(crate) fn opt_list_reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_LIST_REUSE", "command-list reset/recycle fast path")
}

#[inline]
pub(crate) fn opt_release_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "LARP_OPT_RELEASE_HELD",
        "non-blocking release_held + bounded COM reaper",
    )
}

/// Whether to install the title's native fence wait detour on supported builds.
pub fn opt_fence_wait() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_FENCE_WAIT", "title fence wait")
}

#[inline]
pub(crate) fn opt_skip_untouched_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "LARP_OPT_SKIP_UNTOUCHED_LISTS",
        "skip submitting untouched title command lists",
    )
}

// From larpcity (git.larpcity.xyz/larpcity/larp) e9f4282, GPL-3.0-or-later:
/// Whether pinned upload-ring arena misses are coalesced
/// (`crate::uploadgate`; opt-in, default off).
#[inline]
pub(crate) fn upload_singleflight() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = upload_singleflight_value(std::env::var_os("LARP_UPLOAD_SINGLEFLIGHT").as_deref());
        tracing::info!(on, "perf: single-maker coalescing for pinned upload arenas (LARP_UPLOAD_SINGLEFLIGHT)");
        on
    })
}

/// On only for a switch's on word (`1`, `on`, `true`, `yes`); unset, an off
/// word or anything else (with a warning) leaves it off.
fn upload_singleflight_value(value: Option<&std::ffi::OsStr>) -> bool {
    larp_core::switch::word_in(
        "LARP_UPLOAD_SINGLEFLIGHT",
        value,
        &["1", "on", "true", "yes", "0", "off", "false", "no"],
    )
    .is_some_and(|w| matches!(w, "1" | "on" | "true" | "yes"))
}

#[cfg(test)]
mod tests {
    use super::flag_on;
    use std::ffi::OsStr;

    // From larpcity (git.larpcity.xyz/larpcity/larp) e9f4282, GPL-3.0-or-later.
    #[test]
    fn upload_singleflight_is_opt_in_and_defaults_off() {
        use super::upload_singleflight_value;

        for (value, expected) in [
            (None, false),
            (Some(""), false),
            (Some("0"), false),
            (Some("off"), false),
            (Some("false"), false),
            (Some("no"), false),
            (Some("1"), true),
            (Some("on"), true),
            (Some("ON "), true),
            (Some("true"), true),
            (Some("yes"), true),
            (Some("2"), false),
            (Some("garbage"), false),
        ] {
            assert_eq!(upload_singleflight_value(value.map(OsStr::new)), expected, "{value:?}");
        }
    }

    #[test]
    fn unset_or_other_values_leave_the_optimization_on() {
        assert!(flag_on(None));
        assert!(flag_on(Some(OsStr::new("1"))));
        assert!(flag_on(Some(OsStr::new("on"))));
        assert!(flag_on(Some(OsStr::new(""))));
    }

    #[test]
    fn zero_or_off_turn_it_off_even_with_spaces() {
        for v in ["0", "off", "OFF", "Off", "0 ", " 0", "off ", "\t0\r\n"] {
            assert!(
                !flag_on(Some(OsStr::new(v))),
                "{v:?} should turn the flag off"
            );
        }
    }
}
