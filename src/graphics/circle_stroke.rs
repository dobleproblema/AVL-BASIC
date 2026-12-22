//! Subpixel outlines for CIRCLE and CIRCLER. Work in physical canvas pixels.
use super::{antialias::blend, Graphics};
use std::f64::consts::{PI, TAU};

type Point = (f64, f64);

// An arc's round caps only contribute outside its angular interval.
// Test the two half-planes instead of taking atan2 for every pixel.
struct ArcEnds {
    start: Point,
    end: Point,
    major: bool,
}

impl ArcEnds {
    fn new(radius: f64, start: f64, end: f64) -> Self {
        let at = |t: f64| (radius * t.cos(), radius * t.sin());
        Self {
            start: at(start),
            end: at(end),
            major: end - start > PI,
        }
    }

    #[inline]
    fn contains(&self, x: f64, y: f64) -> bool {
        let past_start = self.start.0 * y >= self.start.1 * x;
        let before_end = x * self.end.1 >= y * self.end.0;
        if self.major {
            past_start || before_end
        } else {
            past_start && before_end
        }
    }

    #[inline]
    fn cap_distance(&self, x: f64, y: f64) -> f64 {
        let d2 = |(u, v): Point| (x - u).powi(2) + (y - v).powi(2);
        d2(self.start).min(d2(self.end)).sqrt()
    }
}

impl Graphics {
    pub(super) fn antialiased_arc(
        &mut self,
        (x, y): Point,
        (rx, ry): Point,
        start: f64,
        end: f64,
        ink: u32,
    ) {
        let Some((left, right, top, bottom)) = self.drawable_bounds() else {
            return;
        };
        let (cx, cy) = match self.scale {
            Some(scale) => self.scaled_point(scale, x, y),
            None => (
                x + f64::from(self.origin_x),
                (self.height - 1) as f64 - f64::from(self.origin_y) - y,
            ),
        };
        // Match DRAW's half-pixel offset for even pen widths. Coverage
        // falls from one to zero across the outermost pixel of the pen.
        let bias = if self.pen_width == 1 { 0. } else { 0.5 };
        let (cx, cy) = (cx - bias, cy - bias);
        let edge = (f64::from(self.pen_width) + 1.) * 0.5;
        if rx <= 0.
            || ry <= 0.
            || self.mask == 0
            || ![cx, cy, rx, ry, start, end].iter().all(|v| v.is_finite())
        {
            return;
        }
        let left = left.max((cx - rx - edge).ceil() as i32);
        let right = right.min((cx + rx + edge).floor() as i32);
        let top = top.max((cy - ry - edge).ceil() as i32);
        let bottom = bottom.min((cy + ry + edge).floor() as i32);
        if left > right || top > bottom {
            return;
        }

        let mut stroke = Stroke {
            left,
            right,
            top,
            bottom,
            edge,
            segments: Vec::new(),
        };
        if rx == ry && self.mask == 255 && end > start {
            // Separate closures keep angle tests out of the full-circle loop.
            let radial = |dx: f64, dy: f64| ((dx * dx + dy * dy).sqrt() - rx).abs();
            if end - start == TAU {
                stroke.ring(self, (cx, cy), rx, ink, radial);
            } else {
                let caps = ArcEnds::new(rx, start, end);
                stroke.ring(self, (cx, cy), rx, ink, |dx, dy| {
                    if caps.contains(dx, dy) {
                        radial(dx, dy)
                    } else {
                        caps.cap_distance(dx, dy)
                    }
                });
            }
            return;
        }

        stroke.arc((cx, cy), (rx, ry), start, end, self.mask);
        stroke.paint(self, ink);
    }
}

#[inline]
fn coverage(amount: f64) -> u32 {
    (amount.clamp(0., 1.) * 256. + 0.5) as u32
}

struct Stroke {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
    edge: f64,
    segments: Vec<Segment>,
}

struct Segment {
    top: i32,
    bottom: i32,
    left: i32,
    right: i32,
    start: Point,
    delta: Point,
    inverse_length2: f64,
}

