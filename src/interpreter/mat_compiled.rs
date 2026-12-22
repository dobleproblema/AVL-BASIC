//! Cache MAT syntax while retaining its dynamic array/scalar interpretation.
//!
//! MAT arithmetic shares the scalar parser's tokens, precedence and grouping.
//! Array names remain dynamically resolved; scalar calls use the ordinary
//! evaluator, while TRN/INV, MAP and arithmetic operate on whole matrices.
use super::mat_subarrays::CopyReference;
use super::*;
use crate::expr::{compile_mat_expression, SliceSelector};

mod map_affine;

#[derive(Debug, Clone)]
pub(super) struct CompiledMatAssignment {
    operation: CompiledMatOperation,
}

#[derive(Debug, Clone)]
enum CompiledMatOperation {
    Arithmetic {
        target: String,
        expression: CompiledMatExpr,
    },
    NamedMap {
        target: String,
        plan: map_affine::NamedMap,
    },
    Copy {
        left: CopyReference,
        right: CopyReference,
        source: String,
        rhs: String,
    },
}

#[derive(Debug, Clone)]
pub(super) enum CompiledMatExpr {
    Number(f64),
    Name {
        name: String,
        scalar: Expr,
    },
    Negate(Box<Self>),
    Positive(Box<Self>),
    Binary {
        left: Box<Self>,
        right: Box<Self>,
        op: char,
    },
    DivideByName {
        left: Box<Self>,
        right: Box<Self>,
    },
    Hadamard {
        left: Box<Self>,
        right: Box<Self>,
    },
    MatrixFunction {
        name: String,
        args: Vec<Self>,
    },
    Map {
        function: FastNumberFunction,
        array: Box<Self>,
    },
    InvalidMap(ErrorCode),
    ScalarUnary {
        op: UnaryOp,
        expr: Box<Self>,
    },
    ScalarBinary {
        op: BinaryOp,
        left: Box<Self>,
        right: Box<Self>,
    },
    Scalar(Expr),
    ArraySlice {
        name: String,
        selectors: Vec<SliceSelector>,
    },
    Solve(Vec<Self>),
}

impl CompiledMatAssignment {
    pub(super) fn compile(source: &str) -> Option<Self> {
        let equal = find_assignment_equal(source)?;
        let lhs = source[..equal].trim();
        let rhs = source[equal + 1..].trim();
        if let (Some(left), Some(right)) = (CopyReference::parse(lhs), CopyReference::parse(rhs)) {
            if !right.name.starts_with("FN")
                && !right.is_mat_function_call()
                && (left.selectors.is_some() || right.explicit_slice())
            {
                if left.name.ends_with('$')
                    || right.name.ends_with('$')
                    || left.name.starts_with("FN")
                {
                    // Preserve the existing copy path for text arrays and
                    // function destinations, including destination rank.
                    return None;
                }
                return Some(Self {
                    operation: CompiledMatOperation::Copy {
                        left,
                        right,
                        source: source.to_string(),
                        rhs: rhs.to_string(),
                    },
                });
            }
        }
        let target = lhs.to_ascii_uppercase();
        if !is_basic_identifier(&target) {
            return None;
        }
        if matches!(rhs.to_ascii_uppercase().as_str(), "CON" | "ZER" | "IDN") {
            return None;
        }
        let expression = CompiledMatExpr::compile(rhs)?;
        let operation =
            map_affine::NamedMap::compile(&expression).map(|plan| CompiledMatOperation::NamedMap {
                target: target.clone(),
                plan,
            });
        Some(Self {
            operation: operation.unwrap_or(CompiledMatOperation::Arithmetic { target, expression }),
        })
    }
}

impl CompiledMatExpr {
    pub(super) fn compile(source: &str) -> Option<Self> {
        Self::parse(source).ok()
    }

    pub(super) fn parse(source: &str) -> BasicResult<Self> {
        Ok(Self::from_expr(compile_mat_expression(source)?))
    }

