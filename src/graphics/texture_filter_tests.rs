use super::*;
use std::sync::Arc;

const LINEAR: TextureFilters = TextureFilters {
    bilinear: true,
    mipmap: false,
};
const MIP: TextureFilters = TextureFilters {
    bilinear: false,
    mipmap: true,
};
const BOTH: TextureFilters = TextureFilters {
    bilinear: true,
    mipmap: true,
};

fn grid(width: usize, height: usize, pixels: Vec<u32>) -> Texture {
    assert_eq!(pixels.len(), width * height);
    Texture {
        width,
        height,
        pixels,
        mipmaps: Default::default(),
    }
}

#[test]
fn bilinear_centers_half_weights_bottom_origin_and_wrapping() {
    // Top row blue, white. Bottom row red, green.
    let texture = Texture::from_gscr("2x2:0000ffffffffff000000ff00").unwrap();
    let f = LINEAR.perspective(&texture, None);
    for (u, v, expected) in [
        (0.5, 0.5, 0xff0000),
        (1.5, 1.5, 0xffffff),
        (1.0, 0.5, 0x808000),
        (0.5, 1.0, 0x800080),
        (0., 0., 0x808080),
        (0.75, 0.5, 0xbf4000),
        (-0.5, -0.5, 0xffffff),
    ] {
        for offset in [0., 6., -12., 1e9, -1e9] {
            assert_eq!(f.texel(u + offset, v - offset), expected);
        }
    }
    for value in [f64::MAX, -f64::MAX, 2f64.powi(54)] {
        assert_eq!(f.texel(value, value), 0x808080);
    }
    let tex = grid(3, 1, vec![0x111111, 0x222222, 0x333333]);
    let f = LINEAR.perspective(&tex, None);
    assert_eq!(f.texel(-3.25, 0.), 0x2b2b2b);
    assert_eq!(f.texel(5.75, 0.), 0x2b2b2b);
    assert_eq!(f.texel(f64::MAX, 0.), f.texel(f64::MAX.rem_euclid(3.), 0.));
}

#[test]
fn texture_spans_keep_every_covered_pixel_for_both_windings() {
    let image = grid(1, 1, vec![0x3377ee]);
    for points in [
        [(0, 0), (80, 0), (80, 80)],
        [(0, 0), (80, 80), (0, 80)],
        [(-50, -13), (47, 42), (125, 102)],
        [(15, 78), (70, -9), (57, 34)],
        [(1, 0), (78, 79), (79, 79)],
        [(-1_048_576, 20), (1_048_576, 21), (55, 22)],
    ] {
        let mut v = points.map(|(x, y)| TexturedVertex { x, y, u: 0., v: 0. });
        for _ in 0..2 {
            let mut canvas = Graphics::new_canvas(80, 80);
            canvas.buffer.fill(0);
            canvas.textured_triangle_canvas::<false>(&image, v, 0);
            // Independent full-canvas coverage check, including exact diagonal ties.
            for (i, &color) in canvas.buffer.iter().enumerate() {
                let x = (i % 80) as f64 + 0.5;
                let y = (i / 80) as f64 + 0.5;
                let edges = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| edge_function(v[a], v[b], x, y));
                let inside = edges.iter().all(|&e| e >= 0.) || edges.iter().all(|&e| e <= 0.);
                assert_eq!(color != 0, inside, "{v:?} at {x},{y}");
            }
            v.swap(1, 2);
        }
    }
}

#[test]
fn bilinear_neighbors_preserve_floor_at_centers_and_large_repeated_uvs() {
    let limit = 2f64.powi(44);
    for n in [1, 7, 128, 480] {
        for u in [-limit, -0.5, 0.49, 0.5, 0.51, 7.25, limit - 0.25, limit] {
            let c = if u.abs() < limit {
                u
            } else {
                u.rem_euclid(n as f64)
            };
            let fixed = (c * 128. - 63.5).floor() as i64;
            let first = fixed.div_euclid(128).rem_euclid(n as i64) as usize;
            let expected = (first, (first + 1) % n, fixed.rem_euclid(128) as u32);
            assert_eq!(bilinear::neighbors(u, n), expected, "{u} for size {n}");
        }
    }
}

