use crate::{BasicError, BasicResult, ErrorCode};

type Vector = [f64; 3];

#[derive(Clone, Copy)]
pub(super) struct ModelVertex<const N: usize> {
    view: [f64; N],
    projected: Option<[f64; N]>,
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

struct Camera {
    right: Vector,
    up: Vector,
    forward: Vector,
    center: [f64; 2],
    focal: f64,
    near: f64,
}

impl Camera {
    fn new(
        eye: Vector,
        target: Vector,
        center: [f64; 2],
        focal: f64,
        near: f64,
    ) -> BasicResult<Self> {
        let forward = unit(subtract(target, eye))?;
        let right = cross(forward, [0.0, 1.0, 0.0]);
        let right = unit(if right == [0.0; 3] {
            cross(forward, [0.0, 0.0, 1.0])
        } else {
            right
        })?;
        Ok(Self {
            right,
            up: cross(right, forward),
            forward,
            center,
            focal,
            near,
        })
    }

    fn view_position(&self, relative: Vector) -> Vector {
        [
            dot(self.right, relative),
            dot(self.up, relative),
            dot(self.forward, relative),
        ]
    }

    fn project<const N: usize>(&self, mut vertex: [f64; N]) -> [f64; N] {
        let depth = vertex[2];
        vertex[0] = self.center[0] + vertex[0] * self.focal / depth;
        vertex[1] = self.center[1] + vertex[1] * self.focal / depth;
        vertex[2] = 1.0 / depth;
        vertex
    }

    fn intersect_near<const N: usize>(&self, inside: [f64; N], outside: [f64; N]) -> [f64; N] {
        // Take the edge in the same direction whenever two faces share it.
        let span = inside[2] - outside[2];
        let t = if span.is_finite() {
            (inside[2] - self.near) / span
        } else {
            (inside[2] * 0.5 - self.near * 0.5) / (inside[2] * 0.5 - outside[2] * 0.5)
        };
        let mut crossing = std::array::from_fn(|i| inside[i] * (1.0 - t) + outside[i] * t);
        crossing[2] = self.near;
        self.project(crossing)
    }
}

struct Light {
    position: Vector,
    ambient: f64,
    power: f64,
    falloff: f64,
    shoulder: f64,
}

impl Light {
    fn brightness(&self, position: Vector, normal: Vector) -> f64 {
        let brightness = if self.power == 0.0 {
            self.ambient
        } else {
            let to_light = subtract(self.position, position);
            let distance_squared = dot(to_light, to_light);
            let diffuse = if distance_squared == 0.0 {
                0.0
            } else {
                (dot(normal, to_light) / distance_squared.sqrt()).max(0.0)
            };
            self.ambient + self.power * diffuse / (1.0 + self.falloff * distance_squared)
        };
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

pub(super) struct ModelScene {
    translation: Vector,
    rotation: [[f64; 2]; 3],
    scale: f64,
    camera: Camera,
    light: Light,
}

impl ModelScene {
    pub(super) fn new(
        pose: [f64; 7],
        camera: [f64; 8],
        light: [f64; 7],
        angle_degrees: bool,
        center: [f64; 2],
    ) -> BasicResult<Self> {
        let [tx, ty, tz, rx, ry, rz, scale] = pose;
        let [ex, ey, ez, ax, ay, az, focal, near] = camera;
        let [lx, ly, lz, ambient, power, falloff, shoulder] = light;
        let eye = [ex, ey, ez];
        let rotation = [rx, ry, rz].map(|angle| {
            let angle = if angle_degrees {
                angle.to_radians()
            } else {
                angle
            };
            [angle.sin(), angle.cos()]
        });
        Ok(Self {
            translation: subtract([tx, ty, tz], eye),
            rotation,
            scale,
            camera: Camera::new(eye, [ax, ay, az], center, focal, near)?,
            light: Light {
                position: subtract([lx, ly, lz], eye),
                ambient,
                power,
                falloff,
                shoulder,
            },
        })
    }

    fn rotate(&self, [x, y, z]: Vector) -> Vector {
        let [[sx, cx], [sy, cy], [sz, cz]] = self.rotation;
        let (y, z) = (y * cx - z * sx, z * cx + y * sx);
        let (x, z) = (x * cy + z * sy, z * cy - x * sy);
        [x * cz - y * sz, y * cz + x * sz, z]
    }

    pub(super) fn prepare_point(&self, position: Vector) -> BasicResult<ModelPoint> {
        if position.iter().any(|value| !value.is_finite()) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let rotated = self.rotate(position);
        let relative = std::array::from_fn(|i| rotated[i] * self.scale + self.translation[i]);
        let view = self.camera.view_position(relative);
        if view.iter().any(|value| !value.is_finite()) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let projected = (view[2] >= self.camera.near).then(|| self.camera.project(view));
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
        let brightness = self
            .light
            .brightness(position.relative, self.rotate(normal));
        lit_color(color, brightness)
    }

    pub(super) fn face_color(&self, face: &[ModelPoint], color: Vector) -> BasicResult<Vector> {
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
        lit_color(color, self.light.brightness(center, normal))
    }

    pub(super) fn clip_and_project<const N: usize>(
        &self,
        face: [ModelVertex<N>; 3],
    ) -> [Option<[[f64; N]; 3]>; 2] {
        if let [Some(a), Some(b), Some(c)] = face.map(|vertex| vertex.projected) {
            return [Some([a, b, c]), None];
        }

        // A triangle clipped against one plane has at most four corners.
        let mut contour = [[0.0; N]; 4];
        let mut len = 0;
        let mut previous = face[2];
        for current in face {
            if previous.projected.is_some() != current.projected.is_some() {
                let (inside, outside) = if previous.projected.is_some() {
                    (previous.view, current.view)
                } else {
                    (current.view, previous.view)
                };
                // A corner on the plane is already included as an original vertex.
                if inside[2] > self.camera.near {
                    contour[len] = self.camera.intersect_near(inside, outside);
                    len += 1;
                }
            }
            if let Some(projected) = current.projected {
                contour[len] = projected;
                len += 1;
            }
            previous = current;
        }
        let [a, b, c, d] = contour;
        [
            (len >= 3).then_some([a, b, c]),
            (len == 4).then_some([a, c, d]),
        ]
    }
}

pub(super) fn lit_color(color: Vector, brightness: f64) -> BasicResult<Vector> {
    if color.iter().any(|value| !(0.0..=255.0).contains(value)) {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    let result = color.map(|value| value * brightness);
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
