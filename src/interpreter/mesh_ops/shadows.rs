use super::*;
use crate::graphics::{shadow_region, LightMap};
use model::Camera;

#[derive(Debug, Clone)]
pub(in crate::interpreter) enum CompiledMeshShadow {
    Scale(CompiledNumberExpr),
    Map {
        depth: String,
        slot: Option<CompiledNumberExpr>,
    },
    Use {
        slot: CompiledNumberExpr,
        strength: Option<CompiledNumberExpr>,
        bias: Option<CompiledNumberExpr>,
    },
    Apply {
        depth: String,
        opacity: CompiledNumberExpr,
        bias: Option<CompiledNumberExpr>,
    },
    Off,
}

impl CompiledMeshShadow {
    pub(in crate::interpreter) fn compile(source: &str) -> BasicResult<Self> {
        let source = source.trim();
        if source.eq_ignore_ascii_case("OFF") {
            return Ok(Self::Off);
        }
        // A modifier followed by a comma still names the depth array.
        let (word, args) = source
            .split_once(char::is_whitespace)
            .filter(|(word, rest)| {
                (word.eq_ignore_ascii_case("MAP")
                    || word.eq_ignore_ascii_case("USE")
                    || word.eq_ignore_ascii_case("SCALE"))
                    && !rest.trim_start().starts_with(',')
            })
            .unwrap_or(("", source));
        let args = split_arguments(args);
        if word.eq_ignore_ascii_case("SCALE") {
            let [factor] = args.as_slice() else {
                return Err(BasicError::new(ErrorCode::ArgumentMismatch));
            };
            if factor.trim().is_empty() {
                return Err(BasicError::new(ErrorCode::ArgumentMismatch));
            }
            return Ok(Self::Scale(compile_number_expression(factor.trim())?));
        }
        let count = if word.eq_ignore_ascii_case("MAP") {
            1..=2
        } else if word.eq_ignore_ascii_case("USE") {
            1..=3
        } else {
            2..=3
        };
        if !count.contains(&args.len()) || args.iter().any(|arg| arg.trim().is_empty()) {
            return Err(BasicError::new(ErrorCode::ArgumentMismatch));
        }
        let optional = |index: usize| {
            args.get(index)
                .map(|arg| compile_number_expression(arg.trim()))
                .transpose()
        };
        if word.eq_ignore_ascii_case("MAP") {
            return Ok(Self::Map {
                depth: mesh_array_name(&args[0])?,
                slot: optional(1)?,
            });
        }
        if word.eq_ignore_ascii_case("USE") {
            return Ok(Self::Use {
                slot: compile_number_expression(args[0].trim())?,
                strength: optional(1)?,
                bias: optional(2)?,
            });
        }
        Ok(Self::Apply {
            depth: mesh_array_name(&args[0])?,
            opacity: compile_number_expression(args[1].trim())?,
            bias: optional(2)?,
        })
    }
}

#[derive(Debug, Clone)]
pub(in crate::interpreter) struct MeshShadowMap {
    camera: Camera,
    focal: [f64; 2],
    bounds: [usize; 4],
    stride: usize,
    depth: Vec<f64>,
}

impl Interpreter {
    pub(in crate::interpreter) fn execute_compiled_mesh_shadow(
        &mut self,
        compiled: &CompiledMeshShadow,
    ) -> BasicResult<()> {
        self.update_mesh_shadow(compiled)
            .map_err(|error| self.with_current_line(error))
    }

