//! Matrix products read the active cells of both operands until the new result is ready.
use super::*;
use std::ops::Range;

/// The first cell is active. The stride may include an inactive BASE 1 column
/// or the unused part of a larger matrix when multiplying a rectangular block.
#[derive(Clone, Copy)]
pub(super) struct Matrix<'a> {
    pub(super) data: &'a [f64],
    pub(super) rows: usize,
    pub(super) cols: usize,
    pub(super) stride: usize,
}

impl<'a> Matrix<'a> {
    pub(super) fn dense(data: &'a [f64], rows: usize, cols: usize) -> Self {
        Self {
            data,
            rows,
            cols,
            stride: cols,
        }
    }

    fn from_array(array: &'a ArrayValue, base: usize) -> BasicResult<Self> {
        let ArrayData::Number(values) = &array.data else {
            return Err(BasicError::new(ErrorCode::ForbiddenExpression));
        };
        match array.dims.as_slice() {
            [r] => Ok(Self::dense(&values[base..], r + 1 - base, 1)),
            [r, c] => {
                let (rows, cols, stride) = (r + 1 - base, c + 1 - base, c + 1);
                let data = if rows == 0 || cols == 0 {
                    &[][..]
                } else {
                    &values[base * stride + base..]
                };
                Ok(Self {
                    data,
                    rows,
                    cols,
                    stride,
                })
            }
            _ => Err(BasicError::new(ErrorCode::InvalidDimensions)),
        }
    }

    #[inline]
    pub(super) fn row(self, index: usize) -> &'a [f64] {
        let start = index * self.stride;
        &self.data[start..start + self.cols]
    }

    pub(super) fn block(self, rows: Range<usize>, cols: Range<usize>) -> Self {
        debug_assert!(!rows.is_empty() && rows.end <= self.rows);
        debug_assert!(!cols.is_empty() && cols.end <= self.cols);
        let start = rows.start * self.stride + cols.start;
        let end = (rows.end - 1) * self.stride + cols.end;
        Self {
            data: &self.data[start..end],
            rows: rows.len(),
            cols: cols.len(),
            stride: self.stride,
        }
    }
}

impl Interpreter {
    pub(super) fn mat_matrix_multiply(
        &self,
        left: &ArrayValue,
        right: &ArrayValue,
    ) -> BasicResult<MatExprValue> {
        let vector_result = right.dims.len() == 1;
        let base = self.mat_base as usize;
        let left = Matrix::from_array(left, base).map_err(|error| self.with_current_line(error))?;
        let right =
            Matrix::from_array(right, base).map_err(|error| self.with_current_line(error))?;
        if left.cols != right.rows {
            return Err(self.err(ErrorCode::InvalidDimensions));
        }
        let mut data = checked_zeroed_numeric_matrix_buffer(self.mat_base, left.rows, right.cols)
            .map_err(|error| self.with_current_line(error))?;
        if left.rows != 0 && left.cols != 0 && right.cols != 0 {
            multiply(left, right, &mut data);
        }

        let result = if vector_result {
            // Products with a vector on the right retain its historical
            // representation, including one-index/two-index aliases.
            // Structural functions still use the matrix factory to keep rank.
            let upper = if self.mat_base == 1 {
                left.rows
            } else {
                left.rows.saturating_sub(1)
            };
            let mut vector = ArrayValue::try_new("", vec![upper])
                .map_err(|error| self.with_current_line(error))?;
            let ArrayData::Number(values) = &mut vector.data else {
                unreachable!();
            };
            let lower = self.mat_base as usize;
            values[lower..lower + left.rows].copy_from_slice(&data);
            vector
        } else {
            ArrayValue::from_numeric_matrix("", self.mat_base, left.rows, right.cols, data)
                .map_err(|error| self.with_current_line(error))?
        };
        Ok(MatExprValue::Matrix(result))
    }
}

