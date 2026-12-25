//! Offline shader preparation (`larp prepare-shaders`): the parts of the
//! layer a run uses to fill its caches, called with no title and no window.
//!
//! What a run reads back is exactly what is written here because nothing is
//! recomputed: [`open_host`] makes the run's own host device (`crate::host`,
//! which also sets every host-dependent translation setting: wave size,
//! vendor, mesh and barycentrics fallbacks, ray-tracing sites, the view
//! heap's limits), [`translate`] goes through the run's own shader cache
//! (`crate::shader_cache::host_shader`, the same entry, key and encoding a
//! pipeline's first translation reads), and the pipelines' part is the run's
//! own preload (`crate::pipeline::prepare_listed`). The process' environment
//! must be the run's (`LARP_*` switches, `LARP_SHADER_REPLACE`), as the keys
//! hash it.
//!
//! Adapted from VODKA (skuza-oss/VODKA) `apps/larp/src/translate/prepare.rs`
//! (`prepare_shaders`, `d3d12x::warm_container`), GPL-3.0-or-later.

/// The host device a run would make, made now (`crate::host::host`), with
/// the view heap's limits probed as before a run's first translation. Its
/// error says why there is none.
pub fn open_host() -> Result<HostSummary, String> {
    let host = crate::host::host().ok_or("no D3D12 host device could be made (see the log above)")?;
    crate::descriptor::host::probe_view_limit();
    Ok(HostSummary {
        amd: host.is_amd(),
        mesh_shaders: host.mesh_shaders(),
        wave32: larp_shader::emit::host_uses_wave32(),
        mesh_emulation: larp_shader::emit::mesh_emulation(),
        view_heap_limit: larp_shader::emit::view_heap_limit(),
        view_title_limit: larp_shader::emit::view_title_limit(),
    })
}

/// What [`open_host`] found, for the command's informational lines.
#[derive(Clone, Copy, Debug)]
pub struct HostSummary {
    pub amd: bool,
    pub mesh_shaders: bool,
    pub wave32: bool,
    pub mesh_emulation: bool,
    pub view_heap_limit: u32,
    pub view_title_limit: u32,
}

/// Translates one console shader container through the run's shader cache,
/// as a pipeline's first use of it does (`crate::pipeline` `translate`): from
/// the cache when it is there, else translated and written to it. The error
/// is the translator's (a container the run cannot translate either) or the
/// cache's.
pub fn translate(container: &[u8]) -> Result<(), String> {
    crate::descriptor::host::probe_view_limit();
    crate::shader_cache::host_shader(container).map(drop)
}

/// Translations found in the shader cache and made (and written) since the
/// start: the run's own counters (`crate::shader_cache::counts`).
pub fn cache_counts() -> (u64, u64) {
    crate::shader_cache::counts()
}
