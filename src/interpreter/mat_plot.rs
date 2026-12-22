//! MAT PLOT reads the active block directly. Neither input is copied into
//! an expression temporary, and the palette is resolved once per command.
use super::*;
use crate::graphics::resolve_color_number;

#[derive(Debug, Clone)]
pub(super) struct CompiledMatPlot {
    matrix: String,
    palette: String,
    values: Box<[CompiledNumberExpr]>,
}

impl CompiledMatPlot {
    pub(super) fn compile(source: &str) -> BasicResult<Self> {
        let parts = split_arguments(source);
        if !matches!(parts.len(), 6 | 8) || parts.iter().any(|s| s.trim().is_empty()) {
            return Err(BasicError::new(ErrorCode::ArgumentMismatch));
        }
        let name = |text: &str| {
            let text = text.trim();
            if !is_basic_identifier(text) {
                return Err(BasicError::new(ErrorCode::Syntax));
            }
            if text.ends_with('$') {
                return Err(BasicError::new(ErrorCode::TypeMismatch));
            }
            Ok(text.to_ascii_uppercase())
        };
        Ok(Self {
            matrix: name(&parts[0])?,
            palette: name(&parts[1])?,
            values: parts[2..]
                .iter()
                .map(|part| compile_number_expression(part))
                .collect::<BasicResult<_>>()?,
        })
    }
}

impl Interpreter {
    pub(super) fn execute_mat_plot(&mut self, plot: &CompiledMatPlot) -> BasicResult<()> {
        self.draw_mat_plot(plot)
            .map_err(|error| self.with_current_line(error))?;
        self.refresh_graphics_window()
    }

    fn draw_mat_plot(&mut self, plot: &CompiledMatPlot) -> BasicResult<()> {
        // A function in a coordinate or range can resize either array,
        // change its binding or switch MAT BASE. Resolve the storage last.
        let mut args = [0.; 6];
        for (slot, expression) in args.iter_mut().zip(&plot.values) {
            *slot = expression.eval(self)?;
        }
        let [x, y, width, height, low, high] = args;
        let limits = (plot.values.len() == 6).then_some([low, high]);
        let base = self.mat_base as usize;
        let array = |name: &str| {
            let key = self.array_aliases.get(name).map_or(name, String::as_str);
            let a = self
                .arrays
                .get(key)
                .ok_or_else(|| BasicError::new(ErrorCode::Undefined))?;
            let ArrayData::Number(values) = &a.data else {
                return Err(BasicError::new(ErrorCode::TypeMismatch));
            };
            if a.dims.iter().any(|&bound| bound < base) {
                return Err(BasicError::new(ErrorCode::InvalidDimensions));
            }
            Ok((a.dims.as_slice(), values.as_slice()))
        };
        let ([xmax, ymax], data) = array(&plot.matrix)? else {
            return Err(self.err(ErrorCode::InvalidDimensions));
        };
        let ([_], colors) = array(&plot.palette)? else {
            return Err(self.err(ErrorCode::InvalidDimensions));
        };
        let palette = colors[base..]
            .iter()
            .map(|&n| color_number_from_number(n).map(resolve_color_number))
            .collect::<BasicResult<Vec<_>>>()?;
        self.graphics.plot_matrix(
            data,
            [*xmax, *ymax],
            base,
            &palette,
            [x, y, width, height],
            limits,
        )
    }
}
