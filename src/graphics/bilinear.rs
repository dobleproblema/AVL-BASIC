//! Fixed-point bilinear interpolation. Seven fractional bits keep the
//! unrounded first pass below 32768, even for white (255 * 128).

// Truncation plus a correction for negative fractions avoids calling
// floor() twice per sample on processors without SSE4.1. The input
// is bounded by the coordinate reduction at each call site.
#[inline(always)]
pub(super) fn floor(x: f64) -> i64 {
    let i = x as i64;
    i - i64::from(x < i as f64)
}

#[inline(always)]
pub(super) fn wrap(whole: i64, size: usize) -> usize {
    if size.is_power_of_two() {
        whole as usize & (size - 1)
    } else if (whole as u64) < size as u64 {
        whole as usize
    } else if whole >= -(size as i64) && whole < 0 {
        (whole + size as i64) as usize
    } else if whole >= size as i64 && whole < 2 * size as i64 {
        (whole - size as i64) as usize
    } else {
        whole.rem_euclid(size as i64) as usize
    }
}

#[inline(always)]
pub(super) fn neighbors(coordinate: f64, size: usize) -> (usize, usize, u32) {
    // Texel centers are half-integers. Reduce very large UVs before scaling
    // so the fixed-point conversion cannot saturate or lose the half texel.
    let limit = (1u64 << 44) as f64;
    let fixed = |v: f64| v * 128.0 - 63.5;
    let scaled = if coordinate >= 0.5 && coordinate < limit {
        // From the first texel center on, truncation already rounds down.
        fixed(coordinate) as i64
    } else {
        let c = if coordinate.abs() < limit {
            coordinate
        } else {
            coordinate.rem_euclid(size as f64)
        };
        floor(fixed(c))
    };
    let first = wrap(scaled >> 7, size);
    (
        first,
        if first + 1 == size { 0 } else { first + 1 },
        scaled as u32 & 127,
    )
}

#[inline(always)]
pub(super) fn sample(
    pixels: &[u32],
    width: usize,
    height: usize,
    u: f64,
    v: f64,
    mask: Option<Mask>,
) -> u32 {
    let (colors, x, y) = gather(pixels, width, height, u, v);
    mix_samples(colors, x, y, mask)
}

#[inline(always)]
fn gather(pixels: &[u32], width: usize, height: usize, u: f64, v: f64) -> ([u32; 4], u32, u32) {
    let (x0, x1, x) = neighbors(u, width);
    let (y0, y1, y) = neighbors(v, height);
    let a = (height - 1 - y0) * width;
    let b = (height - 1 - y1) * width;
    let colors = [
        pixels[a + x0],
        pixels[a + x1],
        pixels[b + x0],
        pixels[b + x1],
    ];
    (colors, x, y)
}

// Interpolate associated color and alpha. An invisible texel has no say
// in the RGB of an edge, even if the PNG contains a bright matte there.
#[inline(always)]
pub(super) fn sample_rgba(image: super::Texels<'_>, u: f64, v: f64, key: Option<u32>) -> u32 {
    let (colors, x, y) = gather(image.pixels, image.width, image.height, u, v);
    mix_rgba(colors, x, y, key)
}

#[inline(always)]
pub(super) fn mix_rgba(colors: [u32; 4], x: u32, y: u32, key: Option<u32>) -> u32 {
    let opacity = colors.map(|c| {
        if Some(c & 0xffffff) == key {
            0
        } else {
            c >> 24
        }
    });
    if opacity == [opacity[0]; 4] {
        if opacity[0] == 0 {
            return 0;
        }
        return (mix(colors, x, y) & 0xffffff) | (opacity[0] << 24);
    }
    mix_masked::<true>(colors, opacity, x, y, 0)
}

