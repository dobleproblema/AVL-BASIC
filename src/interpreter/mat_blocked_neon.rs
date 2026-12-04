//! Cache-blocked FP64 matrix multiplication for AArch64.

use std::arch::aarch64::{float64x2_t, vaddq_f64, vdupq_n_f64, vld1q_f64, vmulq_f64, vst1q_f64};
use std::sync::Mutex;

const COLUMN_PANEL: usize = 128;
const DEPTH_PANEL: usize = 128;
const ROWS_PER_JOB: usize = 32;
const MICRO_ROWS: usize = 4;
const MICRO_COLUMNS: usize = 8;
const COLUMN_VECTORS: usize = MICRO_COLUMNS / 2;

/// Returns false with the output untouched if the caller must use the scalar path.
pub(crate) fn try_multiply(
    a: &[f64],
    b: &[f64],
    out: &mut [f64],
    m: usize,
    k: usize,
    n: usize,
    threads: usize,
) -> bool {
    if m == 0
        || k == 0
        || n == 0
        || m.checked_mul(k) != Some(a.len())
        || k.checked_mul(n) != Some(b.len())
        || m.checked_mul(n) != Some(out.len())
        || !std::arch::is_aarch64_feature_detected!("neon")
    {
        return false;
    }

    let Some(packed) = pack_right(b, k, n) else {
        return false;
    };
    let workers = threads.max(1).min(m.div_ceil(MICRO_ROWS));
    if workers == 1 {
        // SAFETY: NEON and all operand dimensions were validated above.
        unsafe { compute(a, &packed, out, m, k, n) };
        return true;
    }

    // Let faster cores claim more strips without splitting any dot product.
    let job_rows = m
        .div_ceil(workers)
        .min(ROWS_PER_JOB)
        .next_multiple_of(MICRO_ROWS);
    let jobs = Mutex::new(Some(out.chunks_mut(job_rows * n).enumerate()));
    let run_jobs = || loop {
        let next = jobs.lock().unwrap().as_mut().and_then(Iterator::next);
        let Some((index, output)) = next else {
            return;
        };
        let rows = output.len() / n;
        let start = index * job_rows * k;
        // SAFETY: NEON was validated and each job owns its complete output rows.
        unsafe { compute(&a[start..start + rows * k], &packed, output, rows, k, n) };
    };

    std::thread::scope(|scope| {
        // Workers start taking rows only after every requested worker is ready.
        // On failure the scope joins the workers with no output to recompute.
        let mut pending = jobs.lock().unwrap();
        for _ in 1..workers.min(m.div_ceil(job_rows)) {
            if std::thread::Builder::new()
                .spawn_scoped(scope, run_jobs)
                .is_err()
            {
                *pending = None;
                return false;
            }
        }
        drop(pending);
        run_jobs();
        true
    })
}

fn pack_right(right: &[f64], k: usize, n: usize) -> Option<Vec<f64>> {
    let mut packed = Vec::new();
    packed.try_reserve_exact(right.len()).ok()?;
    for column in (0..n).step_by(COLUMN_PANEL) {
        let columns = COLUMN_PANEL.min(n - column);
        for depth in (0..k).step_by(DEPTH_PANEL) {
            let depth_len = DEPTH_PANEL.min(k - depth);
            for tile_column in (0..columns).step_by(MICRO_COLUMNS) {
                let width = MICRO_COLUMNS.min(columns - tile_column);
                for inner in depth..depth + depth_len {
                    let start = inner * n + column + tile_column;
                    packed.extend_from_slice(&right[start..start + width]);
                }
            }
        }
    }
    Some(packed)
}

/// A and output contain exactly `rows` complete rows, and right is packed as above.
#[target_feature(enable = "neon")]
unsafe fn compute(a: &[f64], right: &[f64], out: &mut [f64], rows: usize, k: usize, n: usize) {
    for column in (0..n).step_by(COLUMN_PANEL) {
        let columns = COLUMN_PANEL.min(n - column);
        for depth in (0..k).step_by(DEPTH_PANEL) {
            let depth_len = DEPTH_PANEL.min(k - depth);
            let first_depth = depth == 0;
            let panel_start = column * k + depth * columns;
            for tile_column in (0..columns).step_by(MICRO_COLUMNS) {
                let width = MICRO_COLUMNS.min(columns - tile_column);
                let start = panel_start + tile_column * depth_len;
                let packed_tile = &right[start..start + width * depth_len];
                let output_column = column + tile_column;
                for row in (0..rows).step_by(MICRO_ROWS) {
                    let tile_rows = MICRO_ROWS.min(rows - row);
                    let left_start = row * k + depth;
                    let out_start = row * n + output_column;
                    if tile_rows == MICRO_ROWS && width == MICRO_COLUMNS {
                        // SAFETY: This branch has four complete rows and eight
                        // columns, and neither the output tile nor the left
                        // coefficients cross the end of their validated rows.
                        unsafe {
                            multiply_tile(
                                a.as_ptr().add(left_start),
                                packed_tile,
                                out.as_mut_ptr().add(out_start),
                                k,
                                n,
                                first_depth,
                            )
                        };
                    } else {
                        for tile_row in 0..tile_rows {
                            let left_start = left_start + tile_row * k;
                            let out_start = out_start + tile_row * n;
                            multiply_partial_row(
                                &a[left_start..left_start + depth_len],
                                packed_tile,
                                &mut out[out_start..out_start + width],
                                first_depth,
                            );
                        }
                    }
                }
            }
        }
    }
}

fn multiply_partial_row(left: &[f64], right: &[f64], out: &mut [f64], first_depth: bool) {
    let width = out.len();
    for (column, cell) in out.iter_mut().enumerate() {
        let mut sum = if first_depth { 0.0 } else { *cell };
        for (&coefficient, right_row) in left.iter().zip(right.chunks_exact(width)) {
            sum += coefficient * right_row[column];
        }
        *cell = sum;
    }
}

#[inline]
#[target_feature(enable = "neon")]
unsafe fn multiply_tile(
    left: *const f64,
    right: &[f64],
    out: *mut f64,
    k: usize,
    n: usize,
    first_depth: bool,
) {
    let mut sums = [[vdupq_n_f64(0.0); COLUMN_VECTORS]; MICRO_ROWS];
    // SAFETY: All operands cover the full tile. The caller supplies four rows
    // at stride k and n, and every packed right row has eight columns.
    unsafe {
        if !first_depth {
            for (row, row_sums) in sums.iter_mut().enumerate() {
                for (column, sum) in row_sums.iter_mut().enumerate() {
                    *sum = vld1q_f64(out.add(row * n + column * 2));
                }
            }
        }
        for (depth, right_row) in right.chunks_exact(MICRO_COLUMNS).enumerate() {
            let right_vectors: [float64x2_t; COLUMN_VECTORS] =
                std::array::from_fn(|column| vld1q_f64(right_row.as_ptr().add(column * 2)));
            for (row, row_sums) in sums.iter_mut().enumerate() {
                let coefficient = vdupq_n_f64(*left.add(row * k + depth));
                for (sum, right_values) in row_sums.iter_mut().zip(right_vectors) {
                    // Retain two roundings and one dependency chain per cell.
                    *sum = vaddq_f64(*sum, vmulq_f64(coefficient, right_values));
                }
            }
        }
        for (row, row_sums) in sums.iter().enumerate() {
            for (column, &sum) in row_sums.iter().enumerate() {
                vst1q_f64(out.add(row * n + column * 2), sum);
            }
        }
    }
}
