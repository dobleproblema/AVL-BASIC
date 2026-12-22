use super::*;
use std::sync::Arc;

fn projector(width: usize, height: usize, phase: usize) -> LightView {
    let image: Vec<_> = (0..width * height)
        .map(|p| {
            if ((p / height + phase) / 17 + (p % height) / 23) % 3 == 0 {
                0.0
            } else {
                1.15
            }
        })
        .collect();
    let x = [1., 0., 0.];
    let y = [0., 1., 0.];
    let z = [0., 0., 1.];
    let center = [width as f64 / 2., height as f64 / 2.];
    let focal = [180.; 2];
    let map = LightMap::new(
        None,
        &image,
        height,
        [0, width - 1, 0, height - 1],
        [0.; 3],
        x,
        y,
        z,
        center,
        focal,
        0.1,
        None,
    )
    .unwrap();
    LightView::new(Arc::new(map), [0.; 3], x, y, z, center, focal, 1., 0.04)
}

#[test]
fn bands_match_the_whole_frame_including_depth_bits_ids_and_fog() {
    let (w, h) = (357, 219);
    let mut image = Graphics::new_canvas(w, h);
    image.w_left = 7;
    image.w_top = 3;
    image.w_right = w as i32 - 5;
    image.w_bottom = h as i32 - 11;
    image.buffer.fill(0x040608);
    image.owner.fill(11);
    image.clear_buffer_dirty();
    let depth: Vec<f64> = (0..w * h)
        .map(|p| match p % 37 {
            0 => f64::from_bits(0x7ff8_0000_0000_0042),
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            3 => -0.,
            4 => 0.75,
            _ => 0.,
        })
        .collect();
    let texture = Texture {
        mipmaps: Default::default(),
        width: 5,
        height: 3,
        pixels: (0..15)
            .map(|i| {
                if i % 3 == 0 {
                    Texture::HOLE
                } else {
                    0x239af1 ^ (i * 1171)
                }
            })
            .collect(),
    };
    let light = [3, 43, 26, 51].map(|phase| Some(projector(w, h, phase)));
    for (views, effects) in [
        (&light[..], true),
        (&light[..3], true),
        (&light[..2], true),
        (&light[..2], false),
        (&[light[0].clone(), None], true),
        (&[None, light[1].clone()], false),
        (&[None, None], true),
        (&[None, None], false),
    ] {
        let mut mesh = ReceiverMesh::new(views, 2).unwrap();
        let colors: Vec<_> = (0..1 << views.len())
            .map(|mask| {
                let base = [
                    [232., 163., 110.],
                    [90., 41., 29.],
                    [217., 130., 95.],
                    [50., 34., 24.],
                ][mask & 3];
                base.map(|c| c - 4.0 * (mask >> 2) as f64)
            })
            .collect();
        for offset in [0., 0.00000001, 13.42] {
            let xyz = [
                [-20.25, 9.5 + offset, 0.28],
                [388.8, -11.2, 0.65],
                [319.125, 248.7 - offset, 0.92],
            ];
            mesh.push_flat(&image, xyz, &colors).unwrap();
            let vertices = [
                [-15.5, 194.5, 0.68],
                [159.8, -16.3, 0.83],
                [376.2, 212.25 - offset, 0.31],
            ];
            for textured in [false, true] {
                let points = std::array::from_fn(|i| {
                    let [x, y, q] = vertices[i];
                    let u = [-8., 0.5, 20.][i];
                    let v = [8., -6., 15.75][i];
                    [x, y, if textured { q + 0.07 } else { q }, u, v]
                });
                let rgb: [Vec<_>; 3] = std::array::from_fn(|i| {
                    colors
                        .iter()
                        .map(|base| base.map(|c| c - 3.2 * i as f64))
                        .collect()
                });
                let palettes = rgb.each_ref().map(Vec::as_slice);
                mesh.push_smooth(&image, points, palettes, textured)
                    .unwrap();
            }
        }
        let mut reference = image.clone();
        if effects {
            reference.set_mesh_id(Some(83));
            reference.set_mesh_fog(Some((0x8c5090, 1.2, 3.8)));
        }
        let filtered = TextureFilters {
            bilinear: true,
            mipmap: true,
        }
        .perspective(&texture, Some(Texture::HOLE));
        compare_bands(&mesh, &texture, reference.clone(), depth.clone());
        compare_bands(&mesh, &filtered, reference, depth.clone());
    }
}

