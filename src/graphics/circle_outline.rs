//! Unsmoothed, solid circles in canvas pixels.
use super::Graphics;

// Move along one octant, choosing the nearer of x and x - 1 at each row.
// Consecutive samples always touch, including at the diagonal where the
// octants meet. This closes the boundary for the four-way flood fill.
#[inline]
fn octant(radius: f64, first: i64, last: i64, mut plot: impl FnMut(i64, i64)) {
    let remaining = radius * radius - (first as f64).powi(2);
    if remaining < 0. {
        return;
    }
    // Start from the outer candidate. The same midpoint test selects the
    // first pixel whether we started on the axis or at a clipping edge.
    let mut x = if first == 0 { radius } else { remaining.sqrt() } as i64 + 1;
    // Signed error at the midpoint. All subsequent changes are integral,
    // so rounding up preserves the strict > 0 test for fractional radii.
    let mut error = ((x as f64 - 0.5).powi(2) - remaining).ceil() as i64;
    for y in first..=last {
        if error > 0 {
            x -= 1;
            error -= 2 * x;
        }
        if y > x {
            break;
        }
        plot(x, y);
        error += 2 * y + 1;
    }
}

impl Graphics {
    pub(super) fn solid_circle(&mut self, cx: i32, cy: i32, radius: f64, ink: u32) {
        let Some((left, right, top, bottom)) = self.drawable_bounds() else {
            return;
        };
        // A square pen extends one pixel farther left and up for even widths.
        let before = i64::from(self.pen_width / 2);
        let after = i64::from((self.pen_width - 1) / 2);
        let (u, v) = (i64::from(cx), i64::from(cy));
        let reach = radius.round() as i64;
        if reach <= (u - i64::from(left)).min(v - i64::from(top)) - before
            && reach <= (i64::from(right) - u).min(i64::from(bottom) - v) - after
        {
            let base = (cy as usize - before as usize) * self.width + cx as usize - before as usize;
            match self.pen_width {
                1 => self.visible_circle::<1>(base, radius, reach, ink),
                2 => self.visible_circle::<2>(base, radius, reach, ink),
                _ => self.visible_circle::<4>(base, radius, reach, ink),
            }
            return;
        }

        // Include brush centres just outside the viewport. Start each pair
        // of opposite sides at its first visible offset, even for huge radii.
        let x_min = i64::from(left) - after;
        let x_max = i64::from(right) + before;
        let y_min = i64::from(top) - after;
        let y_max = i64::from(bottom) + before;
        let offsets =
            |c: i64, lo: i64, hi: i64| ((lo - c).max(c - hi).max(0), (hi - c).max(c - lo));
        let (x0, x1) = offsets(u, x_min, x_max);
        let (y0, y1) = offsets(v, y_min, y_max);
        if reach < x0.max(y0) || reach > x1 + y1 {
            return;
        }
        let mut stamp = |dx, dy| {
            for y in [v - dy, v + dy] {
                for x in [u - dx, u + dx] {
                    if (x_min..=x_max).contains(&x) && (y_min..=y_max).contains(&y) {
                        self.draw_brush(x as i32, y as i32, ink);
                    }
                }
            }
        };
        octant(radius, y0, y1, &mut stamp);
        octant(radius, x0, x1, |y, x| stamp(x, y));
    }