impl Stroke {
    fn ring(
        &self,
        g: &mut Graphics,
        (cx, cy): Point,
        radius: f64,
        ink: u32,
        distance: impl Fn(f64, f64) -> f64,
    ) {
        let edge = self.edge;
        // The common case needs only the two narrow spans where a row
        // crosses the ring, without angles, temporary storage or joins.
        let outer = (radius + edge).powi(2);
        let inner = (radius - edge).max(0.).powi(2);
        for y in self.top..=self.bottom {
            let dy = f64::from(y) - cy;
            let dy2 = dy * dy;
            let far = (outer - dy2).max(0.).sqrt();
            let near = (inner - dy2).max(0.).sqrt();
            let row = &mut g.buffer[y as usize * g.width..][..g.width];
            let lo = self.left.max((cx - far).ceil() as i32);
            let hi = self.right.min((cx + far).floor() as i32);
            let last = hi.min((cx - near).floor() as i32);
            let first = lo.max((cx + near).ceil() as i32).max(last + 1);
            for x in (lo..=last).chain(first..=hi) {
                let d = distance(f64::from(x) - cx, dy);
                if d >= edge {
                    continue;
                }
                let pixel = &mut row[x as usize];
                *pixel = blend(ink, *pixel, coverage(edge - d));
            }
        }
    }

    fn arc(&mut self, center: Point, radii: Point, start: f64, end: f64, mask: u8) {
        let (rx, ry) = radii;
        let point = |angle: f64| {
            let (s, c) = angle.sin_cos();
            (center.0 + rx * c, center.1 + ry * s)
        };
        let mut a = point(start);
        if start == end {
            if mask & 1 != 0 {
                self.push(a, a);
            }
            return;
        }

        // Split at unit slope. Within each section the dominant axis u
        // is monotone. The other coordinate is a single-valued function
        // of u and the distance swept in u gives the MASK phase.
        let turn = ry.atan2(rx);
        let turns = [turn, PI - turn, PI + turn, TAU - turn];
        let cuts = turns
            .into_iter()
            .chain(turns.map(|t| t + TAU))
            .filter(|&t| start < t && t < end)
            .chain([end]);
        let mut phase: f64 = 0.;
        let mut previous = None;
        for stop in cuts {
            let b = point(stop);
            let steep = (b.1 - a.1).abs() > (b.0 - a.0).abs();
            let axes = |(x, y): Point| if steep { (y, x) } else { (x, y) };
            let (cu, cv) = axes(center);
            let (ru, rv) = axes(radii);
            let ((u0, v0), (u1, v1)) = (axes(a), axes(b));
            let (lo, hi) = if steep {
                (self.top, self.bottom)
            } else {
                (self.left, self.right)
            };
            let low = f64::from(lo) - self.edge - 1.;
            let high = f64::from(hi) + self.edge + 1.;
            let rv = rv.copysign((v0 - cv) + (v1 - cv));
            let at = |u: f64| {
                let t = (u - cu).abs() / ru;
                axes((u, cv + rv * ((1. - t) * (1. + t)).max(0.).sqrt()))
            };
            let first = u0.min(u1).max(low);
            let last = u0.max(u1).min(high);
            if mask == 255 {
                if first > last {
                    a = b;
                    continue;
                }
                // Anchor the subdivision grid to the ellipse, so cropping
                // the viewport doesn't change any surviving edge weights.
                const STEP: f64 = 8.;
                let mut tile = first - (first - cu.rem_euclid(STEP)).rem_euclid(STEP);
                while tile <= last {
                    let from = tile.max(u0.min(u1));
                    let to = (tile + STEP).min(u0.max(u1));
                    self.flatten(&at, from, to, at(from), at(to));
                    tile += STEP;
                }
            } else {
                let forward = u1 >= u0;
                let origin = if forward { first } else { last };
                if origin != u0 {
                    previous = None;
                }
                let pos = ((origin - u0).abs() + phase).rem_euclid(8.);
                let mut delta = pos.ceil() - pos;
                let mut bit = pos.ceil() as u8;
                while delta <= last - first {
                    if mask & (1 << (bit & 7)) != 0 {
                        let p = at(if forward {
                            origin + delta
                        } else {
                            origin - delta
                        });
                        self.push(previous.unwrap_or(p), p);
                        previous = Some(p);
                    } else {
                        previous = None;
                    }
                    delta += 1.;
                    bit = bit.wrapping_add(1);
                }
                if u1 < low || u1 > high {
                    previous = None;
                }
                phase = (phase + (u1 - u0).abs()).rem_euclid(8.);
            }
            a = b;
        }
    }

