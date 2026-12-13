use super::*;
use crate::graphics::resolve_color_number;
use model::{Light, Lighting};

#[derive(Debug, Default)]
pub(in crate::interpreter) struct ActiveMeshScene {
    pub(super) pose: Option<[f64; 7]>,
    pub(super) camera: Option<[f64; 9]>,
    pub(super) light: Option<Lighting>,
    pub(super) shadow_scale: Option<f64>,
}

impl ActiveMeshScene {
    fn set(&mut self, kind: MeshSettingsKind, values: &[f64]) -> BasicResult<()> {
        let invalid = || BasicError::new(ErrorCode::InvalidArgument);
        if values.iter().any(|value| !value.is_finite()) {
            return Err(invalid());
        }
        let xyz = [values[0], values[1], values[2]];
        match kind {
            MeshSettingsKind::Pose => {
                let mut pose = [0.0; 7];
                pose[6] = 1.0;
                pose[..values.len()].copy_from_slice(values);
                if pose[6] <= 0.0 {
                    return Err(invalid());
                }
                self.pose = Some(pose);
            }
            MeshSettingsKind::Camera => {
                let mut camera = [0.0; 9];
                camera[7] = 0.1;
                camera[..values.len()].copy_from_slice(values);
                if camera[..3] == camera[3..6]
                    || camera[6] <= 0.0
                    || camera[7] <= 0.0
                    || (values.len() == 9 && camera[8] <= camera[7])
                {
                    return Err(invalid());
                }
                self.camera = Some(camera);
            }
            MeshSettingsKind::Light => {
                let highlights = values.get(6).copied().unwrap_or(0.0);
                if !(0.0..=1.0).contains(&highlights) || values[3] < 0.0 {
                    return Err(invalid());
                }
                let primary = Light::point(xyz, values[4], values[5], light_color(values.get(7))?)?;
                self.light = Some(Lighting::new(primary, values[3], highlights));
            }
            MeshSettingsKind::AddLight | MeshSettingsKind::Sun => {
                let light = match kind {
                    MeshSettingsKind::AddLight => {
                        Light::point(xyz, values[3], values[4], light_color(values.get(5))?)?
                    }
                    _ => Light::sun(xyz, values[3], light_color(values.get(4))?)?,
                };
                self.light
                    .as_mut()
                    .ok_or_else(|| invalid().with_detail("Set MESHLIGHT before adding lights."))?
                    .add(light);
            }
        }
        Ok(())
    }
}

fn light_color(value: Option<&f64>) -> BasicResult<[f64; 3]> {
    let Some(&value) = value else {
        return Ok([1.0; 3]);
    };
    let rgb = resolve_color_number(color_number_from_number(value)?);
    Ok([16, 8, 0].map(|shift| f64::from((rgb >> shift) & 255u32) / 255.0))
}

#[derive(Debug, Clone, Copy)]
pub(in crate::interpreter) enum MeshSettingsKind {
    Pose,
    Camera,
    Light,
    AddLight,
    Sun,
}

impl MeshSettingsKind {
    fn parameter_count(self) -> std::ops::RangeInclusive<usize> {
        match self {
            Self::Pose => 6..=7,
            Self::Camera => 7..=9,
            Self::Light => 6..=8,
            Self::AddLight => 5..=6,
            Self::Sun => 4..=5,
        }
    }
}

// Shared by the parser and the editor. ADD and SUN remain ordinary names
// in the first coordinate, including expressions such as SUN * 2.
pub(crate) fn mesh_light_modifier(args: &str) -> bool {
    parse_light_modifier(args).is_some()
}

fn parse_light_modifier(source: &str) -> Option<(MeshSettingsKind, &str)> {
    let (word, rest) = source.split_once(char::is_whitespace)?;
    let kind = if word.eq_ignore_ascii_case("ADD") {
        MeshSettingsKind::AddLight
    } else if word.eq_ignore_ascii_case("SUN") {
        MeshSettingsKind::Sun
    } else {
        return None;
    };
    let rest = rest.trim_start();
    let first = rest.chars().next()?;
    let token = rest
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .next()?;
    if ",*/\\^=<>".contains(first)
        || ["MOD", "AND", "OR", "XOR"]
            .iter()
            .any(|op| token.eq_ignore_ascii_case(op))
    {
        return None;
    }
    if matches!(first, '-' | '+' | '(') {
        // Only ADD with a color and a six-argument base light overlap.
        // In that case ADD -1 means an extra light, ADD - 1 a subtraction.
        let count = split_arguments(source).len();
        if count > *kind.parameter_count().end()
            || (count == 6 && first != '(' && rest[1..].starts_with(char::is_whitespace))
        {
            return None;
        }
    }
    Some((kind, rest))
}

#[derive(Debug, Clone)]
pub(in crate::interpreter) struct CompiledMeshSettings {
    kind: MeshSettingsKind,
    values: Box<[CompiledNumberExpr]>,
}

impl CompiledMeshSettings {
    pub(in crate::interpreter) fn compile(
        kind: MeshSettingsKind,
        source: &str,
    ) -> BasicResult<Self> {
        let (kind, source) = match kind {
            MeshSettingsKind::Light => parse_light_modifier(source).unwrap_or((kind, source)),
            _ => (kind, source),
        };
        let values = split_arguments(source);
        if !kind.parameter_count().contains(&values.len())
            || values.iter().any(|value| value.trim().is_empty())
        {
            return Err(BasicError::new(ErrorCode::ArgumentMismatch));
        }
        Ok(Self {
            kind,
            values: values
                .iter()
                .map(|value| compile_number_expression(value.trim()))
                .collect::<BasicResult<_>>()?,
        })
    }
}

impl Interpreter {
    pub(in crate::interpreter) fn execute_compiled_mesh_settings(
        &mut self,
        compiled: &CompiledMeshSettings,
    ) -> BasicResult<()> {
        self.update_mesh_settings(compiled)
            .map_err(|error| self.with_current_line(error))
    }

    fn update_mesh_settings(&mut self, compiled: &CompiledMeshSettings) -> BasicResult<()> {
        // Evaluate and validate the entire setting before replacing it.
        let mut values = [0.0; 9];
        for (value, expr) in values.iter_mut().zip(&compiled.values) {
            *value = expr.eval(self)?;
        }

        self.active_mesh_scene
            .set(compiled.kind, &values[..compiled.values.len()])
    }
}
