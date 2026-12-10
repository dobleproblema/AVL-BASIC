use super::*;

#[derive(Debug, Default)]
pub(in crate::interpreter) struct ActiveMeshScene {
    pose: Option<[f64; 7]>,
    camera: Option<[f64; 8]>,
    light: Option<[f64; 7]>,
}

impl ActiveMeshScene {
    pub(super) fn model_scene(
        &self,
        angle_degrees: bool,
        center: [f64; 2],
    ) -> BasicResult<model::ModelScene> {
        let missing = |message| BasicError::new(ErrorCode::InvalidArgument).with_detail(message);
        model::ModelScene::new(
            self.pose
                .ok_or_else(|| missing("SCENE requires MESHPOSE."))?,
            self.camera
                .ok_or_else(|| missing("SCENE requires MESHCAMERA."))?,
            self.light
                .ok_or_else(|| missing("SCENE requires MESHLIGHT."))?,
            angle_degrees,
            center,
        )
    }

    fn set(&mut self, kind: MeshSettingsKind, values: [f64; 8]) {
        let [a, b, c, d, e, f, g, _] = values;
        match kind {
            MeshSettingsKind::Pose => self.pose = Some([a, b, c, d, e, f, g]),
            MeshSettingsKind::Camera => self.camera = Some(values),
            MeshSettingsKind::Light => self.light = Some([a, b, c, d, e, f, g]),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(in crate::interpreter) enum MeshSettingsKind {
    Pose,
    Camera,
    Light,
}

impl MeshSettingsKind {
    fn parameter_count(self) -> usize {
        match self {
            Self::Pose | Self::Light => 7,
            Self::Camera => 8,
        }
    }

    fn default_last_parameter(self) -> f64 {
        match self {
            Self::Pose => 1.0,
            Self::Camera => 0.1,
            Self::Light => 0.0,
        }
    }

    fn validate(self, values: &[f64]) -> BasicResult<()> {
        let valid = match self {
            Self::Pose => values[6] > 0.0,
            Self::Camera => values[..3] != values[3..6] && values[6] > 0.0 && values[7] > 0.0,
            Self::Light => {
                values[3..6].iter().all(|value| *value >= 0.0) && (0.0..=1.0).contains(&values[6])
            }
        };
        if !valid || values.iter().any(|value| !value.is_finite()) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok(())
    }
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
        let values = split_arguments(source);
        let count = kind.parameter_count();
        if !(count - 1..=count).contains(&values.len())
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
        let count = compiled.kind.parameter_count();
        let mut values = [0.0; 8];
        values[count - 1] = compiled.kind.default_last_parameter();
        for (value, expr) in values.iter_mut().zip(&compiled.values) {
            *value = expr.eval(self)?;
        }

        compiled.kind.validate(&values[..count])?;
        self.active_mesh_scene.set(compiled.kind, values);
        Ok(())
    }
}
