use super::SHADOW_SLOTS;
use crate::{BasicError, BasicResult, ErrorCode};

type Vector = [f64; 3];

#[derive(Clone, Copy)]
pub(super) struct ModelVertex<const N: usize> {
    view: [f64; N],
    pub(super) projected: Option<[f64; N]>,
}

impl ModelVertex<3> {
    pub(super) fn with_attributes<const N: usize>(self, mut values: [f64; N]) -> ModelVertex<N> {
        values[..3].copy_from_slice(&self.view);
        let view = values;
        let projected = self.projected.map(|position| {
            values[..3].copy_from_slice(&position);
            values
        });
        ModelVertex { view, projected }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ModelPoint {
    relative: Vector,
    pub(super) position: ModelVertex<3>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Camera {
    pub(super) eye: Vector,
    pub(super) right: Vector,
    pub(super) up: Vector,
    pub(super) forward: Vector,
    pub(super) center: [f64; 2],
    pub(super) focal: f64,
    pub(super) near: f64,
    pub(super) far: Option<f64>,
}

impl Camera {
    pub(super) fn new(values: [f64; 9], center: [f64; 2]) -> BasicResult<Self> {
        let [ex, ey, ez, ax, ay, az, focal, near, far] = values;
        let eye = [ex, ey, ez];
        let target = [ax, ay, az];
        let forward = unit(subtract(target, eye))?;
        let right = cross(forward, [0.0, 1.0, 0.0]);
        let right = unit(if right == [0.0; 3] {
            cross(forward, [0.0, 0.0, 1.0])
        } else {
            right
        })?;
        Ok(Self {
            eye,
            right,
            up: cross(right, forward),
            forward,
            center,
            focal,
            near,
            far: (far > 0.0).then_some(far),
        })
    }

    fn view_position(&self, relative: Vector) -> BasicResult<Vector> {
        finite_position([
            dot(self.right, relative),
            dot(self.up, relative),
            dot(self.forward, relative),
        ])
    }

    fn in_range(&self, depth: f64) -> bool {
        depth >= self.near && self.far.is_none_or(|far| depth <= far)
    }

    pub(super) fn world_to_view(&self, world: Vector) -> BasicResult<Vector> {
        self.view_position(subtract(world, self.eye))
    }

    pub(super) fn project_world(&self, world: Vector) -> BasicResult<Vector> {
        let view = self.world_to_view(world)?;
        if self.in_range(view[2]) {
            finite_position(self.project(view))
        } else {
            Ok([0.0; 3])
        }
    }

    fn project<const N: usize>(&self, mut vertex: [f64; N]) -> [f64; N] {
        let depth = vertex[2];
        vertex[0] = self.center[0] + vertex[0] * self.focal / depth;
        vertex[1] = self.center[1] + vertex[1] * self.focal / depth;
        vertex[2] = 1.0 / depth;
        vertex
    }

    pub(super) fn project_line(
        &self,
        pose: &Pose,
        mut line: [[f64; 6]; 2],
    ) -> BasicResult<Option<[[f64; 6]; 2]>> {
        for endpoint in &mut line {
            if endpoint[3..].iter().any(|channel| !channel.is_finite()) {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            let position = pose.transform([endpoint[0], endpoint[1], endpoint[2]])?;
            endpoint[..3].copy_from_slice(&self.view_position(position)?);
        }
        for plane in self.planes() {
            match line.map(|p| plane.contains(p[2])) {
                [false, false] => return Ok(None),
                [true, false] => line[1] = plane.intersect(line[0], line[1]),
                [false, true] => line[0] = plane.intersect(line[1], line[0]),
                [true, true] => {}
            }
        }
        Ok(Some(line.map(|endpoint| self.project(endpoint))))
    }

    fn planes(&self) -> impl Iterator<Item = DepthPlane> {
        std::iter::once(DepthPlane::Near(self.near)).chain(self.far.map(DepthPlane::Far))
    }
}

#[derive(Clone, Copy)]
enum DepthPlane {
    Near(f64),
    Far(f64),
}

impl DepthPlane {
    fn contains(self, depth: f64) -> bool {
        match self {
            Self::Near(near) => depth >= near,
            Self::Far(far) => depth <= far,
        }
    }

    fn distance(self) -> f64 {
        match self {
            Self::Near(z) | Self::Far(z) => z,
        }
    }

    fn intersect<const N: usize>(self, inside: [f64; N], outside: [f64; N]) -> [f64; N] {
        // Take the edge in the same direction whenever two faces share it.
        let span = inside[2] - outside[2];
        let plane = self.distance();
        let t = if span.is_finite() {
            (inside[2] - plane) / span
        } else {
            (inside[2] * 0.5 - plane * 0.5) / (inside[2] * 0.5 - outside[2] * 0.5)
        };
        let mut crossing = std::array::from_fn(|i| inside[i] * (1.0 - t) + outside[i] * t);
        crossing[2] = plane;
        crossing
    }

    fn clip<const N: usize>(self, polygon: &[[f64; N]], output: &mut [[f64; N]; 5]) -> usize {
        let mut len = 0;
        let mut previous = polygon[polygon.len() - 1];
        for &current in polygon {
            let inside = self.contains(current[2]);
            if self.contains(previous[2]) != inside {
                let (a, b) = if inside {
                    (current, previous)
                } else {
                    (previous, current)
                };
                // Corners on the plane are already included as original vertices.
                if a[2] != self.distance() {
                    output[len] = self.intersect(a, b);
                    len += 1;
                }
            }
            if inside {
                output[len] = current;
                len += 1;
            }
            previous = current;
        }
        len
    }
}

#[derive(Debug, Clone, Copy)]
enum LightSource {
    Point { position: Vector, falloff: f64 },
    Sun { direction: Vector },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Light {
    source: LightSource,
    power: f64,
    color: Vector,
}

impl Light {
    pub(super) fn point(
        position: Vector,
        power: f64,
        falloff: f64,
        color: Vector,
    ) -> BasicResult<Self> {
        if power < 0.0 || falloff < 0.0 {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok(Self {
            source: LightSource::Point { position, falloff },
            power,
            color,
        })
    }

    pub(super) fn sun(direction: Vector, power: f64, color: Vector) -> BasicResult<Self> {
        if power < 0.0 {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok(Self {
            source: LightSource::Sun {
                direction: unit(direction)?,
            },
            power,
            color,
        })
    }

    fn relative_to(mut self, eye: Vector) -> Self {
        if let LightSource::Point { position, .. } = &mut self.source {
            *position = subtract(*position, eye);
        }
        self
    }

    fn brightness(&self, point: Vector, normal: Vector) -> f64 {
        if self.power == 0.0 {
            return 0.0;
        }
        match self.source {
            LightSource::Sun { direction } => self.power * dot(normal, direction).max(0.0),
            LightSource::Point { position, falloff } => {
                let to_light = subtract(position, point);
                let distance_squared = dot(to_light, to_light);
                if distance_squared == 0.0 {
                    return 0.0;
                }
                let diffuse = (dot(normal, to_light) / distance_squared.sqrt()).max(0.0);
                self.power * diffuse / (1.0 + falloff * distance_squared)
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ShadowBinding {
    light: usize,
    strength: f64,
    bias: f64,
}

#[derive(Debug)]
pub(super) struct Lighting {
    primary: Light,
    additional: Vec<Light>,
    shadows: [Option<ShadowBinding>; SHADOW_SLOTS],
    ambient: f64,
    shoulder: f64,
}

impl Lighting {
    pub(super) fn new(primary: Light, ambient: f64, shoulder: f64) -> Self {
        Self {
            primary,
            additional: Vec::new(),
            shadows: [None; SHADOW_SLOTS],
            ambient,
            shoulder,
        }
    }

    pub(super) fn add(&mut self, light: Light) {
        self.additional.push(light);
    }

    fn point_position(&self, index: usize) -> Option<Vector> {
        let light = if index == 0 {
            &self.primary
        } else {
            self.additional.get(index - 1)?
        };
        match light.source {
            LightSource::Point { position, .. } => Some(position),
            LightSource::Sun { .. } => None,
        }
    }

    pub(super) fn last_point_position(&self) -> Option<Vector> {
        self.point_position(self.additional.len())
    }

    pub(super) fn bound_position(&self, slot: usize) -> Option<Vector> {
        self.point_position(self.shadows[slot]?.light)
    }

    pub(super) fn clear_shadows(&mut self) {
        self.shadows.fill(None);
    }

    pub(super) fn bind_shadow(&mut self, slot: usize, strength: f64, bias: f64) {
        if strength == 0.0 {
            self.shadows[slot] = None;
            return;
        }
        let light = self.additional.len();
        for binding in &mut self.shadows {
            if binding.is_some_and(|b| b.light == light) {
                *binding = None;
            }
        }
        self.shadows[slot] = Some(ShadowBinding {
            light,
            strength,
            bias,
        });
    }

    // Bit i means the i-th projector is blocked. Apply attenuation
    // before compressing highlights, in the same order as regular lighting.
    fn shade_variants<const N: usize>(
        &self,
        position: Vector,
        normal: Vector,
        color: Vector,
    ) -> BasicResult<[Vector; N]> {
        let mut sums = [[self.ambient; 3]; N];
        let mut active: usize = 0;
        for (i, source) in std::iter::once(&self.primary)
            .chain(&self.additional)
            .enumerate()
        {
            let flux = source.brightness(position, normal);
            if flux == 0.0 {
                continue;
            }
            // Split a state only when a new source contributes to this
            // vertex. Zero diffuse terms never multiply the work that follows.
            let binding = self.shadows[..N.ilog2() as usize]
                .iter()
                .enumerate()
                .find_map(|(slot, b)| b.filter(|b| b.light == i).map(|b| (1 << slot, b.strength)));
            let direct = source.color.map(|c| c * flux);
            let mut state = active;
            loop {
                let rgb = sums[state];
                if let Some((bit, strength)) = binding {
                    let shadow = flux * (1.0 - strength);
                    sums[state | bit] = std::array::from_fn(|c| rgb[c] + source.color[c] * shadow);
                }
                sums[state] = std::array::from_fn(|c| rgb[c] + direct[c]);
                if state == 0 {
                    break;
                }
                state = (state - 1) & active;
            }
            if let Some((bit, _)) = binding {
                active |= bit;
            }
        }
        for state in 0..N {
            let used = state & active;
            sums[state] = if used == state {
                modulate(color, sums[state].map(|channel| self.compress(channel)))?
            } else {
                sums[used]
            };
        }
        Ok(sums)
    }

    fn relative_to(&self, eye: Vector) -> Self {
        Self {
            primary: self.primary.relative_to(eye),
            shadows: self.shadows,
            additional: self
                .additional
                .iter()
                .map(|light| light.relative_to(eye))
                .collect(),
            ambient: self.ambient,
            shoulder: self.shoulder,
        }
    }

    fn shade(&self, position: Vector, normal: Vector, color: Vector) -> BasicResult<Vector> {
        let direct = self.primary.brightness(position, normal);
        if self.additional.is_empty() && self.primary.color == [1.0; 3] {
            return lit_color(color, self.compress(self.ambient + direct));
        }
        let mut channels = self.primary.color.map(|tint| self.ambient + tint * direct);
        for light in &self.additional {
            let brightness = light.brightness(position, normal);
            for (channel, tint) in channels.iter_mut().zip(light.color) {
                *channel += tint * brightness;
            }
        }
        modulate(color, channels.map(|channel| self.compress(channel)))
    }

    fn compress(&self, brightness: f64) -> f64 {
        if self.shoulder == 1.0 {
            brightness.min(1.0)
        } else if self.shoulder > 0.0 && brightness > self.shoulder {
            let headroom = 1.0 - self.shoulder;
            let excess = brightness - self.shoulder;
            self.shoulder + headroom * (excess / (headroom + excess))
        } else {
            brightness
        }
    }
}

pub(super) struct Pose {
    translation: Vector,
    rotation: [[f64; 2]; 3],
    scale: f64,
}

impl Pose {
    // Subtract the eye before adding the rotated vertex so distant objects
    // retain small details, even when both world coordinates are large.
    pub(super) fn new(pose: [f64; 7], angle_degrees: bool, eye: Vector) -> Self {
        let [tx, ty, tz, rx, ry, rz, scale] = pose;
        let rotation = [rx, ry, rz].map(|angle| {
            let angle = if angle_degrees {
                angle.to_radians()
            } else {
                angle
            };
            [angle.sin(), angle.cos()]
        });
        Self {
            translation: subtract([tx, ty, tz], eye),
            rotation,
            scale,
        }
    }

    fn rotate(&self, [x, y, z]: Vector) -> Vector {
        let [[sx, cx], [sy, cy], [sz, cz]] = self.rotation;
        let (y, z) = (y * cx - z * sx, z * cx + y * sx);
        let (x, z) = (x * cy + z * sy, z * cy - x * sy);
        [x * cz - y * sz, y * cz + x * sz, z]
    }

    pub(super) fn transform(&self, position: Vector) -> BasicResult<Vector> {
        let rotated = self.rotate(position);
        finite_position(std::array::from_fn(|i| {
            rotated[i] * self.scale + self.translation[i]
        }))
    }
}

pub(super) fn finite_position(position: Vector) -> BasicResult<Vector> {
    if position.iter().all(|value| value.is_finite()) {
        Ok(position)
    } else {
        Err(BasicError::new(ErrorCode::InvalidArgument))
    }
}

pub(super) struct ModelScene {
    pose: Pose,
    camera: Camera,
    light: Lighting,
}

impl ModelScene {
    pub(super) fn new(
        pose: [f64; 7],
        camera: Camera,
        light: &Lighting,
        angle_degrees: bool,
    ) -> Self {
        let eye = camera.eye;
        Self {
            pose: Pose::new(pose, angle_degrees, eye),
            camera,
            light: light.relative_to(eye),
        }
    }

    pub(super) fn prepare_point(&self, position: Vector) -> BasicResult<ModelPoint> {
        let relative = self.pose.transform(position)?;
        let view = self.camera.view_position(relative)?;
        let projected = self
            .camera
            .in_range(view[2])
            .then(|| self.camera.project(view));
        Ok(ModelPoint {
            relative,
            position: ModelVertex { view, projected },
        })
    }

    pub(super) fn vertex_color(
        &self,
        position: ModelPoint,
        normal: Vector,
        color: Vector,
    ) -> BasicResult<Vector> {
        if normal.iter().any(|value| !value.is_finite()) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.light
            .shade(position.relative, self.pose.rotate(normal), color)
    }

    pub(super) fn face_color(&self, face: &[ModelPoint], color: Vector) -> BasicResult<Vector> {
        let (center, normal) = Self::face_geometry(face)?;
        self.light.shade(center, normal, color)
    }

    pub(super) fn shadow_views(
        &mut self,
        graphics: &crate::graphics::Graphics,
        maps: &[Option<std::sync::Arc<crate::graphics::LightMap>>; SHADOW_SLOTS],
    ) -> BasicResult<Option<[Option<crate::graphics::LightView>; SHADOW_SLOTS]>> {
        if self.light.shadows.iter().all(Option::is_none) {
            return Ok(None);
        }
        let camera = self.camera;
        let [center, focal] = graphics.mesh_projection(camera.center, camera.focal)?;
        // This is a private copy for one mesh. Compact live projectors and
        // their bindings together, leaving the BASIC slots untouched. E.g.
        // using just slots 3 and 4 still takes the two-light path.
        let mut views = [const { None }; SHADOW_SLOTS];
        let mut count = 0;
        let bindings = std::mem::take(&mut self.light.shadows);
        for (slot, binding) in bindings.into_iter().enumerate() {
            if let Some(binding) = binding {
                let map = maps[slot]
                    .as_ref()
                    .ok_or_else(|| BasicError::new(ErrorCode::InvalidArgument))?;
                if map.is_empty() {
                    continue;
                }
                // Strength is folded into shade_variants before highlight compression.
                let view = crate::graphics::LightView::new(
                    map.clone(),
                    camera.eye,
                    camera.right,
                    camera.up,
                    camera.forward,
                    center,
                    focal,
                    1.0,
                    binding.bias,
                );
                if view.reaches_screen(graphics.width, graphics.height) {
                    self.light.shadows[count] = Some(binding);
                    views[count] = Some(view);
                    count += 1;
                }
            }
        }
        Ok((count != 0).then_some(views))
    }

    pub(super) fn shadow_vertex<const N: usize>(
        &self,
        point: ModelPoint,
        normal: Vector,
        color: Vector,
    ) -> BasicResult<[Vector; N]> {
        if normal.iter().any(|value| !value.is_finite()) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.light
            .shade_variants(point.relative, self.pose.rotate(normal), color)
    }

    pub(super) fn shadow_face<const N: usize>(
        &self,
        face: &[ModelPoint],
        color: Vector,
    ) -> BasicResult<[Vector; N]> {
        let (center, normal) = Self::face_geometry(face)?;
        self.light.shade_variants(center, normal, color)
    }

    fn face_geometry(face: &[ModelPoint]) -> BasicResult<(Vector, Vector)> {
        let origin = face[0].relative;
        let a = subtract(face[1].relative, origin);
        let b = subtract(face[2].relative, origin);
        let mut normal = cross(a, b);
        if let [_, _, _, last] = face {
            let extra = cross(b, subtract(last.relative, origin));
            normal = std::array::from_fn(|i| normal[i] + extra[i]);
        }
        let normal = if normal == [0.0; 3] {
            normal
        } else {
            unit(normal)?
        };
        let center = std::array::from_fn(|i| {
            face.iter().map(|point| point.relative[i]).sum::<f64>() / face.len() as f64
        });
        Ok((center, normal))
    }

    pub(super) fn outside_depth<const N: usize>(&self, face: &[ModelVertex<N>; 3]) -> bool {
        self.camera
            .planes()
            .any(|plane| face.iter().all(|v| !plane.contains(v.view[2])))
    }

    pub(super) fn clip_and_project<const N: usize>(
        &self,
        face: [ModelVertex<N>; 3],
    ) -> [Option<[[f64; N]; 3]>; 3] {
        if let [Some(a), Some(b), Some(c)] = face.map(|vertex| vertex.projected) {
            return [Some([a, b, c]), None, None];
        }
        // All three corners must be outside the same plane. A triangle with
        // no visible corner can still span the entire near-to-far interval.
        if self.outside_depth(&face) {
            return [None; 3];
        }

        // Clipping a convex triangle adds at most one corner per plane.
        let mut contour = [[0.0; N]; 5];
        contour[..3].copy_from_slice(&face.map(|vertex| vertex.view));
        let mut len = 3;
        for plane in self.camera.planes() {
            let mut clipped = [[0.0; N]; 5];
            len = plane.clip(&contour[..len], &mut clipped);
            if len < 3 {
                return [None; 3];
            }
            contour = clipped;
        }
        for point in &mut contour[..len] {
            *point = self.camera.project(*point);
        }
        let [a, b, c, d, e] = contour;
        [
            Some([a, b, c]),
            (len >= 4).then_some([a, c, d]),
            (len == 5).then_some([a, d, e]),
        ]
    }
}

pub(super) fn lit_color(color: Vector, brightness: f64) -> BasicResult<Vector> {
    modulate(color, [brightness; 3])
}

fn modulate(color: Vector, brightness: Vector) -> BasicResult<Vector> {
    if color.iter().any(|value| !(0.0..=255.0).contains(value)) {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    let result = std::array::from_fn(|i| color[i] * brightness[i]);
    if result.iter().any(|value| !value.is_finite()) {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    Ok(result)
}

fn subtract(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn unit([x, y, z]: Vector) -> BasicResult<Vector> {
    let length = x.hypot(y).hypot(z);
    if length == 0.0 || !length.is_finite() {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    Ok([x / length, y / length, z / length])
}
