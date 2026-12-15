use crate::error::{BasicError, BasicResult, ErrorCode};
use std::sync::Arc;

const SMALL_TILE: usize = 4;
const LARGE_TILE: usize = 8;
// Relative tolerance for the two projections of a point on the same plane.
const PLANE_EPS: f64 = 1e-10;

// D(x,y) stores columns contiguously. Test groups of depths without branching
// on each texel, so the compiler can vectorize the search through empty space.
#[inline]
fn occupied(values: &[f64]) -> bool {
    let (blocks, tail) = values.as_chunks::<16>();
    blocks
        .iter()
        .any(|block| block.iter().fold(false, |hit, &q| hit | (q > 0.0)))
        || tail.iter().any(|&q| q > 0.0)
}

/// Inclusive occupied rectangle in a validated depth buffer. Look at D itself:
/// BASIC may have copied or edited depths since the last drawing command.
fn shadow_extent(
    depth: &[f64],
    height: usize,
    [left, right, bottom, top]: [usize; 4],
) -> Option<[usize; 4]> {
    let column = |x: usize| &depth[x * height + bottom..=x * height + top];
    let x0 = (left..=right).find(|&x| occupied(column(x)))?;
    let x1 = (x0 + 1..=right)
        .rfind(|&x| occupied(column(x)))
        .unwrap_or(x0);
    // Inside the X interval we only need to search beyond the known Y limits.
    // On a full map all four extremes are often found in two columns.
    let last = top - bottom;
    let mut y0 = last;
    let mut y1 = 0;
    for x in x0..=x1 {
        let col = column(x);
        if y0 > 0 && occupied(&col[..y0]) {
            y0 = col[..y0].iter().position(|&q| q > 0.0).unwrap();
        }
        if y1 < last && occupied(&col[y1 + 1..]) {
            y1 = col.iter().rposition(|&q| q > 0.0).unwrap();
        }
        if y0 == 0 && y1 == last {
            break;
        }
    }
    Some([x0, x1, bottom + y0, bottom + y1])
}

/// Keep one empty texel for the 2x2 filter. Only the original viewport edge
/// may clamp a nonempty texel. Both kinds of shadow map use this same rule.
pub(crate) fn shadow_region(
    depth: &[f64],
    height: usize,
    viewport: [usize; 4],
) -> Option<[usize; 4]> {
    let [x0, x1, y0, y1] = shadow_extent(depth, height, viewport)?;
    Some([
        viewport[0].max(x0.saturating_sub(1)),
        viewport[1].min(x1 + 1),
        viewport[2].max(y0.saturating_sub(1)),
        viewport[3].min(y1 + 1),
    ])
}

/// One light's depth image, shared by every draw using that projector.
#[derive(Debug)]
pub(crate) struct LightMap {
    pub(crate) eye: [f64; 3],
    axes: [[f64; 3]; 3],
    center: [f64; 2],
    focal: [f64; 2],
    near: f64,
    far: f64,
    offset: [usize; 2],
    stride: usize,
    depth: Vec<f64>,
    tile_shift: u32,
    tiles_wide: usize,
    ranges: Vec<[f64; 2]>,
    bounds: [f64; 4],
}

// Do both fallible reservations before taking the previous buffers. A
// failed capture must leave the previous map available to MESHSHADOW USE.
fn reserve<T>(buffer: &mut Vec<T>, count: usize) -> BasicResult<()> {
    buffer
        .try_reserve_exact(count.saturating_sub(buffer.len()))
        .map_err(|_| BasicError::new(ErrorCode::Overflow))
}