#[test]
fn mipmap_includes_odd_edges_single_rows_and_columns_and_reuses_just_one_chain() {
    let image = grid(5, 1, vec![0, 0, 0xff0000, 0, 0x00ff00]);
    assert_eq!(image.mipmap_bytes(), 12);
    let first = image.pyramid(None);
    assert_eq!(first.levels.len(), 2);
    assert_eq!(&*first.levels[0].pixels, &[0x330000, 0x336600]);
    assert_eq!(&*first.levels[1].pixels, &[0x333300]);
    assert!(Arc::ptr_eq(&first, &image.pyramid(None)));
    let second = image.pyramid(Some(0));
    assert_ne!(second.levels[1].pixels[0] >> 24, 0);
    assert!(Arc::ptr_eq(&second, &image.pyramid(Some(0))));
    assert_eq!(Arc::strong_count(&first), 1);
    let column = grid(1, 5, image.pixels.clone());
    assert_eq!(
        column.pyramid(None).levels[1].pixels,
        first.levels[1].pixels
    );
    let mut corner = grid(3, 3, vec![0; 9]);
    corner.pixels[8] = 0xffffff;
    assert_eq!(corner.pyramid(None).levels[0].pixels[0], 0x1c1c1c);
    let single = grid(1, 1, vec![0xff00ff]);
    assert_eq!(single.mipmap_bytes(), 0);
    assert!(single.pyramid(None).levels.is_empty());
    assert_eq!(
        BOTH.perspective(&single, None)
            .perspective_texel(-1., 1., 1., &[100.; 6], &[0.; 6]),
        0xff00ff
    );
}

#[test]
fn perspective_and_affine_choose_one_level_and_bilinear_interpolates_within_it() {
    let image = grid(4, 1, vec![0, 0xff0000, 0x0000ff, 0xffffff]);
    // The first reduced row is (128,0,0) (128,128,255).
    let dx = [0., 2., 0., 0., 0., 0.];
    let dy = [0.; 6];
    for (switches, expected) in [(MIP, 0x8080ff), (BOTH, 0x804080)] {
        let f = switches.perspective(&image, None);
        assert_eq!(f.perspective_texel(2., 0., 1., &dx, &dy), expected);
        let vertices =
            [(0, 0, 0.), (2, 0, 4.), (2, 2, 4.)].map(|(x, y, u)| TexturedVertex { x, y, u, v: 0. });
        let a = switches.affine(&image, None, vertices).unwrap();
        assert_eq!(a.texel(2., 0.), expected);
        // Same texture point with a larger pixel footprint samples the coarsest level.
        assert_eq!(f.perspective_texel(1., 0., 3., &dx, &dy), 0x804080);
        // A varying q can cancel the apparent u*q slope.
        assert_eq!(
            f.perspective_texel(0.5, 0., 1., &[4., 2., 0., 0., 0., 0.], &dy),
            0
        );
    }
    let f = MIP.perspective(&image, None);
    for (rho, expected) in [
        (1.4, 0xff0000),
        (1.42, 0x800000),
        (2.8, 0x800000),
        (2.84, 0x804080),
    ] {
        assert_eq!(
            f.perspective_texel(1.5, 0., 1., &dy, &[0., rho, 0., 0., 0., 0.]),
            expected
        );
    }
}

#[test]
fn color_keys_do_not_bleed_and_an_interpolated_color_equal_to_the_key_is_visible() {
    let image = grid(2, 1, vec![0xff00ff, 0x00ffff]);
    let flat = [0.; 6];
    let reduce = [0., 4., 0., 0., 0., 0.];
    for switches in [LINEAR, MIP, BOTH] {
        let f = switches.perspective(&image, Some(0xff00ff));
        for dx in [&flat, &reduce] {
            assert_eq!(f.perspective_texel(0.99, 0.5, 1., dx, &flat), Texture::HOLE);
            assert_eq!(f.perspective_texel(1.01, 0.5, 1., dx, &flat), 0x00ffff);
        }
        let g = switches.perspective(&image, Some(0x00ffff));
        assert_eq!(g.perspective_texel(0.99, 0.5, 1., &reduce, &flat), 0xff00ff);
        assert_eq!(f.perspective_texel(1.01, 0.5, 1., &reduce, &flat), 0x00ffff);
    }
    let image = grid(2, 1, vec![0xff0000, 0]);
    assert_eq!(
        LINEAR.perspective(&image, Some(0x800000)).texel(1., 0.5),
        0x800000
    );
    let mut g = Graphics::new_canvas(5, 5);
    g.filters = LINEAR;
    g.buffer.fill(0x123456);
    g.textured_rect_with_transparency(&image, 0., 0., 4., 4., Some((1., 0., 1., 1.)), Some(30))
        .unwrap();
    assert_eq!(g.test(1., 1.), 0x800000);
}