    fn update_mesh_shadow(&mut self, compiled: &CompiledMeshShadow) -> BasicResult<()> {
        let (name, slot, apply) = match compiled {
            CompiledMeshShadow::Scale(expr) => {
                let factor = expr.eval(self)?;
                if !(factor > 0.0 && factor <= 1.0) {
                    return Err(BasicError::new(ErrorCode::InvalidArgument)
                        .with_detail("MESHSHADOW SCALE requires 0 < factor <= 1."));
                }
                self.active_mesh_scene.shadow_scale = (factor < 1.).then_some(factor);
                return Ok(());
            }
            CompiledMeshShadow::Off => {
                self.active_mesh_scene.shadow_scale = None;
                self.mesh_shadow_map = None;
                self.mesh_light_maps = Default::default();
                if let Some(light) = &mut self.active_mesh_scene.light {
                    light.clear_shadows();
                }
                return Ok(());
            }
            CompiledMeshShadow::Map { depth, slot } => {
                let slot = slot
                    .as_ref()
                    .map(|value| self.light_map_slot(value))
                    .transpose()?;
                (depth, slot, None)
            }
            CompiledMeshShadow::Use {
                slot,
                strength,
                bias,
            } => {
                let slot = self.light_map_slot(slot)?;
                let (strength, bias) = self.shadow_parameters(strength.as_ref(), bias.as_ref())?;
                let map = self.mesh_light_maps[slot].as_ref().ok_or_else(|| {
                    BasicError::new(ErrorCode::InvalidArgument)
                        .with_detail("Capture the light with MESHSHADOW MAP D,slot first.")
                })?;
                let missing = || {
                    BasicError::new(ErrorCode::InvalidArgument)
                        .with_detail("MESHSHADOW USE requires a point light.")
                };
                let light = self.active_mesh_scene.light.as_mut().ok_or_else(missing)?;
                let position = light.last_point_position().ok_or_else(missing)?;
                check_light_position(map.eye, position)?;
                light.bind_shadow(slot, strength, bias);
                return Ok(());
            }
            CompiledMeshShadow::Apply {
                depth,
                opacity,
                bias,
            } => {
                let (opacity, bias) = self.shadow_parameters(Some(opacity), bias.as_ref())?;
                (depth, None, Some((opacity, bias, self.begin_mesh_draw()?)))
            }
        };
        // A stored global map is applied from the viewer's normal camera.
        // Only a successful MAP consumes the scale for the light pass.
        let mut camera = if apply.is_some() {
            self.unscaled_mesh_camera()?
        } else {
            self.mesh_camera()?
        };
        let viewport = self.shadow_viewport();
        let key = self.array_lookup_key(name);
        let array = self
            .arrays
            .get_mut(key.as_ref())
            .ok_or_else(|| BasicError::new(ErrorCode::InvalidArgument))?;
        let (depth, width, height) = mesh_depth_buffer(array)?;
        self.graphics.validate_depth_buffer(depth, width, height)?;
        let [center, focal] = self.graphics.mesh_projection(camera.center, camera.focal)?;
        camera.center = center;
        if let Some((opacity, bias, blocked)) = apply {
            let map = self.mesh_shadow_map.as_ref().ok_or_else(|| {
                BasicError::new(ErrorCode::InvalidArgument)
                    .with_detail("MESHSHADOW requires MESHSHADOW MAP.")
            })?;
            map.apply(&mut self.graphics, camera, focal, depth, opacity, bias);
            if !blocked {
                self.refresh_graphics_window_after_ensure()?;
            }
            return Ok(());
        } else if let Some(slot) = slot {
            // A bound slot can be refreshed without another USE. Reject an
            // incompatible camera before replacing its previous depth map.
            if let Some(position) = self
                .active_mesh_scene
                .light
                .as_ref()
                .and_then(|light| light.bound_position(slot))
            {
                check_light_position(camera.eye, position)?;
            }
            let map = LightMap::new(
                self.mesh_light_maps[slot]
                    .as_mut()
                    .and_then(std::sync::Arc::get_mut),
                depth,
                height,
                viewport,
                camera.eye,
                camera.right,
                camera.up,
                camera.forward,
                camera.center,
                focal,
                camera.near,
                camera.far,
            )?;
            self.mesh_light_maps[slot] = Some(std::sync::Arc::new(map));
        } else {
            self.mesh_shadow_map = Some(MeshShadowMap::capture(
                self.mesh_shadow_map.as_mut(),
                camera,
                focal,
                viewport,
                depth,
                height,
            )?);
        }
        self.active_mesh_scene.shadow_scale = None;
        Ok(())
    }

