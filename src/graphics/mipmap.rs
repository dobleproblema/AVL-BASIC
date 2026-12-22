//! Mip levels belong to the decoded image. Keep a single chain per image:
//! changing the color key replaces it, and replacing the image drops it.
use super::Texture;
use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
pub(super) struct MipCache(Mutex<Option<Arc<Pyramid>>>);

impl Clone for MipCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

#[derive(Debug)]
pub(super) struct Pyramid {
    key: Option<u32>,
    pub(super) levels: Vec<Level>,
}

#[derive(Debug)]
pub(super) struct Level {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) pixels: Box<[u32]>,
    pub(super) scale: [f64; 2],
}

fn sizes(mut w: usize, mut h: usize) -> impl Iterator<Item = (usize, usize)> {
    std::iter::from_fn(move || {
        if w == 1 && h == 1 {
            return None;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        Some((w, h))
    })
}

impl Texture {
    pub(crate) fn mipmap_bytes(&self) -> usize {
        sizes(self.width, self.height)
            .map(|(w, h)| w * h * std::mem::size_of::<u32>())
            .sum()
    }

    pub(super) fn pyramid(&self, key: Option<u32>) -> Arc<Pyramid> {
        self.build_pyramid::<false>(key)
    }

    pub(super) fn rgba_pyramid(&self, key: Option<u32>) -> Arc<Pyramid> {
        self.build_pyramid::<true>(key)
    }

    fn build_pyramid<const RGBA: bool>(&self, key: Option<u32>) -> Arc<Pyramid> {
        // Acquire once before dispatching worker bands. Never lock while
        // sampling a pixel, including when several bands use the same level.
        let mut cache = self.mipmaps.0.lock().unwrap();
        if let Some(chain) = cache.as_ref() {
            if chain.key == key {
                return Arc::clone(chain);
            }
        }
        let mut levels: Vec<Level> = Vec::new();
        for (width, height) in sizes(self.width, self.height) {
            let (src, w, h) = match levels.last() {
                Some(prev) => (&prev.pixels[..], prev.width, prev.height),
                None => (&self.pixels[..], self.width, self.height),
            };
            let mut pixels = Vec::with_capacity(width * height);
            if !RGBA && key.is_none() && w.is_multiple_of(2) && h.is_multiple_of(2) {
                for rows in src.chunks_exact(2 * w) {
                    let (a, b) = rows.split_at(w);
                    for (a, b) in a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0) {
                        let sum =
                            |mask| (a[0] & mask) + (a[1] & mask) + (b[0] & mask) + (b[1] & mask);
                        let rb = ((sum(0xff00ff) + 0x020002) >> 2) & 0xff00ff;
                        let g = ((sum(0x00ff00) + 0x000200) >> 2) & 0x00ff00;
                        pixels.push(rb | g);
                    }
                }
            } else {
                for y in 0..height {
                    for x in 0..width {
                        let mut total = 0.0;
                        let mut coverage = 0.0;
                        let mut rgb = [0.0; 3];
                        for (row, wy) in taps(y, h) {
                            for (col, wx) in taps(x, w) {
                                let color = src[row * w + col];
                                let opacity = match key {
                                    Some(k)
                                        if RGBA && levels.is_empty() && color & 0xffffff == k =>
                                    {
                                        0
                                    }
                                    _ if RGBA => color >> 24,
                                    None => 255,
                                    Some(k) if levels.is_empty() => {
                                        if color == k {
                                            0
                                        } else {
                                            255
                                        }
                                    }
                                    Some(_) => color >> 24,
                                };
                                let weight = wy * wx;
                                total += weight;
                                let contribution = weight * f64::from(opacity);
                                coverage += contribution;
                                for (i, channel) in rgb.iter_mut().enumerate() {
                                    *channel += contribution * f64::from((color >> (8 * i)) & 255);
                                }
                            }
                        }
                        // With a key or RGBA, keep coverage in the high byte so small
                        // opaque areas do not tint an entire coarser level.
                        let mut pixel = 0;
                        if coverage > 0.0 {
                            if RGBA || key.is_some() {
                                pixel = ((coverage / total).round() as u32) << 24;
                            }
                            for (i, sum) in rgb.iter().enumerate() {
                                pixel |= ((sum / coverage).round() as u32) << (8 * i);
                            }
                        }
                        pixels.push(pixel);
                    }
                }
            }
            levels.push(Level {
                width,
                height,
                pixels: pixels.into_boxed_slice(),
                scale: [
                    width as f64 / self.width as f64,
                    height as f64 / self.height as f64,
                ],
            });
        }
        let chain = Arc::new(Pyramid { key, levels });
        *cache = Some(Arc::clone(&chain));
        chain
    }
}

// Exact box overlaps, including the final row/column for odd dimensions.
// Reducing 2*n+1 to n, output i covers [2*i+i/n, 2*i+2+(i+1)/n].
// Multiply the three overlaps by n to obtain integer weights.
fn taps(i: usize, size: usize) -> impl Iterator<Item = (usize, f64)> {
    let weights = if size == 1 {
        [1, 0, 0]
    } else if size.is_multiple_of(2) {
        [1, 1, 0]
    } else {
        [size / 2 - i, size / 2, i + 1]
    };
    (2 * i..)
        .zip(weights)
        .take_while(|&(_, w)| w != 0)
        .map(|(j, w)| (j, w as f64))
}