#[test]
fn filtered_texture_alpha_blends_only_once_on_the_diagonal_and_clips() {
    let mut g = Graphics::new_canvas(12, 12);
    g.filters = BOTH;
    g.buffer.fill(0x0000ff);
    g.owner.fill(71);
    g.set_origin(0, 0, Some((2, 8, 8, 2))).unwrap();
    let image = grid(2, 2, vec![0xff0000, 0, 0, 0xff0000]);
    g.textured_rect_with_alpha(
        &image,
        0.,
        0.,
        10.,
        10.,
        Some((0., 0., 20., 20.)),
        None,
        0.5,
    )
    .unwrap();
    for x in 0..12 {
        for y in 0..12 {
            let expected = if (2..=8).contains(&x) && (2..=8).contains(&y) {
                0x400080
            } else {
                0x0000ff
            };
            assert_eq!(g.buffer[(11 - y) * 12 + x], expected);
        }
    }
    assert!(g.owner.iter().all(|&id| id == 71));
    assert_eq!((g.xpos(), g.ypos()), (0., 10.));
}

#[test]
fn cutout_and_key_agree_before_modulation_and_preserve_depth_ids_and_background() {
    let (w, h) = (16, 12);
    let (image, is_rgba) = Texture::decode_image("2x1@RGBA:ff00ff7fff000080").unwrap();
    assert!(is_rgba);
    let rgba = image.mesh_cutout();
    let rgb = grid(2, 1, vec![0xff00ff, 0xff0000]);
    let uv = [[0., 0., 0.], [8., 0., 18.], [8., 8., 18.], [0., 8., 0.]];
    let quad = uv.map(|[x, y, u]| [x, y, 1., u, 0.5, 128., 255., 255.]);
    let mut mask = None;
    for switches in [TextureFilters::default(), LINEAR, MIP, BOTH] {
        let mut g = Graphics::new_canvas(w, h);
        g.filters = switches;
        g.buffer.fill(0x123456);
        g.set_mesh_id(Some(12));
        let mut mesh_g = g.clone();
        let mut d = vec![0.4; w * h];
        let mut mesh_d = d.clone();
        g.perspective_textured_quad_with_transparency(&rgb, quad, &mut d, w, h, Some(6))
            .unwrap();
        let prepared = mesh_g
            .prepare_perspective_texture_mesh(std::iter::once(Ok(quad)), [[0, 1, 2], [0, 2, 3]])
            .unwrap();
        mesh_g
            .draw_prepared_perspective_texture_mesh(&rgba, prepared, true, &mut mesh_d, w, h)
            .unwrap();
        assert_eq!(d, mesh_d);
        assert_eq!(g.buffer, mesh_g.buffer);
        assert_eq!(g.mesh_effects.ids, mesh_g.mesh_effects.ids);
        assert_eq!(mask.get_or_insert_with(|| d.clone()), &d);
        let ids = g.mesh_effects.ids.unwrap();
        for x in 0..w {
            for y in 0..h {
                let p = (h - 1 - y) * w + x;
                let visible = d[x * h + y] > 0.4;
                assert_eq!(g.buffer[p], if visible { 0x800000 } else { 0x123456 });
                assert_eq!(ids[p], if visible { 12 } else { 0 });
            }
        }
        assert!(d.contains(&1.0));
    }
}

#[test]
fn repeated_power_of_two_tiles_match_floor_and_remainder_at_the_fast_path_limits() {
    let image = grid(8, 4, (0..32).collect());
    let limit = 2f64.powi(63);
    let uv = [
        -0.01,
        0.0,
        7.999,
        8.0,
        8192.25,
        2f64.powi(52) - 0.5,
        2f64.powi(52) + 1.,
        limit - 1024.,
        limit,
        f64::MAX,
        f64::NAN,
        f64::INFINITY,
    ];
    for u in uv {
        for v in uv {
            let col = u.floor().rem_euclid(8.) as u32;
            let row = v.floor().rem_euclid(4.) as u32;
            assert_eq!(image.sample_wrapped(u, v), (3 - row) * 8 + col);
        }
    }
}

