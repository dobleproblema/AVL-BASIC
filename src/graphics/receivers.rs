//! Per-light visibility is resolved only on fragments that win the Z test.
//! Lighting and highlight compression are evaluated at the same frequency
//! as in the original meshes: once per face or once per vertex.
use super::*;

type Rgb = [f64; 3];
type Coefficients = [Rgb; 3];
type Views = [Option<LightView>];

pub(super) struct Receiver<'a> {
    first: light_map::ShadowPlane<'a>,
    second: Option<light_map::ShadowPlane<'a>>,
    flat_base: Rgb,
    // Interpolate an alternative as A + v*qB*(B-A) + w*qC*(C-A).
    alternatives: [Coefficients; 3],
    extra: Option<Box<Extra<'a>>>,
}

// Pay for the larger palettes only on triangles reached by three or four lights.
struct Extra<'a> {
    third: light_map::ShadowPlane<'a>,
    fourth: Option<light_map::ShadowPlane<'a>>,
    alternatives: [Coefficients; 12],
}

impl<'a> Receiver<'a> {
    fn new(views: &'a Views, xyz: [[f64; 3]; 3], light: [&[Rgb]; 3], flat: bool) -> Option<Self> {
        // Compact both the projectors and their bit positions. Degenerate
        // diffuse terms and lights that cannot shadow this triangle disappear.
        debug_assert!(views.len() <= 4);
        let mut maps = [None; 4];
        let mut bits = [0; 4];
        let mut count = 0;
        for (i, view) in views.iter().enumerate() {
            let Some(view) = view else { continue };
            let bit = 1 << i;
            let affects_color = light.iter().any(|rgb| {
                rgb.chunks_exact(bit * 2)
                    .any(|chunk| chunk[..bit] != chunk[bit..])
            });
            if affects_color {
                if let Some(plane) = view.receiver(xyz) {
                    maps[count] = Some(plane);
                    bits[count] = bit;
                    count += 1;
                }
            }
        }
        let first = maps[0]?;
        let coefficients = |mask: usize| {
            let index = (if mask & 1 != 0 { bits[0] } else { 0 })
                | (if mask & 2 != 0 { bits[1] } else { 0 })
                | (if mask & 4 != 0 { bits[2] } else { 0 })
                | (if mask & 8 != 0 { bits[3] } else { 0 });
            std::array::from_fn(|vertex| {
                let rgb = light[vertex][index];
                if flat || vertex == 0 {
                    rgb
                } else {
                    let origin = light[0][index];
                    std::array::from_fn(|i| (rgb[i] - origin[i]) * xyz[vertex][2])
                }
            })
        };
        let extra = maps[2].map(|third| {
            Box::new(Extra {
                third,
                fourth: maps[3],
                alternatives: std::array::from_fn(|i| coefficients(i + 4)),
            })
        });
        Some(Self {
            first,
            second: maps[1],
            alternatives: std::array::from_fn(|i| coefficients(i + 1)),
            flat_base: light[0][0],
            extra,
        })
    }

    // Resolve the high two bits first. A fully lit or occluded pair needs
    // only one row of the palette. Preserve the low-to-high order of blends.
    #[inline(always)]
    fn shade_extra(
        &self,
        extra: &Extra<'_>,
        x: usize,
        y: usize,
        q: f64,
        lit: Rgb,
        weights: impl FnOnce() -> Rgb,
        flat: bool,
    ) -> Rgb {
        let [a, b] = self.coverage(x, y, q);
        let px = x as f64 + 0.5;
        let py = y as f64 + 0.5;
        let c = extra.third.coverage(px, py, q);
        let d = extra.fourth.as_ref().map_or(0.0, |p| p.coverage(px, py, q));
        if a == 0. && b == 0. && c == 0. && d == 0. {
            return lit;
        }
        let [_, v, w] = weights();
        let sample = |state: usize| {
            if state == 0 {
                return lit;
            }
            let [p, r, s] = if state < 4 {
                self.alternatives[state - 1]
            } else {
                extra.alternatives[state - 4]
            };
            if flat {
                p
            } else {
                std::array::from_fn(|i| p[i] + v * r[i] + w * s[i])
            }
        };
        let row = |hi| combine(a, b, sample(hi), |i| sample(hi + i + 1));
        if c == 0.0 && d == 0.0 {
            return row(0);
        }
        if c == 1.0 && d == 1.0 {
            return row(12);
        }
        if c == 1.0 && d == 0.0 {
            return row(4);
        }
        if c == 0.0 && d == 1.0 {
            return row(8);
        }
        combine(c, d, row(0), |i| row((i + 1) * 4))
    }