    fn is_random_fill(&self) -> bool {
        match self {
            Self::Name { name, .. } => name == "RND",
            Self::Scalar(Expr::ArrayOrCall { name, args, .. }) => name == "RND" && args.is_empty(),
            _ => false,
        }
    }

    fn from_expr(expr: Expr) -> Self {
        match expr {
            Expr::Number(number) => Self::Number(number),
            Expr::ArraySlice { name, selectors } => Self::ArraySlice { name, selectors },
            Expr::Var(name) if !name.starts_with("FN") => Self::Name {
                scalar: Expr::Var(name.clone()),
                name,
            },
            Expr::Unary {
                op: UnaryOp::Minus,
                expr,
            } => Self::Negate(Box::new(Self::from_expr(*expr))),
            Expr::Unary {
                op: UnaryOp::Plus,
                expr,
            } => Self::Positive(Box::new(Self::from_expr(*expr))),
            Expr::Binary {
                op: BinaryOp::Hadamard,
                left,
                right,
            } => Self::Hadamard {
                left: Box::new(Self::from_expr(*left)),
                right: Box::new(Self::from_expr(*right)),
            },
            Expr::Binary { op, left, right }
                if matches!(
                    op,
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Pow
                ) =>
            {
                let op = match op {
                    BinaryOp::Add => '+',
                    BinaryOp::Sub => '-',
                    BinaryOp::Mul => '*',
                    BinaryOp::Div => '/',
                    BinaryOp::Pow => '^',
                    _ => unreachable!(),
                };
                let left = Box::new(Self::from_expr(*left));
                let right = Box::new(Self::from_expr(*right));
                if op == '/' && matches!(right.as_ref(), Self::Name { .. }) {
                    Self::DivideByName { left, right }
                } else {
                    Self::Binary { left, right, op }
                }
            }
            Expr::ArrayOrCall { name, args, .. } if matches!(name.as_str(), "TRN" | "INV") => {
                Self::MatrixFunction {
                    name,
                    args: args.into_iter().map(Self::from_expr).collect(),
                }
            }
            Expr::ArrayOrCall { name, args, .. } if name == "SOLVE" => {
                Self::Solve(args.into_iter().map(Self::from_expr).collect())
            }
            Expr::ArrayOrCall { name, args, .. } if name == "MAP" => {
                let Ok([selector, array]) = <[Expr; 2]>::try_from(args) else {
                    return Self::InvalidMap(ErrorCode::ArgumentMismatch);
                };
                let Expr::Var(name) = selector else {
                    return Self::InvalidMap(ErrorCode::InvalidArgument);
                };
                let Some(function) = FastNumberFunction::from_name(&name) else {
                    return Self::InvalidMap(ErrorCode::InvalidArgument);
                };
                Self::Map {
                    function,
                    array: Box::new(Self::from_expr(array)),
                }
            }
            Expr::Unary { op, expr } => Self::ScalarUnary {
                op,
                expr: Box::new(Self::from_expr(*expr)),
            },
            Expr::Binary { op, left, right } => Self::ScalarBinary {
                op,
                left: Box::new(Self::from_expr(*left)),
                right: Box::new(Self::from_expr(*right)),
            },
            scalar => Self::Scalar(scalar),
        }
    }