#[test]
fn filtered_rectangle_maps_match_quads_on_sparse_edges_and_odd_mip_sizes() {
    let image = grid(
        15,
        11,
        (0..165)
            .map(|p| {
                if p % 7 == 0 {
                    0
                } else {
                    (p * 75713) & 0xffffff
                }
            })
            .collect(),
    );
    // Each dimension spans at least 64 visible pixels. Include negative UVs,
    // a reversed axis, exact texel boundaries, and a 1/256 weight boundary.
    for (points, uv) in [
        ([0., 0., 111., 99.], [0., 0., 30., 22.]),
        ([107., 102., -4., 3.], [-150., 110., 150., -110.]),
        (
            [105., -4., 2., 87.],
            [1. / 256., -11.5, 15. + 1. / 256., 11.5],
        ),
        ([-9., 7., 104., 106.], [-8.25, 4.5, 690.25, 556.75]),
    ] {
        let [x0, y0, x1, y1] = points;
        let [u0, v0, u1, v1] = uv;
        let mut initial = Graphics::new_canvas(112, 104);
        initial.buffer.fill(0x1e628d);
        initial.set_origin(0, 0, Some((4, 107, 100, 8))).unwrap();
        for filters in [LINEAR, MIP, BOTH] {
            initial.filters = filters;
            for key in [None, Some(0)] {
                for opacity in [1.0, 0.6] {
                    let mut rect = initial.clone();
                    let mut quad = initial.clone();
                    rect.textured_rect_with_alpha(
                        &image,
                        x0,
                        y0,
                        x1,
                        y1,
                        Some((u0, v0, u1, v1)),
                        key,
                        opacity,
                    )
                    .unwrap();
                    quad.textured_quad_with_alpha(
                        &image, x0, y0, u0, v0, x1, y0, u1, v0, x1, y1, u1, v1, x0, y1, u0, v1,
                        key, opacity,
                    )
                    .unwrap();
                    assert_eq!((rect.xpos(), rect.ypos()), (quad.xpos(), quad.ypos()));
                    assert!(
                        rect.buffer == quad.buffer,
                        "{filters:?} {points:?} {uv:?} {key:?} {opacity}"
                    );
                }
            }
        }
    }
}

#[test]
fn filtered_rectangle_fast_path_handles_clipped_rows_and_opaque_or_keyed_samples() {
    let image = grid(4, 4, (0..16).map(|p| p * 0x101010).collect());
    let mut g = Graphics::new_canvas(111, 99);
    for filters in [LINEAR, MIP, BOTH] {
        g.filters = filters;
        for key in [None, Some(0)] {
            for opacity in [1., 0.6] {
                assert!(g.draw_filtered_rect::<false>(
                    &image,
                    [(0, 99), (111, 0)],
                    [0.125, 0.125, 222.125, 198.125],
                    key,
                    opacity
                ));
            }
        }
    }
}

#[test]
fn rgba_rect_matches_quad_including_wrapping_clipping_keys_and_mip_levels() {
    let image = grid(
        15,
        11,
        (0..165u32)
            .map(|p| {
                let rgb = if p % 5 == 0 {
                    0xff00ff
                } else {
                    (p * 75713) & 0xffffff
                };
                let a = [0, 1, 126, 128, 191, 254, 255][p as usize % 7];
                rgb | (a << 24)
            })
            .collect(),
    );
    let mut g = Graphics::new_canvas(112, 104);
    g.buffer.fill(0x1e628d);
    g.set_origin(0, 0, Some((4, 107, 100, 8))).unwrap();
    for filters in [TextureFilters::default(), LINEAR, MIP, BOTH] {
        g.filters = filters;
        for key in [None, Some(6)] {
            for alpha in [1.0, 0.6] {
                for (points, uv) in [
                    ([0., 0., 111., 99.], [0., 0., 111., 99.]),
                    ([107., 102., -4., 3.], [-150., 110., 150., -110.]),
                    (
                        [105., -4., 2., 87.],
                        [1. / 256., -11.5, 15. + 1. / 256., 11.5],
                    ),
                    ([-9., 7., 104., 106.], [-8.25, 4.5, 690.25, 556.75]),
                    ([0., 0., 110., 100.], [0.125, -0.75, 141.125, 70.25]),
                ] {
                    let [x0, y0, x1, y1] = points;
                    let [u0, v0, u1, v1] = uv;
                    let mut rect = g.clone();
                    let mut quad = g.clone();
                    rect.rgba_rect(&image, points, Some((u0, v0, u1, v1)), key, alpha)
                        .unwrap();
                    quad.rgba_polygon(
                        &image,
                        [
                            [x0, y0, u0, v0],
                            [x1, y0, u1, v0],
                            [x1, y1, u1, v1],
                            [x0, y1, u0, v1],
                        ],
                        key,
                        alpha,
                    )
                    .unwrap();
                    assert_eq!((rect.xpos(), rect.ypos()), (quad.xpos(), quad.ypos()));
                    assert!(
                        rect.buffer == quad.buffer,
                        "{filters:?} {points:?} {uv:?} {key:?} {alpha}"
                    );
                }
            }
        }
    }
}

