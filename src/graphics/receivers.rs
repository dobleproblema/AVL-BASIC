//! Per-light visibility is resolved only on fragments that win the Z test.
//! Lighting and highlight compression are evaluated at the same frequency
//! as in the original meshes: once per face or once per vertex.
use super::*;

type Rgb = [f64; 3];
pub(crate) type SurfaceLight = [Rgb; 4];
type Views = [Option<LightView>; 2];

pub(super) struct Receiver<'a> {
    maps: [Option<&'a LightView>; 2],
    flat_base: Rgb,
    // States 1, 2 and 3 (respectively one, the other or both sources blocked).
    // Express each smooth color as A + v*qB*(B-A) + w*qC*(C-A), with
    // v and w already divided by the pixel q. Constant channels then stay exact.
    alternatives: [[Rgb; 3]; 3],
}

impl<'a> Receiver<'a> {
    fn new(
        views: &'a Views,
        xyz: [[f64; 3]; 3],
        light: [SurfaceLight; 3],
        flat: bool,
    ) -> Option<Self> {
        let maps: [_; 2] = std::array::from_fn(|i| {
            views[i].as_ref().filter(|view| {
                light
                    .iter()
                    .any(|rgb| rgb[0] != rgb[1 << i] || rgb[1 << (1 - i)] != rgb[3])
                    && view.may_shadow(xyz)
            })
        });
        if maps.iter().all(Option::is_none) {
            return None;
        }
        let alternatives = std::array::from_fn(|state| {
            std::array::from_fn(|vertex| {
                let rgb = light[vertex][state + 1];
                if flat || vertex == 0 {
                    rgb
                } else {
                    let origin = light[0][state + 1];
                    std::array::from_fn(|i| (rgb[i] - origin[i]) * xyz[vertex][2])
                }
            })
        });
        Some(Self {
            maps,
            alternatives,
            flat_base: light[0][0],
        })
    }

    #[inline(always)]
    fn coverage(&self, x: usize, y: usize, q: f64) -> [f64; 2] {
        let px = x as f64 + 0.5;
        let py = y as f64 + 0.5;
        let sample = |view: Option<&LightView>| view.map_or(0.0, |v| v.coverage(px, py, q));
        [sample(self.maps[0]), sample(self.maps[1])]
    }

    #[inline(always)]
    fn flat_color(&self, a: f64, b: f64, lit: u32) -> u32 {
        if a == 0.0 && b == 0.0 {
            return lit;
        }
        rounded_rgb(combine(a, b, self.flat_base, |i| self.alternatives[i][0]))
    }

    /// Flat walls and floors often occupy hundreds of pixels per row. Classify
    /// short runs against the two depth hierarchies. Only ambiguous runs need
    /// per-fragment projection, and a known light stays constant even there.
    pub(super) fn flat_span(
        &self,
        graphics: &mut impl bands::Target,
        row: usize,
        y: usize,
        mut x: usize,
        last: usize,
        mut q: f64,
        step: f64,
        lit: u32,
    ) -> bool {
        let mut wrote = false;
        let py = y as f64 + 0.5;
        let mut pending = [None; 2];
        let mut until = x;
        let mut constant = None;
        while x <= last {
            let depth_cell = graphics.depth(x, y);
            if q > 0.0 && q.is_finite() && depth_wins(q, *depth_cell) {
                let px = x as f64 + 0.5;
                if x >= until {
                    until = (x + 32).min(last + 1);
                    let end = until - 1;
                    pending = self.maps.map(|map| match map {
                        None => Some(0.0),
                        Some(view) if end - x >= 7 => {
                            view.span(px, py, q, end as f64 + 0.5, q + (end - x) as f64 * step)
                        }
                        _ => None,
                    });
                    constant = match pending {
                        [Some(a), Some(b)] => Some(self.flat_color(a, b, lit)),
                        _ => None,
                    };
                }
                let color = constant.unwrap_or_else(|| {
                    let [a, b] = std::array::from_fn(|i| {
                        pending[i].unwrap_or_else(|| self.maps[i].unwrap().coverage(px, py, q))
                    });
                    self.flat_color(a, b, lit)
                });
                *depth_cell = q;
                graphics.write_depth_pixel(row + x, color, q);
                wrote = true;
            }
            q += step;
            x += 1;
        }
        wrote
    }