#[inline(always)]
pub(super) fn mix_samples(colors: [u32; 4], x: u32, y: u32, mask: Option<Mask>) -> u32 {
    if let Some(mask) = mask {
        let opacity = match mask.key {
            Some(k) => colors.map(|c| if c == k { 0 } else { 255 }),
            None => colors.map(|c| c >> 24),
        };
        if opacity != [255; 4] {
            return mix_masked::<false>(colors, opacity, x, y, mask.fallback);
        }
    }
    mix(colors, x, y) & 0x00ff_ffff
}

// Original texels use a binary key. Mip texels carry averaged coverage.
pub(super) struct Mask {
    pub(super) key: Option<u32>,
    pub(super) fallback: u32,
}

fn mix_masked<const KEEP_ALPHA: bool>(
    colors: [u32; 4],
    opacity: [u32; 4],
    x: u32,
    y: u32,
    fallback: u32,
) -> u32 {
    let weights = [(128 - x) * (128 - y), x * (128 - y), (128 - x) * y, x * y];
    let weights: [u32; 4] = std::array::from_fn(|i| weights[i] * opacity[i]);
    let total: u32 = weights.iter().sum();
    if total == 0 {
        return fallback;
    }
    let channel = |shift| {
        let sum: u32 = (0..4)
            .map(|i| ((colors[i] >> shift) & 255u32) * weights[i])
            .sum();
        ((sum + total / 2) / total) << shift
    };
    let rgb = channel(0) | channel(8) | channel(16);
    if KEEP_ALPHA {
        // Each axis has 128 steps. The sum of the four spatial weights is 2^14.
        rgb | (((total + 8192) >> 14) << 24)
    } else {
        rgb
    }
}

#[cfg(any(test, not(target_arch = "x86_64")))]
#[inline(always)]
fn mix_scalar([a, b, c, d]: [u32; 4], x: u32, y: u32) -> u32 {
    let channel = |shift: u32| {
        let ac = ((a >> shift) & 255) * (128 - y) + ((c >> shift) & 255) * y;
        let bd = ((b >> shift) & 255) * (128 - y) + ((d >> shift) & 255) * y;
        ((ac * (128 - x) + bd * x + 8192) >> 14) << shift
    };
    channel(0) | channel(8) | channel(16)
}

#[cfg(not(target_arch = "x86_64"))]
use mix_scalar as mix;

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn mix([a, b, c, d]: [u32; 4], x: u32, y: u32) -> u32 {
    use std::arch::x86_64::*;
    // SAFETY: SSE2 is part of the x86-64 baseline. The inputs are register
    // values, with no pointer loads or alignment requirements.
    unsafe {
        let colors = _mm_set_epi32(d as i32, c as i32, b as i32, a as i32);
        let zero = _mm_setzero_si128();
        let ab = _mm_unpacklo_epi8(colors, zero);
        let cd = _mm_unpackhi_epi8(colors, zero);
        let vertical = _mm_add_epi16(
            _mm_slli_epi16::<7>(ab),
            _mm_mullo_epi16(_mm_sub_epi16(cd, ab), _mm_set1_epi16(y as i16)),
        );
        let pairs = _mm_unpacklo_epi16(vertical, _mm_srli_si128::<8>(vertical));
        let weights = _mm_set1_epi32((128 - x + (x << 16)) as i32);
        let sum = _mm_madd_epi16(pairs, weights);
        let rounded = _mm_srli_epi32::<14>(_mm_add_epi32(sum, _mm_set1_epi32(1 << 13)));
        _mm_cvtsi128_si32(_mm_packus_epi16(_mm_packs_epi32(rounded, zero), zero)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_weight_pairs_match_scalar_rounding() {
        let mut state = 0x15da9172u32;
        for x in 0..128 {
            for y in 0..128 {
                let random = std::array::from_fn(|_| {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    state & 0xffffff
                });
                for rgba in [random, [0xffffff; 4], [0, 0xff00ff, 0x00ff00, 0xffffff]] {
                    assert_eq!(mix(rgba, x, y), mix_scalar(rgba, x, y));
                }
            }
        }
    }
}
