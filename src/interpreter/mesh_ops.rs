use super::*;

mod effects;
mod model;
mod query;
mod receivers;
mod settings;
mod shadows;
mod visibility;

pub(super) const SHADOW_SLOTS: usize = 4;

pub(super) use effects::CompiledMeshEffect;
pub(super) use query::CompiledMeshQuery;
pub(crate) use settings::mesh_light_modifier;
pub(super) use settings::{ActiveMeshScene, CompiledMeshSettings, MeshSettingsKind};
pub(super) use shadows::{CompiledMeshShadow, MeshShadowMap};

impl MeshSettingsKind {
    pub(super) fn from_keyword(keyword: &str) -> Self {
        match keyword {
            "MESHPOSE" => Self::Pose,
            "MESHCAMERA" => Self::Camera,
            "MESHLIGHT" => Self::Light,
            _ => unreachable!("mesh settings command"),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct CompiledFlatMesh {
    depth: String,
    vertices: String,
    faces: String,
    colors: String,
    scene: bool,
}

impl CompiledFlatMesh {
    pub(super) fn compile(source: &str) -> BasicResult<Self> {
        let (args, scene) = mesh_arguments(source)?;
        let [depth, vertices, faces, colors] = args.as_slice() else {
            return Err(BasicError::new(ErrorCode::ArgumentMismatch));
        };
        Ok(Self {
            depth: mesh_array_name(depth)?,
            vertices: mesh_array_name(vertices)?,
            faces: mesh_array_name(faces)?,
            colors: mesh_array_name(colors)?,
            scene,
        })
    }
}

#[derive(Debug, Clone)]
pub(super) struct CompiledGouraudMesh {
    depth: String,
    vertices: String,
    faces: String,
    scene: bool,
}

impl CompiledGouraudMesh {
    pub(super) fn compile(source: &str) -> BasicResult<Self> {
        let (args, scene) = mesh_arguments(source)?;
        let [depth, vertices, faces] = args.as_slice() else {
            return Err(BasicError::new(ErrorCode::ArgumentMismatch));
        };
        Ok(Self {
            depth: mesh_array_name(depth)?,
            vertices: mesh_array_name(vertices)?,
            faces: mesh_array_name(faces)?,
            scene,
        })
    }
}

#[derive(Debug, Clone)]
pub(super) struct CompiledTexturedMesh {
    texture: CompiledTextureSource,
    depth: String,
    vertices: String,
    faces: String,
    uv: String,
    lighting: Option<String>,
    scene: bool,
}

impl CompiledTexturedMesh {
    pub(super) fn compile(source: &str) -> BasicResult<Self> {
        let (args, scene) = mesh_arguments(source)?;
        let [texture, depth, vertices, faces, uv, tint @ ..] = args.as_slice() else {
            return Err(BasicError::new(ErrorCode::ArgumentMismatch));
        };
        let lighting = match tint {
            [] => None,
            [lighting] if !scene => Some(mesh_array_name(lighting)?),
            _ => return Err(BasicError::new(ErrorCode::ArgumentMismatch)),
        };
        Ok(Self {
            texture: compile_texture_source(texture)?,
            depth: mesh_array_name(depth)?,
            vertices: mesh_array_name(vertices)?,
            faces: mesh_array_name(faces)?,
            uv: mesh_array_name(uv)?,
            lighting,
            scene,
        })
    }
}

struct MeshFaces<'a> {
    corners: usize,
    indices: &'a [f64],
}

impl<'a> MeshFaces<'a> {
    fn new(bounds: &[usize], indices: &'a [f64]) -> BasicResult<Self> {
        let &[_, last_corner @ (2 | 3)] = bounds else {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        };
        Ok(Self {
            corners: last_corner + 1,
            indices,
        })
    }

    fn len(&self) -> usize {
        self.indices.len() / self.corners
    }

    fn triangle_count(&self) -> usize {
        self.len() * (self.corners - 2)
    }

    fn rows(&self) -> impl Iterator<Item = &'a [f64]> {
        self.indices.chunks_exact(self.corners)
    }
}

struct TextureCorners<'a> {
    uv: &'a [f64],
    lighting: Option<&'a [f64]>,
    corners: usize,
}