impl LightMap {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        previous: Option<&mut Self>,
        depth: &[f64],
        height: usize,
        viewport: [usize; 4],
        eye: [f64; 3],
        right: [f64; 3],
        up: [f64; 3],
        forward: [f64; 3],
        center: [f64; 2],
        focal: [f64; 2],
        near: f64,
        far: Option<f64>,
    ) -> BasicResult<Self> {
        let [left, last, bottom, top] = viewport;
        if left > last || bottom > top || top >= height || last >= depth.len() / height {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        if last - left >= u32::MAX as usize || top - bottom >= u32::MAX as usize {
            return Err(BasicError::new(ErrorCode::Overflow));
        }
        let map = Self {
            eye,
            axes: [right, up, forward],
            center: [
                center[0] - left as f64 + 0.5,
                center[1] - bottom as f64 + 0.5,
            ],
            focal,
            near,
            far: far.unwrap_or(f64::INFINITY),
            offset: [0; 2],
            stride: 0,
            depth: Vec::new(),
            tile_shift: 0,
            tiles_wide: 0,
            ranges: Vec::new(),
            bounds: [0.; 4],
        };
        let Some([x0, x1, y0, y1]) = shadow_region(depth, height, viewport) else {
            return Ok(map);
        };
        // Finer tiles reject more work when each texel covers many screen
        // pixels. Limit their use to small maps to keep the range table in cache.
        let region = [x0, x1, y0, y1];
        if (last - left + 1).saturating_mul(top - bottom + 1) <= 65_536 {
            Self::capture::<SMALL_TILE>(map, previous, depth, height, [left, bottom], region)
        } else {
            Self::capture::<LARGE_TILE>(map, previous, depth, height, [left, bottom], region)
        }
    }

    fn capture<const TILE: usize>(
        mut map: Self,
        previous: Option<&mut Self>,
        depth: &[f64],
        height: usize,
        [left, bottom]: [usize; 2],
        [x0, x1, y0, y1]: [usize; 4],
    ) -> BasicResult<Self> {
        map.tile_shift = TILE.ilog2();
        // Align the crop with the original tile grid. Leave projection and
        // fractional filter weights in the original coordinates and translate
        // only integer indices, so rounding stays identical at shadow edges.
        let dx = (x0 - left) / TILE * TILE;
        let dy = (y0 - bottom) / TILE * TILE;
        let left = left + dx;
        let bottom = bottom + dy;
        let w = x1 - left + 1;
        let h = y1 - bottom + 1;
        // Keep D(x,y) in BASIC order so capturing a moving caster reads
        // and writes consecutive memory. An extra texel on all four sides
        // gives the filter a full 2x2 neighborhood even at a cropped edge.
        let stride = h + 2;
        let tiles_wide = (w + 1).div_ceil(TILE);
        let tiles_high = (h + 1).div_ceil(TILE);
        let overflow = || BasicError::new(ErrorCode::Overflow);
        let size = stride.checked_mul(w + 2).ok_or_else(overflow)?;
        let tile_count = tiles_wide.checked_mul(tiles_high).ok_or_else(overflow)?;
        let old = previous.unwrap_or(&mut map);
        reserve(&mut old.depth, size)?;
        reserve(&mut old.ranges, tile_count)?;
        let mut pixels = std::mem::take(&mut old.depth);
        let mut ranges = std::mem::take(&mut old.ranges);
        pixels.resize(size, 0.0);
        ranges.resize(tile_count, [0.0; 2]);
        for (x, column) in pixels.chunks_exact_mut(stride).skip(1).take(w).enumerate() {
            let from = (left + x) * height + bottom;
            for (dest, &q) in column[1..=h].iter_mut().zip(&depth[from..from + h]) {
                *dest = if q > 0.0 { q } else { 0.0 };
            }
            column[0] = column[1];
            column[h + 1] = column[h];
        }
        pixels.copy_within(stride..2 * stride, 0);
        pixels.copy_within(w * stride..(w + 1) * stride, (w + 1) * stride);

        // Each tile owns TILE x TILE filter origins. Its depth range includes
        // the extra column and row touched by the four comparisons.
        let mut bounds = [w as f64 + 0.5, 0.5, h as f64 + 0.5, 0.5];
        for tx in 0..tiles_wide {
            let x0 = tx * TILE;
            let x1 = (x0 + TILE).min(w + 1);
            for ty in 0..tiles_high {
                let y0 = ty * TILE;
                let y1 = (y0 + TILE).min(h + 1);
                // Each lane reduces one row independently. The final
                // texel belongs to the filter halo. All values are non-NaN.
                let mut lo = f64::INFINITY;
                let mut hi = 0.0_f64;
                if y1 - y0 == TILE {
                    let mut lows = [f64::INFINITY; TILE];
                    let mut highs = [0.0_f64; TILE];
                    for x in x0..=x1 {
                        let base = x * stride + y0;
                        let col = &pixels[base..base + TILE + 1];
                        for i in 0..TILE {
                            let d = col[i];
                            if d < lows[i] {
                                lows[i] = d;
                            }
                            if d > highs[i] {
                                highs[i] = d;
                            }
                        }
                        let d = col[TILE];
                        if d < lo {
                            lo = d;
                        }
                        if d > hi {
                            hi = d;
                        }
                    }
                    for i in 0..TILE {
                        if lows[i] < lo {
                            lo = lows[i];
                        }
                        if highs[i] > hi {
                            hi = highs[i];
                        }
                    }
                } else {
                    for x in x0..=x1 {
                        for &d in &pixels[x * stride + y0..=x * stride + y1] {
                            if d < lo {
                                lo = d;
                            }
                            if d > hi {
                                hi = d;
                            }
                        }
                    }
                }
                ranges[ty * tiles_wide + tx] = [lo, hi];
                if hi > 0.0 {
                    bounds[0] = bounds[0].min((x0 as f64).max(0.5));
                    bounds[1] = bounds[1].max((x1 as f64).min(w as f64 + 0.5));
                    bounds[2] = bounds[2].min((y0 as f64).max(0.5));
                    bounds[3] = bounds[3].max((y1 as f64).min(h as f64 + 0.5));
                }
            }
        }
        map.offset = [dx, dy];
        map.stride = stride;
        map.depth = pixels;
        map.tiles_wide = tiles_wide;
        map.ranges = ranges;
        map.bounds = [
            bounds[0] + dx as f64,
            bounds[1] + dx as f64,
            bounds[2] + dy as f64,
            bounds[3] + dy as f64,
        ];
        Ok(map)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.depth.is_empty()
    }
}

/// Homogeneous screen-to-projector transform for a particular viewer.
#[derive(Debug, Clone)]
pub(crate) struct LightView {
    map: Arc<LightMap>,
    center: [f64; 2],
    rows: [[f64; 4]; 3],
    strength: f64,
    bias: f64,
}

