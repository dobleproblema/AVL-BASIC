use super::*;
use crate::graphics::resolve_color_number;

#[derive(Debug, Clone)]
pub(in crate::interpreter) enum CompiledMeshEffect {
    Id(Option<CompiledNumberExpr>),
    Fog(Option<[CompiledNumberExpr; 3]>),
}

impl CompiledMeshEffect {
    pub(in crate::interpreter) fn compile(keyword: &str, source: &str) -> BasicResult<Self> {
        let off = source.eq_ignore_ascii_case("OFF");
        let args = split_arguments(source);
        if args.iter().any(|arg| arg.trim().is_empty()) {
            return Err(BasicError::new(ErrorCode::ArgumentMismatch));
        }
        match (keyword, args.as_slice()) {
            ("MESHID", [_]) if off => Ok(Self::Id(None)),
            ("MESHID", [id]) => Ok(Self::Id(Some(compile_number_expression(id.trim())?))),
            ("MESHFOG", [_]) if off => Ok(Self::Fog(None)),
            ("MESHFOG", [color, start, end]) => Ok(Self::Fog(Some([
                compile_number_expression(color.trim())?,
                compile_number_expression(start.trim())?,
                compile_number_expression(end.trim())?,
            ]))),
            _ => Err(BasicError::new(ErrorCode::ArgumentMismatch)),
        }
    }
}

impl Interpreter {
    pub(in crate::interpreter) fn execute_compiled_mesh_effect(
        &mut self,
        effect: &CompiledMeshEffect,
    ) -> BasicResult<()> {
        self.update_mesh_effect(effect)
            .map_err(|error| self.with_current_line(error))
    }

    fn update_mesh_effect(&mut self, effect: &CompiledMeshEffect) -> BasicResult<()> {
        match effect {
            CompiledMeshEffect::Id(None) => self.graphics.set_mesh_id(None),
            CompiledMeshEffect::Id(Some(id)) => {
                let id = id.eval(self)?;
                if id.fract() != 0.0 || !(0.0..=u32::MAX as f64).contains(&id) {
                    return Err(BasicError::new(ErrorCode::InvalidArgument));
                }
                self.graphics.set_mesh_id(Some(id as u32));
            }
            CompiledMeshEffect::Fog(None) => self.graphics.set_mesh_fog(None),
            CompiledMeshEffect::Fog(Some([color, start, end])) => {
                let color = resolve_color_number(color_number_from_number(color.eval(self)?)?);
                let start = start.eval(self)?;
                let end = end.eval(self)?;
                if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
                    return Err(BasicError::new(ErrorCode::InvalidArgument));
                }
                self.graphics.set_mesh_fog(Some((color, start, end)));
            }
        }
        Ok(())
    }
}