    fn flatten(&mut self, at: &impl Fn(f64) -> Point, u0: f64, u1: f64, a: Point, b: Point) {
        // Each tile spans at most 8 pixels. Split at most ten times.
        const TOLERANCE: f64 = 1. / 128.;
        let mid = (u0 + u1) * 0.5;
        let p = at(mid);
        let error = (p.0 - (a.0 + b.0) * 0.5)
            .abs()
            .max((p.1 - (a.1 + b.1) * 0.5).abs());
        if u1 - u0 > TOLERANCE && error > TOLERANCE {
            self.flatten(at, u0, mid, a, p);
            self.flatten(at, mid, u1, p, b);
        } else {
            self.push(a, b);
        }
    }

    fn push(&mut self, a: Point, b: Point) {
        let top = self.top.max((a.1.min(b.1) - self.edge).ceil() as i32);
        let bottom = self.bottom.min((a.1.max(b.1) + self.edge).floor() as i32);
        let left = self.left.max((a.0.min(b.0) - self.edge).ceil() as i32);
        let right = self.right.min((a.0.max(b.0) + self.edge).floor() as i32);
        if left <= right && top <= bottom {
            let delta = (b.0 - a.0, b.1 - a.1);
            let len2 = delta.0 * delta.0 + delta.1 * delta.1;
            self.segments.push(Segment {
                top,
                bottom,
                left,
                right,
                start: a,
                delta,
                inverse_length2: if len2 > 0. { len2.recip() } else { 0. },
            });
        }
    }

    fn paint(mut self, g: &mut Graphics, ink: u32) {
        if self.segments.is_empty() {
            return;
        }
        // Adjacent segments, both tips of a thin ellipse and the seam of
        // a closed curve can hit the same pixel. Blend once, at the largest
        // coverage, reusing one row rather than allocating a second image.
        self.segments.sort_unstable_by_key(|s| s.top);
        let first = self.segments[0].top;
        let mut pending = self.segments.iter().peekable();
        let mut active: Vec<&Segment> = Vec::new();
        let mut weights = vec![0; g.width];
        let mut touched = Vec::new();
        for y in first..=self.bottom {
            active.retain(|s| s.bottom >= y);
            if active.is_empty() && pending.peek().is_none() {
                break;
            }
            while let Some(s) = pending.next_if(|s| s.top == y) {
                active.push(s);
            }
            for s in &active {
                let (dx, dy) = s.delta;
                let py = f64::from(y) - s.start.1;
                for x in s.left..=s.right {
                    let px = f64::from(x) - s.start.0;
                    let t = ((px * dx + py * dy) * s.inverse_length2).clamp(0., 1.);
                    let d2 = (px - t * dx).powi(2) + (py - t * dy).powi(2);
                    if d2 < self.edge * self.edge {
                        let amount = coverage(self.edge - d2.sqrt());
                        let weight = &mut weights[x as usize];
                        if *weight == 0 && amount > 0 {
                            touched.push(x as usize);
                        }
                        *weight = amount.max(*weight);
                    }
                }
            }
            for x in touched.drain(..) {
                let pixel = &mut g.buffer[y as usize * g.width + x];
                *pixel = blend(ink, *pixel, std::mem::take(&mut weights[x]));
            }
        }
    }
}
