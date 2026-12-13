use super::*;

impl Interpreter {
    pub(in crate::interpreter) fn mesh_visible(&self, bounds: &str) -> BasicResult<bool> {
        let (dims, values) = self.numeric_mesh_array(bounds)?;
        if dims != [1, 2] {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        let [min, max] = [model_position(values), model_position(&values[3..])];
        if values.iter().any(|v| !v.is_finite()) || (0..3).any(|i| min[i] > max[i]) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let camera = self.mesh_camera()?;
        let [[cx, cy], [fx, fy]] = self.graphics.mesh_projection(camera.center, camera.focal)?;
        let [left, right, bottom, top] = self.shadow_viewport();

        // Reject only if all eight corners lie beyond the SAME plane. A box can
        // fill the viewport even when none of its corners projects inside it.
        // Work before perspective division so boxes straddling the eye are safe.
        let mut outside = [true; 6];
        for x in [min[0], max[0]] {
            for y in [min[1], max[1]] {
                for z in [min[2], max[2]] {
                    let [u, v, depth] = camera.world_to_view([x, y, z])?;
                    outside[0] &= depth < camera.near;
                    outside[1] &= camera.far.is_some_and(|far| depth > far);
                    outside[2] &= u * fx < (left as f64 - cx) * depth;
                    outside[3] &= u * fx > ((right + 1) as f64 - cx) * depth;
                    outside[4] &= v * fy < (bottom as f64 - cy) * depth;
                    outside[5] &= v * fy > ((top + 1) as f64 - cy) * depth;
                    if !outside.contains(&true) {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }
}
