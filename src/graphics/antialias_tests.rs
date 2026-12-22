use super::*;

#[test]
fn integer_coverage_matches_rgb_rounding_including_green_and_extremes() {
    for weight in 0..=256 {
        for (src, dst) in [(0xffffff, 0), (0x123456, 0xa2ccf9), (0xff00ff, 0x00ff00)] {
            assert_eq!(
                antialias::blend(src, dst, weight),
                alpha::blend_rgb(src, dst, weight as f64 / 256.)
            );
        }
    }
}

#[test]
fn antialias_blends_both_sides_has_solid_endpoints_and_preserves_the_cursor() {
    let mut g = Graphics::new_canvas(16, 16);
    g.antialias = true;
    g.owner.fill(91);
    g.line_between(1., 2., 9., 4., None);
    assert_eq!((g.xpos(), g.ypos()), (9., 4.));
    for (x, y, expected) in [
        (1, 2, 0xffffff),
        (2, 2, 0xbfbfbf),
        (2, 3, 0x404040),
        (3, 2, 0x808080),
        (3, 3, 0x808080),
        (9, 4, 0xffffff),
        (10, 4, 0),
    ] {
        assert_eq!(g.test(x as f64, y as f64), expected);
    }
    assert!(g.owner.iter().all(|&id| id == 91));
    g.antialias = false;
    g.buffer.fill(0);
    g.line_between(1., 2., 9., 4., None);
    assert!(g.buffer.iter().all(|&c| c == 0 || c == 0xffffff));
}

#[test]
fn visible_solid_lines_match_the_general_rasterizer_in_all_octants() {
    let mut fast = Graphics::new_canvas(35, 33);
    let mut reference = fast.clone();
    let start = (17, 16);
    for x in 0..35 {
        for y in 0..33 {
            for skip in [false, true] {
                fast.buffer.fill(0);
                reference.buffer.fill(0);
                let a = fast.line_canvas_phase(start.0, start.1, x, y, 0xabcdef, 7, skip);
                let b = reference.integer_line(start, (x, y), 0xabcdef, 7, skip);
                assert_eq!(a, b, "phase at ({x}, {y}), skip={skip}");
                assert_eq!(fast.buffer, reference.buffer, "({x}, {y}), skip={skip}");
            }
        }
    }
}