#[test]
fn invisible_texels_leave_color_depth_owner_and_dirty_state_untouched() {
    let mut g = Graphics::new_canvas(124, 103);
    g.buffer.fill(0xab8725);
    g.owner.fill(71);
    g.set_mesh_id(Some(12));
    let image = grid(4, 4, vec![0x00ff00ff; 16]);
    for filters in [TextureFilters::default(), LINEAR, MIP, BOTH] {
        g.filters = filters;
        g.clear_buffer_dirty();
        assert!(g.draw_filtered_rect::<true>(
            &image,
            [(0, 96), (120, 0)],
            [0.125, 0.125, 240.125, 192.125],
            None,
            1.0
        ));
        assert!(!g.buffer_dirty());
        g.rgba_rect(&image, [0., 0., 12., 16.], None, None, 1.)
            .unwrap();
        assert!(!g.buffer_dirty());
        assert!(g.buffer.iter().all(|&p| p == 0xab8725));
        assert!(g.owner.iter().all(|&id| id == 71));
        let opaque = grid(1, 1, vec![0xffffffff]);
        g.rgba_rect(&opaque, [5., 5., 12., 16.], None, None, 1.)
            .unwrap();
        assert!(g.buffer_dirty());
        assert_eq!(g.test(7., 7.), 0xffffff);
        assert!(g.owner.iter().all(|&id| id == 71));
        assert_eq!(g.mesh_pick(7., 7.), 0);
        g.buffer.fill(0xab8725);
    }
}

#[test]
fn keyed_affine_bilinear_matches_general_sampling_at_wraps_and_color_boundaries() {
    let image = grid(3, 2, vec![0, 0x11ffff, 0xaaff22, 0xff0000, 0, 0xc07e11]);
    let [a, b, c, _] = rect_vertices([(0, 0), (80, 60)], [0., 0., 3., 2.]);
    let coords = [
        -1e20, -1.5, -0.5, -0.001, 0., 0.1, 0.5, 0.999, 1., 1.001, 2.25, 3., 1e20,
    ];
    for key in [0, 0xff0000, 0xabcdef] {
        let filter = BOTH.affine(&image, Some(key), [a, b, c]).unwrap();
        let plane = filter.keyed_bilinear().unwrap();
        for u in coords {
            for v in coords {
                assert_eq!(plane.texel(u, v), filter.texel(u, v), "{u} {v} {key}");
            }
        }
    }
    let [a, b, c, _] = rect_vertices([(0, 0), (80, 60)], [0., 0., 300., 200.]);
    let mip = BOTH.affine(&image, Some(0), [a, b, c]).unwrap();
    assert!(mip.keyed_bilinear().is_none());
}

#[test]
fn scanlines_match_integer_edge_tests_in_both_windings() {
    fn check(mut p: [TexturedVertex; 3], y: i32, left: i32, right: i32) {
        let edge = |a: TexturedVertex, b: TexturedVertex, xx: i32, yy: i32| {
            i64::from(xx - 2 * a.x) * i64::from(b.y - a.y)
                - i64::from(yy - 2 * a.y) * i64::from(b.x - a.x)
        };
        let area = edge(p[0], p[1], 2 * p[2].x, 2 * p[2].y);
        if area == 0 {
            return;
        }
        let rgb = texture_span::<false>(p, y, left, right, true);
        let half_open = texture_span::<true>(p, y, left, right, true);
        if area < 0 {
            p.swap(1, 2);
        }
        for x in left..=right {
            let mut opaque = true;
            let mut blended = true;
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                let w = edge(a, b, 2 * x + 1, 2 * y + 1);
                opaque &= w >= 0;
                blended &= w > 0 || (w == 0 && b.y > a.y);
            }
            assert_eq!(rgb.contains(&x), opaque, "RGB at ({x}, {y})");
            assert_eq!(half_open.contains(&x), blended, "blended at ({x}, {y})");
        }
    }
    let grid = |i: i32| TexturedVertex {
        x: i % 5 - 2,
        y: i / 5 - 2,
        u: 0.,
        v: 0.,
    };
    for a in 0..25 {
        for b in 0..25 {
            for c in 0..25 {
                let t = [grid(a), grid(b), grid(c)];
                let ys = t.map(|v| v.y);
                for y in *ys.iter().min().unwrap()..*ys.iter().max().unwrap() {
                    check(t, y, -2, 2);
                }
            }
        }
    }
    let bound = 1 << 20;
    for offset in -2..=2 {
        let t = [
            (-bound, -bound),
            (bound + offset.min(0), bound),
            (-bound, bound),
        ]
        .map(|(x, y)| TexturedVertex { x, y, u: 0., v: 0. });
        for y in [-bound, -1, 0, 1, bound - 1] {
            check(t, y, y - 3, y + 3);
        }
    }
}
