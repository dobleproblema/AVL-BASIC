use super::*;
use std::ops::Range;

impl Texture {
    // Outside the 24-bit RGB range, so all actual colors remain available.
    pub(super) const HOLE: u32 = 1 << 24;

    pub(crate) fn from_mesh_gscr(screen: &str) -> BasicResult<(Self, bool)> {
        let image = Image::parse(screen)?;
        if image.width == 0 || image.height == 0 {
            return Err(BasicError::new(ErrorCode::InvalidValue));
        }
        let mut pixels = image.pixels()?;
        let cutout = image.encoding == Encoding::Rgba;
        if cutout {
            for pixel in &mut pixels {
                *pixel = if *pixel & 255 < 128 {
                    Self::HOLE
                } else {
                    *pixel >> 8
                };
            }
        }
        Ok((
            Self {
                width: image.width,
                height: image.height,
                pixels,
            },
            cutout,
        ))
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Fog {
    color: u32,
    start: f64,
    end: f64,
}

#[derive(Debug, Default, Clone)]
pub(super) struct MeshEffects {
    pub(super) id: u32,
    pub(super) ids: Option<Vec<u32>>,
    pub(super) fog: Option<Fog>,
    pub(super) depth_clip: Option<[usize; 4]>,
}

impl MeshEffects {
    pub(super) fn clear_ids(&mut self, range: Range<usize>) {
        if let Some(ids) = &mut self.ids {
            ids[range].fill(0);
        }
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn active(&self) -> bool {
        self.ids.is_some() || self.fog.is_some()
    }
}

impl Graphics {
    pub(crate) fn reset_mesh_effects(&mut self) {
        self.mesh_effects = MeshEffects::default();
    }

    pub(crate) fn set_mesh_id(&mut self, id: Option<u32>) {
        let state = &mut self.mesh_effects;
        state.id = id.unwrap_or(0);
        if id.is_none() {
            state.ids = None;
        } else if state.id != 0 && state.ids.is_none() {
            state.ids = Some(vec![0; self.buffer.len()]);
        }
    }

    pub(crate) fn mesh_pick(&self, x: f64, y: f64) -> u32 {
        let Some(ids) = &self.mesh_effects.ids else {
            return 0;
        };
        let (x, y) = self.user_to_canvas(x, y);
        self.index(x, y).map_or(0, |i| ids[i])
    }

    pub(crate) fn set_mesh_fog(&mut self, fog: Option<(u32, f64, f64)>) {
        self.mesh_effects.fog = fog.map(|(color, start, end)| Fog { color, start, end });
    }

    // Called only for fragments that passed both the opacity and depth tests.
    #[inline(always)]
    pub(super) fn write_depth_pixel(&mut self, index: usize, rgb: u32, q: f64) {
        if let Some(ids) = &mut self.mesh_effects.ids {
            ids[index] = self.mesh_effects.id;
        }
        self.buffer[index] = fog_color(self.mesh_effects.fog, rgb, q);
    }
}

#[inline(always)]
pub(super) fn fog_color(fog: Option<Fog>, mut rgb: u32, q: f64) -> u32 {
    if let Some(fog) = fog {
        let z = q.recip();
        if z >= fog.end {
            rgb = fog.color;
        } else if z > fog.start {
            rgb = alpha::blend_rgb(fog.color, rgb, (z - fog.start) / (fog.end - fog.start));
        }
    }
    rgb
}
