//! Axis-aligned rectangles share horizontal weights down a column, and
//! vertical weights along a row. A TQUAD still uses the general rasterizer.
use super::super::{alpha, edge_function, rect_vertices, rgba_texture, Graphics, TexturedVertex};
use super::{bilinear, Filtered, Sampler, Texture};

const EDGE: usize = usize::MAX;

#[derive(Clone, Copy)]
struct Axis {
    original: usize,
    first: usize,
    second: usize,
    weight: u32,
}

#[inline(always)]
fn mix(pixels: &[u32], x: Axis, y: Axis, mask: Option<bilinear::Mask>) -> u32 {
    bilinear::mix_samples(neighbors(pixels, x, y), x.weight, y.weight, mask)
}

#[inline(always)]
fn neighbors(pixels: &[u32], x: Axis, y: Axis) -> [u32; 4] {
    [
        pixels[y.first + x.first],
        pixels[y.first + x.second],
        pixels[y.second + x.first],
        pixels[y.second + x.second],
    ]
}

impl Filtered<'_> {
    fn rect_axis(
        &self,
        range: std::ops::Range<i32>,
        [start, end]: [i32; 2],
        [a, b]: [f64; 2],
        vertical: bool,
    ) -> Option<Vec<Axis>> {
        let plane = self.plane::<false>(self.affine_level);
        let size = |img: super::super::Texels<'_>| if vertical { img.height } else { img.width };
        let index = |img: super::super::Texels<'_>, i| {
            if vertical {
                (img.height - 1 - i) * img.width
            } else {
                i
            }
        };
        let scale = plane.scale[usize::from(vertical)];
        let limit = range.len() / 4;
        let mut edges = 0;
        let mut samples = Vec::with_capacity(range.len());
        // With bounded corners the edge products are exact. Budget for
        // rounding of the barycentric weights and the subsequent UV scale.
        let tolerance = 64.0 * f64::EPSILON * a.abs().max(b.abs()).max(1.0);
        let ambiguous = |v: f64, step: f64| (v - v.round()).abs() <= tolerance * step;
        for pixel in range {
            let t = (f64::from(pixel - start) + 0.5) / f64::from(end - start);
            let coord = a + t * (b - a);
            let scaled = coord * scale;
            let n = size(plane.image);
            let (first, second, weight, edge) = if self.bilinear {
                let (l, r, w) = bilinear::neighbors(scaled, n);
                (l, r, w, ambiguous(scaled * 128.0 - 63.5, 128.0))
            } else {
                let i = Texture::wrapped_coordinate(scaled, n);
                (i, i, 0, ambiguous(scaled, 1.0))
            };
            let original = if (n > 1 && edge)
                || (self.key.is_some() && size(self.base) > 1 && ambiguous(coord, 1.0))
            {
                edges += 1;
                if edges > limit {
                    return None;
                }
                EDGE
            } else if self.key.is_some() {
                index(
                    self.base,
                    Texture::wrapped_coordinate(coord, size(self.base)),
                )
            } else {
                0
            };
            samples.push(Axis {
                original,
                first: index(plane.image, first),
                second: index(plane.image, second),
                weight,
            });
        }
        Some(samples)
    }

    fn edge_sample(&self, [a, b, c, d]: [TexturedVertex; 4], px: f64, py: f64) -> u32 {
        // Match the second triangle's ownership of the diagonal in TQUAD.
        let area = edge_function(a, b, c.x as f64, c.y as f64);
        let diagonal = edge_function(a, c, px, py);
        let second = if area > 0.0 {
            diagonal >= 0.0
        } else {
            diagonal <= 0.0
        };
        let [b, c] = if second { [c, d] } else { [b, c] };
        let l0 = edge_function(b, c, px, py) / area;
        let l1 = edge_function(c, a, px, py) / area;
        let l2 = edge_function(a, b, px, py) / area;
        self.texel(
            a.u * l0 + b.u * l1 + c.u * l2,
            a.v * l0 + b.v * l1 + c.v * l2,
        )
    }
}

