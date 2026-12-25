//! The copy of a readback item's level into its block (the phone's photos
//! and their thumbnails, `crate::copyback::buffers::item_copy`), VIllow
//! 25/12/2026.
//!
//! **What breaks the photos (proven on the RX 5700 XT, [`probe`]).** The
//! photo's host texture is a 960x536 R8G8B8A8 render target, made
//! committed with no unordered access: the AMD driver compresses it (DCC;
//! with `D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS` the same texture
//! takes 64 KiB less, the room of its metadata). The bytes a compressed
//! target leaves in its memory, read as plain texels, are the saved photos'
//! broken rows exactly: in each 8x8 cell (one 256-byte block) data in the
//! left four columns only, fewer rows of it the better the block packs, the
//! right half zero, colours near the block's average. A copy into a buffer
//! reads those raw bytes when nothing orders it after the draw that wrote
//! the target: with no barrier between them, or one whose sync before is
//! none, the probe's copy read 3264 of 3360 cells that way; with a barrier
//! that waits for the draw (a texture barrier from any layout, or a global
//! barrier of all work) every pixel was right, in every layout tried. The
//! photo's draw and the title's copy into the block are recorded in one
//! list one after the other (`LARP_PHOTO_TRACE`, 25/12), and only the first
//! MiB of the photo was raw: a copy that ran while the draw's compressed
//! blocks and their metadata were still reaching memory. On the console the
//! photo is a linear texture, which is never compressed. Not yet seen in
//! the title's own stream: which barrier (if any) stands between the two
//! (`LARP_PHOTO_TRACE` now says each barrier of the photo's host texture and
//! the global ones of its list, and the layout at the copy).
//!
//! **The switch** `LARP_ITEM_COPY_BARRIER` (on by default since 25/12/2026:
//! the player's photos came out clean with it; `0` turns it off): a global barrier (all work before, all after, any access:
//! [`crate::barriers::FULL`]) recorded just before each such copy. It names
//! no texture and no layout, so it cannot disagree with the layouts the
//! title's barriers leave. One barrier per item: a photo, a thumbnail.

use std::sync::OnceLock;

#[cfg(test)]
mod probe;

/// What the layer did before a copy into an item's block, for the trace
/// (`crate::photowatch::block_copy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Before {
    /// The texture's host copy (the `Arc`'s address, as the trace keys it).
    pub(crate) host: usize,
    /// Its host layout where the copy stands, and whether a barrier of this
    /// list's own said it (else the lists submitted so far did; `None`: not
    /// known, a texture of more than one subresource).
    pub(crate) layout: Option<(u32, bool)>,
    /// Whether [`asked`] put a global barrier just before the copy.
    pub(crate) barrier: bool,
}

/// Whether the default-on switch stays on: anything but `0`, `off`,
/// `false` or `no`, trimmed (a `.cmd`'s `set X=0 ` keeps the space).
fn switch_on(value: Option<&str>) -> bool {
    value.map(str::trim).is_none_or(|v| !matches!(v.to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// `LARP_ITEM_COPY_BARRIER` (default on): a global barrier before each copy
/// into a readback item's block (module comment). Read once, said once.
pub(crate) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("LARP_ITEM_COPY_BARRIER").ok().as_deref());
        if on {
            tracing::info!(
                "readback items: a global barrier (all work before, any access) stands before each copy of an item's \
                 level into its block, so the copy reads the texture the draw finished, not its compressed blocks \
                 (LARP_ITEM_COPY_BARRIER=0 turns it off)"
            );
        } else {
            tracing::info!("readback items: no barrier before the copies into their blocks (LARP_ITEM_COPY_BARRIER=0)");
        }
        on
    })
}

/// The barrier to record before a copy into an item's block, by the switch
/// (`on`): the full global barrier, or none.
pub(crate) fn barrier_for(on: bool) -> Option<crate::barriers::Global> {
    on.then_some(crate::barriers::FULL)
}

/// A host layout's name, for the trace.
pub(crate) fn layout_name(layout: u32) -> &'static str {
    match layout {
        0 => "COMMON",
        1 => "GENERIC_READ",
        2 => "RENDER_TARGET",
        3 => "UNORDERED_ACCESS",
        4 => "DEPTH_STENCIL_WRITE",
        5 => "DEPTH_STENCIL_READ",
        6 => "SHADER_RESOURCE",
        7 => "COPY_SOURCE",
        8 => "COPY_DEST",
        9 => "RESOLVE_SOURCE",
        10 => "RESOLVE_DEST",
        11 => "SHADING_RATE_SOURCE",
        18 => "DIRECT_QUEUE_COMMON",
        19 => "DIRECT_QUEUE_GENERIC_READ",
        20 => "DIRECT_QUEUE_UNORDERED_ACCESS",
        21 => "DIRECT_QUEUE_SHADER_RESOURCE",
        22 => "DIRECT_QUEUE_COPY_SOURCE",
        23 => "DIRECT_QUEUE_COPY_DEST",
        24 => "COMPUTE_QUEUE_COMMON",
        25 => "COMPUTE_QUEUE_GENERIC_READ",
        26 => "COMPUTE_QUEUE_UNORDERED_ACCESS",
        27 => "COMPUTE_QUEUE_SHADER_RESOURCE",
        28 => "COMPUTE_QUEUE_COPY_SOURCE",
        29 => "COMPUTE_QUEUE_COPY_DEST",
        u32::MAX => "UNDEFINED",
        _ => "another",
    }
}

/// Whether a copy's read is allowed in host layout `layout` with no change
/// of layout (the specification's table; a direct queue's).
pub(crate) fn holds_copy_read(layout: u32) -> bool {
    matches!(layout, 0 | 1 | 7 | 18 | 19 | 22 | 24 | 25 | 28)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_on_unless_zero_or_off() {
        assert!(switch_on(None));
        assert!(switch_on(Some("1")));
        assert!(switch_on(Some("")));
        assert!(switch_on(Some("On")));
        assert!(!switch_on(Some("0")));
        assert!(!switch_on(Some(" 0 ")));
        assert!(!switch_on(Some("off")));
        assert!(!switch_on(Some("No")));
    }

    #[test]
    fn the_barrier_waits_for_all_work_and_names_no_texture() {
        assert_eq!(barrier_for(false), None);
        let g = barrier_for(true).expect("on: a barrier");
        assert_eq!(g, crate::barriers::FULL);
        assert_eq!(g.sync, [crate::barriers::SYNC_ALL; 2]);
        assert_eq!(g.access, [crate::barriers::ACCESS_COMMON; 2]);
    }

    #[test]
    fn layouts_are_named_and_copy_reads_told() {
        assert_eq!(layout_name(2), "RENDER_TARGET");
        assert_eq!(layout_name(7), "COPY_SOURCE");
        assert_eq!(layout_name(u32::MAX), "UNDEFINED");
        assert!(holds_copy_read(7) && holds_copy_read(0) && holds_copy_read(1) && holds_copy_read(22));
        assert!(!holds_copy_read(2) && !holds_copy_read(6) && !holds_copy_read(u32::MAX));
    }
}
