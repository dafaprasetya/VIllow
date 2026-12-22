// Ported from LumeGX-RDNA1 (https://github.com/gabztoo/LumeGX-RDNA1, d9b9e5e, shaders/replace/21e71a8255a23fba.pixel.hlsl), GPL-3.0-or-later.
// Off unless LARP_LUMEGX_REPLACE names it (crates/larp-gpu/src/shader_replace.rs, LUMEGX).
//
// 21e71a8255a23fba, pixel: TL_PS_NoDir_PBR_MATERIAL_SHEEN, the clustered deferred lighting of cloth (sheen and
// fuzz) with no directional light. The program is tl_pbr_lighting.hlsli with TL_SHEEN.

// Included here too so the build also compiles the 2,097,152-slot variant (README, "Descriptor heap layouts").
#include "view_heap_layout.hlsli"
#define TL_SHEEN 1
#include "tl_pbr_lighting.hlsli"

PSOut main(float4 pos : SV_Position) { return tl_main(pos); }