    #[inline]
    pub(super) fn eval(&self, interpreter: &mut Interpreter) -> BasicResult<MatExprValue> {
        match self {
            Self::Number(number) => Ok(MatExprValue::Scalar(Value::number(*number))),
            Self::Name { name, scalar } => {
                // A name can become an array after DIM, CLEAR, a function call,
                // or an alias change. Never bind its kind during compilation.
                if let Some(array) = interpreter.array_ref(name) {
                    return Ok(MatExprValue::Matrix(array.clone()));
                }
                Self::eval_scalar_value(interpreter, scalar)
            }
            Self::Negate(inner) => {
                let value = inner.eval(interpreter)?;
                interpreter.mat_unary_minus(value)
            }
            Self::Positive(inner) => {
                let value = inner.eval(interpreter)?;
                match &value {
                    MatExprValue::Matrix(array) if array.is_string() => {
                        Err(interpreter.err(ErrorCode::ForbiddenExpression))
                    }
                    // Scalar unary plus preserves the value, including text,
                    // just as it does inside ordinary function arguments.
                    _ => Ok(value),
                }
            }
            Self::Binary { left, right, op } => {
                // Only plain array names can both be borrowed. All other
                // expressions retain the left snapshot across RHS effects.
                if let ('*', Self::Name { name: a, .. }, Self::Name { name: b, .. }) =
                    (*op, left.as_ref(), right.as_ref())
                {
                    if let (Some(a), Some(b)) = (interpreter.array_ref(a), interpreter.array_ref(b))
                    {
                        if !a.is_string() && !b.is_string() {
                            return interpreter.mat_matrix_multiply(a, b);
                        }
                    }
                }
                let mut left = left.eval(interpreter)?;
                // Preserve scalar conversion errors before RHS effects without
                // interpreting a matrix operand as a scalar.
                if let MatExprValue::Scalar(value) = &left {
                    if *op != '+' {
                        value
                            .as_number()
                            .map_err(|error| interpreter.with_current_line(error))?;
                    }
                }
                if matches!(op, '+' | '-') {
                    if let MatExprValue::Matrix(array) = &mut left {
                        let applied = if *op == '+' {
                            right.apply_named_numeric_rhs(interpreter, array, |a, b| a + b)?
                        } else {
                            right.apply_named_numeric_rhs(interpreter, array, |a, b| a - b)?
                        };
                        if applied {
                            return Ok(left);
                        }
                    }
                }
                let right = right.eval(interpreter)?;
                interpreter.mat_binary(left, right, *op)
            }
            extended => extended.eval_extended(interpreter),
        }
    }

    #[inline]
    fn apply_named_numeric_rhs(
        &self,
        interpreter: &Interpreter,
        left: &mut ArrayValue,
        operation: impl Fn(f64, f64) -> f64,
    ) -> BasicResult<bool> {
        // Resolve the name after evaluating the left operand and its effects.
        let Self::Name { name, .. } = self else {
            return Ok(false);
        };
        let Some(right) = interpreter.array_ref(name) else {
            return Ok(false);
        };
        if left.dims != right.dims {
            return Ok(false);
        }
        let (ArrayData::Number(left_values), ArrayData::Number(right_values)) =
            (&mut left.data, &right.data)
        else {
            return Ok(false);
        };
        interpreter.validate_mat_elementwise_shapes(&left.dims, &right.dims)?;
        for (a, &b) in left_values.iter_mut().zip(right_values) {
            *a = operation(*a, b);
        }
        Ok(true)
    }

    fn transpose_named_matrix(
        interpreter: &Interpreter,
        array: &ArrayValue,
    ) -> BasicResult<MatExprValue> {
        if let Some(result) = mat_transpose::try_transpose(array, interpreter.mat_base) {
            return result
                .map(MatExprValue::Matrix)
                .map_err(|error| interpreter.with_current_line(error));
        }
        Self::transpose_compact_matrix(interpreter, interpreter.array_to_numeric_matrix(array)?)
    }

    fn transpose_owned_matrix(
        interpreter: &Interpreter,
        array: ArrayValue,
    ) -> BasicResult<MatExprValue> {
        if let Some(result) = mat_transpose::try_transpose(&array, interpreter.mat_base) {
            return result
                .map(MatExprValue::Matrix)
                .map_err(|error| interpreter.with_current_line(error));
        }
        Self::transpose_compact_matrix(
            interpreter,
            interpreter.owned_array_to_numeric_matrix(array)?,
        )
    }

