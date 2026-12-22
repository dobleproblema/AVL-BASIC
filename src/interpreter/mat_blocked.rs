//! Cache-blocked FP64 matrix multiplication.
//!
//! Pack the right operand into contiguous column micro-panels, and keep
//! separate multiply and add instructions. Workers prepare disjoint column panels, then
//! compute disjoint output rows. Each output starts at +0 and accumulates in ascending inner index.

#[cfg(all(test, target_arch = "x86_64"))]
pub(super) use x86::try_multiply_queued;
#[cfg(target_arch = "x86_64")]
pub(super) use x86::{try_multiply, try_multiply_small};

#[cfg(target_arch = "aarch64")]
#[path = "mat_blocked_neon.rs"]
mod neon;
#[cfg(target_arch = "aarch64")]
pub(super) use neon::try_multiply;

#[cfg(all(test, target_arch = "aarch64"))]
#[path = "mat_blocked_neon_tests.rs"]
mod neon_tests;

use super::mat_product::Matrix;

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
pub(super) fn try_multiply(
    _a: Matrix<'_>,
    _b: Matrix<'_>,
    _out: &mut [f64],
    _threads: usize,
) -> bool {
    false
}

#[cfg(not(target_arch = "x86_64"))]
pub(super) fn try_multiply_small(_a: Matrix<'_>, _b: Matrix<'_>, _out: &mut [f64]) -> bool {
    false
}

const DEPTH_PANEL: usize = 128;

/// Validate every stride and extent before entering any of the SIMD kernels.
fn valid_product(a: Matrix<'_>, b: Matrix<'_>, out: &[f64]) -> bool {
    let valid = |x: Matrix<'_>| {
        x.rows != 0
            && x.cols != 0
            && x.stride >= x.cols
            && (x.rows - 1)
                .checked_mul(x.stride)
                .and_then(|v| v.checked_add(x.cols))
                == Some(x.data.len())
    };
    valid(a) && valid(b) && a.cols == b.rows && a.rows.checked_mul(b.cols) == Some(out.len())
}

/// Both AVX and NEON visit the same packed order. Partition only at full
/// column-panel boundaries so serial and parallel layouts are identical.
fn pack_right<const PANEL: usize, const TILE: usize>(
    b: Matrix<'_>,
    workers: usize,
) -> Option<Vec<f64>> {
    let len = b.rows.checked_mul(b.cols)?;
    let mut values = Vec::<f64>::new();
    values.try_reserve_exact(len).ok()?;
    let dst = &mut values.spare_capacity_mut()[..len];
    let write = |first: usize, dst: &mut [std::mem::MaybeUninit<f64>]| {
        let end = first + dst.len() / b.rows;
        let mut offset = 0;
        for column in (first..end).step_by(PANEL) {
            let columns = PANEL.min(end - column);
            for depth in (0..b.rows).step_by(DEPTH_PANEL) {
                let depth_len = DEPTH_PANEL.min(b.rows - depth);
                for tile in (0..columns).step_by(TILE) {
                    let width = TILE.min(columns - tile);
                    let mut start = depth * b.stride + column + tile;
                    for _ in 0..depth_len {
                        dst[offset..offset + width]
                            .write_copy_of_slice(&b.data[start..start + width]);
                        offset += width;
                        start += b.stride;
                    }
                }
            }
        }
        assert_eq!(offset, dst.len());
    };

    // Starting another group of workers pays off only for large right operands.
    let threads = workers.clamp(1, 8).min(b.cols.div_ceil(PANEL));
    if len < 524_288 || b.cols < 512 || b.rows < 128 || threads == 1 {
        write(0, dst);
    } else {
        let columns = b.cols.div_ceil(PANEL).div_ceil(threads) * PANEL;
        let complete = std::thread::scope(|scope| {
            let mut chunks = dst.chunks_mut(columns * b.rows).enumerate();
            let (_, first) = chunks.next().unwrap();
            for (index, chunk) in chunks {
                if std::thread::Builder::new()
                    .spawn_scoped(scope, move || write(index * columns, chunk))
                    .is_err()
                {
                    return false;
                }
            }
            write(0, first);
            true
        });
        if !complete {
            // All started workers have joined. Refill the entire buffer.
            write(0, dst);
        }
    }
    // SAFETY: Each disjoint slice was written from start to end before the
    // scope returned. A failed spawn instead initialized the whole slice here.
    unsafe { values.set_len(len) };
    Some(values)
}