#[test]
fn mask_phase_and_square_brush_agree_with_integer_lines_in_all_octants() {
    for width in [1, 2, 4] {
        let mut g = Graphics::new_canvas(19, 17);
        g.set_pen_width(width).unwrap();
        g.set_origin(0, 0, Some((2, 16, 14, 2))).unwrap();
        for (dx, dy) in [(0, 0), (12, 0), (0, 13), (11, 11), (11, 4), (5, 11)] {
            for (sx, sy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let (x, y) = (9 + sx * dx, 8 + sy * dy);
                for mask in [0, 0x59, 0xff] {
                    g.mask = mask;
                    for skip in [false, true] {
                        let mut aliased = g.clone();
                        let mut smooth = g.clone();
                        smooth.antialias = true;
                        let a = aliased.line_canvas_phase(9, 8, x, y, 0xffffff, 5, skip);
                        let b = smooth.line_canvas_phase(9, 8, x, y, 0xffffff, 5, skip);
                        assert_eq!(a, b);
                        if dx == dy || dx == 0 || dy == 0 {
                            assert_eq!(aliased.buffer, smooth.buffer);
                        }
                        if mask == 255 && !skip {
                            let mut reversed = g.clone();
                            reversed.antialias = true;
                            reversed.line_canvas(x, y, 9, 8, 0xffffff);
                            assert_eq!(smooth.buffer, reversed.buffer);
                        }
                        for (i, &color) in smooth.buffer.iter().enumerate() {
                            if !smooth.in_drawable_bounds((i % 19) as i32, (i / 19) as i32)
                                || mask == 0
                            {
                                assert_eq!(color, 0);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn extreme_clipping_consumes_mask_steps_without_visiting_the_invisible_span() {
    let mut g = Graphics::new_canvas(16, 16);
    g.antialias = true;
    g.mask = 0x55;
    assert_eq!(
        g.line_canvas_phase(i32::MIN, 2, i32::MAX, 10, 0xffffff, 0, false),
        0
    );
    for x in 0..16 {
        assert_eq!(g.buffer[6 * 16 + x], if x % 2 == 0 { 0xffffff } else { 0 });
    }
}

#[test]
fn antialiased_gline_obeys_depth_per_fragment_blends_fog_and_writes_only_visible_ids() {
    let (w, h) = (12, 12);
    let mut g = Graphics::new_canvas(w, h);
    g.antialias = true;
    g.set_mesh_id(Some(42));
    g.set_mesh_fog(Some((0xff0000, 1., 2.)));
    g.mask = 0;
    g.pen_width = 4;
    g.buffer.fill(0x0000ff);
    let mut d = vec![0.; w * h];
    d[4 * h + 3] = 1.;
    let line = [[2.5, 4., 0.4, 0., 255., 0.], [8.5, 4., 0.4, 0., 255., 0.]];
    g.gouraud_line(line, &mut d, w, h).unwrap();
    assert_eq!((g.xpos(), g.ypos()), (8.5, 4.));
    let ids = g.mesh_effects.ids.as_ref().unwrap();
    for x in 0..w {
        for y in 0..h {
            let touched = (2..=8).contains(&x) && (3..=4).contains(&y) && (x, y) != (4, 3);
            let p = (h - 1 - y) * w + x;
            assert_eq!(g.buffer[p], if touched { 0x800080 } else { 0x0000ff });
            assert_eq!(ids[p], if touched { 42 } else { 0 });
            assert_eq!(
                d[x * h + y],
                if touched {
                    0.4
                } else if (x, y) == (4, 3) {
                    1.
                } else {
                    0.
                }
            );
        }
    }
    let before = g.buffer.clone();
    g.gouraud_line(line, &mut d, w, h).unwrap();
    assert_eq!(before, g.buffer);
}

#[test]
fn gline_clips_the_smooth_fringe_and_keeps_the_original_half_open_pixel_bounds() {
    for (y, row, classic, smooth) in [
        (-0.25, 0, 0, 0x404040),
        (0.0, 0, 0xffffff, 0x808080),
        (0.5, 0, 0xffffff, 0xffffff),
        (7.75, 7, 0xffffff, 0xbfbfbf),
        (8.0, 7, 0, 0x808080),
        (8.25, 7, 0, 0x404040),
        (8.5, 7, 0, 0),
    ] {
        for (aa, color) in [(false, classic), (true, smooth)] {
            let mut g = Graphics::new_canvas(8, 8);
            g.antialias = aa;
            let mut depth = [0.; 64];
            let line = [1.5, 6.5].map(|x| [x, y, 1., 255., 255., 255.]);
            g.gouraud_line(line, &mut depth, 8, 8).unwrap();
            assert_eq!(g.test(3., row as f64), color, "y={y} aa={aa}");
            assert_eq!(depth[3 * 8 + row], if color == 0 { 0. } else { 1. });
        }
    }
}

#[test]
fn bounded_gline_matches_staged_validation_in_color_depth_and_ids() {
    fn compare<const AA: bool>() {
        let (w, h) = (23, 19);
        let mut direct = Graphics::new_canvas(w, h);
        direct.set_mesh_id(Some(9));
        direct.set_mesh_fog(Some((0x113355, 1., 5.)));
        direct.set_origin(0, 0, Some((2, 20, 17, 3))).unwrap();
        let mut staged = direct.clone();
        let mut d = vec![0.; w * h];
        let mut s = d.clone();
        let mut state = 0xb021ef43u32;
        let mut random = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(state) / 4294967296.
        };
        for i in 0..300 {
            let mut line = [0; 2].map(|_| {
                [
                    48. * random() - 12.,
                    40. * random() - 10.,
                    0.05 + random(),
                    300. * random(),
                    300. * random(),
                    300. * random(),
                ]
            });
            if i % 23 == 0 {
                line[1] = line[0];
            }
            if i % 11 == 0 {
                d.fill(0.);
                s.fill(0.);
            }
            direct
                .raster_gouraud_line::<AA, true>(line, &mut d, h)
                .unwrap();
            staged
                .raster_gouraud_line::<AA, false>(line, &mut s, h)
                .unwrap();
            assert_eq!(direct.buffer, staged.buffer);
            assert_eq!(d, s);
            assert_eq!(direct.mesh_effects.ids, staged.mesh_effects.ids);
        }
    }
    compare::<false>();
    compare::<true>();
}

#[test]
fn antialiased_circles_blend_once_and_keep_the_cursor_and_sprite_owners() {
    let mut g = Graphics::new_canvas(41, 41);
    g.antialias = true;
    g.move_to(4., 7.);
    g.owner.fill(93);
    g.buffer.fill(0x113355);
    g.clear_buffer_dirty();
    let ink = g.current_color;
    g.circle(20., 20., 10.25, Some(0xcc8844), false).unwrap();
    let color = |coverage| antialias::blend(0xcc8844, 0x113355, coverage) as i32;
    for (x, y) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
        assert_eq!(g.test(20. + 10. * x, 20. + 10. * y), color(192));
        assert_eq!(g.test(20. + 11. * x, 20. + 11. * y), color(64));
    }
    assert_eq!(g.test(20., 20.), color(0));
    assert_eq!((g.xpos(), g.ypos(), g.current_color), (4., 7., ink));
    assert!(g.owner.iter().all(|&id| id == 93));
    assert!(g.buffer_dirty());
}

#[test]
fn antialiased_circle_and_ellipse_preserve_pen_alignment_and_symmetry() {
    for width in [1, 2, 4] {
        for aspect in [1., 0.5, 1.75] {
            let mut g = Graphics::new_canvas(81, 81);
            g.antialias = true;
            g.set_pen_width(width).unwrap();
            g.circle_arc(40., 40., 16., None, false, None, None, aspect)
                .unwrap();
            let mirror = 80 - usize::from(width > 1);
            let mut partial = false;
            for y in 0..=mirror {
                for x in 0..=mirror {
                    let p = |x: usize, y: usize| g.buffer[y * g.width + x];
                    let color = p(x, y);
                    partial |= color != 0 && color != 0xffffff;
                    assert_eq!(color, p(mirror - x, y), "{width}, {aspect}, {x}, {y}");
                    assert_eq!(color, p(x, mirror - y), "{width}, {aspect}, {x}, {y}");
                }
            }
            assert!(partial);
            let row = &g.buffer[40 * g.width..41 * g.width];
            assert_eq!(
                row[40..].iter().filter(|&&c| c > 0x808080).count(),
                width as usize
            );
        }
    }
}

#[test]
fn antialiased_arc_clipping_preserves_the_visible_stroke_and_mask_phase() {
    for width in [1, 2, 4] {
        for mask in [0, 85, 187, 255] {
            for aspect in [1., 0.375, 1.6] {
                for (start, end) in [(None, None), (Some(5.4), Some(3.9))] {
                    let mut g = Graphics::new_canvas(111, 95);
                    g.antialias = true;
                    g.set_pen_width(width).unwrap();
                    g.set_mask(Some(mask)).unwrap();
                    let mut cropped = g.clone();
                    cropped.set_origin(0, 0, Some((29, 86, 75, 18))).unwrap();
                    for image in [&mut g, &mut cropped] {
                        image
                            .circle_arc(58.25, 44.75, 33.5, None, false, start, end, aspect)
                            .unwrap();
                    }
                    assert_eq!(g.buffer.iter().all(|&v| v == 0), mask == 0);
                    for y in 0..95 {
                        for x in 0..111 {
                            let expected = if (29..=86).contains(&x) && (18..=75).contains(&y) {
                                g.test(x as f64, y as f64)
                            } else {
                                0
                            };
                            assert_eq!(cropped.test(x as f64,y as f64),expected,
                                "({x},{y}), width={width}, mask={mask}, aspect={aspect}, start={start:?}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn antialiased_arc_bounds_work_for_subpixel_and_enormous_radii() {
    let mut g = Graphics::new_canvas(65, 65);
    g.antialias = true;
    g.circle(12.25, 30., 0.25, None, false).unwrap();
    assert_eq!(g.test(12., 30.), 0xffffff);
    for mask in [255, 85] {
        for aspect in [1., 2.] {
            g.set_mask(Some(mask)).unwrap();
            g.buffer.fill(0);
            g.circle_arc(
                32. - aspect * 1e9,
                32.,
                1e9,
                None,
                false,
                None,
                None,
                aspect,
            )
            .unwrap();
            assert_eq!(g.test(32., 32.), 0xffffff);
            assert_eq!(g.test(31., 32.), 0);
            assert_eq!(g.test(33., 32.), 0);
        }
    }
}

#[test]
fn masked_arc_samples_begin_at_the_first_bit_and_follow_the_curve() {
    let mut g = Graphics::new_canvas(101, 101);
    g.antialias = true;
    g.set_mask(Some(0b0000_0101)).unwrap();
    // The arc starts at three o'clock and proceeds downwards. In this
    // octant every step is exactly one canvas row.
    g.circle_arc(50., 50., 36., None, false, Some(0.), Some(0.5), 1.)
        .unwrap();
    for step in 0..16 {
        let row = &g.buffer[(50 + step) * 101..(51 + step) * 101];
        assert_eq!(
            row.iter().any(|&p| p != 0),
            matches!(step % 8, 0 | 2),
            "{step}"
        );
    }
}

#[test]
fn antialias_off_keeps_the_classic_integer_stamps_for_every_pattern() {
    for width in [1, 2, 4] {
        for mask in 0..=255 {
            let mut g = Graphics::new_canvas(39, 39);
            g.set_pen_width(width).unwrap();
            g.set_mask(Some(mask)).unwrap();
            let mut reference = g.clone();
            g.circle_arc(26., 19., 14., None, false, Some(0.25), Some(5.), 1.25)
                .unwrap();
            // The original implementation joins each pair of distinct
            // rounded samples with an independent Bresenham stroke.
            let steps = (17.5 * std::f64::consts::TAU).ceil() as usize;
            let mut prev = None;
            for i in 0..=steps {
                let t = 0.25 + 4.75 * (i as f64 / steps as f64);
                let x = (26. + 17.5 * t.cos()).round() as i32;
                let y = (19. + 14. * t.sin()).round() as i32;
                match prev {
                    Some((u, v)) if (u, v) != (x, y) => reference.line_canvas(u, v, x, y, 0xffffff),
                    None => reference.draw_brush(x, y, 0xffffff),
                    _ => {}
                }
                prev = Some((x, y));
            }
            assert_eq!(g.buffer, reference.buffer, "{width}, {mask}");
        }
    }
}

#[test]
fn full_discs_keep_the_original_scanlines_when_only_one_side_is_visible() {
    for cy in [-13, 4, 17, 29, 48] {
        for (cx, rx, ry) in [
            (19, 3.8, 4.0),
            (24, 9.0, 12.25),
            (-3, 19.5, 35.0),
            (31, 22., 30.5),
        ] {
            let mut g = Graphics::new_canvas(45, 35);
            g.set_origin(0, 0, Some((4, 39, 29, 6))).unwrap();
            let mut reference = g.clone();
            g.circle_arc(
                cx as f64,
                (34 - cy) as f64,
                ry,
                None,
                true,
                None,
                None,
                rx / ry,
            )
            .unwrap();
            // The original opaque fill truncates both endpoints toward zero.
            let (left, right, top, bottom) = reference.drawable_bounds().unwrap();
            let a = top.max((cy as f64 - ry).trunc() as i32);
            let b = bottom.min((cy as f64 + ry).trunc() as i32);
            for y in a..=b {
                let v = f64::from(y - cy) * ry.recip();
                let dx = (1.0 - v * v).max(0.).sqrt() * (ry * (rx / ry));
                let start = left.max((cx as f64 - dx).trunc() as i32);
                let end = right.min((cx as f64 + dx).trunc() as i32);
                for x in start..=end {
                    reference.buffer[y as usize * reference.width + x as usize] = 0xffffff;
                }
            }
            assert_eq!(g.buffer, reference.buffer, "({cx},{cy}), {rx} x {ry}");
        }
    }
}

#[test]
fn square_pen_stamps_keep_the_same_pixels_at_canvas_and_viewport_edges() {
    for width in [2, 4] {
        let mut g = Graphics::new_canvas(17, 15);
        g.set_pen_width(width).unwrap();
        for bounds in [None, Some((2, 12, 10, 3))] {
            g.set_origin(0, 0, bounds).unwrap();
            let mut reference = g.clone();
            for y in -3..=17 {
                for x in -3..=19 {
                    g.buffer.fill(0);
                    reference.buffer.fill(0);
                    let d = width / 2;
                    reference.fill_canvas_rect(x - d, y - d, x + d - 1, y + d - 1, 0xdead45);
                    g.draw_brush(x, y, 0xdead45);
                    assert_eq!(g.buffer, reference.buffer, "({x},{y}), {width}, {bounds:?}");
                }
            }
        }
    }
}

#[test]
fn masked_visible_lines_keep_bresenham_pixels_and_phase_in_both_directions() {
    let mut g = Graphics::new_canvas(17, 19);
    let mut reference = g.clone();
    for mask in [0, 1, 63, 85, 147, 254] {
        g.set_mask(Some(mask)).unwrap();
        reference.set_mask(Some(mask)).unwrap();
        for y in 0..19 {
            for x in 0..17 {
                let phase = ((x + 3 * y) % 8) as u8;
                let origin = (8, 9);
                for (a, b) in [((x, y), origin), (origin, (x, y))] {
                    for skip in [false, true] {
                        g.buffer.fill(0);
                        reference.buffer.fill(0);
                        let next = g.line_canvas_phase(a.0, a.1, b.0, b.1, 0x93e2fc, phase, skip);
                        let expected = reference.integer_line(a, b, 0x93e2fc, phase, skip);
                        assert_eq!(next, expected);
                        assert_eq!(g.buffer, reference.buffer, "{a:?}, {b:?}, {mask}, {skip}");
                    }
                }
            }
        }
    }
}

#[test]
fn filled_sector_rows_match_individual_angle_tests_at_both_ends() {
    use std::f64::consts::{PI, TAU};
    for dx in [-145., -47., -1., 0., 14.] {
        for dy in [-1., -0.01, -0., 0., 0.07, 1.] {
            for length in [1, 3, 4, 8, 97] {
                for (start, end) in [
                    (0., 0.),
                    (0., PI),
                    (PI, PI),
                    (PI, TAU),
                    (1., 1.001),
                    (3.8, 4.1),
                    (5., 7.),
                    (PI * 0.25, PI * 1.25),
                    (PI * 1.75, PI * 2.25),
                    (0., TAU - 0.0001),
                ] {
                    let mut pixels = vec![0x173150; length];
                    Graphics::fill_sector_row(&mut pixels, dx, 0.01, dy, start, end, 0xffccb1);
                    for (i, pixel) in pixels.iter().enumerate() {
                        let mut angle = dy.atan2((dx + i as f64) * 0.01);
                        if angle < start {
                            angle += TAU;
                        }
                        let expected = if angle >= start && angle <= end {
                            0xffccb1
                        } else {
                            0x173150
                        };
                        assert_eq!(*pixel, expected, "x={i}, dx={dx}, dy={dy}, {start}..{end}");
                    }
                }
            }
        }
    }
}

#[test]
fn solid_columns_preserve_both_ends_and_every_remainder() {
    let mut g = Graphics::new_canvas(5, 480);
    let mut reference = g.clone();
    for length in 0..480 {
        for (start, end) in [(0, length), (length, 0)] {
            for skip in [true, false] {
                g.buffer.fill(0);
                reference.buffer.fill(0);
                let next = g.line_canvas_phase(2, start, 2, end, 0xe78342, 5, skip);
                let expected = reference.integer_line((2, start), (2, end), 0xe78342, 5, skip);
                assert_eq!(next, expected);
                assert_eq!(g.buffer, reference.buffer, "{start} to {end}, skip={skip}");
            }
        }
    }
}