#[inline]
fn component([a, b, c, d]: [f64; 4], x: f64, y: f64, q: f64) -> f64 {
    d + a * x + b * y + c * q
}

impl LightView {
    /// A projector can point away from the entire screen. Test its half-spaces
    /// before generating the lighting palettes. In homogeneous coordinates a
    /// screen point is a ray from the eye plus a positive multiple of the
    /// offset between the two cameras. Reject only if both terms lie outside
    /// the same plane, allowing for rounding near the boundary.
    pub(crate) fn reaches_screen(&self, width: usize, height: usize) -> bool {
        let [cx, cy] = self.center;
        let [u, v, z] = self.rows;
        let outside = |a: [f64; 4], k: f64, b: [f64; 4], l: f64| {
            let plane = |i: usize| a[i] * k + b[i] * l;
            let magnitude = |i: usize| (a[i] * k).abs() + (b[i] * l).abs();
            if !plane(2).is_finite() || plane(2) >= -1e-9 * magnitude(2) {
                return false;
            }
            let x = if plane(0) > 0.0 {
                width as f64 - cx
            } else {
                -cx
            };
            let y = if plane(1) > 0.0 {
                height as f64 - cy
            } else {
                -cy
            };
            let tolerance = 1e-9
                * (1.0
                    + magnitude(3)
                    + magnitude(0) * (width as f64 + cx.abs())
                    + magnitude(1) * (height as f64 + cy.abs()));
            plane(3) + plane(0) * x + plane(1) * y < -tolerance
        };
        let [left, right, bottom, top] = self.map.bounds;
        let [x, y] = self.map.center;
        let [fx, fy] = self.map.focal;
        !outside(z, 1.0, [0.0, 0.0, 1.0, 0.0], -self.map.near)
            && !outside(u, fx, z, x - left)
            && !outside(u, -fx, z, right - x)
            && !outside(v, fy, z, y - bottom)
            && !outside(v, -fy, z, top - y)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        map: Arc<LightMap>,
        eye: [f64; 3],
        right: [f64; 3],
        up: [f64; 3],
        forward: [f64; 3],
        center: [f64; 2],
        focal: [f64; 2],
        strength: f64,
        bias: f64,
    ) -> Self {
        // Multiply light coordinates by viewer q. Keep the arithmetic order
        // of the separate shadow pass so exact edge hits agree with it.
        let offset = std::array::from_fn(|i| eye[i] - map.eye[i]);
        let rows = map.axes.map(|axis| {
            let dot = |v: [f64; 3]| axis[0] * v[0] + axis[1] * v[1] + axis[2] * v[2];
            [
                dot(right) / focal[0],
                dot(up) / focal[1],
                dot(offset),
                dot(forward),
            ]
        });
        Self {
            map,
            center,
            rows,
            strength,
            bias,
        }
    }

    #[inline]
    fn project(&self, x: f64, y: f64, q: f64, z: f64) -> [f64; 2] {
        let map = &*self.map;
        let inv = z.recip();
        [
            map.center[0] + map.focal[0] * component(self.rows[0], x, y, q) * inv,
            map.center[1] + map.focal[1] * component(self.rows[1], x, y, q) * inv,
        ]
    }

    fn projected(&self, [x, y, q]: [f64; 3]) -> [f64; 3] {
        let x = x - self.center[0];
        let y = y - self.center[1];
        let z = component(self.rows[2], x, y, q);
        if q <= 0.0 || z == 0.0 {
            return [f64::NAN; 3];
        }
        let [u, v] = self.project(x, y, q, z);
        [u, v, z / q]
    }

