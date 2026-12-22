//! Optional area coverage for strokes. As with the integer rasterizer,
//! one step along the dominant axis consumes one MASK bit.
use super::Graphics;

// Two packed channels fit in a word with an 8-bit fractional part.
// Coverage is in 0..=256 so both endpoints are exact.
#[inline]
pub(super) fn blend(ink: u32, paper: u32, coverage: u32) -> u32 {
    let mix = |mask, rounding| {
        (((ink & mask) * coverage + (paper & mask) * (256 - coverage) + rounding) >> 8) & mask
    };
    mix(0xff00ff, 0x800080) | mix(0x00ff00, 0x008000)
}

impl Graphics {
    pub(super) fn antialiased_line(
        &mut self,
        a: (i32, i32),
        b: (i32, i32),
        ink: u32,
        phase: u8,
        skip_first: bool,
    ) -> u8 {
        let steep = a.1.abs_diff(b.1) > a.0.abs_diff(b.0);
        let axes = |(x, y): (i32, i32)| {
            if steep {
                (i64::from(y), i64::from(x))
            } else {
                (i64::from(x), i64::from(y))
            }
        };
        let (start, end) = (axes(a), axes(b));
        let reversed = start.0 > end.0;
        let ((x0, y0), (x1, y1)) = if reversed { (end, start) } else { (start, end) };
        let skip = i64::from(skip_first);
        let next = ((i64::from(phase) + x1 - x0 + 1 - skip) & 7) as u8;
        let Some((left, right, top, bottom)) = self.drawable_bounds() else {
            return next;
        };
        if self.mask == 0 {
            return next;
        }
        let (lo, low) = axes((left, top));
        let (hi, high) = axes((right, bottom));
        let first = x0 + if reversed { 0 } else { skip };
        let last = x1 - if reversed { skip } else { 0 };
        let enabled = |x: i64| {
            let step = if reversed { x1 - x } else { x - x0 };
            self.mask & (1 << ((i64::from(phase) + step - skip) & 7)) != 0
        };
        let width = i64::from(self.pen_width);
        let before = width / 2;
        let after = width - 1 - before;
        let direction = (y1 - y0).signum();
        let slope = (y1 - y0).abs() as f64 * 256.0 / (x1 - x0).max(1) as f64;
        let centre = |x: i64| y0 * 256 + direction * ((x - x0) as f64 * slope + 0.5) as i64;
        if width == 1 {
            // A hairline touches at most two neighbors along the minor axis.
            let (along, across) = if steep {
                (self.width, 1)
            } else {
                (1, self.width)
            };
            for x in lo.max(first)..=hi.min(last) {
                if !enabled(x) {
                    continue;
                }
                let pos = centre(x);
                let y = pos >> 8;
                let frac = (pos & 255) as u32;
                if y >= low && y <= high {
                    let p = &mut self.buffer[x as usize * along + y as usize * across];
                    *p = blend(ink, *p, 256 - frac);
                }
                if frac != 0 && y + 1 >= low && y < high {
                    let p = &mut self.buffer[x as usize * along + (y + 1) as usize * across];
                    *p = blend(ink, *p, frac);
                }
            }
            return next;
        }

        // Sweep each visible column once. For PENWIDTH 2/4 the square brush
        // covers several consecutive samples. Their union is a single span:
        // blending stamps separately would darken overlapping edges.
        for x in lo.max(first - before)..=hi.min(last + after) {
            let mut l = first.max(x - after);
            let mut r = last.min(x + before);
            while l <= r && !enabled(l) {
                l += 1;
            }
            if l > r {
                continue;
            }
            while r > l && !enabled(r) {
                r -= 1;
            }
            let a = centre(l);
            let b = if l == r { a } else { centre(r) };
            let bottom = a.min(b) - 256 * before;
            let top = a.max(b) + 256 * (after + 1);
            for y in low.max(bottom >> 8)..=high.min((top - 1) >> 8) {
                let coverage = (top.min((y + 1) * 256) - bottom.max(y * 256)) as u32;
                let (px, py) = if steep { (y, x) } else { (x, y) };
                let pixel = &mut self.buffer[py as usize * self.width + px as usize];
                *pixel = if coverage == 256 {
                    ink
                } else {
                    blend(ink, *pixel, coverage)
                };
            }
        }
        next
    }
}