    fn transpose_compact_matrix(
        interpreter: &Interpreter,
        mut matrix: NumericMatrix,
    ) -> BasicResult<MatExprValue> {
        let out = if matrix.rows == matrix.cols {
            let size = matrix.rows;
            for r in 0..size {
                for c in r + 1..size {
                    matrix.data.swap(r * size + c, c * size + r);
                }
            }
            matrix.data
        } else if matrix.rows == 1 || matrix.cols == 1 {
            // A row or column keeps its compact element order.
            matrix.data
        } else {
            let mut out = checked_zeroed_numeric_buffer(matrix.rows, matrix.cols)
                .map_err(|error| interpreter.with_current_line(error))?;
            for r in 0..matrix.rows {
                for c in 0..matrix.cols {
                    out[c * matrix.rows + r] = matrix.data[r * matrix.cols + c];
                }
            }
            out
        };
        ArrayValue::from_numeric_matrix("", interpreter.mat_base, matrix.cols, matrix.rows, out)
            .map(MatExprValue::Matrix)
            .map_err(|error| interpreter.with_current_line(error))
    }

    // Keep ordinary fills, copies and arithmetic independent of the stack and
    // code size needed by structural functions and less common scalar nodes.
    #[inline(never)]
    fn eval_extended(&self, interpreter: &mut Interpreter) -> BasicResult<MatExprValue> {
        match self {
            Self::DivideByName { left, right } => {
                let left = left.eval(interpreter)?;
                if let MatExprValue::Scalar(value) = &left {
                    value
                        .as_number()
                        .map_err(|error| interpreter.with_current_line(error))?;
                }
                let Self::Name { name, scalar } = right.as_ref() else {
                    unreachable!("named division requires a name on the right");
                };
                // Resolve the divisor after taking the left snapshot and
                // running any left-side effects. The array kernel only reads
                // the divisor while writing into the owned numerator.
                let right = if let Some(divisor) = interpreter.array_ref(name) {
                    if let MatExprValue::Matrix(numerator) = left {
                        return interpreter.mat_divide_arrays(numerator, divisor);
                    }
                    MatExprValue::Matrix(divisor.clone())
                } else {
                    Self::eval_scalar_value(interpreter, scalar)?
                };
                interpreter.mat_binary(left, right, '/')
            }
            Self::Hadamard { left, right } => {
                let mut left = left.eval_numeric_array(interpreter)?;
                if right.apply_named_numeric_rhs(interpreter, &mut left, |a, b| a * b)? {
                    return Ok(MatExprValue::Matrix(left));
                }
                let right = right.eval_numeric_array(interpreter)?;
                interpreter.mat_numeric_elementwise(left, right, |a, b| a * b)
            }
            Self::Map { function, array } => {
                let mut array = array.eval_numeric_array(interpreter)?;
                let ArrayData::Number(values) = &mut array.data else {
                    unreachable!("numeric array required by MAP");
                };
                let degrees = interpreter.angle_degrees;
                let apply = |cells: &mut [f64]| -> BasicResult<()> {
                    for value in cells {
                        *value = eval_fast_number_function(*function, *value, degrees)?;
                    }
                    Ok(())
                };
                match (interpreter.mat_base, array.dims.as_slice()) {
                    (0, [_] | [_, _]) => apply(values)?,
                    (1, [_]) => apply(&mut values[1..])?,
                    (1, [_, cols]) => {
                        for row in values.chunks_exact_mut(cols + 1).skip(1) {
                            apply(&mut row[1..])?;
                        }
                    }
                    _ => return Err(interpreter.err(ErrorCode::InvalidDimensions)),
                }
                Ok(MatExprValue::Matrix(array))
            }
            Self::InvalidMap(code) => Err(interpreter.err(*code)),
            Self::MatrixFunction { name, args } => {
                if args.len() != 1 {
                    return Err(interpreter.err(ErrorCode::ArgumentMismatch));
                }
                if name == "TRN" {
                    if let Self::Name { name, .. } = &args[0] {
                        if let Some(array) = interpreter.array_ref(name) {
                            return Self::transpose_named_matrix(interpreter, array);
                        }
                    }
                }
                let value = args[0].eval(interpreter)?;
                if name == "TRN" {
                    return match value {
                        MatExprValue::Matrix(array) => {
                            Self::transpose_owned_matrix(interpreter, array)
                        }
                        MatExprValue::Scalar(_) => {
                            Err(interpreter.err(ErrorCode::ForbiddenExpression))
                        }
                    };
                }
                // INV preserves the inactive border. Save it from the evaluated
                // snapshot before compacting the active block.
                enum InverseBorder {
                    Vector(f64),
                    Matrix { stride: usize, values: Vec<f64> },
                }
                let inactive_border = if name == "INV" && interpreter.mat_base == 1 {
                    match &value {
                        MatExprValue::Matrix(ArrayValue {
                            dims,
                            data: ArrayData::Number(values),
                            ..
                        }) => match dims.as_slice() {
                            [1] => Some(InverseBorder::Vector(values[0])),
                            [rows, cols] => {
                                let stride = cols + 1;
                                let mut border = Vec::with_capacity(stride + rows);
                                border.extend_from_slice(&values[..stride]);
                                for row in 1..=*rows {
                                    border.push(values[row * stride]);
                                }
                                Some(InverseBorder::Matrix {
                                    stride,
                                    values: border,
                                })
                            }
                            _ => None,
                        },
                        _ => None,
                    }
                } else {
                    None
                };
                let matrix = interpreter.mat_value_to_numeric_matrix(value)?;
                if name == "INV" {
                    let mut inverse = interpreter.invert_numeric_matrix(matrix)?;
                    if let Some(border) = inactive_border {
                        let ArrayData::Number(values) = &mut inverse.data else {
                            unreachable!();
                        };
                        match border {
                            // V(0) belongs to row 0 of the implicit column 1.
                            InverseBorder::Vector(zero) => values[1] = zero,
                            InverseBorder::Matrix {
                                stride,
                                values: border,
                            } => {
                                values[..stride].copy_from_slice(&border[..stride]);
                                for (offset, value) in border[stride..].iter().enumerate() {
                                    values[(offset + 1) * stride] = *value;
                                }
                            }
                        }
                    }
                    return Ok(MatExprValue::Matrix(inverse));
                }
                Self::transpose_compact_matrix(interpreter, matrix)
            }
            Self::ScalarUnary { op, expr } => {
                let value = expr.eval(interpreter)?;
                let MatExprValue::Scalar(value) = value else {
                    return Err(interpreter.err(ErrorCode::ForbiddenExpression));
                };
                let expression = Expr::Unary {
                    op: *op,
                    expr: Box::new(value_as_expr(value)),
                };
                eval_compiled(interpreter, &expression)
                    .map(MatExprValue::Scalar)
                    .map_err(|error| interpreter.with_current_line(error))
            }
            Self::ScalarBinary { op, left, right } => {
                let MatExprValue::Scalar(left) = left.eval(interpreter)? else {
                    return Err(interpreter.err(ErrorCode::ForbiddenExpression));
                };
                // Numeric scalar operators validate the left operand before
                // evaluating the right one. Preserve that error/effect order;
                // comparisons instead accept both numbers and text.
                if matches!(
                    op,
                    BinaryOp::IntDiv | BinaryOp::Mod | BinaryOp::And | BinaryOp::Xor | BinaryOp::Or
                ) {
                    left.as_number()
                        .map_err(|error| interpreter.with_current_line(error))?;
                }
                let MatExprValue::Scalar(right) = right.eval(interpreter)? else {
                    return Err(interpreter.err(ErrorCode::ForbiddenExpression));
                };
                let expression = Expr::Binary {
                    op: *op,
                    left: Box::new(value_as_expr(left)),
                    right: Box::new(value_as_expr(right)),
                };
                eval_compiled(interpreter, &expression)
                    .map(MatExprValue::Scalar)
                    .map_err(|error| interpreter.with_current_line(error))
            }
            Self::Scalar(scalar) => Self::eval_scalar_value(interpreter, scalar),
            Self::ArraySlice { name, selectors } => interpreter
                .eval_mat_array_slice(name, selectors)
                .map(MatExprValue::Matrix),
            Self::Solve(args) => {
                let [coefficients, rhs] = args.as_slice() else {
                    return Err(interpreter.err(ErrorCode::ArgumentMismatch));
                };
                let coefficients = coefficients.eval_numeric_array(interpreter)?;
                let rhs = rhs.eval_numeric_array(interpreter)?;
                interpreter
                    .solve_mat_arrays(coefficients, rhs)
                    .map(MatExprValue::Matrix)
            }
            _ => unreachable!("ordinary MAT nodes are evaluated by the inline path"),
        }
    }