fn compare_bands(
    mesh: &ReceiverMesh<'_>,
    sampler: &(impl Sampler + Sync),
    mut reference: Graphics,
    mut a: Vec<f64>,
) {
    let mut candidate = reference.clone();
    let mut b = a.clone();
    let tex = Some((sampler, true));
    mesh.paint(&mut (&mut reference, a.as_mut_slice()), tex);
    // The clipped rectangle excludes both left and right columns. Check
    // the complete buffers so a shifted band origin cannot go unnoticed.
    let mut bounds = bands::Extent::default();
    for (triangle, _) in &mesh.triangles {
        triangle.extend(&mut bounds);
    }
    let jobs_per_worker = if mesh.views.len() > 2 { 5 } else { 2 };
    bounds.draw_bands(&mut candidate, &mut b, 5, jobs_per_worker, |band| {
        mesh.paint(band, tex)
    });
    assert!(reference.buffer_dirty);
    assert!(a.iter().zip(&b).all(|(p, q)| p.to_bits() == q.to_bits()));
    assert_eq!(reference.buffer_dirty, candidate.buffer_dirty);
    assert_eq!(reference.buffer, candidate.buffer);
    assert_eq!(reference.owner, candidate.owner);
    assert_eq!(reference.mesh_effects.ids, candidate.mesh_effects.ids);
}

#[test]
fn large_tquad_preserves_clipped_depth_texels_ids_holes_and_cursor() {
    check_large_tquad(379, 231);
}

#[test]
fn aligned_depth_bands_preserve_the_clipped_margin_and_all_fragments() {
    check_large_tquad(379, 240);
}

fn check_large_tquad(w: usize, h: usize) {
    let mut image = Graphics::new_canvas(w, h);
    image.w_left = 7;
    image.w_top = 13;
    image.w_right = w as i32 - 17;
    image.w_bottom = h as i32 - 3;
    image.set_mesh_id(Some(27));
    image.set_mesh_fog(Some((0x6080a0, 1.3, 4.2)));
    image.buffer.fill(0x040608);
    image.buffer_dirty = false;
    let key = resolve_color_number(7);
    let tex = Texture {
        mipmaps: Default::default(),
        width: 3,
        height: 2,
        pixels: vec![0x78152a, key, 0xffc003, 0x3784a1, 0x7061dd, key],
    };
    let initial: Vec<f64> = (0..w * h)
        .map(|p| if p % 19 == 0 { 0.72 } else { 0. })
        .collect();
    for transparent in [None, Some(7)] {
        for intensity in [255., 100.] {
            let vertices = [
                [-15.25, 8.5, 0.28, -2., 0., 255., 255., 255.],
                [401.25, -2.5, 0.95, 15., -4., 255., intensity, 255.],
                [362.25, 245.5, 0.8, 9.5, 17.1, 255., 255., 255.],
                [-3., 221.75, 0.52, 0., 6., intensity, 255., 255.],
            ];
            let mut reference = image.clone();
            let mut actual = image.clone();
            let mut a = initial.clone();
            let mut b = initial.clone();
            let poly = reference
                .prepare_perspective_textured_polygon(vertices, [[0, 1, 2], [0, 2, 3]])
                .unwrap();
            for tri in poly.triangles.into_iter().flatten() {
                Graphics::draw_prepared_texture_triangle(
                    &mut (&mut reference, a.as_mut_slice()),
                    &tex,
                    tri,
                    transparent.map(resolve_color_number),
                );
            }
            reference.move_depth_primitive_cursor(poly.endpoint);
            actual
                .perspective_textured_quad_with_transparency(
                    &tex,
                    vertices,
                    &mut b,
                    w,
                    h,
                    transparent,
                )
                .unwrap();
            assert!(reference.buffer_dirty && actual.buffer_dirty);
            assert!(a.iter().zip(&b).all(|(p, q)| p.to_bits() == q.to_bits()));
            assert_eq!(reference.buffer, actual.buffer);
            assert_eq!(reference.mesh_effects.ids, actual.mesh_effects.ids);
            assert_eq!(reference.cursor_x, actual.cursor_x);
            assert_eq!(reference.cursor_y, actual.cursor_y);
            assert_eq!(reference.cursor_user_x, actual.cursor_user_x);
            assert_eq!(reference.cursor_user_y, actual.cursor_user_y);
        }
    }
}