    fn visible_circle<const W: usize>(&mut self, base: usize, radius: f64, reach: i64, ink: u32) {
        let stride = self.width;
        octant(radius, 0, reach, |x, y| {
            let (x, y) = (x as usize, y as usize);
            let mut pair = |mid: usize, offset: usize| {
                for row in 0..W {
                    let pos = mid + row * stride;
                    // Bound both tips together. Only the ends receive ink.
                    let span = &mut self.buffer[pos - offset..pos + offset + W];
                    let last = span.len() - W;
                    span[..W].fill(ink);
                    span[last..].fill(ink);
                }
            };
            pair(base - y * stride, x);
            pair(base + y * stride, x);
            pair(base - x * stride, y);
            pair(base + x * stride, y);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Graphics;

    #[test]
    fn solid_circles_separate_inside_and_outside_for_fill() {
        let mut g = Graphics::new_canvas(73, 73);
        for width in [1, 2, 4] {
            g.set_pen_width(width).unwrap();
            for quarter in 4 * width..=128 {
                let r = f64::from(quarter) * 0.25;
                g.buffer.fill(0);
                g.circle(36., 36., r, None, false).unwrap();
                let outline = g.buffer.clone();
                g.fill(36., 36., Some(0xcc8044));
                assert_eq!(g.buffer[0], 0, "FILL escaped at r={r}, width={width}");
                g.fill(0., 0., Some(0x224466));
                for (i, &pixel) in g.buffer.iter().enumerate() {
                    let x = (i % g.width) as i32 - 36;
                    let y = (i / g.width) as i32 - 36;
                    let expected = if outline[i] != 0 {
                        0xffffff
                    } else if f64::from(x * x + y * y) < r * r {
                        0xcc8044
                    } else {
                        0x224466
                    };
                    assert_eq!(pixel, expected, "r={r}, width={width}, offset=({x},{y})");
                }
            }
        }
    }

    #[test]
    fn clipped_and_visible_circles_match_the_nearest_pixel_in_each_octant() {
        let mut g = Graphics::new_canvas(93, 93);
        for width in [1, 2, 4] {
            g.set_pen_width(width).unwrap();
            for clip in [None, Some((15, 73, 62, 18)), Some((61, 69, 74, 63))] {
                g.set_origin(0, 0, clip).unwrap();
                for r in [
                    0.1_f64, 0.5, 1., 1.5, 2.25, 4.8, 12., 22.75, 29., 39.5, 47.8,
                ] {
                    g.buffer.fill(0);
                    g.circle(46., 46., r, Some(0x884433), false).unwrap();
                    let mut reference = g.clone();
                    reference.buffer.fill(0);
                    // Independent reference: round the major coordinate at
                    // each possible minor offset, then stamp the ordinary pen.
                    for y in -48_i32..=48 {
                        for x in -48_i32..=48 {
                            let minor = x.abs().min(y.abs());
                            let major = x.abs().max(y.abs());
                            let d = r * r - f64::from(minor * minor);
                            if d >= 0. && d.sqrt().round() == f64::from(major) {
                                reference.draw_brush(46 + x, 46 + y, 0x884433);
                            }
                        }
                    }
                    assert_eq!(g.buffer, reference.buffer, "r={r}, width={width}, {clip:?}");
                }
            }
        }
    }

    #[test]
    fn clipping_cannot_change_midpoint_ties() {
        // The square root at row 1 can round to 2.5 even when the
        // squared distance is just below 2.5 squared.
        let mut full = Graphics::new_canvas(17, 17);
        let mut clipped = full.clone();
        clipped.set_origin(0, 0, Some((0, 16, 16, 9))).unwrap();
        for g in [&mut full, &mut clipped] {
            g.circle(8., 8., 7.25_f64.sqrt(), None, false).unwrap();
        }
        assert_eq!(&full.buffer[..8 * 17], &clipped.buffer[..8 * 17]);
    }

    #[test]
    fn huge_solid_circles_only_visit_the_visible_part() {
        let mut g = Graphics::new_canvas(65, 65);
        for r in [1e9, 2147483648.] {
            g.buffer.fill(0);
            g.circle(32. - r, 32., r, None, false).unwrap();
            for row in g.buffer.chunks_exact(65) {
                assert_eq!(row[32], 0xffffff);
                assert_eq!(row.iter().filter(|&&c| c != 0).count(), 1);
            }
        }
        g.buffer.fill(0);
        g.circle(32., 32., f64::MAX, None, false).unwrap();
        assert!(g.buffer.iter().all(|&color| color == 0));
    }
}