    /// Reuse the light-space projections needed for rejection. The slope
    /// belongs to the geometric face, independent of the shading normals.
    pub(super) fn receiver(&self, vertices: [[f64; 3]; 3]) -> Option<ShadowPlane<'_>> {
        let points = vertices.map(|v| self.projected(v));
        if self.classify::<3, false>(points, 0.0).is_some() {
            return None;
        }
        Some(ShadowPlane {
            view: self,
            slope: receiver_slope(points, self.bias),
        })
    }

    #[inline]
    fn classify<const N: usize, const CHECK_DARK: bool>(
        &self,
        projected: [[f64; 3]; N],
        reach: f64,
    ) -> Option<f64> {
        let map = &*self.map;
        let [left, right, bottom, top] = map.bounds;
        if self.strength == 0.0 || left >= right {
            return Some(0.0);
        }
        // A ratio of affine functions with a positive denominator takes
        // its extrema at vertices. Keep triangles crossing the light plane
        // and allow for the rasterizer's small edge tolerance.
        const EPS: f64 = 1e-7;
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for point in projected {
            for i in 0..3 {
                if !point[i].is_finite() {
                    return None;
                }
                low[i] = low[i].min(point[i]);
                high[i] = high[i].max(point[i]);
            }
        }
        let farthest = high[2] * (1.0 + EPS);
        let nearest = low[2] * (1.0 - EPS);
        if farthest < map.near || farthest <= self.bias || nearest > map.far {
            return Some(0.0);
        }
        if nearest <= 0.0 {
            return None;
        }
        let x0 = (low[0] - EPS).max(left);
        let x1 = (high[0] + EPS).min(right);
        let y0 = (low[1] - EPS).max(bottom);
        let y1 = (high[1] + EPS).min(top);
        if x0 > x1 || y0 > y1 {
            return Some(0.0);
        }
        let tx0 = (x0 as u32 as usize - map.offset[0]) >> map.tile_shift;
        let ty0 = (y0 as u32 as usize - map.offset[1]) >> map.tile_shift;
        let tx1 = (x1 as u32 as usize - map.offset[0]) >> map.tile_shift;
        let ty1 = (y1 as u32 as usize - map.offset[1]) >> map.tile_shift;
        if CHECK_DARK && (tx1 - tx0 + 1) * (ty1 - ty0 + 1) > 16 {
            return None;
        }
        // A partly clipped run can be entirely lit, but it can never be
        // classified as entirely dark because outside samples return zero.
        let mut dark = CHECK_DARK
            && nearest >= map.near
            && farthest <= map.far
            && nearest > self.bias
            && low[0] - EPS >= left
            && high[0] + EPS < right
            && low[1] - EPS >= bottom
            && high[1] + EPS < top;
        let mut lit = true;
        for ty in ty0..=ty1 {
            let row = ty * map.tiles_wide;
            for tx in tx0..=tx1 {
                let [lo, hi] = map.ranges[row + tx];
                lit &= hi * (farthest - self.bias) < 1.0;
                dark &= (lo - reach) * (nearest - self.bias) > 1.0 + PLANE_EPS;
                if !(lit || dark) {
                    return None;
                }
            }
        }
        Some(if lit { 0.0 } else { self.strength })
    }
}

/// Inverse light depth is affine in shadow-map texels. Solve for its two
/// derivatives once per triangle and light, including scaled shadow maps.
fn receiver_slope(points: [[f64; 3]; 3], bias: f64) -> [f64; 2] {
    let [[u, v, z], [u1, v1, z1], [u2, v2, z2]] = points;
    if !(z > 0.0 && z1 > 0.0 && z2 > 0.0) {
        return [0.; 2];
    }
    let (a, b, c, d) = (u1 - u, v1 - v, u2 - u, v2 - v);
    let det = a * d - b * c;
    if det.abs() <= 1e-12 * (a.abs() * d.abs() + b.abs() * c.abs()) {
        return [0.; 2];
    }
    // Factor the common denominator z*z1*z2 out of the differences
    // 1/z1 - 1/z and 1/z2 - 1/z to use a single division.
    let r = (z - z1) * z2;
    let s = (z - z2) * z1;
    let inv = (det * z * z1 * z2).recip();
    let du = (r * d - s * b) * inv;
    let dv = (a * s - c * r) * inv;
    // When the fixed bias already covers a full texel at the farthest
    // vertex it covers every tap. Keep the original inner loop in that case.
    let far = z.max(z1).max(z2);
    let reach = du.abs() + dv.abs();
    if reach.is_finite() && reach * far * far > bias {
        [du, dv]
    } else {
        [0.; 2]
    }
}

#[derive(Clone, Copy)]
pub(super) struct ShadowPlane<'a> {
    view: &'a LightView,
    slope: [f64; 2],
}

