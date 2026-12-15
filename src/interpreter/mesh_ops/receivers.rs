use super::*;
use crate::graphics::{LightView, ReceiverMesh};

pub(super) fn flat<'a>(
    graphics: &Graphics,
    views: &'a [Option<LightView>],
    scene: &model::ModelScene,
    faces: &MeshFaces<'_>,
    vertices: &[f64],
    stride: usize,
    colors: &[[f64; 3]],
) -> BasicResult<ReceiverMesh<'a>> {
    let points = prepare_model_vertices(vertices, stride, |vertex| {
        scene.prepare_point(model_position(vertex))
    })?;
    let views = &views[..views.iter().flatten().count()];
    let mut mesh = ReceiverMesh::new(views, faces.triangle_count())?;
    match views.len() {
        1 => prepare_flat::<2>(&mut mesh, graphics, scene, faces, &points, colors)?,
        2 => prepare_flat::<4>(&mut mesh, graphics, scene, faces, &points, colors)?,
        3 => prepare_flat::<8>(&mut mesh, graphics, scene, faces, &points, colors)?,
        _ => prepare_flat::<16>(&mut mesh, graphics, scene, faces, &points, colors)?,
    }
    Ok(mesh)
}

fn prepare_flat<const N: usize>(
    mesh: &mut ReceiverMesh<'_>,
    graphics: &Graphics,
    scene: &model::ModelScene,
    faces: &MeshFaces<'_>,
    points: &[model::ModelPoint],
    colors: &[[f64; 3]],
) -> BasicResult<()> {
    for (indices, &color) in faces.rows().zip(colors) {
        let face = indexed_face::<_, 4>(points, indices)?;
        let shades = scene.shadow_face::<N>(&face[..faces.corners], color)?;
        for triangle in clip_model_face(scene, face.map(|p| p.position), faces.corners) {
            mesh.push_flat(graphics, triangle, &shades)?;
        }
    }
    Ok(())
}

pub(super) fn smooth<'a>(
    graphics: &Graphics,
    views: &'a [Option<LightView>],
    scene: &model::ModelScene,
    faces: &MeshFaces<'_>,
    vertices: &[f64],
    stride: usize,
    texture: Option<&TextureCorners<'_>>,
) -> BasicResult<ReceiverMesh<'a>> {
    let views = &views[..views.iter().flatten().count()];
    let mut mesh = ReceiverMesh::new(views, faces.triangle_count())?;
    // Five position/texture components followed by one RGB per visibility state.
    match views.len() {
        1 => prepare_smooth::<2, 11>(&mut mesh, graphics, scene, faces, vertices, stride, texture)?,
        2 => prepare_smooth::<4, 17>(&mut mesh, graphics, scene, faces, vertices, stride, texture)?,
        3 => prepare_smooth::<8, 29>(&mut mesh, graphics, scene, faces, vertices, stride, texture)?,
        _ => {
            prepare_smooth::<16, 53>(&mut mesh, graphics, scene, faces, vertices, stride, texture)?
        }
    }
    Ok(mesh)
}

fn prepare_smooth<const N: usize, const ATTRS: usize>(
    mesh: &mut ReceiverMesh<'_>,
    graphics: &Graphics,
    scene: &model::ModelScene,
    faces: &MeshFaces<'_>,
    vertices: &[f64],
    stride: usize,
    texture: Option<&TextureCorners<'_>>,
) -> BasicResult<()> {
    let batch = if stride == 3 {
        usize::MAX
    } else if N >= 8 {
        256
    } else {
        512
    };
    let vertices = crate::graphics::prepare_lighting(vertices, stride, batch, |vertex| {
        let point = scene.prepare_point(model_position(vertex))?;
        let colors = if stride == 3 {
            [[255.0; 3]; N]
        } else {
            let base = if stride == 6 {
                [255.0; 3]
            } else {
                model_color(vertex)
            };
            scene.shadow_vertex(point, model_normal(vertex), base)?
        };
        Ok((point, colors))
    })?;
    for (face, indices) in faces.rows().enumerate() {
        // Keep the palettes at the vertices. Only a triangle that crosses a
        // clipping plane needs to carry all its colors through interpolation.
        let mut points = [&vertices[mesh_vertex_index(indices[0], vertices.len())?]; 4];
        for i in 1..indices.len() {
            points[i] = &vertices[mesh_vertex_index(indices[i], vertices.len())?];
        }
        let face_color = if stride == 3 {
            let positions = points.map(|p| p.0);
            Some(scene.shadow_face::<N>(&positions[..faces.corners], [255.0; 3])?)
        } else {
            None
        };
        let uv = texture.map_or([[0.0; 2]; 4], |tex| tex.face_uv::<4>(face));
        for corners in face_triangles(faces.corners) {
            let positions = corners.map(|i| points[i].0.position);
            let colors = corners.map(|i| face_color.as_ref().unwrap_or(&points[i].1));
            if let [Some(a), Some(b), Some(c)] = positions.map(|v| v.projected) {
                let xyz = [a, b, c];
                let vertices = std::array::from_fn(|i| {
                    let [x, y, q] = xyz[i];
                    let [u, v] = uv[corners[i]];
                    [x, y, q, u, v]
                });
                mesh.push_smooth(
                    graphics,
                    vertices,
                    colors.map(|c| &c[..]),
                    texture.is_some(),
                )?;
            } else if !scene.outside_depth(&positions) {
                let triangle = std::array::from_fn(|i| {
                    let mut attributes = [0.0; ATTRS];
                    attributes[3..5].copy_from_slice(&uv[corners[i]]);
                    attributes[5..].copy_from_slice(colors[i].as_flattened());
                    positions[i].with_attributes(attributes)
                });
                for clipped in scene.clip_and_project(triangle).into_iter().flatten() {
                    if clipped
                        .iter()
                        .any(|v| v[5..].iter().any(|c| !c.is_finite()))
                    {
                        return Err(BasicError::new(ErrorCode::InvalidArgument));
                    }
                    let positions = clipped.each_ref().map(|v| [v[0], v[1], v[2], v[3], v[4]]);
                    let colors = clipped.each_ref().map(|v| v[5..].as_chunks::<3>().0);
                    mesh.push_smooth(graphics, positions, colors, texture.is_some())?;
                }
            }
        }
    }
    Ok(())
}
