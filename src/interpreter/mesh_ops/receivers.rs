use super::*;
use crate::graphics::{LightView, ReceiverMesh, SurfaceLight};

pub(super) fn flat<'a>(
    graphics: &Graphics,
    views: &'a [Option<LightView>; 2],
    scene: &model::ModelScene,
    faces: &MeshFaces<'_>,
    vertices: &[f64],
    stride: usize,
    colors: &[[f64; 3]],
) -> BasicResult<ReceiverMesh<'a>> {
    let points = prepare_model_vertices(vertices, stride, |vertex| {
        scene.prepare_point(model_position(vertex))
    })?;
    let mut mesh = ReceiverMesh::new(views);
    for (indices, &color) in faces.rows().zip(colors) {
        let points = indexed_face::<_, 4>(&points, indices)?;
        let variants = scene.shadow_face(&points[..faces.corners], color)?;
        for triangle in clip_model_face(scene, points.map(|p| p.position), faces.corners) {
            mesh.push_flat(graphics, triangle, variants)?;
        }
    }
    Ok(mesh)
}

pub(super) fn smooth<'a>(
    graphics: &Graphics,
    views: &'a [Option<LightView>; 2],
    scene: &model::ModelScene,
    faces: &MeshFaces<'_>,
    vertices: &[f64],
    stride: usize,
    texture: Option<&TextureCorners<'_>>,
) -> BasicResult<ReceiverMesh<'a>> {
    let vertices = prepare_model_vertices(vertices, stride, |vertex| {
        let point = scene.prepare_point(model_position(vertex))?;
        let colors = if stride == 3 {
            [[255.0; 3]; 4]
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
    let mut mesh = ReceiverMesh::new(views);
    for (face, indices) in faces.rows().enumerate() {
        let points = indexed_face::<_, 4>(&vertices, indices)?;
        let face_color = if stride == 3 {
            let positions = points.map(|p| p.0);
            Some(scene.shadow_face(&positions[..faces.corners], [255.0; 3])?)
        } else {
            None
        };
        let uv = texture.map_or([[0.0; 2]; 4], |tex| tex.face_uv::<4>(face));
        for indices in face_triangles(faces.corners) {
            let triangle = indices.map(|i| {
                let (point, colors) = points[i];
                let colors: SurfaceLight = face_color.unwrap_or(colors);
                let mut attributes = [0.0; 17];
                attributes[3..5].copy_from_slice(&uv[i]);
                attributes[5..].copy_from_slice(colors.as_flattened());
                point.position.with_attributes(attributes)
            });
            // Avoid materializing the full five-corner clipping buffer for an
            // already visible triangle with twelve color attributes.
            if let [Some(a), Some(b), Some(c)] = triangle.map(|v| v.projected) {
                mesh.push_smooth(graphics, [a, b, c], texture.is_some())?;
            } else {
                for clipped in scene.clip_and_project(triangle).into_iter().flatten() {
                    mesh.push_smooth(graphics, clipped, texture.is_some())?;
                }
            }
        }
    }
    Ok(mesh)
}