    fn light_map_slot(&mut self, value: &CompiledNumberExpr) -> BasicResult<usize> {
        let slot = value.eval(self)?;
        if (1.0..=SHADOW_SLOTS as f64).contains(&slot) && slot.fract() == 0.0 {
            Ok(slot as usize - 1)
        } else {
            Err(BasicError::new(ErrorCode::InvalidArgument).with_detail(format!(
                "MESHSHADOW slot must be an integer from 1 to {SHADOW_SLOTS}."
            )))
        }
    }

    fn shadow_parameters(
        &mut self,
        strength: Option<&CompiledNumberExpr>,
        bias: Option<&CompiledNumberExpr>,
    ) -> BasicResult<(f64, f64)> {
        let strength = strength
            .map(|value| value.eval(self))
            .transpose()?
            .unwrap_or(1.0);
        let bias = bias
            .map(|value| value.eval(self))
            .transpose()?
            .unwrap_or(0.02);
        if !(0.0..=1.0).contains(&strength) || !bias.is_finite() || bias < 0.0 {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok((strength, bias))
    }
}

fn check_light_position(eye: [f64; 3], position: [f64; 3]) -> BasicResult<()> {
    if eye != position {
        return Err(BasicError::new(ErrorCode::InvalidArgument)
            .with_detail("The shadow camera must be at the point light position."));
    }
    Ok(())
}

impl MeshShadowMap {
    fn capture(
        previous: Option<&mut Self>,
        camera: Camera,
        focal: [f64; 2],
        viewport: [usize; 4],
        depth: &[f64],
        height: usize,
    ) -> BasicResult<Self> {
        let mut map = Self {
            camera,
            focal,
            bounds: viewport,
            stride: 0,
            depth: Vec::new(),
        };
        let Some(bounds) = shadow_region(depth, height, viewport) else {
            // An empty capture is still a valid map and replaces any previous one.
            return Ok(map);
        };
        // Keep the original projection. Only integer indices use the crop offset.
        let [left, right, bottom, top] = bounds;
        map.bounds = bounds;
        map.stride = top - bottom + 1;
        // The cropped rectangle is a subset of a validated depth buffer.
        let count = (right - left + 1) * map.stride;
        // Reserve before taking the old buffer. A failed MAP must leave the
        // previous shadow usable, even if the new capture is larger.
        let storage = previous.unwrap_or(&mut map);
        storage
            .depth
            .try_reserve_exact(count.saturating_sub(storage.depth.len()))
            .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
        let mut pixels = std::mem::take(&mut storage.depth);
        pixels.clear();
        if map.stride == height {
            pixels.extend_from_slice(&depth[left * height..(right + 1) * height]);
        } else {
            for x in left..=right {
                pixels.extend_from_slice(&depth[x * height + bottom..=x * height + top]);
            }
        }
        map.depth = pixels;
        Ok(map)
    }

    fn apply(
        &self,
        graphics: &mut Graphics,
        view: Camera,
        focal: [f64; 2],
        depth: &[f64],
        opacity: f64,
        bias: f64,
    ) {
        if self.depth.is_empty() {
            return;
        }
        // Express the viewer's rays directly in the light's coordinate frame.
        // Multiplying by the inverse depth q avoids unprojecting and dividing
        // again for each pixel. Only one perspective division remains.
        let lamp = self.camera;
        let rotate = |v: [f64; 3]| {
            [lamp.right, lamp.up, lamp.forward]
                .map(|axis| v[0] * axis[0] + v[1] * axis[1] + v[2] * axis[2])
        };
        let offset = rotate(std::array::from_fn(|i| view.eye[i] - lamp.eye[i]));
        let dx = rotate(view.right).map(|v| v / focal[0]);
        let dy = rotate(view.up).map(|v| v / focal[1]);
        let forward = rotate(view.forward);
        let far = lamp.far.unwrap_or(f64::INFINITY);
        graphics.shade_shadows(depth, opacity, |x, y, q| {
            let x = x - view.center[0];
            let y = y - view.center[1];
            let component = |i: usize| forward[i] + x * dx[i] + y * dy[i] + q * offset[i];
            let z = component(2);
            if z < lamp.near * q || z > far * q || z <= bias * q {
                return 0.0;
            }
            let inv = 1.0 / z;
            let u = lamp.center[0] + self.focal[0] * component(0) * inv;
            let v = lamp.center[1] + self.focal[1] * component(1) * inv;
            self.coverage(u, v, z - bias * q, q)
        });
    }

