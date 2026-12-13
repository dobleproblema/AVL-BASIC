//! Geometry queries use the same pose and camera as drawing, without lighting.
use super::*;
use model::{Camera, Pose};

#[derive(Debug, Clone)]
pub(in crate::interpreter) enum CompiledMeshQuery {
    Bounds {
        vertices: String,
        bounds: String,
        scene: bool,
    },
    Project {
        coordinates: Box<[CompiledNumberExpr; 3]>,
        outputs: Box<[CompiledLValue; 3]>,
    },
}

impl CompiledMeshQuery {
    pub(in crate::interpreter) fn compile(keyword: &str, source: &str) -> BasicResult<Self> {
        match keyword {
            "MESHBOUNDS" => {
                let (args, scene) = mesh_arguments(source)?;
                let [vertices, bounds] = args.as_slice() else {
                    return Err(BasicError::new(ErrorCode::ArgumentMismatch));
                };
                Ok(Self::Bounds {
                    vertices: mesh_array_name(vertices)?,
                    bounds: mesh_array_name(bounds)?,
                    scene,
                })
            }
            "MESHPROJECT" => {
                let args = split_arguments(source);
                let [x, y, z, sx, sy, q] = args.as_slice() else {
                    return Err(BasicError::new(ErrorCode::ArgumentMismatch));
                };
                if args.iter().any(|a| a.trim().is_empty()) {
                    return Err(BasicError::new(ErrorCode::ArgumentMismatch));
                }
                let output = |name: &str| {
                    let target = compile_assignment_lvalue(name, ErrorCode::Syntax)?;
                    match target {
                        CompiledLValue::Scalar {
                            is_string: false, ..
                        } => Ok(target),
                        CompiledLValue::Scalar { .. } => {
                            Err(BasicError::new(ErrorCode::TypeMismatch))
                        }
                        _ => Err(BasicError::new(ErrorCode::Syntax)),
                    }
                };
                Ok(Self::Project {
                    coordinates: Box::new([
                        compile_number_expression(x.trim())?,
                        compile_number_expression(y.trim())?,
                        compile_number_expression(z.trim())?,
                    ]),
                    outputs: Box::new([output(sx)?, output(sy)?, output(q)?]),
                })
            }
            _ => unreachable!("mesh query command"),
        }
    }
}

impl Interpreter {
    pub(in crate::interpreter) fn execute_compiled_mesh_query(
        &mut self,
        query: &CompiledMeshQuery,
    ) -> BasicResult<()> {
        self.mesh_query(query)
            .map_err(|error| self.with_current_line(error))
    }

    fn mesh_query(&mut self, query: &CompiledMeshQuery) -> BasicResult<()> {
        match query {
            CompiledMeshQuery::Bounds {
                vertices,
                bounds,
                scene,
            } => self.mesh_bounds(vertices, bounds, *scene),
            CompiledMeshQuery::Project {
                coordinates,
                outputs,
            } => {
                let [x, y, z] = coordinates.as_ref();
                let world = [x.eval(self)?, y.eval(self)?, z.eval(self)?];
                let projected = self.mesh_camera()?.project_world(world)?;
                for (target, value) in outputs.iter().zip(projected) {
                    self.assign_compiled_lvalue(target, Value::number(value))?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn unscaled_mesh_camera(&self) -> BasicResult<Camera> {
        let camera = self.active_mesh_scene.camera.ok_or_else(|| {
            BasicError::new(ErrorCode::InvalidArgument).with_detail("Set MESHCAMERA first.")
        })?;
        Camera::new(camera, self.mesh_center())
    }

    pub(super) fn mesh_camera(&self) -> BasicResult<Camera> {
        self.scaled_mesh_camera(self.unscaled_mesh_camera()?)
    }

    pub(super) fn scaled_mesh_camera(&self, mut camera: Camera) -> BasicResult<Camera> {
        if let Some(scale) = self.active_mesh_scene.shadow_scale {
            camera.center = self.graphics.shadow_center(camera.center, scale)?;
            camera.focal *= scale;
        }
        Ok(camera)
    }

    fn mesh_pose(&self, eye: [f64; 3]) -> BasicResult<Pose> {
        let pose = self.active_mesh_scene.pose.ok_or_else(|| {
            BasicError::new(ErrorCode::InvalidArgument).with_detail("SCENE requires MESHPOSE.")
        })?;
        Ok(Pose::new(pose, self.angle_degrees, eye))
    }

    pub(in crate::interpreter) fn project_mesh_line(
        &self,
        line: [[f64; 6]; 2],
    ) -> BasicResult<Option<[[f64; 6]; 2]>> {
        let camera = self.mesh_camera()?;
        camera.project_line(&self.mesh_pose(camera.eye)?, line)
    }

    fn mesh_bounds(&mut self, vertices: &str, bounds: &str, scene: bool) -> BasicResult<()> {
        let pose = scene.then(|| self.mesh_pose([0.0; 3])).transpose()?;
        let (dims, vertices) = self.numeric_mesh_array(vertices)?;
        let stride = model_stride(dims)?;
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for vertex in vertices.chunks_exact(stride) {
            let position = model_position(vertex);
            let point = match &pose {
                Some(pose) => pose.transform(position)?,
                None => model::finite_position(position)?,
            };
            for i in 0..3 {
                min[i] = min[i].min(point[i]);
                max[i] = max[i].max(point[i]);
            }
        }

        let key = self.array_lookup_key(bounds);
        let array = self
            .arrays
            .get_mut(key.as_ref())
            .ok_or_else(|| BasicError::new(ErrorCode::InvalidArgument))?;
        if array.dims != [1, 2] {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        let ArrayData::Number(values) = &mut array.data else {
            return Err(BasicError::new(ErrorCode::TypeMismatch));
        };
        values[..3].copy_from_slice(&min);
        values[3..].copy_from_slice(&max);
        array.clear_debug_write();
        Ok(())
    }
}
