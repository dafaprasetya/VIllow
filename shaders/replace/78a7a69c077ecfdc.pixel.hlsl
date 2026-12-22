// Ported from LumeGX-RDNA1 (https://github.com/gabztoo/LumeGX-RDNA1, d9b9e5e, shaders/replace/78a7a69c077ecfdc.pixel.hlsl), GPL-3.0-or-later.
// Off unless LARP_LUMEGX_REPLACE names it (crates/larp-gpu/src/shader_replace.rs, LUMEGX).
//
// 78a7a69c077ecfdc, pixel: TL_PS_PBR_MATERIAL_SHEEN, the clustered deferred lighting of cloth materials with
// the directional light. The program is tl_pbr_lighting.hlsli with the cloth terms and tl_pbr_sun.hlsli.

// Included here too so the build also compiles the 2,097,152-slot variant (README, "Descriptor heap layouts").
#include "view_heap_layout.hlsli"
#define TL_SHEEN 1
#define TL_SUN 1
#include "tl_pbr_lighting.hlsli"

PSOut main(float4 pos : SV_Position) { return tl_main(pos); }