    #[inline]
    fn coverage(&self, u: f64, v: f64, z: f64, q: f64) -> f64 {
        let [left, right, bottom, top] = self.bounds;
        if !(u >= left as f64
            && u < (right + 1) as f64
            && v >= bottom as f64
            && v < (top + 1) as f64)
        {
            return 0.0;
        }
        // Bilinearly filter four depth *comparisons*, never the depths themselves.
        // The last row and column are already repeated by dv and du below.
        let u = (u - 0.5).max(left as f64);
        let v = (v - 0.5).max(bottom as f64);
        // The viewport uses 32-bit coordinates. Keep the fractional
        // weights in double precision even on a 64-bit target.
        let x = u as u32;
        let y = v as u32;
        let tx = u - f64::from(x);
        let ty = v - f64::from(y);
        let (x, y) = (x as usize, y as usize);
        let first = (x - left) * self.stride + y - bottom;
        let du = if x < right { self.stride } else { 0 };
        let dv = usize::from(y < top);
        let blocked = |i| self.depth[i] * z > q;
        let a = blocked(first);
        let b = blocked(first + dv);
        let c = blocked(first + du);
        let d = blocked(first + du + dv);
        // Nearly every filter lies fully inside or outside a shadow.
        if (a == b) & (a == c) & (a == d) {
            return f64::from(u8::from(a));
        }
        let [a, b, c, d] = [a, b, c, d].map(|hit| f64::from(u8::from(hit)));
        let a = a + (b - a) * ty;
        let b = c + (d - c) * ty;
        a + (b - a) * tx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recaptured_global_map_filters_all_16_patterns_and_clamps_at_edges() {
        let camera = Camera::new([0., 0., 5., 0., 0., 0., 32., 0.1, 0.], [32., 16.]).unwrap();
        let mut map = None;
        for mask in 0u8..16 {
            // Keep a full 2x2 map, including the samples tied with the receiver.
            let bits: [f64; 4] = std::array::from_fn(|i| f64::from((mask >> i) & 1));
            let depth = bits.map(|bit| 0.25 + 0.5 * bit);
            let next =
                MeshShadowMap::capture(map.as_mut(), camera, [32.; 2], [0, 1, 0, 1], &depth, 2)
                    .unwrap();
            let [a, b, c, d] = bits;
            for u in [0., 0.5, 0.75, 1.25, 1.5, 1.875] {
                for v in [0., 0.5, 0.625, 1., 1.5, 1.75] {
                    let x = (u - 0.5_f64).clamp(0., 1.);
                    let y = (v - 0.5_f64).clamp(0., 1.);
                    let expected = (1. - x) * ((1. - y) * a + y * b) + x * ((1. - y) * c + y * d);
                    assert_eq!(next.coverage(u, v, 1., 0.25), expected);
                }
            }
            map = Some(next);
        }
    }

    #[test]
    fn global_map_stores_only_the_caster_and_filter_halo() {
        let camera = Camera::new([0., 0., 5., 0., 0., 0., 32., 0.1, 0.], [32., 16.]).unwrap();
        let mut depth = vec![0.; 64 * 32];
        depth[11 * 32 + 17] = 0.5;
        depth[62 * 32 + 18] = 1.; // Outside the captured viewport.
        let mut map =
            MeshShadowMap::capture(None, camera, [32.; 2], [4, 59, 2, 30], &depth, 32).unwrap();
        assert_eq!(map.bounds, [10, 12, 16, 18]);
        assert_eq!(map.depth.len(), 9);
        assert_eq!(map.depth[4], 0.5);
        depth[11 * 32 + 17] = 0.;
        let empty =
            MeshShadowMap::capture(Some(&mut map), camera, [32.; 2], [4, 59, 2, 30], &depth, 32)
                .unwrap();
        assert!(empty.depth.is_empty());
    }
}