impl Graphics {
    pub(in super::super) fn draw_filtered_rect<const RGBA: bool>(
        &mut self,
        texture: &Texture,
        points: [(i32, i32); 2],
        uv: [f64; 4],
        key: Option<u32>,
        opacity: f64,
    ) -> bool {
        let [(ax, ay), (bx, by)] = points;
        let Some((l, r, t, b)) = self.drawable_bounds() else {
            return false;
        };
        let left = ax.min(bx).max(l);
        let right = ax.max(bx).min(r.saturating_add(1));
        let top = ay.min(by).max(t);
        let bottom = ay.max(by).min(b.saturating_add(1));
        if !points
            .iter()
            .all(|&(x, y)| x.unsigned_abs() <= 1 << 20 && y.unsigned_abs() <= 1 << 20)
            || !uv.iter().all(|v| v.abs() <= 1_048_576.0)
            || right <= left
            || bottom <= top
            || i64::from(right - left) * i64::from(bottom - top) < 4096
        {
            return false;
        }
        let vertices = rect_vertices(points, uv);
        let [a, b, c, _] = vertices;
        let filter = if RGBA {
            let mut filters = self.filters;
            if filters.bilinear && filters.unfiltered_rect(points, uv) {
                filters.bilinear = false;
            }
            filters.rgba(texture, key, [a, b, c])
        } else if let Some(rgb) = self.filters.affine(texture, key, [a, b, c]) {
            rgb
        } else {
            return false;
        };
        let [u0, v0, u1, v1] = uv;
        let Some(columns) = filter.rect_axis(left..right, [ax, bx], [u0, u1], false) else {
            return false;
        };
        let Some(rows) = filter.rect_axis(top..bottom, [ay, by], [v0, v1], true) else {
            return false;
        };
        // ALPHA uses oriented, half-open triangles. Defer any borderline
        // samples to that path before writing a single destination pixel.
        let edges = columns.iter().chain(&rows).any(|p| p.original == EDGE);
        if (RGBA || opacity != 1.0) && edges {
            return false;
        }
        let plane = filter.plane::<false>(filter.affine_level);
        let pixels = plane.image.pixels;
        if RGBA {
            let key = if plane.scale == [1., 1.] { key } else { None };
            let mut wrote = false;
            for (dy, &y) in rows.iter().enumerate() {
                let row = (top as usize + dy) * self.width + left as usize;
                let dest = &mut self.buffer[row..row + columns.len()];
                for (&x, pixel) in columns.iter().zip(dest) {
                    let color = if filter.bilinear {
                        bilinear::mix_rgba(neighbors(pixels, x, y), x.weight, y.weight, key)
                    } else {
                        rgba_texture::keyed(pixels[y.first + x.first], key)
                    };
                    wrote |= rgba_texture::composite(pixel, color, opacity);
                }
            }
            self.buffer_dirty |= wrote;
            return true;
        }
        // Without a color key or ambiguous UVs, the axis tables suffice.
        if key.is_none() && !edges {
            for (dy, &y) in rows.iter().enumerate() {
                let row = (top as usize + dy) * self.width + left as usize;
                let dest = &mut self.buffer[row..row + columns.len()];
                if opacity != 1.0 {
                    for (&x, pixel) in columns.iter().zip(dest) {
                        let color = if filter.bilinear {
                            mix(pixels, x, y, None)
                        } else {
                            pixels[y.first + x.first]
                        };
                        *pixel = alpha::blend_rgb(color, *pixel, opacity);
                    }
                } else if filter.bilinear {
                    for (&x, pixel) in columns.iter().zip(dest) {
                        *pixel = mix(pixels, x, y, None);
                    }
                } else {
                    // Point samples already have a source column. Slice out
                    // the row once, then gather independent columns in groups.
                    let source = &pixels[y.first..y.first + plane.image.width];
                    let (groups, tail) = columns.as_chunks::<8>();
                    let (blocks, rest) = dest.as_chunks_mut::<8>();
                    for (x, block) in groups.iter().zip(blocks) {
                        *block = std::array::from_fn(|i| source[x[i].first]);
                    }
                    for (x, pixel) in tail.iter().zip(rest) {
                        *pixel = source[x.first];
                    }
                }
            }
            self.buffer_dirty = true;
            return true;
        }
        let is_base = plane.scale == [1.0, 1.0];
        let mut wrote = false;
        for (dy, &y) in rows.iter().enumerate() {
            let row = (top as usize + dy) * self.width + left as usize;
            let dest = &mut self.buffer[row..row + columns.len()];
            for (dx, (&x, pixel)) in columns.iter().zip(dest).enumerate() {
                let color = if x.original == EDGE || y.original == EDGE {
                    filter.edge_sample(
                        vertices,
                        (left as usize + dx) as f64 + 0.5,
                        (top as usize + dy) as f64 + 0.5,
                    )
                } else {
                    let mask = if let Some(key) = key {
                        let original = filter.base.pixels[y.original + x.original];
                        if original == key {
                            continue;
                        }
                        Some(bilinear::Mask {
                            key: is_base.then_some(key),
                            fallback: original,
                        })
                    } else {
                        None
                    };
                    if filter.bilinear {
                        mix(pixels, x, y, mask)
                    } else {
                        let first = pixels[y.first + x.first];
                        match mask {
                            Some(mask) if first >> 24 == 0 => mask.fallback,
                            Some(_) => first & 0x00ff_ffff,
                            None => first,
                        }
                    }
                };
                if color != Texture::HOLE {
                    *pixel = if opacity == 1.0 {
                        color
                    } else {
                        alpha::blend_rgb(color, *pixel, opacity)
                    };
                    wrote = true;
                }
            }
        }
        self.buffer_dirty |= wrote;
        true
    }
}