    #[inline]
    fn eval_scalar_value(
        interpreter: &mut Interpreter,
        scalar: &Expr,
    ) -> BasicResult<MatExprValue> {
        match eval_compiled(interpreter, scalar)
            .map_err(|error| interpreter.with_current_line(error))?
        {
            Value::ArrayRef(name) => interpreter
                .array_ref(&name)
                .cloned()
                .map(MatExprValue::Matrix)
                .ok_or_else(|| interpreter.err(ErrorCode::Undefined)),
            value => Ok(MatExprValue::Scalar(value)),
        }
    }

    fn eval_numeric_array(&self, interpreter: &mut Interpreter) -> BasicResult<ArrayValue> {
        match self.eval(interpreter)? {
            MatExprValue::Matrix(array) if !array.is_string() => Ok(array),
            _ => Err(interpreter.err(ErrorCode::ForbiddenExpression)),
        }
    }
}

fn value_as_expr(value: Value) -> Expr {
    match value {
        Value::Number(number) => Expr::Number(number),
        Value::Str(text) => Expr::Str(text),
        Value::ArrayRef(_) => unreachable!("MAT resolves array references before scalar operators"),
    }
}

impl ArrayVariables {
    fn copy_numeric_array(&mut self, to: &str, from: &str) -> bool {
        let (Some(&dst), Some(&src)) = (self.names.get(to), self.names.get(from)) else {
            return false;
        };
        let Ok([Some(dst), Some(src)]) = self.slots.get_disjoint_mut([dst, src]) else {
            return false;
        };
        if src.dims != dst.dims || !(1..=2).contains(&src.dims.len()) {
            return false;
        }
        let ArrayData::Number(input) = &src.data else {
            return false;
        };
        if dst.is_string() || dst.data_len() != input.len() {
            return false;
        }
        dst.remember_debug_array_before();
        let ArrayData::Number(out) = &mut dst.data else {
            return false;
        };
        out.copy_from_slice(input);
        dst.clear_debug_write();
        true
    }
}