impl ShadowPlane<'_> {
    // All four taps lie within one texel on either axis. Only the fully
    // shadowed fast path needs widening: the correction can only remove shadow.
    #[inline]
    fn reach(&self) -> f64 {
        self.slope[0].abs() + self.slope[1].abs()
    }

    /// Only skip a whole span when all four corrected taps agree throughout.
    pub(super) fn span(&self, x: f64, y: f64, q: f64, end_x: f64, end_q: f64) -> Option<f64> {
        let points = [[x, y, q], [end_x, y, end_q]].map(|v| self.view.projected(v));
        self.view.classify::<2, true>(points, self.reach())
    }

    #[inline]
    pub(super) fn coverage(&self, x: f64, y: f64, q: f64) -> f64 {
        let view = self.view;
        let map = &*view.map;
        let x = x - view.center[0];
        let y = y - view.center[1];
        let z = component(view.rows[2], x, y, q);
        let test = z - view.bias * q;
        if !(q > 0.0 && z >= map.near * q && z <= map.far * q && test > 0.0) {
            return 0.0;
        }
        let [u, v] = view.project(x, y, q, z);
        let [left, right, bottom, top] = map.bounds;
        if !(u >= left && u < right && v >= bottom && v < top) {
            return 0.0;
        }
        // Canvas coordinates fit in 32 bits. Going directly from f64 to
        // unsigned 64-bit indices is considerably slower on x86-64.
        let ix = u as u32;
        let iy = v as u32;
        let x = ix as usize - map.offset[0];
        let y = iy as usize - map.offset[1];
        let [lo, hi] = map.ranges[(y >> map.tile_shift) * map.tiles_wide + (x >> map.tile_shift)];
        if hi * test <= q {
            return 0.0;
        }
        let reach = self.reach();
        if (lo - reach) * test > q * (1.0 + PLANE_EPS) {
            return view.strength;
        }

        // Bilinearly filter comparisons, not depths. The offset of +0.5
        // in map.center includes both the pixel center and the border.
        let tx = u - f64::from(ix);
        let ty = v - f64::from(iy);
        let index = x * map.stride + y;
        let samples = &map.depth[index..index + map.stride + 2];
        if reach == 0.0 {
            let blocked = |i: usize| f64::from(u8::from(samples[i] * test > q));
            let column = |i| {
                let a = blocked(i);
                a + (blocked(i + 1) - a) * ty
            };
            let a = column(0);
            return (a + (column(map.stride) - a) * tx) * view.strength;
        }

        // q/z is inverse light depth here. At each tap, compare against
        // the greater of the user's fixed threshold and the depth predicted
        // by the receiver plane. Multiplication avoids a division per tap.
        let [du, dv] = self.slope;
        let delta = -tx * du - ty * dv;
        // The extra row/column repeats the boundary depth. Use the actual
        // texel's correction for both taps, not an extrapolation past the edge.
        let tx = if x == 0 {
            1.
        } else if index >= map.depth.len() - 2 * map.stride {
            0.
        } else {
            tx
        };
        let ty = if y == 0 {
            1.
        } else if y + 2 == map.stride {
            0.
        } else {
            ty
        };
        let blocked = |i: usize, correction: f64| {
            let sample = samples[i];
            f64::from(u8::from(
                (sample * test > q) & ((sample - correction) * z > q * (1.0 + PLANE_EPS)),
            ))
        };
        let column = |i, offset| {
            let a = blocked(i, offset);
            a + (blocked(i + 1, offset + dv) - a) * ty
        };
        let a = column(0, delta);
        (a + (column(map.stride, delta + du) - a) * tx) * view.strength
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl LightView {
        fn flat(&self) -> ShadowPlane<'_> {
            ShadowPlane {
                view: self,
                slope: [0.; 2],
            }
        }
    }

    const X: [f64; 3] = [1., 0., 0.];
    const Y: [f64; 3] = [0., 1., 0.];
    const Z: [f64; 3] = [0., 0., 1.];

    fn aligned(depth: &[f64], viewport: [usize; 4]) -> LightView {
        // A power-of-two focal length makes the exact viewport edges
        // representable through both projection and unprojection.
        let map = LightMap::new(
            None,
            depth,
            32,
            viewport,
            [0.; 3],
            X,
            Y,
            Z,
            [16.; 2],
            [16.; 2],
            0.5,
            Some(10.),
        )
        .unwrap();
        LightView::new(
            Arc::new(map),
            [0.; 3],
            X,
            Y,
            Z,
            [16.; 2],
            [16.; 2],
            0.8,
            0.1,
        )
    }

    #[test]
    fn screen_rejection_never_discards_a_visible_projector() {
        let view = aligned(&[1.; 40 * 32], [2, 36, 1, 29]);
        let mut rejected = 0;
        let mut visible = 0;
        for i in 0..32 {
            let (s, c) = (std::f64::consts::TAU * i as f64 / 32.).sin_cos();
            for eye in [[0.; 3], [3.5, 0.1, -3.], [-2., 4., 1.5], [0., -5., -4.]] {
                let projector = LightView::new(
                    view.map.clone(),
                    eye,
                    [c, 0., -s],
                    Y,
                    [s, 0., c],
                    [18.5, 8.],
                    [28., 13.],
                    1.,
                    0.02,
                );
                let kept = projector.reaches_screen(40, 32);
                rejected += usize::from(!kept);
                let plane = projector.flat();
                for q in [0.02, 0.1, 0.2, 0.5, 1., 10.] {
                    for x in (0..40).step_by(3) {
                        for y in (0..32).step_by(3) {
                            if plane.coverage(x as f64 + 0.5, y as f64 + 0.5, q) > 0. {
                                assert!(kept, "eye={eye:?} angle={i} q={q} x={x} y={y}");
                                visible += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(rejected > 0 && visible > 0);
    }

    #[test]
    fn sloped_receiver_removes_bands_but_keeps_an_independent_blocker() {
        // The four interpolation taps straddle a surface seen at a grazing
        // angle. Only one of the four taps contains an actual occluder.
        let depth_at = |u: f64, v: f64| 0.4 + (u - 16.) * 0.012 - (v - 16.) * 0.008;
        let mut depth: Vec<_> = (0..32 * 32)
            .map(|i| depth_at((i / 32) as f64 + 0.5, (i % 32) as f64 + 0.5))
            .collect();
        let vertices = [[6., 4.], [29., 11.], [11., 27.]].map(|[u, v]| [u, v, depth_at(u, v)]);
        for blocker in [false, true] {
            if blocker {
                depth[16 * 32 + 15] = 0.6;
            }
            let mut view = aligned(&depth, [0, 31, 0, 31]);
            view.bias = 0.005;
            assert!(view.flat().coverage(16., 16., 0.4) > 0.2);
            let plane = view.receiver(vertices).unwrap();
            let expected = if blocker { 0.2 } else { 0. };
            assert_eq!(plane.coverage(16., 16., 0.4), expected);
        }
    }

    #[test]
    fn sloped_plane_prevents_incorrect_full_shadow_shortcuts() {
        let mut view = aligned(&vec![0.41; 32 * 32], [0, 31, 0, 31]);
        view.bias = 0.005;
        let plane = view
            .receiver([[8., 4., 0.4], [28., 14., 0.24], [16., 28., 0.496]])
            .unwrap();
        // du = -.012 and dv = .008. At (16,16) the top left tap
        // lies on the receiver although the whole tile passes the fixed test.
        assert_eq!(view.flat().span(16., 16., 0.4, 24., 0.304), Some(0.8));
        assert_eq!(plane.span(16., 16., 0.4, 24., 0.304), None);
        assert!((plane.coverage(16., 16., 0.4) - 0.6).abs() < 1e-12);
    }

    #[test]
    fn sloped_filter_uses_repeated_texel_positions_at_map_edges() {
        for (u, v, du, dv) in [
            (0.1, 16., 0.01, 0.),
            (31.9, 16., -0.01, 0.),
            (16., 0.1, 0., 0.01),
            (16., 31.9, 0., -0.01),
        ] {
            let depth_at = |x: f64, y: f64| 0.4 + (x - u) * du + (y - v) * dv;
            let depth: Vec<_> = (0..32 * 32)
                .map(|i| depth_at((i / 32) as f64 + 0.5, (i % 32) as f64 + 0.5))
                .collect();
            let mut view = aligned(&depth, [0, 31, 0, 31]);
            view.bias = 0.005;
            let vertices =
                [[-20., -20.], [64., -20.], [16., 64.]].map(|[x, y]| [x, y, depth_at(x, y)]);
            assert!(view.flat().coverage(u, v, 0.4) > 0.);
            assert_eq!(view.receiver(vertices).unwrap().coverage(u, v, 0.4), 0.);
        }
    }

    #[test]
    fn slope_falls_back_for_flat_degenerate_or_unprojectable_planes() {
        for points in [
            [[0., 0., 2.], [1., 0., 2.], [0., 1., 2.]],
            [[0., 0., 1.], [1., 1., 2.], [2., 2., 4.]],
            [[0., 0., -1.], [1., 0., 2.], [0., 1., 3.]],
            [[0., 0., f64::NAN], [1., 0., 2.], [0., 1., 3.]],
        ] {
            assert_eq!(receiver_slope(points, 0.02), [0.; 2]);
        }
    }

    #[test]
    fn extent_matches_a_full_scan_including_short_columns_and_isolated_hits() {
        let mut seed = 41_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as usize
        };
        let mut d = vec![0.; 45 * 57];
        for i in 0..500 {
            let l = next() % 45;
            let r = l + next() % (45 - l);
            let b = next() % 57;
            let t = b + next() % (57 - b);
            d.fill(1.);
            let mut expected = None;
            let mut rect = [r, l, t, b];
            for x in l..=r {
                for y in b..=t {
                    let q = match next() % (i + 1) {
                        0 => 0.5,
                        1 => f64::INFINITY,
                        2 => f64::NAN,
                        3 => -1.,
                        _ => 0.,
                    };
                    d[x * 57 + y] = q;
                    if q > 0. {
                        rect = [
                            rect[0].min(x),
                            rect[1].max(x),
                            rect[2].min(y),
                            rect[3].max(y),
                        ];
                        expected = Some(rect);
                    }
                }
            }
            assert_eq!(shadow_extent(&d, 57, [l, r, b, t]), expected);
        }
    }

    #[test]
    fn empty_and_sparse_maps_omit_unused_depths_and_tiles() {
        let mut d = vec![0.; 96 * 32];
        let viewport = [2, 91, 1, 30];
        d[93 * 32 + 22] = 1.;
        let empty = aligned(&d, viewport);
        assert!(empty.map.is_empty() && empty.map.ranges.is_empty());
        assert_eq!(empty.flat().coverage(70., 21., 0.2), 0.);
        assert!(empty.receiver([[70., 21., 0.2]; 3]).is_none());
        d[70 * 32 + 21] = 0.5;
        let sparse = aligned(&d, viewport);
        assert_eq!(sparse.map.offset, [64, 16]);
        assert!(sparse.map.depth.len() <= (SMALL_TILE + 4).pow(2));
        assert_eq!(sparse.map.ranges.len(), 4);
        assert_eq!(sparse.flat().coverage(70.5, 21.5, 0.2), 0.8);
        assert_eq!(sparse.flat().coverage(71., 22., 0.2), 0.2);
        assert_eq!(sparse.flat().coverage(71.5, 22., 0.2), 0.);
    }

    #[test]
    fn crop_preserves_fractional_coverage_at_tile_and_viewport_edges() {
        let viewport = [3, 92, 1, 30];
        for (x, y) in [(3, 1), (35, 18), (42, 24), (43, 25), (85, 30), (92, 30)] {
            let mut d = vec![0.; 96 * 32];
            d[x * 32 + y] = 0.5;
            let cropped = aligned(&d, viewport);
            // Force a full-size map with depths too distant to cast a shadow.
            for corner in [3 * 32 + 1, 92 * 32 + 30] {
                if d[corner] == 0. {
                    d[corner] = f64::MIN_POSITIVE;
                }
            }
            let full = aligned(&d, viewport);
            assert_eq!(full.map.offset, [0; 2]);
            for i in -30..=30 {
                let u = x as f64 + 0.5 + i as f64 / 12.;
                for j in -30..=30 {
                    let v = y as f64 + 0.5 + j as f64 / 11.;
                    let expected = full.flat().coverage(u, v, 0.2);
                    assert_eq!(cropped.flat().coverage(u, v, 0.2), expected);
                    if expected > 0. {
                        assert!(cropped.receiver([[u, v, 0.2]; 3]).is_some());
                    }
                    if let Some(value) = cropped.flat().span(u, v, 0.2, u + 9., 0.2) {
                        for k in 0..=9 {
                            assert_eq!(value, full.flat().coverage(u + k as f64, v, 0.2));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn cropped_viewport_repeats_boundary_texels_and_tests_light_depth() {
        let mut depth = vec![0.; 40 * 32];
        depth[3 * 32 + 2] = 0.5;
        depth[37 * 32 + 29] = 0.5;
        let view = aligned(&depth, [3, 37, 2, 29]);
        depth.fill(0.);
        assert_eq!(view.flat().coverage(3., 2., 0.1), 0.8);
        assert_eq!(view.flat().coverage(37.99, 29.99, 0.25), 0.8);
        assert_eq!(view.flat().coverage(4., 3., 0.25), 0.2);
        assert_eq!(view.flat().coverage(38., 29., 0.25), 0.);
        assert_eq!(view.flat().coverage(3., 2., 0.49), 0.);
        assert_eq!(view.flat().coverage(3., 2., 0.09), 0.);
        for invalid in [0., -1., f64::INFINITY, f64::NAN] {
            assert_eq!(view.flat().coverage(3., 2., invalid), 0.);
        }
        let single = aligned(&[4.; 32], [0, 0, 3, 3]);
        assert_eq!(single.flat().coverage(0.5, 3., 2.), 0.8);
        assert_eq!(single.flat().coverage(0.5, 3., 2.1), 0.);
    }

    #[test]
    fn triangle_rejection_includes_the_filter_halo_and_checks_depth() {
        let mut depth = vec![0.; 40 * 32];
        depth[7 * 32 + 7] = 0.5;
        depth[34 * 32 + 25] = 0.2;
        let view = aligned(&depth, [0, 39, 0, 31]);
        // A caster at (7,7) contributes to filter cells in four tiles.
        for x in [7., 8.] {
            for y in [7., 8.] {
                assert!(view.receiver([[x, y, 0.3]; 3]).is_some());
                assert_eq!(view.flat().coverage(x, y, 0.3), 0.2);
            }
        }
        assert!(view
            .receiver([[27., 22., 0.4], [36., 25., 0.4], [31., 28., 0.3]])
            .is_none());
        assert!(view
            .receiver([[17., 17., 0.2], [20., 21., 0.2], [22., 17., 0.2]])
            .is_none());
        assert!(view
            .receiver([[1., 1., 0.9], [38., 28., 0.15], [25., 21., 0.1]])
            .is_some());
    }

    #[test]
    fn span_rejects_mixed_depth_and_partly_clipped_shadows() {
        let mut depth = vec![0.; 96 * 32];
        depth[..34 * 32].fill(0.8);
        depth[64 * 32..].fill(0.3);
        let view = aligned(&depth, [1, 94, 1, 30]);
        assert_eq!(view.flat().span(3.5, 5.5, 0.2, 27.5, 0.4), Some(0.8));
        assert_eq!(view.flat().span(42.5, 5.5, 0.2, 54.5, 0.4), Some(0.));
        assert_eq!(view.flat().span(4.5, 5.5, 0.2, 35.5, 0.4), None);
        assert_eq!(view.flat().span(0.5, 5.5, 0.2, 25.5, 0.4), None);
        assert_eq!(view.flat().span(3.5, 5.5, 0.09, 25.5, 0.4), None);
        assert_eq!(view.flat().span(71.5, 5.5, 0.2, 93.5, 0.4), None);
        assert_eq!(view.flat().span(71.5, 5.5, 0.4, 93.5, 0.45), Some(0.));
        assert_eq!(view.flat().span(1.5, 5.5, 0.02, 25.5, 0.09), Some(0.));
    }

    #[test]
    fn classified_spans_match_each_projected_sample() {
        let mut depth = vec![0.; 96 * 32];
        depth[..40 * 32].fill(0.75);
        depth[65 * 32..].fill(0.2);
        let map = LightMap::new(
            None,
            &depth,
            32,
            [2, 91, 1, 30],
            [0.3, 0.2, -1.],
            [0.8, 0., -0.6],
            Y,
            [0.6, 0., 0.8],
            [48., 16.],
            [27., 19.],
            0.1,
            Some(12.),
        )
        .unwrap();
        let view = LightView::new(
            Arc::new(map),
            [0.; 3],
            X,
            Y,
            Z,
            [48., 16.],
            [48., 32.],
            0.65,
            0.02,
        );
        let mut count = [0; 2];
        for i in -30..100 {
            for j in -5..40 {
                let x = i as f64 + 0.5;
                let y = j as f64 + 0.5;
                let q = 0.06 + (j + 5) as f64 / 80.;
                let end_q = 0.1 + (i + 30) as f64 / 340.;
                if let Some(value) = view.flat().span(x, y, q, x + 31., end_q) {
                    count[usize::from(value > 0.)] += 1;
                    for step in 0..=31 {
                        let t = step as f64 / 31.;
                        assert_eq!(
                            view.flat()
                                .coverage(x + step as f64, y, q + t * (end_q - q)),
                            value
                        );
                    }
                }
            }
        }
        assert!(count[0] > 100 && count[1] > 100);
    }

    #[test]
    fn angled_projector_matches_independent_unprojection_and_four_comparisons() {
        let depth: Vec<_> = (0..40 * 32).map(|i| (i * 43 % 29) as f64 / 35.).collect();
        let map = LightMap::new(
            None,
            &depth,
            32,
            [0, 39, 0, 31],
            [1.25, 0., -0.5],
            [0.8, 0., -0.6],
            Y,
            [0.6, 0., 0.8],
            [20., 11.],
            [23., 17.],
            0.01,
            None,
        )
        .unwrap();
        let view = LightView::new(
            Arc::new(map),
            [0.; 3],
            X,
            Y,
            Z,
            [20., 11.],
            [20., 16.],
            0.7,
            0.02,
        );
        let mut checked = 0;
        for i in 0..80 {
            for j in 0..40 {
                let x = i as f64 + 0.5;
                let y = j as f64 + 0.5;
                let q = 0.13 + (i * 11 + j * 7) as f64 / 3000.;
                let dx = (x - 20.) / (20. * q) - 1.25;
                let dy = (y - 11.) / (16. * q);
                let dz = q.recip() + 0.5;
                let distance = 0.6 * dx + 0.8 * dz;
                let u = 20. + 23. * (0.8 * dx - 0.6 * dz) / distance;
                let v = 11. + 17. * dy / distance;
                let mut expected = 0.;
                if distance > 0.02 && (0.0..40.).contains(&u) && (0.0..32.).contains(&v) {
                    let u = (u - 0.5).clamp(0., 39.);
                    let v = (v - 0.5).clamp(0., 31.);
                    for a in 0..=1 {
                        for b in 0..=1 {
                            let sx = (u as usize + a).min(39);
                            let sy = (v as usize + b).min(31);
                            if depth[sx * 32 + sy] * (distance - 0.02) > 1. {
                                let weight = |t: f64, n: usize| 1. - (t.fract() - n as f64).abs();
                                expected += 0.7 * weight(u, a) * weight(v, b);
                            }
                        }
                    }
                    checked += 1;
                }
                assert!((view.flat().coverage(x, y, q) - expected).abs() < 1e-12);
            }
        }
        assert!(checked > 1000);
    }
    #[test]
    fn recapture_writes_all_filter_borders_and_all_tile_ranges() {
        let mut previous = None;
        for variant in 0..6 {
            // Reuse a slot across both grid sizes and a fully empty map.
            let (w, h) = if variant % 2 == 0 {
                (43, 37)
            } else {
                (337, 211)
            };
            let mut depths = vec![0.0; w * h];
            for x in 0..w {
                for y in 0..h {
                    let q = if (x * 7 + y + variant) % 13 == 0 {
                        f64::NAN
                    } else {
                        (1 + x + y * 3 + variant) as f64
                    };
                    depths[x * h + y] = match variant {
                        1 if x < 12 || y < 17 => 0.,
                        2 if (x, y) != (13, 16) => -1.,
                        4 => 0.,
                        _ => q,
                    };
                }
            }
            let map = LightMap::new(
                previous.as_mut(),
                &depths,
                h,
                [0, w - 1, 0, h - 1],
                [0.; 3],
                X,
                Y,
                Z,
                [20.; 2],
                [32.; 2],
                0.1,
                None,
            )
            .unwrap();
            if variant == 4 {
                assert!(map.is_empty());
                previous = Some(map);
                continue;
            }
            let stride = map.stride;
            let cols = map.depth.len() / stride;
            for x in 0..cols {
                for y in 0..stride {
                    let sx = map.offset[0] + x.clamp(1, cols - 2) - 1;
                    let sy = map.offset[1] + y.clamp(1, stride - 2) - 1;
                    assert_eq!(map.depth[x * stride + y], depths[sx * h + sy].max(0.));
                }
            }
            for (i, &limits) in map.ranges.iter().enumerate() {
                let tile = 1 << map.tile_shift;
                let x = (i % map.tiles_wide) * tile;
                let y = (i / map.tiles_wide) * tile;
                let mut min = f64::INFINITY;
                let mut max = 0.0_f64;
                for u in x..=(x + tile).min(cols - 1) {
                    for v in y..=(y + tile).min(stride - 1) {
                        let d = map.depth[u * stride + v];
                        min = min.min(d);
                        max = max.max(d);
                    }
                }
                assert_eq!(limits, [min, max]);
            }
            previous = Some(map);
        }
    }
}