    #[inline(always)]
    fn coverage(&self, x: usize, y: usize, q: f64) -> [f64; 2] {
        let px = x as f64 + 0.5;
        let py = y as f64 + 0.5;
        [
            self.first.coverage(px, py, q),
            self.second.as_ref().map_or(0.0, |v| v.coverage(px, py, q)),
        ]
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
        x: usize,
        last: usize,
        q: f64,
        step: f64,
        lit: u32,
    ) -> bool {
        if let Some(extra) = &self.extra {
            let mut wrote = false;
            let mut depth = q;
            for i in x..=last {
                let cell = graphics.depth(i, y);
                if depth > 0.0 && depth.is_finite() && depth_wins(depth, *cell) {
                    let rgb =
                        self.shade_extra(extra, i, y, depth, self.flat_base, || [0.; 3], true);
                    *cell = depth;
                    graphics.write_depth_pixel(row + i, rounded_rgb(rgb), depth);
                    wrote = true;
                }
                depth += step;
            }
            return wrote;
        }
        if let Some(second) = &self.second {
            self.draw_span(
                graphics,
                row,
                y,
                x,
                last,
                q,
                step,
                lit,
                [&self.first, second],
            )
        } else {
            self.draw_span(graphics, row, y, x, last, q, step, lit, [&self.first])
        }
    }

