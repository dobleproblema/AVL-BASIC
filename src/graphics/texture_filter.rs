//! The original texel fetch and the opt-in filter use separate instantiations
//! of the same rasterizers. No filter lookup or LOD arithmetic is needed in
//! the default pixel loop.
use super::{bilinear, mipmap::Pyramid, Texture, TextureFilters, TexturedVertex};
use std::sync::Arc;

mod rectangle;

pub(super) trait Sampler {
    fn texel(&self, u: f64, v: f64) -> u32;

    #[inline(always)]
    fn perspective_texel(
        &self,
        u: f64,
        v: f64,
        _inverse_q: f64,
        _dx: &[f64; 6],
        _dy: &[f64; 6],
    ) -> u32 {
        self.texel(u, v)
    }
}

impl Sampler for super::Texels<'_> {
    #[inline(always)]
    fn texel(&self, u: f64, v: f64) -> u32 {
        self.sample_wrapped(u, v)
    }
}

#[cfg(test)]
impl Sampler for Texture {
    #[inline(always)]
    fn texel(&self, u: f64, v: f64) -> u32 {
        self.sample_wrapped(u, v)
    }
}

pub(super) struct Filtered<'a> {
    base: super::Texels<'a>,
    key: Option<u32>,
    bilinear: bool,
    pyramid: Option<Arc<Pyramid>>,
    affine_level: usize,
}

impl TextureFilters {
    #[inline]
    pub(super) fn active(self) -> bool {
        self.bilinear || self.mipmap
    }

    pub(super) fn unfiltered_rect(
        self,
        [(x0, y0), (x1, y1)]: [(i32, i32); 2],
        [u0, v0, u1, v1]: [f64; 4],
    ) -> bool {
        let w = f64::from(x0.abs_diff(x1));
        let h = f64::from(y0.abs_diff(y1));
        if self.bilinear {
            // At 1:1, integer UV bounds hit the texel centers exactly.
            return (u1 - u0).abs() == w
                && (v1 - v0).abs() == h
                && [u0, v0, u1, v1]
                    .iter()
                    .all(|c| c.fract() == 0.0 && c.abs() <= 1_048_576.0);
        }
        // Preserve the fast rectangle rasterizer for point sampling at
        // level zero, including small reductions below the first threshold.
        let dx = (u1 - u0) / w;
        let dy = (v1 - v0) / h;
        level_for((dx * dx).max(dy * dy)) == 0
    }

    pub(super) fn perspective<'a>(self, base: &'a Texture, key: Option<u32>) -> Filtered<'a> {
        Filtered {
            base: base.texels(),
            key,
            bilinear: self.bilinear,
            pyramid: self.mipmap.then(|| base.pyramid(key)),
            affine_level: 0,
        }
    }

    // RGBA uses the color key to zero source alpha, before filtering.
    // The RGB silhouette test (Filtered::key) must stay disabled.
    pub(super) fn rgba<'a>(
        self,
        base: &'a Texture,
        key: Option<u32>,
        vertices: [TexturedVertex; 3],
    ) -> Filtered<'a> {
        let level = if self.mipmap {
            affine_level(vertices)
        } else {
            0
        };
        Filtered {
            base: base.texels(),
            key: None,
            bilinear: self.bilinear,
            pyramid: (level > 0).then(|| base.rgba_pyramid(key)),
            affine_level: level,
        }
    }

    pub(super) fn affine<'a>(
        self,
        base: &'a Texture,
        key: Option<u32>,
        vertices: [TexturedVertex; 3],
    ) -> Option<Filtered<'a>> {
        let level = if self.mipmap {
            affine_level(vertices)
        } else {
            0
        };
        if !self.bilinear && level == 0 {
            return None;
        }
        Some(Filtered {
            base: base.texels(),
            key,
            bilinear: self.bilinear,
            pyramid: (level > 0).then(|| base.pyramid(key)),
            affine_level: level,
        })
    }
}

// Round log2(rho) to the nearest level from the exponent of rho^2.
// Transitions are at 2, 8, 32, ... Magnification always uses level zero.
#[inline(always)]
fn level_for(rho_squared: f64) -> usize {
    ((rho_squared.to_bits() >> 52) as usize).saturating_sub(1022) >> 1
}

fn affine_level([a, b, c]: [TexturedVertex; 3]) -> usize {
    let (bx, by) = (
        f64::from(b.x) - f64::from(a.x),
        f64::from(b.y) - f64::from(a.y),
    );
    let (cx, cy) = (
        f64::from(c.x) - f64::from(a.x),
        f64::from(c.y) - f64::from(a.y),
    );
    let area = bx * cy - cx * by;
    if area == 0.0 {
        return 0;
    }
    let gradient = |b: f64, c: f64| ((b * cy - c * by) / area, (c * bx - b * cx) / area);
    let (ux, uy) = gradient(b.u - a.u, c.u - a.u);
    let (vx, vy) = gradient(b.v - a.v, c.v - a.v);
    level_for((ux * ux + vx * vx).max(uy * uy + vy * vy))
}