impl TextureCorners<'_> {
    fn face_uv<const N: usize>(&self, face: usize) -> [[f64; 2]; N] {
        let offset = face * self.corners;
        let uv = self.uv.as_chunks::<2>().0;
        std::array::from_fn(|corner| uv[offset + corner.min(self.corners - 1)])
    }

    fn projected_faces<'a, const N: usize>(
        &'a self,
        faces: &'a MeshFaces<'_>,
        positions: &'a [[f64; 3]],
    ) -> impl Iterator<Item = BasicResult<[[f64; 8]; N]>> + 'a {
        faces.rows().enumerate().map(|(face, indices)| {
            let positions = indexed_face::<_, N>(positions, indices)?;
            let uv = self.face_uv::<N>(face);
            Ok(std::array::from_fn(|corner| {
                let rgb = self.lighting.map_or([255.0; 3], |values| {
                    values.as_chunks::<3>().0[face * N + corner]
                });
                texture_vertex(positions[corner], uv[corner], rgb)
            }))
        })
    }
}

pub(super) fn split_scene_suffix(source: &str) -> (&str, bool) {
    let source = source.trim_end();
    // A name after a comma or operator is still an argument, even if it is SCENE.
    match source.rsplit_once(char::is_whitespace) {
        Some((args, suffix))
            if suffix.eq_ignore_ascii_case("SCENE") && can_end_expression(args.trim_end()) =>
        {
            (args.trim_end(), true)
        }
        _ => (source, false),
    }
}