    #[inline(always)]
    pub(super) fn shade(
        &self,
        x: usize,
        y: usize,
        q: f64,
        lit: Rgb,
        weights: impl FnOnce() -> Rgb,
    ) -> Rgb {
        let [a, b] = self.coverage(x, y, q);
        if a == 0.0 && b == 0.0 {
            return lit;
        }
        let [_, v, w] = weights();
        combine(a, b, lit, |i| {
            let [p, r, s] = self.alternatives[i];
            std::array::from_fn(|c| p[c] + v * r[c] + w * s[c])
        })
    }
}

// Most fragments are either completely lit or completely in shadow.
// Only filter between visibility states at the edges of a shadow.
#[inline(always)]
fn combine(a: f64, b: f64, base: Rgb, alt: impl Fn(usize) -> Rgb) -> Rgb {
    let mix = |x: Rgb, y: Rgb, t: f64| std::array::from_fn(|i| x[i] + (y[i] - x[i]) * t);
    if b == 0.0 {
        return if a == 1.0 {
            alt(0)
        } else {
            mix(base, alt(0), a)
        };
    }
    if a == 0.0 {
        return if b == 1.0 {
            alt(1)
        } else {
            mix(base, alt(1), b)
        };
    }
    if a == 1.0 {
        return if b == 1.0 {
            alt(2)
        } else {
            mix(alt(0), alt(2), b)
        };
    }
    if b == 1.0 {
        return mix(alt(1), alt(2), a);
    }
    mix(mix(base, alt(0), a), mix(alt(1), alt(2), a), b)
}

#[derive(Clone, Copy)]
enum Triangle {
    Flat(DepthRaster<1>, u32),
    Smooth(DepthRaster<4>),
    Texture(PreparedPerspectiveTextureTriangle),
}

pub(crate) struct ReceiverMesh<'a> {
    views: &'a Views,
    triangles: Vec<(Triangle, Option<Receiver<'a>>)>,
    endpoint: Option<(f64, f64)>,
}

impl<'a> ReceiverMesh<'a> {
    pub(crate) fn new(views: &'a Views) -> Self {
        Self {
            views,
            triangles: Vec::new(),
            endpoint: None,
        }
    }

    pub(crate) fn push_flat(
        &mut self,
        graphics: &Graphics,
        positions: [[f64; 3]; 3],
        colors: SurfaceLight,
    ) -> BasicResult<()> {
        self.endpoint = Some((positions[2][0], positions[2][1]));
        let mapped = graphics.map_depth_vertices(positions)?;
        let Some(raster) = graphics.prepare_depth_raster(mapped, mapped.map(|p| [p[2]]))? else {
            return Ok(());
        };
        let receiver = Receiver::new(self.views, mapped, [colors; 3], true);
        self.push(Triangle::Flat(raster, rounded_rgb(colors[0])), receiver)
    }

