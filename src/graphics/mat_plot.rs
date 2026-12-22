use super::*;

// Coordinate in the original (unclipped) destination rectangle. For
// magnification sample the centre of each pixel. For reduction sample
// the nearest grid point starting at zero, preserving the origin and
// the central sample of even-sized fields such as diffraction patterns.
fn sample(offset: u32, span: u32, count: usize) -> usize {
    let span = u64::from(span);
    let count = count as u64;
    let start = u64::from(offset) * count;
    ((start + span.min(count) / 2) / span) as usize
}

impl Graphics {
    pub(crate) fn plot_matrix(
        &mut self,
        data: &[f64],
        [xmax, ymax]: [usize; 2],
        base: usize,
        palette: &[u32],
        [x, y, width, height]: [f64; 4],
        limits: Option<[f64; 2]>,
    ) -> BasicResult<()> {
        let invalid = || BasicError::new(ErrorCode::InvalidArgument);
        let (xend, yend) = (x + width, y + height);
        if ![x, y, width, height, xend, yend]
            .into_iter()
            .all(f64::is_finite)
            || width <= 0.
            || height <= 0.
        {
            return Err(invalid());
        }
        let last = palette.len() - 1;
        let range = if let Some([low, high]) = limits {
            if !low.is_finite() || !high.is_finite() || high <= low {
                return Err(invalid());
            }
            // Opposite finite extremes can have an infinite difference.
            let factor = if (high - low).is_infinite() { 0.5 } else { 1. };
            Some((factor * low, factor * high - factor * low, factor))
        } else {
            None
        };
        let stride = ymax + 1;
        let nx = xmax + 1 - base;
        let ny = stride - base;
        // Validate the active cells before altering the framebuffer.
        if !data
            .chunks_exact(stride)
            .skip(base)
            .all(|column| column[base..].iter().all(|v| v.is_finite()))
        {
            return Err(invalid());
        }
        let (x0, y0) = self.user_to_canvas(x, y);
        let (x1, y1) = self.user_to_canvas(xend, yend);
        // In canvas coordinates y grows downwards: include the lower edge
        // and exclude the upper edge. Only allocate for visible columns.
        let left = x0.max(self.w_left);
        let right = x1.min(self.w_right + 1);
        let bottom = y0.min(self.w_bottom);
        let top = y1.max(self.w_top - 1);
        if left >= right || bottom <= top {
            return Ok(());
        }
        let columns: Vec<_> = (left..right)
            .map(|cx| (base + sample(cx.abs_diff(x0), x1.abs_diff(x0), nx)) * stride)
            .collect();
        let mut previous = None;
        for cy in (top + 1..=bottom).rev() {
            let row = base + sample(cy.abs_diff(y0), y0.abs_diff(y1), ny);
            let start = cy as usize * self.width + left as usize;
            let end = start + columns.len();
            if previous == Some(row) {
                self.buffer
                    .copy_within(start + self.width..end + self.width, start);
                continue;
            }
            for (pixel, &column) in self.buffer[start..end].iter_mut().zip(&columns) {
                let value = data[column + row];
                // Normalize first. Precomputing last/span would overflow for
                // tiny spans and round 50% of a 256-color ramp down to 127.
                let level = match range {
                    Some((low, span, factor)) => (value * factor - low) / span * last as f64,
                    None => value - base as f64,
                };
                // Float-to-usize saturates below zero and above usize::MAX.
                *pixel = palette[((level + 0.5) as usize).min(last)];
            }
            previous = Some(row);
        }
        self.buffer_dirty = true;
        Ok(())
    }
}
