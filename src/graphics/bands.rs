//! Independent bands of complete scanlines. Never reorder triangles in a band.
pub(super) use super::workers::available;
use super::*;
use std::sync::Mutex;

pub(super) fn run<T: Send>(items: &mut [T], workers: usize, draw: impl Fn(&mut T) + Sync) {
    if workers < 2 {
        items.iter_mut().for_each(draw);
        return;
    }
    let pending = Mutex::new(items.iter_mut());
    let worker = || loop {
        let item = pending.lock().unwrap().next();
        let Some(item) = item else {
            break;
        };
        draw(item);
    };
    super::workers::dispatch(workers, worker);
}

/// Vertex lighting is independent. Reuse the raster workers before the bands
/// are submitted, and report errors in the same order as a serial pass.
pub(crate) fn prepare_lighting<T: Copy + Send>(
    input: &[f64],
    stride: usize,
    min_batch: usize,
    prepare: impl Fn(&[f64]) -> BasicResult<T> + Sync,
) -> BasicResult<Vec<T>> {
    let rows = input.chunks_exact(stride);
    let count = rows.len();
    let workers = (count / min_batch).min(available());
    let mut output = Vec::new();
    output
        .try_reserve_exact(count)
        .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
    if workers < 2 {
        for row in rows {
            output.push(prepare(row)?);
        }
        return Ok(output);
    }
    let first = prepare(&input[..stride])?;
    output.resize(count, first);
    let chunk = count.div_ceil(workers * 3);
    let mut jobs: Vec<_> = input[stride..]
        .chunks(stride * chunk)
        .zip(output[1..].chunks_mut(chunk))
        .map(|(src, dest)| (src, dest, Ok(())))
        .collect();
    run(&mut jobs, workers, |(src, dest, result)| {
        *result = src
            .chunks_exact(stride)
            .zip(dest.iter_mut())
            .try_for_each(|(row, point)| {
                *point = prepare(row)?;
                Ok(())
            });
    });
    for (_, _, result) in jobs {
        result?;
    }
    Ok(output)
}

// Full buffers and disjoint row bands share identical interpolation,
// depth and shading code. No worker holds a mutable reference to Graphics.
pub(super) trait Target {
    fn row(&self, y: usize) -> usize;
    fn depth(&mut self, x: usize, y: usize) -> &mut f64;
    fn write_depth_pixel(&mut self, index: usize, color: u32, q: f64);
    fn dirty(&mut self);
    fn limits(&self) -> (usize, usize) {
        (0, usize::MAX)
    }
    fn gouraud(&mut self, raster: DepthRaster<4>)
    where
        Self: Sized,
    {
        Graphics::raster_depth_scalar(self, raster, 0, None)
    }
}

impl Target for (&mut Graphics, &mut [f64]) {
    #[inline(always)]
    fn row(&self, y: usize) -> usize {
        (self.0.height - 1 - y) * self.0.width
    }
    #[inline(always)]
    fn depth(&mut self, x: usize, y: usize) -> &mut f64 {
        &mut self.1[x * self.0.height + y]
    }
    #[inline(always)]
    fn write_depth_pixel(&mut self, index: usize, color: u32, q: f64) {
        self.0.write_depth_pixel(index, color, q);
    }
    fn dirty(&mut self) {
        self.0.buffer_dirty = true;
    }
    fn gouraud(&mut self, raster: DepthRaster<4>) {
        self.0.raster_gouraud::<true>(raster, self.1, self.0.height)
    }
}

pub(super) struct Band<'a> {
    pub(super) bottom: usize,
    pub(super) top: usize,
    width: usize,
    left: usize,
    columns: Vec<&'a mut [f64]>,
    buffer: &'a mut [u32],
    ids: Option<&'a mut [u32]>,
    id: u32,
    fog: Option<mesh_effects::Fog>,
    changed: bool,
}

impl Target for Band<'_> {
    #[inline(always)]
    fn row(&self, y: usize) -> usize {
        (self.top - y) * self.width
    }
    #[inline(always)]
    fn depth(&mut self, x: usize, y: usize) -> &mut f64 {
        &mut self.columns[x - self.left][y - self.bottom]
    }
    #[inline(always)]
    fn write_depth_pixel(&mut self, index: usize, color: u32, q: f64) {
        if let Some(ids) = &mut self.ids {
            ids[index] = self.id;
        }
        self.buffer[index] = mesh_effects::fog_color(self.fog, color, q);
    }
    fn dirty(&mut self) {
        self.changed = true;
    }
    fn limits(&self) -> (usize, usize) {
        (self.bottom, self.top)
    }
}

#[inline(always)]
pub(super) fn clip_rows<const N: usize>(
    target: &impl Target,
    bottom: usize,
    top: usize,
    weights: &mut [f64; 3],
    dy: [f64; 3],
    attrs: &mut [f64; N],
    delta: [f64; N],
) -> Option<(usize, usize)> {
    let (lo, hi) = target.limits();
    let first = bottom.max(lo);
    let last = top.min(hi);
    if first > last {
        return None;
    }
    // Never recompute skipped values via multiplication. That can change
    // rounding at a shared edge, a texel boundary or a nearly tied Z test.
    for _ in bottom..first {
        for i in 0..3 {
            weights[i] += dy[i];
        }
        for i in 0..N {
            attrs[i] += delta[i];
        }
    }
    Some((first, last))
}

