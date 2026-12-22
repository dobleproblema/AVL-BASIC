//! A GRAPH is one stroke even when it is sampled once per column.
use super::{antialias::blend, round_scaled_canvas_coord, Graphics};

// A pen of width W touches W+1 columns including its fractional edge.
// On a steep segment, W-1 more steps can still touch the same row,
// each shifting the brush by at most one column. Maximum PENWIDTH is 4.
const EDGE_COLUMNS: usize = 2 * 4;

#[derive(Default)]
pub(crate) struct GraphStroke {
    phase: u8,
    connected: bool,
    edges: Vec<[Edge; EDGE_COLUMNS]>,
}

#[derive(Clone, Copy, Default)]
struct Edge {
    x: i32,
    coverage: u32,
    background: u32,
}

impl GraphStroke {
    pub(crate) fn restart(&mut self) {
        self.phase = 0;
        self.connected = false;
    }

    pub(crate) fn segment(&mut self, g: &mut Graphics, segment: Option<(f64, f64, f64, f64)>) {
        let Some((x0, y0, x1, y1)) = segment else {
            self.connected = false;
            return;
        };
        let Some(scale) = g.scale.filter(|_| g.antialias) else {
            (self.phase, self.connected) =
                g.line_between_with_mask_phase(x0, y0, x1, y1, None, self.phase, self.connected);
            return;
        };

        // GRAPH requires SCALE. Keep the fractional ordinate until we know
        // how much of each pixel the pen covers, even for one-column spans.
        let a = g.scaled_point(scale, x0, y0);
        let b = g.scaled_point(scale, x1, y1);
        if ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
            self.connected = false;
            return;
        }
        self.stroke_segment(g, a, b);
        g.cursor_x = round_scaled_canvas_coord(b.0);
        g.cursor_y = g.canvas_y_to_logical(round_scaled_canvas_coord(b.1));
        g.cursor_user_x = x1;
        g.cursor_user_y = y1;
    }

    fn stroke_segment(&mut self, g: &mut Graphics, a: (f64, f64), b: (f64, f64)) {
        // A diagonal must keep the same stepping axis across samples. Tiny
        // projection errors near a half pixel would otherwise shift MASK.
        let tolerance = 4.0 * f64::EPSILON * g.width.max(g.height) as f64;
        let steep = (b.1 - a.1).abs() - (b.0 - a.0).abs() > tolerance;
        if steep {
            self.sweep::<true>(g, a, b);
        } else {
            self.sweep::<false>(g, a, b);
        }
    }

    fn sweep<const STEEP: bool>(&mut self, g: &mut Graphics, a: (f64, f64), b: (f64, f64)) {
        let axes = |(x, y)| if STEEP { (y, x) } else { (x, y) };
        let ((u0, v0), (u1, v1)) = (axes(a), axes(b));
        let start = i64::from(round_scaled_canvas_coord(u0));
        let end = i64::from(round_scaled_canvas_coord(u1));
        let skip = i64::from(self.connected);
        if start == end && self.connected {
            return;
        }
        let phase = i64::from(self.phase);
        self.phase = ((phase + (end - start).abs() + 1 - skip) & 7) as u8;
        self.connected = true;
        g.buffer_dirty = true;
        let Some((left, right, top, bottom)) = g.drawable_bounds() else {
            return;
        };
        if g.mask == 0 {
            return;
        }

        let ((lo, hi), (low, high)) = if STEEP {
            ((top, bottom), (left, right))
        } else {
            ((left, right), (top, bottom))
        };
        let width = i64::from(g.pen_width);
        let before = width / 2;
        let after = width - 1 - before;
        let first = if start <= end {
            start + skip
        } else {
            start - skip
        };
        let slope = if u1 == u0 { 0.0 } else { (v1 - v0) / (u1 - u0) };
        let from = first.min(end).max(i64::from(lo) - after);
        let to = first.max(end).min(i64::from(hi) + before);
        for u in from..=to {
            if g.mask & (1 << ((phase + (u - first).abs()) & 7)) == 0 {
                continue;
            }
            let v = v0 + (u as f64 - u0) * slope;
            if v < f64::from(low) - width as f64 || v > f64::from(high) + width as f64 {
                continue;
            }
            let centre = (v * 256.0).round() as i64;
            let min = centre - before * 256;
            let max = centre + (after + 1) * 256;
            for x in (u - before).max(i64::from(lo))..=(u + after).min(i64::from(hi)) {
                for y in (min >> 8).max(i64::from(low))..=((max - 1) >> 8).min(i64::from(high)) {
                    let coverage = (max.min((y + 1) * 256) - min.max(y * 256)) as u32;
                    let (px, py) = if STEEP { (y, x) } else { (x, y) };
                    self.cover(g, px as usize, py as usize, coverage);
                }
            }
        }
    }

    // Adjacent pen stamps overlap. Blend the strongest coverage against the
    // original pixel, never against a partially blended copy of the same line.
    // GRAPH advances in X, so columns outside the brush can be recycled.
    #[inline]
    fn cover(&mut self, g: &mut Graphics, x: usize, y: usize, coverage: u32) {
        let pixel = &mut g.buffer[y * g.width + x];
        let ink = g.current_color;
        if coverage == 256 {
            *pixel = ink;
        } else if *pixel != ink {
            if self.edges.is_empty() {
                self.edges.resize(g.height, Default::default());
            }
            let edge = &mut self.edges[y][x % EDGE_COLUMNS];
            if edge.coverage == 0 || edge.x != x as i32 {
                *edge = Edge {
                    x: x as i32,
                    coverage: 0,
                    background: *pixel,
                };
            }
            if coverage > edge.coverage {
                edge.coverage = coverage;
                *pixel = blend(ink, edge.background, coverage);
            }
        }
    }
}