    // Clipped attributes are XYZ, UV, and four RGB triplets.
    pub(crate) fn push_smooth(
        &mut self,
        graphics: &Graphics,
        vertices: [[f64; 17]; 3],
        textured: bool,
    ) -> BasicResult<()> {
        self.endpoint = Some((vertices[2][0], vertices[2][1]));
        let mapped = graphics.map_depth_vertices(vertices)?;
        let xyz = mapped.map(|v| [v[0], v[1], v[2]]);
        let triangle = if textured {
            let points = mapped.map(|v| [v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]]);
            let Some(raster) = graphics.prepare_perspective_texture::<true>(points)? else {
                return Ok(());
            };
            let white = points.iter().all(|v| v[5..] == [255.0; 3]);
            Triangle::Texture(PreparedPerspectiveTextureTriangle { raster, white })
        } else {
            let points = mapped.map(|v| [v[0], v[1], v[2], v[5], v[6], v[7]]);
            let Some(raster) = graphics.prepare_gouraud_raster(points)? else {
                return Ok(());
            };
            Triangle::Smooth(raster)
        };
        let colors = mapped.map(|v| {
            std::array::from_fn(|i| {
                let k = 5 + 3 * i;
                [v[k], v[k + 1], v[k + 2]]
            })
        });
        let receiver = Receiver::new(self.views, xyz, colors, false);
        self.push(triangle, receiver)
    }

    fn push(&mut self, triangle: Triangle, receiver: Option<Receiver<'a>>) -> BasicResult<()> {
        self.triangles
            .try_reserve(1)
            .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
        self.triangles.push((triangle, receiver));
        Ok(())
    }

    pub(crate) fn draw(
        self,
        graphics: &mut Graphics,
        texture: Option<(&Texture, bool)>,
        depth: &mut [f64],
        width: usize,
        height: usize,
    ) -> BasicResult<()> {
        graphics.validate_depth_buffer(depth, width, height)?;
        let mut extent = bands::Extent::default();
        for (tri, _) in &self.triangles {
            tri.extend(&mut extent);
        }
        if !extent.draw(graphics, depth, bands::SHADOW, |band| {
            self.paint(band, texture)
        }) {
            self.paint(&mut (&mut *graphics, depth), texture);
        }
        if let Some(endpoint) = self.endpoint {
            graphics.move_depth_primitive_cursor(endpoint);
        }
        Ok(())
    }
    fn paint(&self, target: &mut impl bands::Target, texture: Option<(&Texture, bool)>) {
        let (lo, hi) = target.limits();
        for (triangle, receiver) in &self.triangles {
            if !triangle.overlaps(lo, hi) {
                continue;
            }

            match (*triangle, receiver.as_ref()) {
                (Triangle::Flat(raster, color), None) => {
                    Graphics::raster_depth_scalar(target, raster, color, None)
                }
                (Triangle::Flat(raster, color), Some(shadow)) => {
                    Graphics::raster_depth_scalar(target, raster, color, Some(shadow))
                }
                (Triangle::Smooth(raster), None) => target.gouraud(raster),
                (Triangle::Smooth(raster), Some(shadow)) => {
                    Graphics::raster_depth_scalar(target, raster, 0, Some(shadow))
                }
                (Triangle::Texture(triangle), shadow) => {
                    let (tex, cutout) = texture.expect("prepared textured mesh");
                    if shadow.is_none() {
                        Graphics::draw_prepared_texture_triangle(
                            target,
                            tex,
                            triangle,
                            cutout.then_some(Texture::HOLE),
                        );
                    } else if Graphics::perspective_values_are_bounded::<true>(&triangle.raster) {
                        #[cfg(target_arch = "x86_64")]
                        if std::arch::is_x86_feature_detected!("avx") {
                            // SAFETY: the AVX entry point requires AVX and bounded interpolants.
                            unsafe {
                                Graphics::raster_texture_shadow_avx(
                                    target,
                                    tex,
                                    triangle.raster,
                                    shadow,
                                );
                            }
                            continue;
                        }
                        Graphics::raster_perspective_texture_kernel::<true, true, true, false>(
                            target,
                            tex,
                            triangle.raster,
                            Texture::HOLE,
                            shadow,
                        );
                    } else {
                        Graphics::raster_perspective_texture_kernel::<true, true, false, false>(
                            target,
                            tex,
                            triangle.raster,
                            Texture::HOLE,
                            shadow,
                        );
                    }
                }
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
impl Graphics {
    #[target_feature(enable = "avx")]
    unsafe fn raster_texture_shadow_avx(
        target: &mut impl bands::Target,
        texture: &Texture,
        raster: PerspectiveTextureRaster,
        shadow: Option<&Receiver<'_>>,
    ) {
        Self::raster_perspective_texture_kernel::<true, true, true, true>(
            target,
            texture,
            raster,
            Texture::HOLE,
            shadow,
        );
    }
}

impl Triangle {
    fn extend(&self, e: &mut bands::Extent) {
        match self {
            Self::Flat(r, _) => e.add(r.left, r.right, r.bottom, r.top),
            Self::Smooth(r) => e.add(r.left, r.right, r.bottom, r.top),
            Self::Texture(t) => {
                let r = &t.raster;
                e.add(r.left, r.right, r.bottom, r.top);
            }
        }
    }
    fn overlaps(&self, lo: usize, hi: usize) -> bool {
        match self {
            Self::Flat(r, _) => r.top >= lo && r.bottom <= hi,
            Self::Smooth(r) => r.top >= lo && r.bottom <= hi,
            Self::Texture(t) => t.raster.top >= lo && t.raster.bottom <= hi,
        }
    }
}

#[cfg(test)]
#[path = "band_tests.rs"]
mod band_tests;