// An affine triangle samples a single resolution. Select it before
// rasterization so an opaque blit never has to inspect masks or LOD.
pub(super) struct Plane<'a, const LINEAR: bool> {
    image: super::Texels<'a>,
    scale: [f64; 2],
}

impl<const LINEAR: bool> Sampler for Plane<'_, LINEAR> {
    #[inline(always)]
    fn texel(&self, u: f64, v: f64) -> u32 {
        let (u, v) = (u * self.scale[0], v * self.scale[1]);
        if LINEAR {
            bilinear::sample(
                self.image.pixels,
                self.image.width,
                self.image.height,
                u,
                v,
                None,
            )
        } else {
            let col = Texture::wrapped_coordinate(u, self.image.width);
            let row = self.image.height - 1 - Texture::wrapped_coordinate(v, self.image.height);
            self.image.pixels[row * self.image.width + col]
        }
    }
}

// For an affine polygon at level zero, the key is tested against the
// very image being filtered. Decide this once, outside the pixel loop.
pub(super) struct KeyedBilinear<'a> {
    base: super::Texels<'a>,
    key: u32,
}

impl Sampler for KeyedBilinear<'_> {
    #[inline(always)]
    fn texel(&self, u: f64, v: f64) -> u32 {
        let original = self.base.sample_wrapped(u, v);
        if original == self.key {
            return Texture::HOLE;
        }
        bilinear::sample(
            self.base.pixels,
            self.base.width,
            self.base.height,
            u,
            v,
            Some(bilinear::Mask {
                key: Some(self.key),
                fallback: original,
            }),
        )
    }
}

impl Filtered<'_> {
    pub(super) fn keyed_bilinear(&self) -> Option<KeyedBilinear<'_>> {
        if self.bilinear && self.affine_level == 0 {
            Some(KeyedBilinear {
                base: self.base,
                key: self.key?,
            })
        } else {
            None
        }
    }

    #[inline(always)]
    fn plane<const LINEAR: bool>(&self, level: usize) -> Plane<'_, LINEAR> {
        let mip = level.checked_sub(1).and_then(|i| {
            let levels = &self.pyramid.as_ref()?.levels;
            levels.get(i).or_else(|| levels.last())
        });
        if let Some(mip) = mip {
            Plane {
                image: super::Texels::new(mip.width, mip.height, &mip.pixels),
                scale: mip.scale,
            }
        } else {
            Plane {
                image: self.base,
                scale: [1., 1.],
            }
        }
    }

    pub(super) fn rgba_plane(&self) -> (super::Texels<'_>, [f64; 2]) {
        let plane = self.plane::<false>(self.affine_level);
        (plane.image, plane.scale)
    }

    pub(super) fn opaque<const LINEAR: bool>(&self) -> Plane<'_, LINEAR> {
        debug_assert!(self.key.is_none());
        self.plane(self.affine_level)
    }

    #[inline(always)]
    fn sample(&self, u: f64, v: f64, level: usize) -> u32 {
        // Preserve the original cutout silhouette, even when reducing.
        // A synthesized RGB equal to the key is still a visible color.
        if let Some(key) = self.key {
            let original = self.base.sample_wrapped(u, v);
            if original == key {
                return Texture::HOLE;
            }
            let p = self.plane::<false>(level);
            let base = p.image.width == self.base.width && p.image.height == self.base.height;
            if self.bilinear {
                let mask = bilinear::Mask {
                    key: base.then_some(key),
                    fallback: original,
                };
                return bilinear::sample(
                    p.image.pixels,
                    p.image.width,
                    p.image.height,
                    u * p.scale[0],
                    v * p.scale[1],
                    Some(mask),
                );
            }
            if base {
                return original;
            }
            let color = p.texel(u, v);
            return if color >> 24 == 0 {
                original
            } else {
                color & 0x00ff_ffff
            };
        }
        if self.bilinear {
            self.plane::<true>(level).texel(u, v)
        } else {
            self.plane::<false>(level).texel(u, v)
        }
    }
}

impl Sampler for Filtered<'_> {
    #[inline(always)]
    fn texel(&self, u: f64, v: f64) -> u32 {
        self.sample(u, v, self.affine_level)
    }

    #[inline(always)]
    fn perspective_texel(
        &self,
        u: f64,
        v: f64,
        inverse_q: f64,
        dx: &[f64; 6],
        dy: &[f64; 6],
    ) -> u32 {
        let level = if self.pyramid.is_some() {
            // Differentiate (u*q)/q and (v*q)/q at this visible fragment.
            let rho = |d: &[f64; 6]| {
                let du = d[1] - u * d[0];
                let dv = d[2] - v * d[0];
                du * du + dv * dv
            };
            level_for(rho(dx).max(rho(dy)) * inverse_q * inverse_q)
        } else {
            0
        };
        self.sample(u, v, level)
    }
}
