//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use windows::Win32::Graphics::Direct3D12::*;

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    /// LOD bias, then secondary bias.
    bias: [f32; 2],
    border: [f32; 4],
}

/// Sums the console's two LOD bias words into the one host bias. Both bias
/// the LOD, and a title may set either alone: an upscaler's bias can sit in
/// the secondary word with the first at zero. A `NaN` word counts as no bias,
/// so it cannot wipe out the other; a sum with no value (opposite infinities)
/// is no bias; the sum clamps to the host D3D12 range.
///
/// Deliberate deviation from RDNA's 6-bit `s1.4` (`[-2.0, 1.9375]`) secondary
/// register field: the secondary word is not pre-clamped to that range so
/// aggressive upscaling modes such as Ultra Performance (`log2(1/3) - 1`) keep
/// their full PC mip bias within D3D12's `[-16.0, 15.99]` range.
fn lod_bias([primary, secondary]: [f32; 2]) -> f32 {
    let word = |bias: f32| if bias.is_nan() { 0.0 } else { bias };
    let sum = word(primary) + word(secondary);
    if sum.is_nan() {
        0.0
    } else {
        sum.clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
    }
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = self.mag >= 2 || self.min >= 2;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: D3D12_TEXTURE_ADDRESS_MODE(self.address[0] as i32),
            AddressV: D3D12_TEXTURE_ADDRESS_MODE(self.address[1] as i32),
            AddressW: D3D12_TEXTURE_ADDRESS_MODE(self.address[2] as i32),
            MipLODBias: lod_bias(self.bias),
            MaxAnisotropy: if aniso {
                self.anisotropy.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: D3D12_COMPARISON_FUNC(self.compare.max(1) as i32),
            BorderColor: self.border,
            MinLOD: self.min_lod,
            // Without a mip filter the console samples mip 0 only.
            MaxLOD: if self.mip == 0 {
                self.min_lod
            } else {
                self.max_lod
            },
        }
    }
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        // From larpcity 5467467 (GPL-3.0-or-later): the secondary bias word,
        // where a title's upscaler can put its negative mip bias, was dropped.
        bias: [f(11), f(12)],
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host()
}

#[cfg(test)]
mod tests {
    use super::console;
    use windows::Win32::Graphics::Direct3D12::{D3D12_MIP_LOD_BIAS_MAX, D3D12_MIP_LOD_BIAS_MIN};

    /// The host bias for a description whose LOD bias word is `primary` and
    /// secondary bias word is `secondary`, every other word left at zero.
    fn summed_bias(primary: f32, secondary: f32) -> f32 {
        let mut w = [0u32; 27];
        w[11] = primary.to_bits();
        w[12] = secondary.to_bits();
        console(&w).MipLODBias
    }

    #[test]
    fn both_lod_bias_words_add_into_the_host_bias() {
        // An upscaler at half the output size per axis asks for
        // log2(1/2) - 1 = -2 in the secondary word alone.
        assert_eq!(summed_bias(0.0, -2.0), -2.0);
        assert_eq!(summed_bias(0.75, 0.0), 0.75);
        assert_eq!(summed_bias(0.5, -1.5), -1.0);
        assert_eq!(summed_bias(-10.0, -10.0), D3D12_MIP_LOD_BIAS_MIN);
        assert_eq!(summed_bias(10.0, 10.0), D3D12_MIP_LOD_BIAS_MAX);
        assert_eq!(summed_bias(f32::INFINITY, 1.0), D3D12_MIP_LOD_BIAS_MAX);
        assert_eq!(summed_bias(-1.0, f32::NEG_INFINITY), D3D12_MIP_LOD_BIAS_MIN);
        assert_eq!(summed_bias(f32::MAX, f32::MAX), D3D12_MIP_LOD_BIAS_MAX);
    }

    #[test]
    fn a_nan_lod_bias_word_drops_out_of_the_sum() {
        assert_eq!(summed_bias(f32::NAN, -1.5), -1.5);
        assert_eq!(summed_bias(0.25, f32::NAN), 0.25);
        assert_eq!(summed_bias(f32::NAN, f32::NAN), 0.0);
        assert_eq!(summed_bias(f32::INFINITY, f32::NEG_INFINITY), 0.0);
        assert_eq!(summed_bias(f32::NEG_INFINITY, f32::INFINITY), 0.0);
    }
}
