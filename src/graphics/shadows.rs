use super::*;

impl Graphics {
    /// Convert a mesh camera to the same physical raster coordinates as its depth buffer.
    pub(crate) fn mesh_projection(
        &self,
        center: [f64; 2],
        focal: f64,
    ) -> BasicResult<[[f64; 2]; 2]> {
        let [center] = self.map_depth_vertices([center])?;
        let focal = if let Some(scale) = self.scale {
            let (_, _, sx, sy) = self.scale_canvas_geometry(scale);
            [focal * sx, focal * sy]
        } else {
            [focal; 2]
        };
        if focal.iter().any(|f| !f.is_finite() || *f == 0.0) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok([center, focal])
    }

    pub(crate) fn mesh_viewport(&self) -> [usize; 4] {
        [
            self.w_left as usize,
            self.w_right as usize,
            self.height - 1 - self.w_bottom as usize,
            self.height - 1 - self.w_top as usize,
        ]
    }

    pub(crate) fn scaled_shadow_viewport(&self, scale: f64) -> [usize; 4] {
        let axis = |lo: usize, hi: usize| {
            let size = hi - lo + 1;
            let reduced = ((size as f64 * scale).round() as usize).clamp(1, size);
            let first = lo + (size - reduced) / 2;
            (first, first + reduced - 1)
        };
        let [l, r, b, t] = self.mesh_viewport();
        let (left, right) = axis(l, r);
        let (bottom, top) = axis(b, t);
        [left, right, bottom, top]
    }

    // Scale around the viewport midpoint in physical pixels, even if an
    // ORIGIN or SCALE moved the optical center. Convert the shift back to
    // camera coordinates without changing either graphics setting.
    pub(crate) fn shadow_center(&self, center: [f64; 2], scale: f64) -> BasicResult<[f64; 2]> {
        let [original, units] = self.mesh_projection(center, 1.)?;
        let mid = |[l, r, b, t]: [usize; 4]| [(l + r + 1) as f64 * 0.5, (b + t + 1) as f64 * 0.5];
        let before = mid(self.mesh_viewport());
        let after = mid(self.scaled_shadow_viewport(scale));
        Ok(std::array::from_fn(|i| {
            let scaled = after[i] + (original[i] - before[i]) * scale;
            center[i] + (scaled - original[i]) / units[i]
        }))
    }

    pub(crate) fn swap_depth_clip(&mut self, clip: Option<[usize; 4]>) -> Option<[usize; 4]> {
        std::mem::replace(&mut self.mesh_effects.depth_clip, clip)
    }

    #[inline]
    pub(super) fn depth_viewport(&self) -> [f64; 4] {
        if let Some(clip) = self.mesh_effects.depth_clip {
            return clip.map(|v| v as i32 as f64);
        }
        let last = self.height as i32 - 1;
        [
            self.w_left as f64,
            self.w_right as f64,
            (last - self.w_bottom) as f64,
            (last - self.w_top) as f64,
        ]
    }

    /// This is a color-only pass. The original depth, object IDs, sprite ownership
    /// and graphics cursor must survive it.
    pub(crate) fn shade_shadows(
        &mut self,
        depth: &[f64],
        opacity: f64,
        coverage: impl Fn(f64, f64, f64) -> f64 + Sync,
    ) {
        if opacity == 0.0 {
            return;
        }
        let [left, right, bottom, top] = self.mesh_viewport();
        // Fully shadowed pixels share the same opacity. Tabulate the
        // original blend one channel at a time, keeping exact rounding.
        let dark: [u32; 256] = std::array::from_fn(|i| alpha::blend_rgb(0, i as u32, opacity));
        let width = self.width;
        let height = self.height;
        if left > right || bottom > top {
            return;
        }
        let rows = top + 1 - bottom;
        let workers = ((right + 1 - left) * rows / 32_768)
            .min(bands::available())
            .max(1);
        // Keep enough bands to share the expensive shadow edges, without
        // doubling the scheduling overhead on smaller machines.
        let band_rows = if workers > 4 { 16 } else { 32 };
        let workers = workers.min(rows.div_ceil(band_rows));
        let buffer = &mut self.buffer[(height - 1 - top) * width..(height - bottom) * width];
        let mut jobs: Vec<_> = buffer
            .chunks_mut(band_rows * width)
            .enumerate()
            .map(|(i, pixels)| (top - i * band_rows, pixels, false))
            .collect();
        bands::run(&mut jobs, workers, |(last, pixels, wrote)| {
            let top = *last;
            let bottom = top + 1 - pixels.len() / width;
            let mut changed = false;
            // BASIC stores D(x,y) with y contiguous. Only touch the framebuffer for
            // covered pixels, converting y to the top-down layout at that point.
            for x in left..=right {
                let column = &depth[x * height..][bottom..=top];
                for (y, &q) in (bottom..=top).zip(column) {
                    if q <= 0.0 || !q.is_finite() {
                        continue;
                    }
                    let amount = coverage(x as f64 + 0.5, y as f64 + 0.5, q);
                    if amount > 0.0 {
                        let pixel = &mut pixels[(top - y) * width + x];
                        *pixel = if amount == 1.0 {
                            let c = *pixel as usize;
                            (dark[(c >> 16) & 255] << 16)
                                | (dark[(c >> 8) & 255] << 8)
                                | dark[c & 255]
                        } else {
                            alpha::blend_rgb(0, *pixel, opacity * amount)
                        };
                        changed = true;
                    }
                }
            }
            *wrote = changed;
        });
        self.buffer_dirty |= jobs.iter().any(|j| j.2);
    }
}

#[cfg(test)]
#[test]
fn shadow_bands_preserve_the_clipped_scalar_blend() {
    let (width, height) = (563, 321);
    let mut image = Graphics::new_canvas(width, height);
    image.w_left = 9;
    image.w_top = 13;
    image.w_right = width as i32 - 17;
    image.w_bottom = height as i32 - 6;
    for (i, pixel) in image.buffer.iter_mut().enumerate() {
        *pixel = (i as u32).wrapping_mul(123457) & 0x00ff_ffff;
    }
    let depth: Vec<_> = (0..width * height)
        .map(|p| match p % 19 {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => 0.,
            _ => 1. / (1. + (p % 23) as f64),
        })
        .collect();
    let at = |x: f64, y: f64, q: f64| match (x as usize + 3 * y as usize) % 7 {
        0 => 0.,
        1 => q,
        _ => 1.,
    };
    for opacity in [0., 0.26, 0.5, 1.0] {
        let mut actual = image.clone();
        let mut expected = image.buffer.clone();
        let [left, right, bottom, top] = image.mesh_viewport();
        for x in left..=right {
            for y in bottom..=top {
                let q = depth[x * height + y];
                if q.is_finite() && q > 0. {
                    let amount = at(x as f64 + 0.5, y as f64 + 0.5, q);
                    let dst = &mut expected[(height - 1 - y) * width + x];
                    *dst = alpha::blend_rgb(0, *dst, opacity * amount);
                }
            }
        }
        actual.shade_shadows(&depth, opacity, at);
        assert_eq!(actual.buffer, expected);
    }
}