/// A zeroed output also covers empty products and the omitted margins of
/// a smaller product. Every retained dot product accumulates in ascending k.
fn multiply(a: Matrix<'_>, b: Matrix<'_>, out: &mut [f64]) {
    if a.rows >= 128 && a.cols >= 128 && b.cols >= 128 && try_reduce(a, b, out).is_some() {
        return;
    }
    dense(a, b, out);
}

fn dense(a: Matrix<'_>, b: Matrix<'_>, out: &mut [f64]) {
    let (m, k, n) = (a.rows, a.cols, b.cols);
    if n <= 4 {
        for (r, row) in out.chunks_exact_mut(n).enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                let mut sum = 0.0;
                for (j, &coefficient) in a.row(r).iter().enumerate() {
                    sum += coefficient * b.row(j)[c];
                }
                *cell = sum;
            }
        }
        return;
    }
    if m >= 5 && k >= 5 && try_blocked(a, b, out) {
        return;
    }
    // Never skip individual zeros here. Zero times infinity or NaN is NaN.
    for (r, row) in out.chunks_exact_mut(n).enumerate() {
        for (j, &coefficient) in a.row(r).iter().enumerate() {
            for (cell, &value) in row.iter_mut().zip(b.row(j)) {
                *cell += coefficient * value;
            }
        }
    }
}

#[inline(never)]
fn try_blocked(a: Matrix<'_>, b: Matrix<'_>, out: &mut [f64]) -> bool {
    let (m, k, n) = (a.rows, a.cols, b.cols);
    let work = m.saturating_mul(k).saturating_mul(n);
    if m >= 16 && k >= 32 && n >= 32 && work >= 1_048_576 {
        mat_blocked::try_multiply(a, b, out, matrix_product_threads(m, work))
    } else {
        mat_blocked::try_multiply_small(a, b, out)
    }
}

fn matrix_product_threads(rows: usize, work: usize) -> usize {
    // Scoped workers have a fixed startup cost. Increase the limit only
    // when the product and the number of output rows can amortize it.
    let target = match work {
        0..4_194_304 => return 1,
        4_194_304..67_108_864 => 4,
        67_108_864..134_217_728 => 8,
        134_217_728..402_653_184 => 16,
        _ => 24,
    };
    static AVAILABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let available =
        *AVAILABLE.get_or_init(|| std::thread::available_parallelism().map_or(1, usize::from));
    target.min(available).min(rows.div_ceil(16))
}

// Probing decides only whether a full scan is worth doing. Products with no
// long runs of zeros normally pay for just these few reads.
fn may_have_zero_bands(x: Matrix<'_>) -> bool {
    let (mut rows, mut cols) = (0, 0);
    for i in 0..32 {
        let r = i * (x.rows - 1) / 31;
        let c = i * (x.cols - 1) / 31;
        let row = x.row(r);
        if row[0] == 0.0 && row[x.cols / 2] == 0.0 && row[x.cols - 1] == 0.0 {
            rows += 1;
        }
        if x.row(0)[c] == 0.0 && x.row(x.rows / 2)[c] == 0.0 && x.row(x.rows - 1)[c] == 0.0 {
            cols += 1;
        }
    }
    rows >= 6 || cols >= 6
}

struct Support {
    rows: Vec<bool>,
    cols: Vec<u64>,
}

impl Support {
    // A dense partner only needs the finiteness check. Even a single
    // infinity or NaN rules out eliding zero products in either operand.
    fn scan(x: Matrix<'_>, find_zeros: bool) -> Option<Self> {
        let mut rows = Vec::new();
        let mut cols = Vec::new();
        if find_zeros {
            rows.try_reserve_exact(x.rows).ok()?;
            cols.try_reserve_exact(x.cols).ok()?;
            cols.resize(x.cols, 0);
        }
        let mut largest = 0;
        for r in 0..x.rows {
            let row = x.row(r);
            if find_zeros {
                let mut max = 0;
                for (bits, v) in cols.iter_mut().zip(row) {
                    let magnitude = v.abs().to_bits();
                    *bits |= magnitude;
                    max = max.max(magnitude);
                }
                rows.push(max != 0);
                largest = largest.max(max);
            } else {
                for v in row {
                    largest = largest.max(v.abs().to_bits());
                }
            }
        }
        (largest < f64::INFINITY.to_bits()).then_some(Self { rows, cols })
    }