#[cfg(test)]
mod packing_tests {
    use super::*;

    fn check<const PANEL: usize, const TILE: usize>(b: Matrix<'_>) {
        let serial = pack_right::<PANEL, TILE>(b, 1).unwrap();
        let parallel = pack_right::<PANEL, TILE>(b, 8).unwrap();
        assert_eq!(serial.len(), b.rows * b.cols);
        assert!(serial
            .iter()
            .zip(&parallel)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
        // Derive the address from the logical coordinates independently.
        for r in 0..b.rows {
            for c in 0..b.cols {
                let col = c / PANEL * PANEL;
                let width = PANEL.min(b.cols - col);
                let d = r / DEPTH_PANEL * DEPTH_PANEL;
                let h = DEPTH_PANEL.min(b.rows - d);
                let t = (c - col) / TILE * TILE;
                let i =
                    col * b.rows + d * width + t * h + (r - d) * TILE.min(width - t) + c - col - t;
                assert_eq!(parallel[i].to_bits(), b.row(r)[c].to_bits(), "cell {r},{c}");
            }
        }
    }

    #[test]
    fn parallel_packing_respects_strides_and_partial_panels() {
        let (rows, cols) = (531, 1003);
        let mut data: Vec<_> = (0..(rows + 1) * (cols + 1)).map(|i| i as f64).collect();
        data[cols + 2] = -0.;
        *data.last_mut().unwrap() = f64::from_bits(0x7ff8_0000_0000_0003);
        let b = Matrix::dense(&data, rows + 1, cols + 1).block(1..rows + 1, 1..cols + 1);
        check::<128, 8>(b);
        check::<120, 12>(b);
    }

    #[test]
    fn invalid_strides_and_overflows_are_rejected_before_simd() {
        let data = [0.; 12];
        let a = Matrix::dense(&data, 3, 4);
        let b = Matrix::dense(&data, 4, 3);
        let out = [0.; 9];
        assert!(valid_product(a, b, &out));
        assert!(!valid_product(Matrix { stride: 3, ..a }, b, &out));
        assert!(!valid_product(
            Matrix {
                stride: usize::MAX,
                ..a
            },
            b,
            &out
        ));
        assert!(!valid_product(
            a,
            Matrix {
                data: &data[1..],
                ..b
            },
            &out
        ));
        assert!(!valid_product(a, b, &out[1..]));
    }
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    const COLUMN_PANEL: usize = 128;
    const LARGE_COLUMN_PANEL: usize = 120;
    use super::{pack_right, valid_product, Matrix, DEPTH_PANEL};
    const MICRO_COLUMNS: usize = 8;
    const PACK_COLUMNS: usize = 12;
    const MICRO_ROWS: usize = 4;

    /// Computes a small product without packing either input or starting workers.
    pub(crate) fn try_multiply_small(a: Matrix<'_>, b: Matrix<'_>, out: &mut [f64]) -> bool {
        if a.rows < 5
            || a.cols < 5
            || b.cols < 5
            || !valid_product(a, b, out)
            || !std::arch::is_x86_feature_detected!("avx")
        {
            return false;
        }
        // SAFETY: Both strided inputs, the output and AVX support were checked.
        unsafe { avx::compute_small(a, b, out) };
        true
    }

    /// Returns false before writing any output if the blocked kernel is unavailable.
    pub(crate) fn try_multiply(
        a: Matrix<'_>,
        b: Matrix<'_>,
        out: &mut [f64],
        threads: usize,
    ) -> bool {
        let (m, k, n) = (a.rows, a.cols, b.cols);
        if n < 4 || !valid_product(a, b, out) || !std::arch::is_x86_feature_detected!("avx") {
            return false;
        }
        let workers = threads.max(1).min(m.div_ceil(MICRO_ROWS));
        if workers >= 8 && m >= 2048 && k >= 2048 && n >= 2048 {
            // SAFETY: AVX and the input/output lengths were checked above.
            return unsafe { multiply_queued(a, b, out, workers) };
        }
        let Some(packed) = PackedRight::try_new::<COLUMN_PANEL, MICRO_COLUMNS>(b, workers) else {
            return false;
        };
        let chunk_rows = m.div_ceil(workers * MICRO_ROWS) * MICRO_ROWS;
        if chunk_rows >= m {
            compute(a.data, out, m, a.stride, n, &packed);
            return true;
        }

        let completed = std::thread::scope(|scope| {
            let mut chunks = out.chunks_mut(chunk_rows * n).enumerate();
            let (_, first) = chunks.next().expect("nonempty output");
            for (index, chunk) in chunks {
                let rows = chunk.len() / n;
                let begin = index * chunk_rows;
                let a_rows = a.block(begin..begin + rows, 0..k);
                let packed = &packed;
                if std::thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        compute(a_rows.data, chunk, rows, a_rows.stride, n, packed)
                    })
                    .is_err()
                {
                    // The scope joins the workers already started. Recompute all rows
                    // from +0 on this thread after they have finished.
                    return false;
                }
            }
            compute(a.data, first, chunk_rows, a.stride, n, &packed);
            true
        });
        if !completed {
            compute(a.data, out, m, a.stride, n, &packed);
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn try_multiply_queued(
        a: Matrix<'_>,
        b: Matrix<'_>,
        out: &mut [f64],
        workers: usize,
    ) -> bool {
        if !std::arch::is_x86_feature_detected!("avx") || !valid_product(a, b, out) {
            return false;
        }
        // SAFETY: AVX and all dimensions were just validated.
        unsafe { multiply_queued(a, b, out, workers) }
    }

    // Requires AVX and complete input and output slices for the supplied strides.
    unsafe fn multiply_queued(
        a: Matrix<'_>,
        b: Matrix<'_>,
        out: &mut [f64],
        workers: usize,
    ) -> bool {
        let n = b.cols;
        let Some(packed) = PackedRight::try_new::<LARGE_COLUMN_PANEL, PACK_COLUMNS>(b, workers)
        else {
            return false;
        };

        // Workers claim disjoint output rows. Faster cores can claim more
        // strips, and the queue never partitions an individual dot product.
        const ROWS_PER_JOB: usize = 56;
        let jobs = std::sync::Mutex::new(out.chunks_mut(ROWS_PER_JOB * n).enumerate());
        std::thread::scope(|scope| {
            let run_jobs = || loop {
                // Release the lock before computing an entire strip.
                let next = jobs.lock().unwrap().next();
                let Some((index, chunk)) = next else {
                    return;
                };
                let rows = chunk.len() / n;
                let begin = index * ROWS_PER_JOB;
                let left = a.block(begin..begin + rows, 0..a.cols);
                // SAFETY: AVX and all dimensions were validated by the caller.
                unsafe { avx::compute_large(left.data, chunk, rows, left.stride, n, &packed) };
            };
            for _ in 1..workers {
                if std::thread::Builder::new()
                    .spawn_scoped(scope, run_jobs)
                    .is_err()
                {
                    // Workers already started and this thread finish the queue.
                    break;
                }
            }
            run_jobs();
        });
        true
    }

    #[inline]
    fn compute(a: &[f64], out: &mut [f64], rows: usize, k: usize, n: usize, packed: &PackedRight) {
        // SAFETY: try_multiply verifies that the CPU and OS support AVX.
        unsafe { avx::compute(a, out, rows, k, n, packed) };
    }

    struct Panel {
        column: usize,
        columns: usize,
        depth: usize,
        depth_len: usize,
        packed_start: usize,
    }

    struct PackedRight {
        values: Vec<f64>,
        panels: Vec<Panel>,
    }

    impl PackedRight {
        fn try_new<const PANEL_WIDTH: usize, const TILE_WIDTH: usize>(
            b: Matrix<'_>,
            workers: usize,
        ) -> Option<Self> {
            let (k, n) = (b.rows, b.cols);
            let panel_count = n
                .div_ceil(PANEL_WIDTH)
                .checked_mul(k.div_ceil(DEPTH_PANEL))?;
            let mut panels = Vec::new();
            panels.try_reserve_exact(panel_count).ok()?;
            for column in (0..n).step_by(PANEL_WIDTH) {
                let columns = PANEL_WIDTH.min(n - column);
                for depth in (0..k).step_by(DEPTH_PANEL) {
                    let depth_len = DEPTH_PANEL.min(k - depth);
                    panels.push(Panel {
                        column,
                        columns,
                        depth,
                        depth_len,
                        packed_start: column * k + depth * columns,
                    });
                }
            }
            let values = pack_right::<PANEL_WIDTH, TILE_WIDTH>(b, workers)?;
            Some(Self { values, panels })
        }
    }

    // Evaluate the columns from column_offset to width. The vectorized kernel
    // also uses this routine for its final one to three columns.
    #[inline]
    fn scalar_tile(
        left: &[f64],
        right: &[f64],
        out: &mut [f64],
        width: usize,
        column_offset: usize,
        first_depth: bool,
    ) {
        for (column, target) in out.iter_mut().enumerate() {
            let mut acc = if first_depth { 0.0 } else { *target };
            for (coefficient, right_row) in left.iter().zip(right.chunks_exact(width)) {
                acc += *coefficient * right_row[column + column_offset];
            }
            *target = acc;
        }
    }

    mod avx {
        use super::{scalar_tile, PackedRight, MICRO_COLUMNS, MICRO_ROWS, PACK_COLUMNS};
        use std::arch::x86_64::{
            __m256d, _mm256_add_pd, _mm256_loadu_pd, _mm256_mul_pd, _mm256_set1_pd,
            _mm256_setzero_pd, _mm256_storeu_pd,
        };

        #[target_feature(enable = "avx")]
        pub(super) fn compute_small(a: super::Matrix<'_>, b: super::Matrix<'_>, out: &mut [f64]) {
            let full_rows = a.rows / MICRO_ROWS * MICRO_ROWS;
            for row in (0..full_rows).step_by(MICRO_ROWS) {
                small_rows::<4>(a, b, &mut out[row * b.cols..], row);
            }
            if full_rows != a.rows {
                let output = &mut out[full_rows * b.cols..];
                match a.rows - full_rows {
                    1 => small_rows::<1>(a, b, output, full_rows),
                    2 => small_rows::<2>(a, b, output, full_rows),
                    3 => small_rows::<3>(a, b, output, full_rows),
                    _ => unreachable!("the last tile has at most three rows"),
                }
            }
        }

        #[inline]
        #[target_feature(enable = "avx")]
        fn small_rows<const ROWS: usize>(
            a: super::Matrix<'_>,
            b: super::Matrix<'_>,
            out: &mut [f64],
            first: usize,
        ) {
            let n = b.cols;
            let left = &a.data[first * a.stride..];
            let full_cols = n / MICRO_COLUMNS * MICRO_COLUMNS;
            // SAFETY: All tiles cover complete four-element AVX vectors, and
            // the caller supplies ROWS complete rows of the input and output.
            unsafe {
                for column in (0..full_cols).step_by(MICRO_COLUMNS) {
                    small_tile::<ROWS, 2>(
                        left.as_ptr(),
                        b.data.as_ptr().add(column),
                        out.as_mut_ptr().add(column),
                        a.cols,
                        n,
                        a.stride,
                        b.stride,
                    );
                }
                if n - full_cols >= 4 {
                    small_tile::<ROWS, 1>(
                        left.as_ptr(),
                        b.data.as_ptr().add(full_cols),
                        out.as_mut_ptr().add(full_cols),
                        a.cols,
                        n,
                        a.stride,
                        b.stride,
                    );
                }
            }
            let tail_start = n / 4 * 4;
            if tail_start == n {
                return;
            }
            for (r, out_row) in out.chunks_exact_mut(n).take(ROWS).enumerate() {
                let a_row = a.row(first + r);
                for (column, value) in out_row.iter_mut().enumerate().skip(tail_start) {
                    let mut sum = 0.0;
                    for (depth, &coefficient) in a_row.iter().enumerate() {
                        sum += coefficient * b.row(depth)[column];
                    }
                    *value = sum;
                }
            }
        }

        #[inline]
        #[target_feature(enable = "avx")]
        unsafe fn small_tile<const ROWS: usize, const VECTORS: usize>(
            left: *const f64,
            right: *const f64,
            dst: *mut f64,
            k: usize,
            n: usize,
            a_stride: usize,
            b_stride: usize,
        ) {
            let mut sums = [[_mm256_setzero_pd(); VECTORS]; ROWS];
            // SAFETY: The caller provides ROWS complete rows of A/C and
            // VECTORS complete four-element columns of B/C. Only the output
            // is always contiguous. Both input strides have been validated.
            unsafe {
                for depth in 0..k {
                    let right_row = right.add(depth * b_stride);
                    let values = std::array::from_fn(|col| _mm256_loadu_pd(right_row.add(col * 4)));
                    update(&mut sums, left, a_stride, depth, values);
                }
                for (row, sums) in sums.iter().enumerate() {
                    for (col, sum) in sums.iter().enumerate() {
                        _mm256_storeu_pd(dst.add(row * n + col * 4), *sum);
                    }
                }
            }
        }

        #[target_feature(enable = "avx")]
        pub(super) fn compute(
            a: &[f64],
            out: &mut [f64],
            rows: usize,
            k: usize,
            n: usize,
            packed: &PackedRight,
        ) {
            for panel in &packed.panels {
                let first_depth = panel.depth == 0;
                for tile_column in (0..panel.columns).step_by(MICRO_COLUMNS) {
                    let width = MICRO_COLUMNS.min(panel.columns - tile_column);
                    let start = panel.packed_start + tile_column * panel.depth_len;
                    let right = &packed.values[start..start + width * panel.depth_len];
                    let output_column = panel.column + tile_column;
                    for row in (0..rows).step_by(MICRO_ROWS) {
                        let tile_rows = MICRO_ROWS.min(rows - row);
                        let left_start = row * k + panel.depth;
                        let out_start = row * n + output_column;
                        if width >= 4 {
                            // SAFETY: The selected const dimensions fit the row
                            // and column tails. The slices and strides account for
                            // every element of this tile and the packed panel.
                            unsafe {
                                let left = a.as_ptr().add(left_start);
                                let dst = out.as_mut_ptr().add(out_start);
                                if width == 8 {
                                    row_tile::<2>(
                                        left,
                                        right,
                                        dst,
                                        k,
                                        n,
                                        width,
                                        tile_rows,
                                        first_depth,
                                    );
                                } else {
                                    row_tile::<1>(
                                        left,
                                        right,
                                        dst,
                                        k,
                                        n,
                                        width,
                                        tile_rows,
                                        first_depth,
                                    );
                                }
                            }
                        }
                        let tail = width % 4;
                        if tail != 0 {
                            let offset = width - tail;
                            for local_row in 0..tile_rows {
                                let left_start = left_start + local_row * k;
                                let out_start = out_start + local_row * n + offset;
                                scalar_tile(
                                    &a[left_start..left_start + panel.depth_len],
                                    right,
                                    &mut out[out_start..out_start + tail],
                                    width,
                                    offset,
                                    first_depth,
                                );
                            }
                        }
                    }
                }
            }
        }

        #[target_feature(enable = "avx")]
        pub(super) fn compute_large(
            a: &[f64],
            out: &mut [f64],
            rows: usize,
            k: usize,
            n: usize,
            packed: &PackedRight,
        ) {
            for panel in &packed.panels {
                let first_depth = panel.depth == 0;
                for tile_column in (0..panel.columns).step_by(PACK_COLUMNS) {
                    let width = PACK_COLUMNS.min(panel.columns - tile_column);
                    let start = panel.packed_start + tile_column * panel.depth_len;
                    let right = &packed.values[start..start + width * panel.depth_len];
                    let output_column = panel.column + tile_column;
                    for row in (0..rows).step_by(MICRO_ROWS) {
                        let tile_rows = MICRO_ROWS.min(rows - row);
                        let left_start = row * k + panel.depth;
                        let out_start = row * n + output_column;
                        if width >= 4 {
                            // SAFETY: The selected const dimensions fit the row
                            // and column tails. The slices and strides account for
                            // every element of this tile and the packed panel.
                            unsafe {
                                let left = a.as_ptr().add(left_start);
                                let dst = out.as_mut_ptr().add(out_start);
                                if tile_rows == 4 && width == 12 {
                                    full_tile(
                                        left,
                                        right.as_ptr(),
                                        dst,
                                        k,
                                        n,
                                        panel.depth_len,
                                        first_depth,
                                    );
                                } else {
                                    match width / 4 {
                                        1 => row_tile::<1>(
                                            left,
                                            right,
                                            dst,
                                            k,
                                            n,
                                            width,
                                            tile_rows,
                                            first_depth,
                                        ),
                                        2 => row_tile::<2>(
                                            left,
                                            right,
                                            dst,
                                            k,
                                            n,
                                            width,
                                            tile_rows,
                                            first_depth,
                                        ),
                                        3 => row_tile::<3>(
                                            left,
                                            right,
                                            dst,
                                            k,
                                            n,
                                            width,
                                            tile_rows,
                                            first_depth,
                                        ),
                                        _ => unreachable!(),
                                    }
                                }
                            }
                        }
                        let tail = width % 4;
                        if tail != 0 {
                            let offset = width - tail;
                            for local_row in 0..tile_rows {
                                let left_start = left_start + local_row * k;
                                let out_start = out_start + local_row * n + offset;
                                scalar_tile(
                                    &a[left_start..left_start + panel.depth_len],
                                    right,
                                    &mut out[out_start..out_start + tail],
                                    width,
                                    offset,
                                    first_depth,
                                );
                            }
                        }
                    }
                }
            }
        }

        #[inline]
        #[target_feature(enable = "avx")]
        unsafe fn full_tile(
            left: *const f64,
            right: *const f64,
            dst: *mut f64,
            k: usize,
            n: usize,
            len: usize,
            first: bool,
        ) {
            unsafe {
                let a0 = left;
                let a1 = left.add(k);
                let a2 = left.add(2 * k);
                let a3 = left.add(3 * k);
                let mut s00 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst)
                };
                let mut s01 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(4))
                };
                let mut s02 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(8))
                };
                let mut s10 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(n))
                };
                let mut s11 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(n + 4))
                };
                let mut s12 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(n + 8))
                };
                let mut s20 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(2 * n))
                };
                let mut s21 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(2 * n + 4))
                };
                let mut s22 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(2 * n + 8))
                };
                let mut s30 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(3 * n))
                };
                let mut s31 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(3 * n + 4))
                };
                let mut s32 = if first {
                    _mm256_setzero_pd()
                } else {
                    _mm256_loadu_pd(dst.add(3 * n + 8))
                };
                let mut depth: usize = 0;
                macro_rules! step {
                    ($d:expr) => {{
                        let b0 = _mm256_loadu_pd(right.add($d * 12 + 0));
                        let b1 = _mm256_loadu_pd(right.add($d * 12 + 4));
                        let b2 = _mm256_loadu_pd(right.add($d * 12 + 8));
                        let coeff = _mm256_set1_pd(*a0.add($d));
                        s00 = _mm256_add_pd(s00, _mm256_mul_pd(coeff, b0));
                        s01 = _mm256_add_pd(s01, _mm256_mul_pd(coeff, b1));
                        s02 = _mm256_add_pd(s02, _mm256_mul_pd(coeff, b2));
                        let coeff = _mm256_set1_pd(*a1.add($d));
                        s10 = _mm256_add_pd(s10, _mm256_mul_pd(coeff, b0));
                        s11 = _mm256_add_pd(s11, _mm256_mul_pd(coeff, b1));
                        s12 = _mm256_add_pd(s12, _mm256_mul_pd(coeff, b2));
                        let coeff = _mm256_set1_pd(*a2.add($d));
                        s20 = _mm256_add_pd(s20, _mm256_mul_pd(coeff, b0));
                        s21 = _mm256_add_pd(s21, _mm256_mul_pd(coeff, b1));
                        s22 = _mm256_add_pd(s22, _mm256_mul_pd(coeff, b2));
                        let coeff = _mm256_set1_pd(*a3.add($d));
                        s30 = _mm256_add_pd(s30, _mm256_mul_pd(coeff, b0));
                        s31 = _mm256_add_pd(s31, _mm256_mul_pd(coeff, b1));
                        s32 = _mm256_add_pd(s32, _mm256_mul_pd(coeff, b2));
                    }};
                }
                while depth + 4 <= len {
                    step!(depth + 0);
                    step!(depth + 1);
                    step!(depth + 2);
                    step!(depth + 3);
                    depth += 4;
                }
                while depth < len {
                    step!(depth);
                    depth += 1;
                }
                _mm256_storeu_pd(dst, s00);
                _mm256_storeu_pd(dst.add(4), s01);
                _mm256_storeu_pd(dst.add(8), s02);
                _mm256_storeu_pd(dst.add(n), s10);
                _mm256_storeu_pd(dst.add(n + 4), s11);
                _mm256_storeu_pd(dst.add(n + 8), s12);
                _mm256_storeu_pd(dst.add(2 * n), s20);
                _mm256_storeu_pd(dst.add(2 * n + 4), s21);
                _mm256_storeu_pd(dst.add(2 * n + 8), s22);
                _mm256_storeu_pd(dst.add(3 * n), s30);
                _mm256_storeu_pd(dst.add(3 * n + 4), s31);
                _mm256_storeu_pd(dst.add(3 * n + 8), s32);
            }
        }

        #[inline]
        #[target_feature(enable = "avx")]
        unsafe fn row_tile<const VECTORS: usize>(
            left: *const f64,
            right: &[f64],
            dst: *mut f64,
            k: usize,
            n: usize,
            width: usize,
            rows: usize,
            first_depth: bool,
        ) {
            // SAFETY: The caller selects complete AVX vectors and valid row
            // tails. Every arm stays inside those same rows and columns.
            unsafe {
                match rows {
                    4 => tile::<4, VECTORS>(left, right, dst, k, n, width, first_depth),
                    3 => tile::<3, VECTORS>(left, right, dst, k, n, width, first_depth),
                    2 => tile::<2, VECTORS>(left, right, dst, k, n, width, first_depth),
                    1 => tile::<1, VECTORS>(left, right, dst, k, n, width, first_depth),
                    _ => unreachable!("a tile has one to four rows"),
                }
            }
        }

        #[inline]
        #[target_feature(enable = "avx")]
        unsafe fn tile<const ROWS: usize, const VECTORS: usize>(
            left: *const f64,
            right: &[f64],
            dst: *mut f64,
            k: usize,
            n: usize,
            width: usize,
            first_depth: bool,
        ) {
            let mut sums = [[_mm256_setzero_pd(); VECTORS]; ROWS];
            // SAFETY: The caller guarantees ROWS rows with strides k/n and
            // VECTORS complete four-element columns in each source/dest row.
            unsafe {
                if !first_depth {
                    for (row, sums) in sums.iter_mut().enumerate() {
                        for (col, sum) in sums.iter_mut().enumerate() {
                            *sum = _mm256_loadu_pd(dst.add(row * n + col * 4));
                        }
                    }
                }
                for (depth, right_row) in right.chunks_exact(width).enumerate() {
                    let mut b = [_mm256_setzero_pd(); VECTORS];
                    for (col, value) in b.iter_mut().enumerate() {
                        *value = _mm256_loadu_pd(right_row.as_ptr().add(col * 4));
                    }
                    update::<ROWS, VECTORS>(&mut sums, left, k, depth, b);
                }
                for (row, sums) in sums.iter().enumerate() {
                    for (col, sum) in sums.iter().enumerate() {
                        _mm256_storeu_pd(dst.add(row * n + col * 4), *sum);
                    }
                }
            }
        }

        #[inline]
        #[target_feature(enable = "avx")]
        unsafe fn update<const ROWS: usize, const VECTORS: usize>(
            sums: &mut [[__m256d; VECTORS]; ROWS],
            left: *const f64,
            k: usize,
            depth: usize,
            b: [__m256d; VECTORS],
        ) {
            // SAFETY: The caller's tile contains this depth of each left row.
            unsafe {
                for (row, sums) in sums.iter_mut().enumerate() {
                    let coefficient = _mm256_set1_pd(*left.add(row * k + depth));
                    for (sum, value) in sums.iter_mut().zip(b) {
                        *sum = _mm256_add_pd(*sum, _mm256_mul_pd(coefficient, value));
                    }
                }
            }
        }
    }
}