fn mesh_arguments(source: &str) -> BasicResult<(Vec<String>, bool)> {
    let (source, scene) = split_scene_suffix(source);
    let (source, alpha) = compile_alpha_clause(source)?;
    let args = split_arguments(source);
    if alpha.is_some() || args.iter().any(|a| a.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    Ok((args, scene))
}

fn mesh_array_name(source: &str) -> BasicResult<String> {
    let name = source.trim();
    if !is_basic_identifier(name) {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    if name.ends_with('$') {
        return Err(BasicError::new(ErrorCode::TypeMismatch));
    }
    Ok(name.to_ascii_uppercase())
}

#[inline]
fn mesh_vertex_index(value: f64, vertex_count: usize) -> BasicResult<usize> {
    // Vertices live in a slice, so even the largest valid index
    // fits in a signed word. The unsigned check rejects negatives too.
    let index = value as isize;
    if value == index as f64 && (index as usize) < vertex_count {
        Ok(index as usize)
    } else {
        Err(BasicError::new(ErrorCode::InvalidIndex))
    }
}

impl Interpreter {
    pub(super) fn execute_compiled_flat_mesh(
        &mut self,
        compiled: &CompiledFlatMesh,
    ) -> BasicResult<()> {
        self.with_scene_clip(compiled.scene, |vm| vm.draw_flat_mesh(compiled))
            .map_err(|error| self.with_current_line(error))
    }

    fn draw_flat_mesh(&mut self, compiled: &CompiledFlatMesh) -> BasicResult<()> {
        let scene = self.mesh_scene(compiled.scene)?;
        let blocked = self.begin_mesh_draw()?;
        let (bounds, vertices) = self.numeric_mesh_array(&compiled.vertices)?;
        let faces = self.mesh_faces(&compiled.faces)?;
        let (color_bounds, colors) = self.numeric_mesh_array(&compiled.colors)?;
        if color_bounds != [faces.len() - 1, 2] {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        let colors = colors.as_chunks::<3>().0;
        let prepared = if let Some(mut scene) = scene {
            let stride = model_stride(bounds)?;
            if let Some(views) = scene.shadow_views(&self.graphics, &self.mesh_light_maps)? {
                let mesh = receivers::flat(
                    &self.graphics,
                    &views,
                    &scene,
                    &faces,
                    vertices,
                    stride,
                    colors,
                )?;
                return self.finish_mesh_draw(
                    &compiled.depth,
                    blocked,
                    |graphics, depth, width, height| {
                        mesh.draw(graphics, None, depth, width, height)
                    },
                );
            }
            let points = prepare_model_vertices(vertices, stride, |vertex| {
                scene.prepare_point(model_position(vertex))
            })?;
            let triangles = faces.rows().zip(colors).flat_map(|(indices, &color)| {
                face_items(indexed_face(&points, indices).and_then(|points| {
                    let color = scene.face_color(&points[..faces.corners], color)?;
                    let positions = points.map(|point| point.position);
                    Ok(clip_model_face(&scene, positions, faces.corners)
                        .map(move |triangle| (triangle, color)))
                }))
            });
            self.graphics
                .prepare_flat_mesh(triangles, faces.triangle_count())?
        } else {
            if !matches!(bounds, [_, 2]) {
                return Err(BasicError::new(ErrorCode::InvalidIndex));
            }
            let vertices = vertices.as_chunks::<3>().0;
            let triangles = faces.rows().zip(colors).flat_map(|(indices, &color)| {
                face_items(
                    indexed_face::<_, 4>(vertices, indices).and_then(|vertices| {
                        let color = model::lit_color(color, 1.0)?;
                        Ok(face_triangles(faces.corners)
                            .map(move |corners| (corners.map(|corner| vertices[corner]), color)))
                    }),
                )
            });
            self.graphics
                .prepare_flat_mesh(triangles, faces.triangle_count())?
        };
        self.finish_mesh_draw(
            &compiled.depth,
            blocked,
            |graphics, depth, width, height| {
                graphics.draw_prepared_flat_mesh(prepared, depth, width, height)
            },
        )
    }

    pub(super) fn execute_compiled_gouraud_mesh(
        &mut self,
        compiled: &CompiledGouraudMesh,
    ) -> BasicResult<()> {
        self.with_scene_clip(compiled.scene, |vm| vm.draw_gouraud_mesh(compiled))
            .map_err(|error| self.with_current_line(error))
    }

    fn draw_gouraud_mesh(&mut self, compiled: &CompiledGouraudMesh) -> BasicResult<()> {
        let scene = self.mesh_scene(compiled.scene)?;
        let blocked = self.begin_mesh_draw()?;
        let (bounds, vertices) = self.numeric_mesh_array(&compiled.vertices)?;
        let faces = self.mesh_faces(&compiled.faces)?;
        let prepared = if let Some(mut scene) = scene {
            if !matches!(bounds, [_, 8]) {
                return Err(BasicError::new(ErrorCode::InvalidIndex));
            }
            if let Some(views) = scene.shadow_views(&self.graphics, &self.mesh_light_maps)? {
                let mesh =
                    receivers::smooth(&self.graphics, &views, &scene, &faces, vertices, 9, None)?;
                return self.finish_mesh_draw(
                    &compiled.depth,
                    blocked,
                    |graphics, depth, width, height| {
                        mesh.draw(graphics, None, depth, width, height)
                    },
                );
            }
            let vertices = prepare_model_vertices(vertices, 9, |vertex| {
                let point = scene.prepare_point(model_position(vertex))?;
                let [r, g, b] =
                    scene.vertex_color(point, model_normal(vertex), model_color(vertex))?;
                Ok(point.position.with_attributes([0.0, 0.0, 0.0, r, g, b]))
            })?;
            let triangles = faces.rows().flat_map(|indices| {
                face_items(
                    indexed_face(&vertices, indices)
                        .map(|face| clip_model_face(&scene, face, faces.corners)),
                )
            });
            self.graphics
                .prepare_gouraud_mesh(triangles, faces.triangle_count())?
        } else {
            if !matches!(bounds, [_, 5]) {
                return Err(BasicError::new(ErrorCode::InvalidIndex));
            }
            let vertices = vertices.as_chunks::<6>().0;
            if faces.corners == 3 {
                let triangles = faces.rows().map(|indices| indexed_face(vertices, indices));
                self.graphics.prepare_gouraud_mesh(triangles, faces.len())?
            } else {
                let triangles = faces.rows().flat_map(|indices| {
                    face_items(indexed_face::<_, 4>(vertices, indices).map(|face| {
                        face_triangles(faces.corners)
                            .map(move |corners| corners.map(|corner| face[corner]))
                    }))
                });
                self.graphics
                    .prepare_gouraud_mesh(triangles, faces.triangle_count())?
            }
        };
        self.finish_mesh_draw(
            &compiled.depth,
            blocked,
            |graphics, depth, width, height| {
                graphics.draw_prepared_gouraud_mesh(prepared, depth, width, height)
            },
        )
    }

    pub(super) fn execute_compiled_textured_mesh(
        &mut self,
        compiled: &CompiledTexturedMesh,
    ) -> BasicResult<()> {
        // A texture expression can rebind arrays or change scene settings.
        let texture = self
            .decode_texture(&compiled.texture, true)
            .map_err(|error| self.with_current_line(error))?;
        self.with_scene_clip(compiled.scene, |vm| {
            vm.draw_textured_mesh(compiled, texture)
        })
        .map_err(|error| self.with_current_line(error))
    }

    fn draw_textured_mesh(
        &mut self,
        compiled: &CompiledTexturedMesh,
        texture: CachedTexture,
    ) -> BasicResult<()> {
        let scene = self.mesh_scene(compiled.scene)?;
        let blocked = self.begin_mesh_draw()?;
        let (bounds, positions) = self.numeric_mesh_array(&compiled.vertices)?;
        let faces = self.mesh_faces(&compiled.faces)?;
        let (uv_bounds, uv) = self.numeric_mesh_array(&compiled.uv)?;
        let face_bounds = [faces.len() - 1, faces.corners - 1];
        if uv_bounds != [face_bounds[0], face_bounds[1], 1] {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        let lighting = if let Some(name) = &compiled.lighting {
            let (bounds, values) = self.numeric_mesh_array(name)?;
            if bounds != [face_bounds[0], face_bounds[1], 2] {
                return Err(BasicError::new(ErrorCode::InvalidIndex));
            }
            Some(values)
        } else {
            None
        };
        let corners = TextureCorners {
            uv,
            lighting,
            corners: faces.corners,
        };
        let prepared = if let Some(mut scene) = scene {
            let stride = model_stride(bounds)?;
            if uv.iter().any(|value| !value.is_finite()) {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            if let Some(views) = scene.shadow_views(&self.graphics, &self.mesh_light_maps)? {
                let mesh = receivers::smooth(
                    &self.graphics,
                    &views,
                    &scene,
                    &faces,
                    positions,
                    stride,
                    Some(&corners),
                )?;
                return self.finish_mesh_draw(
                    &compiled.depth,
                    blocked,
                    |graphics, depth, width, height| {
                        mesh.draw(
                            graphics,
                            Some((&texture.texture, texture.cutout)),
                            depth,
                            width,
                            height,
                        )
                    },
                );
            }
            let vertices = prepare_model_vertices(positions, stride, |vertex| {
                let point = scene.prepare_point(model_position(vertex))?;
                let color = match stride {
                    3 => [255.0; 3],
                    6 => scene.vertex_color(point, model_normal(vertex), [255.0; 3])?,
                    _ => scene.vertex_color(point, model_normal(vertex), model_color(vertex))?,
                };
                Ok((point, color))
            })?;
            let triangles = faces.rows().enumerate().flat_map(|(face, indices)| {
                face_items(indexed_face::<_, 4>(&vertices, indices).and_then(|points| {
                    let face_color = if stride == 3 {
                        let positions = points.map(|(point, _)| point);
                        Some(scene.face_color(&positions[..faces.corners], [255.0; 3])?)
                    } else {
                        None
                    };
                    let uv = corners.face_uv::<4>(face);
                    let vertices = std::array::from_fn(|corner| {
                        let (point, color) = points[corner];
                        point.position.with_attributes(texture_vertex(
                            [0.0; 3],
                            uv[corner],
                            face_color.unwrap_or(color),
                        ))
                    });
                    Ok(clip_model_face(&scene, vertices, faces.corners))
                }))
            });
            self.graphics
                .prepare_perspective_texture_mesh(triangles, [[0, 1, 2]])?
        } else {
            if !matches!(bounds, [_, 2]) {
                return Err(BasicError::new(ErrorCode::InvalidIndex));
            }
            let positions = positions.as_chunks::<3>().0;
            if faces.corners == 3 {
                self.graphics.prepare_perspective_texture_mesh(
                    corners.projected_faces::<3>(&faces, positions),
                    [[0, 1, 2]],
                )?
            } else {
                self.graphics.prepare_perspective_texture_mesh(
                    corners.projected_faces::<4>(&faces, positions),
                    [[0, 1, 2], [0, 2, 3]],
                )?
            }
        };
        self.finish_mesh_draw(
            &compiled.depth,
            blocked,
            |graphics, depth, width, height| {
                graphics.draw_prepared_perspective_texture_mesh(
                    &texture.texture,
                    prepared,
                    texture.cutout,
                    depth,
                    width,
                    height,
                )
            },
        )
    }

    fn begin_mesh_draw(&mut self) -> BasicResult<bool> {
        let blocked = self.graphics_window_blocked();
        if !blocked && !self.graphics_window_ready_for_program_drawing() {
            self.ensure_graphics_window()?;
        }
        Ok(blocked)
    }

    fn finish_mesh_draw(
        &mut self,
        depth_name: &str,
        blocked: bool,
        draw: impl FnOnce(&mut Graphics, &mut [f64], usize, usize) -> BasicResult<()>,
    ) -> BasicResult<()> {
        let key = self.array_lookup_key(depth_name);
        let array = self
            .arrays
            .get_mut(key.as_ref())
            .ok_or_else(|| BasicError::new(ErrorCode::InvalidArgument))?;
        let (depth, width, height) = mesh_depth_buffer(array)?;
        draw(&mut self.graphics, depth, width, height)?;
        array.clear_debug_write();
        if !blocked {
            self.refresh_graphics_window_after_ensure()?;
        }
        Ok(())
    }

    fn mesh_faces(&self, name: &str) -> BasicResult<MeshFaces<'_>> {
        let (bounds, values) = self.numeric_mesh_array(name)?;
        MeshFaces::new(bounds, values)
    }

    fn numeric_mesh_array(&self, name: &str) -> BasicResult<(&[usize], &[f64])> {
        let array = self
            .array_ref(name)
            .ok_or_else(|| BasicError::new(ErrorCode::InvalidArgument))?;
        let ArrayData::Number(values) = &array.data else {
            return Err(BasicError::new(ErrorCode::TypeMismatch));
        };
        Ok((&array.dims, values))
    }

    fn mesh_scene(&self, enabled: bool) -> BasicResult<Option<model::ModelScene>> {
        if !enabled {
            return Ok(None);
        }
        let missing = |message| BasicError::new(ErrorCode::InvalidArgument).with_detail(message);
        let scene = &self.active_mesh_scene;
        Ok(Some(model::ModelScene::new(
            scene
                .pose
                .ok_or_else(|| missing("SCENE requires MESHPOSE."))?,
            self.scaled_mesh_camera(model::Camera::new(
                scene
                    .camera
                    .ok_or_else(|| missing("SCENE requires MESHCAMERA."))?,
                self.mesh_center(),
            )?)?,
            scene
                .light
                .as_ref()
                .ok_or_else(|| missing("SCENE requires MESHLIGHT."))?,
            self.angle_degrees,
        )))
    }

    fn shadow_viewport(&self) -> [usize; 4] {
        match self.active_mesh_scene.shadow_scale {
            Some(scale) => self.graphics.scaled_shadow_viewport(scale),
            None => self.graphics.mesh_viewport(),
        }
    }

    // Clip only projected scene geometry. ORIGIN, SCALE, other graphics
    // commands and the full-size D array remain untouched, even on errors.
    pub(super) fn with_scene_clip(
        &mut self,
        scene: bool,
        draw: impl FnOnce(&mut Self) -> BasicResult<()>,
    ) -> BasicResult<()> {
        if !scene || self.active_mesh_scene.shadow_scale.is_none() {
            return draw(self);
        }
        let saved = self.graphics.swap_depth_clip(Some(self.shadow_viewport()));
        let result = draw(self);
        self.graphics.swap_depth_clip(saved);
        result
    }

    fn mesh_center(&self) -> [f64; 2] {
        [
            self.graphics.width as f64 / 2.0,
            self.graphics.height as f64 / 2.0,
        ]
    }
}

fn model_stride(bounds: &[usize]) -> BasicResult<usize> {
    match bounds {
        [_, last @ (2 | 5 | 8)] => Ok(last + 1),
        _ => Err(BasicError::new(ErrorCode::InvalidIndex)),
    }
}

fn model_position(vertex: &[f64]) -> [f64; 3] {
    [vertex[0], vertex[1], vertex[2]]
}

fn model_normal(vertex: &[f64]) -> [f64; 3] {
    [vertex[3], vertex[4], vertex[5]]
}

fn model_color(vertex: &[f64]) -> [f64; 3] {
    [vertex[6], vertex[7], vertex[8]]
}

fn texture_vertex([x, y, q]: [f64; 3], [u, v]: [f64; 2], [r, g, b]: [f64; 3]) -> [f64; 8] {
    [x, y, q, u, v, r, g, b]
}

fn prepare_model_vertices<T>(
    vertices: &[f64],
    stride: usize,
    prepare: impl FnMut(&[f64]) -> BasicResult<T>,
) -> BasicResult<Vec<T>> {
    let rows = vertices.chunks_exact(stride);
    let mut result = Vec::new();
    result
        .try_reserve_exact(rows.len())
        .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
    for vertex in rows.map(prepare) {
        result.push(vertex?);
    }
    Ok(result)
}

#[inline]
fn indexed_face<T: Copy, const N: usize>(vertices: &[T], indices: &[f64]) -> BasicResult<[T; N]> {
    let first = mesh_vertex_index(indices[0], vertices.len())?;
    let mut face = [vertices[first]; N];
    for (corner, vertex) in face.iter_mut().enumerate().skip(1) {
        let index = mesh_vertex_index(indices[corner.min(indices.len() - 1)], vertices.len())?;
        *vertex = vertices[index];
    }
    Ok(face)
}

fn face_triangles(corners: usize) -> impl Iterator<Item = [usize; 3]> {
    [[0, 1, 2], [0, 2, 3]].into_iter().take(corners - 2)
}

fn clip_model_face<const N: usize>(
    scene: &model::ModelScene,
    vertices: [model::ModelVertex<N>; 4],
    corners: usize,
) -> impl Iterator<Item = [[f64; N]; 3]> + '_ {
    face_triangles(corners).flat_map(move |corners| {
        scene
            .clip_and_project(corners.map(|corner| vertices[corner]))
            .into_iter()
            .flatten()
    })
}

fn face_items<T>(
    face: BasicResult<impl Iterator<Item = T>>,
) -> impl Iterator<Item = BasicResult<T>> {
    let (items, error) = match face {
        Ok(items) => (Some(items), None),
        Err(error) => (None, Some(Err(error))),
    };
    error.into_iter().chain(items.into_iter().flatten().map(Ok))
}

fn mesh_depth_buffer(array: &mut ArrayValue) -> BasicResult<(&mut [f64], usize, usize)> {
    let [width, height] = array.dims.as_slice() else {
        return Err(BasicError::new(ErrorCode::InvalidIndex));
    };
    let ArrayData::Number(depth) = &mut array.data else {
        return Err(BasicError::new(ErrorCode::TypeMismatch));
    };
    Ok((depth, width + 1, height + 1))
}
