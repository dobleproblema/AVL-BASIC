use super::Matrix;

fn try_multiply(
    a: &[f64],
    b: &[f64],
    out: &mut [f64],
    m: usize,
    k: usize,
    n: usize,
    threads: usize,
) -> bool {
    super::try_multiply(Matrix::dense(a, m, k), Matrix::dense(b, k, n), out, threads)
}

#[test]
fn neon_mat_product_preserves_order_across_panels_and_workers() {
    if !std::arch::is_aarch64_feature_detected!("neon") {
        return;
    }

    let (rows, inner, columns) = (37, 259, 137);
    let mut left: Vec<f64> = (0..rows * inner)
        .map(|index| ((17 * index + 29) % 103) as f64 / 37.0 - 1.5)
        .collect();
    let mut right: Vec<f64> = (0..inner * columns)
        .map(|index| ((23 * index + 11) % 107) as f64 / 43.0 - 1.25)
        .collect();
    let middle_row = rows / 2;
    let last_row = rows - 1;
    for row in [0, middle_row, last_row] {
        left[row * inner..(row + 1) * inner].fill(0.0);
    }
    for row in right.chunks_exact_mut(columns) {
        row[..3].fill(0.0);
        row[columns - 1] = 0.0;
    }

    // A fused multiply-add would keep a residual where separate operations
    // produce +0.
    let delta = 2.0_f64.powi(-27);
    left[0] = -1.0;
    left[1] = 1.0 + delta;
    right[0] = 1.0;
    right[columns] = 1.0 - delta;

    // Resetting or reducing partial sums across the depth boundary loses 1.
    let cancellation = middle_row * inner + 127;
    left[cancellation..cancellation + 3].copy_from_slice(&[1.0e16, -1.0e16, 1.0]);
    for depth in 127..130 {
        right[depth * columns + 1] = 1.0;
    }

    // Exercise +0 accumulation and subnormal output in the last row/column.
    let smallest_subnormal = f64::from_bits(1);
    left[last_row * inner] = -0.0;
    right[2] = 1.0;
    left[rows * inner - 1] = smallest_subnormal;
    right[inner * columns - 1] = -1.0;

    left[inner + 3] = f64::INFINITY;
    right[3 * columns + 3] = 1.0;
    left[2 * inner + 4] = f64::NEG_INFINITY;
    right[4 * columns + 4] = 1.0;
    right[5 * columns + 5] = f64::NAN;
    left[3 * inner + 6] = f64::MAX;
    right[6 * columns + 6] = 2.0;

    let mut expected = vec![0.0_f64; rows * columns];
    for (row, cells) in expected.chunks_exact_mut(columns).enumerate() {
        for (column, cell) in cells.iter_mut().enumerate() {
            for depth in 0..inner {
                *cell += left[row * inner + depth] * right[depth * columns + column];
            }
        }
    }
    assert_eq!(expected[0].to_bits(), 0);
    assert_eq!(expected[middle_row * columns + 1], 1.0);
    assert_eq!(expected[last_row * columns + 2].to_bits(), 0);
    assert_eq!(
        expected[rows * columns - 1].to_bits(),
        (-smallest_subnormal).to_bits()
    );
    assert!(expected[columns].is_nan());
    assert_eq!(expected[columns + 3], f64::INFINITY);
    assert_eq!(expected[2 * columns + 4], f64::NEG_INFINITY);
    assert!(expected[5].is_nan());
    assert_eq!(expected[3 * columns + 6], f64::INFINITY);

    let sentinel = -12345.25_f64;
    for workers in [0, 1, 6] {
        let mut guarded_output = vec![sentinel; expected.len() + 2];
        let actual = &mut guarded_output[1..][..expected.len()];
        actual.fill(f64::NAN);
        assert!(try_multiply(
            &left, &right, actual, rows, inner, columns, workers
        ));
        for (index, (&actual, &expected)) in actual.iter().zip(&expected).enumerate() {
            let (row, column) = (index / columns, index % columns);
            if expected.is_nan() {
                // NaN payload selection is architecture-dependent.
                assert!(actual.is_nan(), "workers {workers}, cell {row},{column}");
            } else {
                assert_eq!(
                    actual.to_bits(),
                    expected.to_bits(),
                    "workers {workers}, cell {row},{column}"
                );
            }
        }
        assert_eq!(guarded_output[0].to_bits(), sentinel.to_bits());
        assert_eq!(
            guarded_output[expected.len() + 1].to_bits(),
            sentinel.to_bits()
        );
    }
}

#[test]
fn neon_mat_product_rejects_invalid_shapes_before_writing() {
    let (rows, inner, columns) = (5, 3, 7);
    let left = [1.0; 5 * 3];
    let right = [1.0; 3 * 7];
    let initial = [-12345.25; 5 * 7];
    let mut actual = initial;

    assert!(!try_multiply(
        &left[1..],
        &right,
        &mut actual,
        rows,
        inner,
        columns,
        6
    ));
    assert_eq!(actual, initial);
    assert!(!try_multiply(
        &left,
        &right[1..],
        &mut actual,
        rows,
        inner,
        columns,
        6
    ));
    assert_eq!(actual, initial);
    assert!(!try_multiply(
        &left,
        &right,
        &mut actual[1..],
        rows,
        inner,
        columns,
        6
    ));
    assert_eq!(actual, initial);
    assert!(!try_multiply(&[], &[], &mut actual, rows, 0, columns, 6));
    assert_eq!(actual, initial);
    assert!(!try_multiply(
        &[],
        &right,
        &mut actual[..0],
        0,
        inner,
        columns,
        6
    ));
    assert_eq!(actual, initial);
    assert!(!try_multiply(
        &left,
        &[],
        &mut actual[..0],
        rows,
        inner,
        0,
        6
    ));
    assert_eq!(actual, initial);
    assert!(!try_multiply(
        &[],
        &[],
        &mut actual,
        usize::MAX,
        2,
        columns,
        6
    ));
    assert_eq!(actual, initial);
}
