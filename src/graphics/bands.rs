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
        &mut self.columns[x][y - self.bottom]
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
    work: usize,
}

impl Extent {
    pub(super) fn add(&mut self, left: usize, right: usize, bottom: usize, top: usize) {
        self.lo = Some(self.lo.map_or(bottom, |lo| lo.min(bottom)));
        self.hi = self.hi.max(top);
        self.work = self
            .work
            .saturating_add((right + 1 - left) * (top + 1 - bottom));
    }

    pub(super) fn draw(
        self,
        graphics: &mut Graphics,
        depth: &mut [f64],
        budget: usize,
        draw: impl Fn(&mut Band<'_>) + Sync,
    ) -> bool {
        let Some(bottom) = self.lo else {
            return false;
        };
        let rows = self.hi + 1 - bottom;
        let workers = available().min(self.work / budget).min(rows / 16);
        if workers < 2 {
            return false;
        }
        self.draw_bands(graphics, depth, workers, draw);
        true
    }

    pub(super) fn draw_bands(
        self,
        graphics: &mut Graphics,
        depth: &mut [f64],
        workers: usize,
        draw: impl Fn(&mut Band<'_>) + Sync,
    ) {
        let bottom = self.lo.expect("nonempty triangle bounds");
        let rows = self.hi + 1 - bottom;
        let width = graphics.width;
        let height = graphics.height;
        let begin = (height - 1 - self.hi) * width;
        let end = begin + width * rows;
        let chunk = rows.div_ceil(workers * 2).max(8).next_multiple_of(8);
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
                    columns: Vec::with_capacity(width),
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
        for col in depth.chunks_exact_mut(height) {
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