    fn row_active(&self, r: usize) -> bool {
        self.rows.is_empty() || self.rows[r]
    }

    fn col_active(&self, c: usize) -> bool {
        self.cols.is_empty() || self.cols[c] != 0
    }
}

fn extent(len: usize, active: impl Fn(usize) -> bool) -> Range<usize> {
    let mut indexes = (0..len).filter(|&i| active(i));
    let Some(first) = indexes.next() else {
        return 0..0;
    };
    first..indexes.next_back().unwrap_or(first) + 1
}

/// Try an exact reduction of the dense product. A missing plan or scratch
/// buffer leaves the original zeroed output intact for the dense fallback.
#[inline(never)]
fn try_reduce(a: Matrix<'_>, b: Matrix<'_>, out: &mut [f64]) -> Option<()> {
    let (probe_a, probe_b) = (may_have_zero_bands(a), may_have_zero_bands(b));
    if !probe_a && !probe_b {
        return None;
    }
    let left = Support::scan(a, probe_a)?;
    let right = Support::scan(b, probe_b)?;
    let rows = extent(a.rows, |r| left.row_active(r));
    let cols = extent(b.cols, |c| right.col_active(c));
    if rows.is_empty() || cols.is_empty() {
        return Some(());
    }

    // Retain k in its original order, including across disjoint runs. A
    // fragmented gather or a small saving is better left to the dense kernel.
    let active = |k| left.col_active(k) && right.row_active(k);
    let mut runs = Vec::new();
    let mut inner = 0;
    let mut k = 0;
    while k < a.cols {
        if !active(k) {
            k += 1;
            continue;
        }
        let start = k;
        k += 1;
        while k < a.cols && active(k) {
            k += 1;
        }
        if runs.len() == 32 {
            return None;
        }
        runs.try_reserve(1).ok()?;
        runs.push(start..k);
        inner += k - start;
    }
    if inner == 0 {
        return Some(());
    }
    let (m, n) = (rows.len(), cols.len());
    if 4 * m as u128 * inner as u128 * n as u128
        > 3 * a.rows as u128 * a.cols as u128 * b.cols as u128
    {
        return None;
    }

    let (mut packed_a, mut packed_b) = (Vec::new(), Vec::new());
    let (lhs, rhs) = if let [span] = runs.as_slice() {
        (
            a.block(rows.clone(), span.clone()),
            b.block(span.clone(), cols.clone()),
        )
    } else {
        packed_a.try_reserve_exact(m * inner).ok()?;
        packed_b.try_reserve_exact(inner * n).ok()?;
        for r in rows.clone() {
            for span in &runs {
                packed_a.extend_from_slice(&a.row(r)[span.clone()]);
            }
        }
        for span in runs {
            for j in span {
                packed_b.extend_from_slice(&b.row(j)[cols.clone()]);
            }
        }
        (
            Matrix::dense(&packed_a, m, inner),
            Matrix::dense(&packed_b, inner, n),
        )
    };

    let body = &mut out[rows.start * b.cols..rows.end * b.cols];
    dense(lhs, rhs, &mut body[..m * n]);
    if n < b.cols {
        // Widen in reverse order so a destination never clobbers a pending row.
        for r in (0..m).rev() {
            let start = r * b.cols;
            body.copy_within(r * n..(r + 1) * n, start + cols.start);
            body[start..start + cols.start].fill(0.0);
            body[start + cols.end..start + b.cols].fill(0.0);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compare with scalar arithmetic in the original order, including signed
    // zeros and underflow. Never infer that a reduction ran from timing alone.
    fn check(a: Matrix<'_>, b: Matrix<'_>, reduced: bool) {
        let mut out = vec![0.0; a.rows * b.cols];
        let used = try_reduce(a, b, &mut out).is_some();
        assert_eq!(used, reduced);
        if !used {
            assert!(out.iter().all(|v| v.to_bits() == 0));
            dense(a, b, &mut out);
        }
        for r in 0..a.rows {
            for c in 0..b.cols {
                let mut expected = 0.0;
                for k in 0..a.cols {
                    expected += a.row(r)[k] * b.row(k)[c];
                }
                let actual = out[r * b.cols + c];
                if expected.is_nan() {
                    assert!(actual.is_nan(), "cell {r},{c}");
                } else {
                    assert_eq!(actual.to_bits(), expected.to_bits(), "cell {r},{c}");
                }
            }
        }
    }

    #[test]
    fn disjoint_inner_bands_preserve_order_and_both_output_margins() {
        let (m, k, n) = (133, 175, 139);
        let mut a = vec![0.; m * k];
        let mut b = vec![-0.; k * n];
        for r in 5..m - 3 {
            for j in (7..31).chain(122..151) {
                a[r * k + j] = ((17 * r + 11 * j) % 83) as f64 / 31.0 - 1.0;
            }
        }
        for j in (11..35).chain(120..141) {
            for c in 9..n - 4 {
                b[j * n + c] = ((23 * j + 7 * c) % 101) as f64 / 23.0 - 1.0;
            }
        }
        let special = &mut a[5 * k..6 * k];
        special.fill(0.);
        for (j, v) in [(11, 1e16), (122, -1e16), (140, 1.0)] {
            special[j] = v;
            b[j * n + 9] = 1.;
        }
        check(Matrix::dense(&a, m, k), Matrix::dense(&b, k, n), true);
    }

    #[test]
    fn probes_never_erase_a_single_unsampled_subnormal_or_zero_times_infinity() {
        let (m, k, n) = (128, 129, 130);
        let mut a = vec![0.; m * k];
        let mut b = vec![-0.; k * n];
        let row = 47;
        let depth = 62;
        let col = 57;
        a[row * k + depth] = f64::from_bits(1);
        b[depth * n + col] = -1.;
        let left = Matrix::dense(&a, m, k);
        check(left, Matrix::dense(&b, k, n), true);
        b[depth * n + col] = -0.;
        check(left, Matrix::dense(&b, k, n), true);
        b[0] = f64::INFINITY;
        check(left, Matrix::dense(&b, k, n), false);
        b[0] = f64::NAN;
        check(left, Matrix::dense(&b, k, n), false);
        b.fill(1.);
        a[0] = f64::NEG_INFINITY;
        check(Matrix::dense(&a, m, k), Matrix::dense(&b, k, n), false);
    }

    #[test]
    fn contiguous_band_borrows_strided_inputs_and_ignores_inactive_borders() {
        let (m, k, n) = (137, 141, 145);
        let mut a = vec![f64::NAN; (m + 1) * (k + 1)];
        let mut b = vec![f64::NAN; (k + 1) * (n + 1)];
        for r in 1..=m {
            for j in 1..=k {
                a[r * (k + 1) + j] = (r + j) as f64 / 73.;
            }
        }
        for j in 1..=k {
            for c in 1..=n {
                b[j * (n + 1) + c] = if (29..104).contains(&j) && (15..132).contains(&c) {
                    (j + c) as f64 / 113.
                } else {
                    0.
                };
            }
        }
        let left = Matrix::dense(&a, m + 1, k + 1).block(1..m + 1, 1..k + 1);
        let right = Matrix::dense(&b, k + 1, n + 1).block(1..k + 1, 1..n + 1);
        check(left, right, true);
        b[3 * (n + 1) + 7] = f64::INFINITY;
        check(
            left,
            Matrix::dense(&b, k + 1, n + 1).block(1..k + 1, 1..n + 1),
            false,
        );
    }
}