// Estimate work by the sum of clipped triangle bounding boxes. Thresholds
// are pixels per worker. Flat fills justify fewer workers than shadow filters.
pub(super) const FLAT: usize = 32_768;
pub(super) const GOURAUD: usize = 16_384;
pub(super) const TEXTURE: usize = 24_576;
pub(super) const SHADOW: usize = 12_288;

#[derive(Default)]
pub(super) struct Extent {
    lo: Option<usize>,
    hi: usize,
    left: usize,
    right: usize,
    work: usize,
}

impl Extent {
    pub(super) fn add(&mut self, left: usize, right: usize, bottom: usize, top: usize) {
        self.left = self.lo.map_or(left, |_| self.left.min(left));
        self.right = self.right.max(right);
        self.lo = Some(self.lo.map_or(bottom, |lo| lo.min(bottom)));
        self.hi = self.hi.max(top);
        self.work = self
            .work
            .saturating_add((right + 1 - left) * (top + 1 - bottom));
    }

    // D(x, y) stores consecutive f64 rows in each column. Bands are split
    // top down in multiples of eight rows. Align their upper end so workers
    // don't share a cache line at every column along a band boundary.
    // Only the storage grows. Each triangle retains its own clipping bounds.
    fn align_texture_bands(&mut self, height: usize, depth: &[f64]) {
        if height.is_multiple_of(8) {
            let end = self.hi + 1;
            let pad = depth[end..].as_ptr().align_offset(64);
            if pad <= height - end {
                self.hi += pad;
            }
        }
    }

    pub(super) fn draw(
        mut self,
        graphics: &mut Graphics,
        depth: &mut [f64],
        budget: usize,
        draw: impl Fn(&mut Band<'_>) + Sync,
    ) -> bool {
        let Some(bottom) = self.lo else {
            return false;
        };
        let rows = self.hi + 1 - bottom;
        let limit = if budget == SHADOW {
            workers::shadow_limit()
        } else {
            available()
        };
        let workers = limit.min(self.work / budget).min(rows / 16);
        if workers < 2 {
            return false;
        }
        // A row that crosses several penumbrae can cost much more than a
        // fully lit row. Give the pool more, smaller jobs on large shadows,
        // so a worker finishing a cheap band can pick up another one.
        let jobs_per_worker = if budget == SHADOW && workers >= 8 {
            5
        } else {
            2
        };
        if budget == TEXTURE {
            self.align_texture_bands(graphics.height, depth);
        }
        self.draw_bands(graphics, depth, workers, jobs_per_worker, draw);
        true
    }

    pub(super) fn draw_bands(
        self,
        graphics: &mut Graphics,
        depth: &mut [f64],
        workers: usize,
        jobs_per_worker: usize,
        draw: impl Fn(&mut Band<'_>) + Sync,
    ) {
        let bottom = self.lo.expect("nonempty triangle bounds");
        let rows = self.hi + 1 - bottom;
        let width = graphics.width;
        let height = graphics.height;
        let begin = (height - 1 - self.hi) * width;
        let end = begin + width * rows;
        let chunk = rows
            .div_ceil(workers * jobs_per_worker)
            .max(8)
            .next_multiple_of(8);
        let state = &mut graphics.mesh_effects;
        let mut ids = state
            .ids
            .as_mut()
            .map(|pixels| pixels[begin..end].chunks_mut(chunk * width));
        let mut jobs: Vec<_> = graphics.buffer[begin..end]
            .chunks_mut(chunk * width)
            .enumerate()
            .map(|(i, pixels)| {
                let top = self.hi - i * chunk;
                Band {
                    bottom: top + 1 - pixels.len() / width,
                    top,
                    width,
                    left: self.left,
                    columns: Vec::with_capacity(self.right + 1 - self.left),
                    buffer: pixels,
                    ids: ids.as_mut().map(|ids| ids.next().unwrap()),
                    id: state.id,
                    fog: state.fog,
                    changed: false,
                }
            })
            .collect();
        // D(x,y) stores columns bottom to top. Split each column in the
        // opposite order to the framebuffer, without transposing or copying it.
        // A small object only touches a fraction of the canvas. Split just
        // the columns within its clipped horizontal bounds among the workers.
        let columns = &mut depth[self.left * height..(self.right + 1) * height];
        for col in columns.chunks_exact_mut(height) {
            for (job, part) in jobs
                .iter_mut()
                .zip(col[bottom..=self.hi].rchunks_mut(chunk))
            {
                job.columns.push(part);
            }
        }
        run(&mut jobs, workers, draw);
        graphics.buffer_dirty |= jobs.iter().any(|b| b.changed);
    }
}

#[cfg(test)]
mod tests {
    use super::Extent;

    #[test]
    fn texture_bands_align_each_depth_column_without_leaving_the_canvas() {
        let data = vec![0.0; 224 * 5 + 8];
        for offset in 0..8 {
            let depth = &data[offset..][..224 * 5];
            let mut extent = Extent::default();
            extent.add(1, 4, 7, 183);
            extent.align_texture_bands(219, depth);
            assert_eq!(extent.hi, 183);
            extent.align_texture_bands(224, depth);
            assert!((183..=190).contains(&extent.hi));
            for col in depth.as_chunks::<224>().0 {
                let split = extent.hi + 1 - 32;
                assert_eq!(col[split..].as_ptr().align_offset(64), 0);
            }
            extent.add(1, 4, 7, 223);
            extent.align_texture_bands(224, depth);
            assert_eq!(extent.hi, 223);
        }
    }
}