impl Interpreter {
    #[inline(never)]
    pub(super) fn execute_compiled_mat_assignment(
        &mut self,
        compiled: &CompiledMatAssignment,
    ) -> BasicResult<()> {
        if let CompiledMatOperation::NamedMap { target, plan } = &compiled.operation {
            return self.execute_named_map(target, plan);
        }
        let CompiledMatOperation::Arithmetic { target, expression } = &compiled.operation else {
            let CompiledMatOperation::Copy {
                left,
                right,
                source,
                rhs,
            } = &compiled.operation
            else {
                unreachable!();
            };
            // Bare destinations only select the copy grammar while their RHS
            // name is an array. Preserve the legacy error/autodimension path
            // when that binding is absent, even after this plan was cached.
            if left.selectors.is_none() && !self.array_exists(&right.name) {
                return self.execute_mat_assignment(source);
            }
            return self.execute_mat_subarray_copy_refs(left, right, rhs);
        };
        let target_key = self.array_lookup_key(target);
        // This implicit declaration precedes RHS evaluation in the ordinary
        // MAT path, including when the expression later fails.
        if !self.arrays.contains_key(target_key.as_ref()) {
            self.arrays.insert(
                target_key.to_string(),
                ArrayValue::new(target_key.as_ref(), vec![10]),
            );
        }
        self.execute_mat_arithmetic(target, target_key, expression)
    }

    pub(super) fn try_execute_named_map(
        &mut self,
        target: &str,
        expression: &CompiledMatExpr,
    ) -> Option<BasicResult<()>> {
        let plan = map_affine::NamedMap::compile(expression)?;
        Some(self.execute_named_map(target, &plan))
    }