    fn draw_span<const N: usize>(
        &self,
        graphics: &mut impl bands::Target,
        row: usize,
        y: usize,
        mut x: usize,
        last: usize,
        mut q: f64,
        step: f64,
        lit: u32,
        maps: [&light_map::ShadowPlane<'_>; N],
    ) -> bool {
        let mut wrote = false;
        let py = y as f64 + 0.5;
        let mut pending = [None; N];
        let mut until = x;
        let mut constant = None;
        while x <= last {
            let depth_cell = graphics.depth(x, y);
            if q > 0.0 && q.is_finite() && depth_wins(q, *depth_cell) {
                let px = x as f64 + 0.5;
                if x >= until {
                    until = (x + 32).min(last + 1);
                    let end = until - 1;
                    pending = if end - x >= 7 {
                        maps.map(|view| {
                            view.span(px, py, q, end as f64 + 0.5, q + (end - x) as f64 * step)
                        })
                    } else {
                        [None; N]
                    };
                    constant = match (pending[0], if N == 2 { pending[1] } else { Some(0.0) }) {
                        (Some(a), Some(b)) => Some(self.flat_color(a, b, lit)),
                        _ => None,
                    };
                }
                let color = constant.unwrap_or_else(|| {
                    let sample =
                        |i: usize| pending[i].unwrap_or_else(|| maps[i].coverage(px, py, q));
                    self.flat_color(sample(0), if N == 2 { sample(1) } else { 0.0 }, lit)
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
        if let Some(extra) = &self.extra {
            return self.shade_extra(extra, x, y, q, lit, weights, false);
        }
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
        return if a == 0.0 {
            base
        } else if a == 1.0 {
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
    extent: bands::Extent,
    endpoint: Option<(f64, f64)>,
}

impl<'a> ReceiverMesh<'a> {
    pub(crate) fn new(views: &'a Views, triangle_count: usize) -> BasicResult<Self> {
        let mut triangles = Vec::new();
        // Avoid recopying large receivers as the mesh grows. Bound the initial
        // allocation since clipping can also discard most of a large model.
        triangles
            .try_reserve_exact(triangle_count.min(1024))
            .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
        Ok(Self {
            views,
            triangles,
            extent: bands::Extent::default(),
            endpoint: None,
        })
    }

    pub(crate) fn push_flat(
        &mut self,
        graphics: &Graphics,
        positions: [[f64; 3]; 3],
        colors: &[Rgb],
    ) -> BasicResult<()> {
        self.endpoint = Some((positions[2][0], positions[2][1]));
        let mapped = graphics.map_depth_vertices(positions)?;
        let Some(raster) = graphics.prepare_depth_raster(mapped, mapped.map(|p| [p[2]]))? else {
            return Ok(());
        };
        let receiver = Receiver::new(self.views, mapped, [colors; 3], true);
        self.push(Triangle::Flat(raster, rounded_rgb(colors[0])), receiver)
    }

    // Transform only XYZ and UV. Palettes were validated during lighting.
    pub(crate) fn push_smooth(
        &mut self,
        graphics: &Graphics,
        vertices: [[f64; 5]; 3],
        colors: [&[Rgb]; 3],
        textured: bool,
    ) -> BasicResult<()> {
        self.endpoint = Some((vertices[2][0], vertices[2][1]));
        let mapped = graphics.map_depth_vertices(vertices)?;
        let xyz = mapped.map(|v| [v[0], v[1], v[2]]);
        let triangle = if textured {
            let points = std::array::from_fn(|i| {
                let [x, y, q, u, v] = mapped[i];
                let [r, g, b] = colors[i][0];
                [x, y, q, u, v, r, g, b]
            });
            let Some(raster) = graphics.prepare_perspective_texture::<true>(points)? else {
                return Ok(());
            };
            let white = points.iter().all(|v| v[5..] == [255.0; 3]);
            Triangle::Texture(PreparedPerspectiveTextureTriangle { raster, white })
        } else {
            let points = std::array::from_fn(|i| {
                let [x, y, q, _, _] = mapped[i];
                let [r, g, b] = colors[i][0];
                [x, y, q, r, g, b]
            });
            let Some(raster) = graphics.prepare_gouraud_raster(points)? else {
                return Ok(());
            };
            Triangle::Smooth(raster)
        };
        let receiver = Receiver::new(self.views, xyz, colors, false);
        self.push(triangle, receiver)
    }

    fn push(&mut self, triangle: Triangle, receiver: Option<Receiver<'a>>) -> BasicResult<()> {
        self.triangles
            .try_reserve(1)
            .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
        triangle.extend(&mut self.extent);
        self.triangles.push((triangle, receiver));
        Ok(())
    }

    pub(crate) fn draw(
        mut self,
        graphics: &mut Graphics,
        texture: Option<(&Texture, bool)>,
        depth: &mut [f64],
        width: usize,
        height: usize,
    ) -> BasicResult<()> {
        graphics.validate_depth_buffer(depth, width, height)?;
        let extent = std::mem::take(&mut self.extent);
        if let Some((base, cutout)) =
            texture.filter(|_| graphics.filters.active() && !self.triangles.is_empty())
        {
            let filtered = graphics
                .filters
                .perspective(base, cutout.then_some(Texture::HOLE));
            self.render(graphics, depth, extent, Some((&filtered, true)));
        } else {
            let point = texture.map(|(base, cutout)| (base.texels(), cutout));
            self.render(
                graphics,
                depth,
                extent,
                point.as_ref().map(|(image, cutout)| (image, *cutout)),
            );
        }
        if let Some(endpoint) = self.endpoint {
            graphics.move_depth_primitive_cursor(endpoint);
        }
        Ok(())
    }

    fn render(
        &self,
        graphics: &mut Graphics,
        depth: &mut [f64],
        extent: bands::Extent,
        texture: Option<(&(impl Sampler + Sync), bool)>,
    ) {
        if !extent.draw(graphics, depth, bands::SHADOW, |band| {
            self.paint(band, texture)
        }) {
            self.paint(&mut (&mut *graphics, depth), texture);
        }
    }

    fn paint(&self, target: &mut impl bands::Target, texture: Option<(&impl Sampler, bool)>) {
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
        texture: &impl Sampler,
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