    #[inline]
    pub(super) fn execute_mat_arithmetic(
        &mut self,
        target: &str,
        target_key: Cow<'_, str>,
        expression: &CompiledMatExpr,
    ) -> BasicResult<()> {
        // Whole numeric assignments often restore a large depth buffer.
        // Reuse storage when the ordinary clone would replace it with an
        // array of exactly the same shape. Aliases still resolve at runtime.
        if let CompiledMatExpr::Name { name, .. } = expression {
            let source_key = self.array_lookup_key(name);
            if self
                .arrays
                .copy_numeric_array(target_key.as_ref(), source_key.as_ref())
            {
                self.return_array_for_active_function(target);
                return Ok(());
            }
        }
        if expression.is_random_fill() {
            self.mat_random_fill(target_key.as_ref())?;
            self.return_array_for_active_function(target);
            return Ok(());
        }
        let value = expression
            .eval(self)
            .map_err(|error| self.with_current_line(error))?;
        self.finish_mat_assignment(target, target_key, value)
    }

    #[inline]
    pub(super) fn finish_mat_assignment(
        &mut self,
        target: &str,
        target_key: Cow<'_, str>,
        value: MatExprValue,
    ) -> BasicResult<()> {
        match value {
            MatExprValue::Scalar(value) => {
                self.mat_fill_array(target_key.as_ref(), value)?;
                self.return_array_for_active_function(target);
                Ok(())
            }
            MatExprValue::Matrix(mut matrix) => {
                if matrix.dims.is_empty()
                    || (matrix.dims.len() > 2
                        && !self
                            .active_function_name()
                            .is_some_and(|name| name.eq_ignore_ascii_case(target)))
                {
                    return Err(self.err(ErrorCode::InvalidDimensions));
                }
                if matrix.is_string()
                    != self
                        .arrays
                        .get(target_key.as_ref())
                        .map(|array| array.is_string())
                        .unwrap_or_else(|| target.ends_with('$'))
                {
                    return Err(self.err(ErrorCode::TypeMismatch));
                }
                matrix.clear_debug_write();
                self.arrays.insert(target_key.into_owned(), matrix);
                self.return_array_for_active_function(target);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod repeated_copy_tests {
    use super::*;

    #[test]
    fn numeric_copy_reuses_storage_and_keeps_distinct_bindings() {
        let mut arrays = ArrayVariables::default();
        let mut source = ArrayValue::new("A", vec![2, 2]);
        let ArrayData::Number(input) = &mut source.data else {
            unreachable!()
        };
        input[0] = -0.;
        input[4] = f64::from_bits(0x7ff8_0000_0000_0042);
        input[8] = 42.;
        let mut dst = ArrayValue::new("D", vec![2, 2]);
        dst.debug_binding_id.set(73);
        dst.remember_debug_write("D", &[1, 1]);
        let ArrayData::Number(out) = &dst.data else {
            unreachable!()
        };
        let storage = out.as_ptr();
        arrays.insert("D".into(), dst);
        arrays.insert("A".into(), source);
        arrays.insert("B".into(), ArrayValue::new("B", vec![8]));
        arrays.insert("C$".into(), ArrayValue::new("C$", vec![2, 2]));
        assert!(!arrays.copy_numeric_array("D", "D"));
        assert!(!arrays.copy_numeric_array("D", "B"));
        assert!(!arrays.copy_numeric_array("D", "C$"));
        assert!(!arrays.copy_numeric_array("D", "MISSING"));
        assert!(arrays.copy_numeric_array("D", "A"));
        let dst = arrays.get("D").unwrap();
        assert_eq!(dst.debug_binding_id.get(), 73);
        assert!(dst.last_debug_write.is_none());
        let ArrayData::Number(out) = &dst.data else {
            unreachable!()
        };
        assert_eq!(storage, out.as_ptr());
        let ArrayData::Number(input) = &arrays.get("A").unwrap().data else {
            unreachable!()
        };
        assert_ne!(input.as_ptr(), out.as_ptr());
        assert!(input
            .iter()
            .zip(out)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}
