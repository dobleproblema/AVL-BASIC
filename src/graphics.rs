use crate::error::{BasicError, BasicResult, ErrorCode};
use crate::fonts::{FontKind, font_dimensions, glyph_chars, glyph_rows};
use std::collections::{HashMap, HashSet};
use std::path::Path;

mod antialias;
#[cfg(test)]
mod antialias_tests;
mod bilinear;
mod circle_outline;
mod circle_stroke;
mod graph_stroke;
pub(crate) use graph_stroke::GraphStroke;
#[path = "graphics/gscr.rs"]
mod gscr;
mod light_map;
mod mat_plot;
mod mipmap;
mod rgba_texture;
mod texture_filter;
#[cfg(test)]
mod texture_filter_tests;
pub(crate) use light_map::{shadow_region, LightMap, LightView};
use texture_filter::Sampler;
mod bands;
pub(crate) use bands::prepare_lighting;
mod receivers;
mod workers;
pub(crate) use receivers::ReceiverMesh;
mod mesh_effects;
mod shadows;
use gscr::{parse_rgb as parse_gscr, Encoding, Image};

#[cfg(target_arch = "x86_64")]
#[path = "graphics/gouraud.rs"]
mod gouraud;

#[derive(Debug, Clone)]
pub struct Graphics {
    pub width: usize,
    pub height: usize,
    buffer: Vec<u32>,
    owner: Vec<i32>,
    mesh_effects: mesh_effects::MeshEffects,
    current_color: u32,
    background_color: u32,
    origin_x: i32,
    origin_y: i32,
    w_left: i32,
    w_top: i32,
    w_right: i32,
    w_bottom: i32,
    cursor_x: i32,
    cursor_y: i32,
    cursor_user_x: f64,
    cursor_user_y: f64,
    text_col: i32,
    text_row: i32,
    font: FontKind,
    text_transparent: bool,
    ldir: f64,
    // PENWIDTH accepts 1, 2 or 4. A byte leaves room for the three
    // switches without enlarging the interpreter's graphics state.
    pen_width: u8,
    mask: u8,
    pub(crate) antialias: bool,
    pub(crate) filters: TextureFilters,
    scale: Option<Scale>,
    cross_at_x: Option<f64>,
    cross_at_y: Option<f64>,
    graph_range: Option<(f64, f64, f64, f64)>,
    graph_x_axis_range: Option<(f64, f64)>,
    graph_y_axis_range: Option<(f64, f64)>,
    x_axis_label_bboxes: Vec<(i32, i32, i32, i32)>,
    y_axis_label_bboxes: Vec<(i32, i32, i32, i32)>,
    collision_mode: i32,
    collision_color: Option<u32>,
    hit: bool,
    hit_color: bool,
    hit_sprite: bool,
    hit_color_rgb: u32,
    hit_id: i32,
    sprites: HashMap<i32, SpriteMemory>,
    buffer_dirty: bool,
}

#[derive(Debug, Clone, Copy)]
struct Scale {
    xmin: f64,
    xmax: f64,
    ymin: f64,
    ymax: f64,
    border: i32,
}

// The BASIC value and any number of sprite IDs can share this immutable
// snapshot. Replacing the value must not change an already registered sprite.
#[derive(Debug, Clone)]
pub(crate) struct SpriteImage(std::sync::Arc<SpritePixels>);

#[derive(Debug)]
struct SpritePixels {
    width: usize,
    height: usize,
    rgba: bool,
    data: Vec<u32>,
    // Source alpha is immutable. A MOVE may choose another color key.
    spans: Vec<std::ops::Range<u32>>,
}

impl SpriteImage {
    pub(crate) fn decode(source: &str) -> BasicResult<Self> {
        let image = Image::parse(source)?;
        let data = image.pixels()?;
        let rgba = image.encoding == Encoding::Rgba;
        // Don't spend more than an eighth of the image size on row bounds.
        let spans = if rgba && image.width >= 16 {
            data.chunks_exact(image.width)
                .map(|row| {
                    let visible = |p: &u32| *p as u8 != 0;
                    match row.iter().position(visible) {
                        None => 0..0,
                        Some(left) => {
                            left as u32..row.iter().rposition(visible).unwrap() as u32 + 1
                        }
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(Self(std::sync::Arc::new(SpritePixels {
            width: image.width,
            height: image.height,
            rgba,
            data,
            spans,
        })))
    }

    pub(crate) fn storage_bytes(&self) -> usize {
        self.0.data.capacity() * std::mem::size_of::<u32>()
            + self.0.spans.capacity() * std::mem::size_of::<std::ops::Range<u32>>()
    }
}

#[derive(Debug, Clone)]
struct SpriteMemory {
    image: SpriteImage,
    transparent: Option<u32>,
    alpha: f64,
    footprint: SpriteFootprint,
}

// The owner map already records holes and overlaps. An ID can only own
// pixels inside the clipped rectangle of its last draw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct SpriteFootprint {
    column: usize,
    row: usize,
    width: usize,
    height: usize,
    canvas: usize,
}

impl SpriteFootprint {
    // Source offset, canvas offset and count for each potentially visible row.
    fn rows<'a>(
        &'a self,
        image: &'a SpritePixels,
        stride: usize,
    ) -> impl Iterator<Item = (usize, usize, usize)> + 'a {
        (0..self.height).filter_map(move |i| {
            let y = self.row + i;
            let mut first = self.column;
            let mut end = first + self.width;
            if let Some(span) = image.spans.get(y) {
                first = first.max(span.start as usize);
                end = end.min(span.end as usize);
                if first >= end {
                    return None;
                }
            }
            let start = self.canvas + i * stride + (first - self.column);
            Some((y * image.width + first, start, end - first))
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TextureFilters {
    pub(crate) bilinear: bool,
    pub(crate) mipmap: bool,
}

#[derive(Debug, Clone)]
pub struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
    mipmaps: mipmap::MipCache,
}

// Keep the immutable pixel view separate from the lazily updated cache.
#[derive(Clone, Copy)]
struct Texels<'a> {
    width: usize,
    height: usize,
    pixels: &'a [u32],
    limits: [f64; 2],
    masks: [usize; 2],
}

#[derive(Debug, Clone, Copy)]
struct TexturedVertex {
    x: i32,
    y: i32,
    u: f64,
    v: f64,
}

/// Fully validated, clipped interpolation state. Preparing all triangles of a
/// quad first keeps invalid arithmetic from leaving a partially drawn quad.
#[derive(Debug, Clone, Copy)]
struct PerspectiveTextureRaster {
    left: usize,
    right: usize,
    bottom: usize,
    top: usize,
    weight_dx: [f64; 3],
    weight_dy: [f64; 3],
    row_weights: [f64; 3],
    attribute_dx: [f64; 6],
    attribute_dy: [f64; 6],
    row_attributes: [f64; 6],
}

#[derive(Clone, Copy)]
struct PreparedPerspectiveTextureTriangle {
    raster: PerspectiveTextureRaster,
    white: bool,
}

struct PreparedPerspectiveTexturePolygon<const T: usize> {
    triangles: [Option<PreparedPerspectiveTextureTriangle>; T],
    endpoint: (f64, f64),
}

pub(crate) struct PreparedTextureMesh {
    triangles: Vec<PreparedPerspectiveTextureTriangle>,
    endpoint: Option<(f64, f64)>,
}

#[derive(Clone, Copy)]
struct DepthRaster<const ATTRS: usize> {
    left: usize,
    right: usize,
    bottom: usize,
    top: usize,
    weight_dx: [f64; 3],
    weight_dy: [f64; 3],
    row_weights: [f64; 3],
    attribute_dx: [f64; ATTRS],
    attribute_dy: [f64; ATTRS],
    row_attributes: [f64; ATTRS],
}

pub(crate) struct PreparedGouraudMesh {
    triangles: Vec<DepthRaster<4>>,
    endpoint: Option<(f64, f64)>,
}

pub(crate) struct PreparedFlatMesh {
    triangles: Vec<(DepthRaster<1>, u32)>,
    endpoint: Option<(f64, f64)>,
}

struct DepthLinePixel {
    x: usize,
    y: usize,
    q: f64,
    rgb: u32,
    coverage: u32,
}

impl Texture {
    pub(crate) fn decode_image(screen: &str) -> BasicResult<(Self, bool)> {
        let image = Image::parse(screen)?;
        if image.width == 0 || image.height == 0 {
            return Err(BasicError::new(ErrorCode::InvalidValue));
        }
        let mut pixels = image.pixels()?;
        let rgba = image.encoding == Encoding::Rgba;
        if rgba {
            for pixel in &mut pixels {
                // Store alpha in the high byte, with RGB in its usual place.
                *pixel = pixel.rotate_right(8);
            }
        }
        Ok((
            Self {
                width: image.width,
                height: image.height,
                pixels,
                mipmaps: Default::default(),
            },
            rgba,
        ))
    }

    pub(crate) fn storage_bytes(&self) -> usize {
        self.pixels.capacity() * std::mem::size_of::<u32>()
    }

    pub fn from_gscr(screen: &str) -> BasicResult<Self> {
        let (width, height, pixels) = parse_gscr(screen)?;
        if width == 0 || height == 0 {
            return Err(BasicError::new(ErrorCode::InvalidValue));
        }
        Ok(Self {
            width,
            height,
            pixels,
            mipmaps: Default::default(),
        })
    }

    #[inline]
    fn texels(&self) -> Texels<'_> {
        Texels::new(self.width, self.height, &self.pixels)
    }

    #[cfg(test)]
    fn sample_wrapped(&self, u: f64, v: f64) -> u32 {
        self.texels().sample_wrapped(u, v)
    }

    #[inline]
    fn wrapped_coordinate(value: f64, size: usize) -> usize {
        // For normal UVs, reduce the integer part without a floating
        // remainder. Keep the original operation at extreme magnitudes.
        if value.abs() < (1u64 << 52) as f64 {
            bilinear::wrap(bilinear::floor(value), size)
        } else {
            value.floor().rem_euclid(size as f64) as usize
        }
    }
}

impl<'a> Texels<'a> {
    #[inline]
    fn new(width: usize, height: usize, pixels: &'a [u32]) -> Self {
        // For each power-of-two axis a mask wraps every nonnegative i64.
        // On other axes take the first tile directly and wrap outside it.
        let axis = |size: usize| {
            if size.is_power_of_two() {
                (-(i64::MIN as f64), size - 1)
            } else {
                (size as f64, usize::MAX)
            }
        };
        let (u, x) = axis(width);
        let (v, y) = axis(height);
        Self {
            width,
            height,
            pixels,
            limits: [u, v],
            masks: [x, y],
        }
    }

    #[inline(always)]
    fn sample_wrapped(&self, u: f64, v: f64) -> u32 {
        if u >= 0.0 && u < self.limits[0] && v >= 0.0 && v < self.limits[1] {
            // SAFETY: both bounds are at most 2^63. The comparisons exclude
            // nonfinite values, negatives and values outside the i64 range.
            let col = unsafe { u.to_int_unchecked::<i64>() } as usize & self.masks[0];
            let logical_row = unsafe { v.to_int_unchecked::<i64>() } as usize & self.masks[1];
            let row = self.height - 1 - logical_row;
            return self.pixels[row * self.width + col];
        }
        let col = Texture::wrapped_coordinate(u, self.width);
        let logical_row = Texture::wrapped_coordinate(v, self.height);
        let row = self.height - 1 - logical_row;
        self.pixels[row * self.width + col]
    }
}

impl Default for Graphics {
    fn default() -> Self {
        Self::new(640)
    }
}

impl Graphics {
    pub(crate) fn mode_dimensions(mode_width: usize) -> Option<(usize, usize)> {
        match mode_width {
            640 => Some((640, 480)),
            800 => Some((800, 600)),
            960 => Some((960, 540)),
            1024 => Some((1024, 768)),
            1280 => Some((1280, 720)),
            _ => None,
        }
    }

    pub fn new(mode_width: usize) -> Self {
        let (width, height) = Self::mode_dimensions(mode_width).unwrap_or((640, 480));
        Self::new_canvas(width, height)
    }

    fn new_canvas(width: usize, height: usize) -> Self {
        let background_color = 0x000000;
        Self {
            width,
            height,
            buffer: vec![background_color; width * height],
            owner: vec![0; width * height],
            mesh_effects: Default::default(),
            current_color: 0xffffff,
            background_color,
            origin_x: 0,
            origin_y: 0,
            w_left: 0,
            w_top: 0,
            w_right: width as i32 - 1,
            w_bottom: height as i32 - 1,
            cursor_x: 0,
            cursor_y: 0,
            cursor_user_x: 0.0,
            cursor_user_y: 0.0,
            text_col: 0,
            text_row: 0,
            font: FontKind::Small,
            text_transparent: false,
            ldir: 0.0,
            pen_width: 1,
            mask: 255,
            antialias: false,
            filters: TextureFilters::default(),
            scale: None,
            cross_at_x: None,
            cross_at_y: None,
            graph_range: None,
            graph_x_axis_range: None,
            graph_y_axis_range: None,
            x_axis_label_bboxes: Vec::new(),
            y_axis_label_bboxes: Vec::new(),
            collision_mode: 0,
            collision_color: None,
            hit: false,
            hit_color: false,
            hit_sprite: false,
            hit_color_rgb: 0,
            hit_id: 0,
            sprites: HashMap::new(),
            buffer_dirty: true,
        }
    }

    pub fn reset_state(&mut self) {
        let (width, height) = (self.width, self.height);
        let mut buffer = std::mem::take(&mut self.buffer);
        *self = Self::new_canvas(width, height);
        debug_assert_eq!(buffer.len(), self.buffer.len());
        buffer.fill(self.background_color);
        self.buffer = buffer;
    }

    pub fn reset_window_state_preserving_buffer(&mut self) {
        self.current_color = 0xffffff;
        self.background_color = 0x000000;
        self.origin_x = 0;
        self.origin_y = 0;
        self.reset_viewport();
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.cursor_user_x = 0.0;
        self.cursor_user_y = 0.0;
        self.text_col = 0;
        self.text_row = 0;
        self.font = FontKind::Small;
        self.text_transparent = false;
        self.ldir = 0.0;
        self.pen_width = 1;
        self.mask = 255;
        self.scale = None;
        self.cross_at_x = None;
        self.cross_at_y = None;
        self.reset_graph_ranges();
        self.x_axis_label_bboxes.clear();
        self.y_axis_label_bboxes.clear();
        self.collision_mode = 0;
        self.collision_color = None;
        self.reset_sprite_hits();
        self.owner.fill(0);
        self.reset_mesh_effects();
        self.sprites.clear();
    }

    pub fn set_mode(&mut self, mode_width: usize) -> BasicResult<()> {
        let Some((new_width, new_height)) = Self::mode_dimensions(mode_width) else {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        };
        self.set_mode_dimensions(new_width, new_height)
    }

    pub(crate) fn validate_mode_dimensions(
        &self,
        new_width: usize,
        new_height: usize,
    ) -> BasicResult<()> {
        if !matches!(
            (new_width, new_height),
            (640, 480) | (640, 360) | (800, 600) | (960, 540) | (1024, 768) | (1280, 720)
        ) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        if let Some(scale) = self.scale {
            let double_border = scale.border.saturating_mul(2);
            let viewport_width = new_width as i32 - 1;
            let viewport_height = new_height as i32 - 1;
            if double_border >= viewport_width || double_border >= viewport_height {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
        }
        Ok(())
    }

    pub fn set_mode_dimensions(&mut self, new_width: usize, new_height: usize) -> BasicResult<()> {
        self.validate_mode_dimensions(new_width, new_height)?;
        let mut reusable_buffer = (new_width == self.width && new_height == self.height)
            .then(|| std::mem::take(&mut self.buffer));
        let current_color = self.current_color;
        let background_color = self.background_color;
        let font = self.font;
        let ldir = self.ldir;
        let scale = self.scale;
        let (antialias, filters) = (self.antialias, self.filters);
        *self = Self::new_canvas(new_width, new_height);
        self.antialias = antialias;
        self.filters = filters;
        self.current_color = current_color;
        self.background_color = background_color;
        self.font = font;
        self.ldir = ldir;
        self.scale = scale;
        if let Some(mut buffer) = reusable_buffer.take() {
            debug_assert_eq!(buffer.len(), self.buffer.len());
            buffer.fill(background_color);
            self.buffer = buffer;
        }
        self.clg();
        Ok(())
    }

    pub fn clg(&mut self) {
        self.x_axis_label_bboxes.clear();
        self.y_axis_label_bboxes.clear();
        let left = self.w_left.max(0) as usize;
        let right = self.w_right.min(self.width as i32 - 1) as usize;
        let top = self.w_top.max(0) as usize;
        let bottom = self.w_bottom.min(self.height as i32 - 1) as usize;
        if left <= right && top <= bottom {
            self.buffer_dirty = true;
            for y in top..=bottom {
                let start = y * self.width + left;
                let end = y * self.width + right + 1;
                self.buffer[start..end].fill(self.background_color);
                self.owner[start..end].fill(0);
                self.mesh_effects.clear_ids(start..end);
            }
        }
        self.reset_sprite_hits();
        self.move_to(0.0, 0.0);
        self.locate(0, 0);
    }

    pub fn set_ink(&mut self, color: i32) {
        self.current_color = resolve_color_number(color);
    }

    pub fn set_ink_rgb(&mut self, r: i32, g: i32, b: i32) -> BasicResult<()> {
        self.current_color = rgb_number(r, g, b)? as u32;
        Ok(())
    }

    pub fn set_paper(&mut self, color: i32) {
        self.background_color = resolve_color_number(color);
    }

    pub fn set_paper_rgb(&mut self, r: i32, g: i32, b: i32) -> BasicResult<()> {
        self.background_color = rgb_number(r, g, b)? as u32;
        Ok(())
    }

    pub fn set_pen_width(&mut self, width: i32) -> BasicResult<()> {
        if !matches!(width, 1 | 2 | 4) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.pen_width = width as u8;
        Ok(())
    }

    pub fn set_mask(&mut self, mask: Option<i32>) -> BasicResult<()> {
        let mask = mask.unwrap_or(255);
        if !(0..=255).contains(&mask) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.mask = mask as u8;
        Ok(())
    }

    /// Sets the physical origin and optional bottom-left viewport.  An explicit
    /// SCALE maps into the saved viewport and ignores the origin translation
    /// until the user scale is disabled.
    pub fn set_origin(
        &mut self,
        x: i32,
        y: i32,
        viewport: Option<(i32, i32, i32, i32)>,
    ) -> BasicResult<()> {
        let (left, right, top, bottom) =
            viewport.unwrap_or((0, self.width as i32 - 1, self.height as i32 - 1, 0));
        let left = left.clamp(0, self.width as i32 - 1);
        let right = right.clamp(0, self.width as i32 - 1);
        let top = top.clamp(0, self.height as i32 - 1);
        let bottom = bottom.clamp(0, self.height as i32 - 1);
        if left >= right || bottom >= top {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        if let Some(scale) = self.scale {
            let double_border = scale.border.saturating_mul(2);
            let viewport_width = right - left;
            let viewport_height = top - bottom;
            if double_border >= viewport_width || double_border >= viewport_height {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
        }
        self.origin_x = x;
        self.origin_y = y;
        self.w_left = left;
        self.w_right = right;
        self.w_top = self.height as i32 - 1 - top;
        self.w_bottom = self.height as i32 - 1 - bottom;
        self.reset_graph_ranges();
        self.move_to(0.0, 0.0);
        Ok(())
    }

    pub fn set_scale(&mut self, args: Option<(f64, f64, f64, f64, i32)>) -> BasicResult<()> {
        let saved_canvas_x = self.cursor_x;
        let saved_canvas_y = self.logical_y_to_canvas(self.cursor_y);
        if let Some((xmin, xmax, ymin, ymax, border)) = args {
            let double_border = border.saturating_mul(2);
            let viewport_width = self.w_right - self.w_left;
            let viewport_height = self.w_bottom - self.w_top;
            if !xmin.is_finite()
                || !xmax.is_finite()
                || !ymin.is_finite()
                || !ymax.is_finite()
                || xmax <= xmin
                || ymax <= ymin
                || border < 0
                || double_border >= viewport_width
                || double_border >= viewport_height
            {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            self.scale = Some(Scale {
                xmin,
                xmax,
                ymin,
                ymax,
                border,
            });
        } else {
            self.scale = None;
        }
        self.reset_graph_ranges();
        self.set_cursor_from_canvas(saved_canvas_x, saved_canvas_y);
        Ok(())
    }

    pub fn has_explicit_scale(&self) -> bool {
        self.scale.is_some()
    }

    pub fn scale_bounds(&self) -> (f64, f64, f64, f64) {
        if let Some(scale) = self.scale {
            (scale.xmin, scale.xmax, scale.ymin, scale.ymax)
        } else {
            (
                0.0,
                self.width.saturating_sub(1) as f64,
                0.0,
                self.height.saturating_sub(1) as f64,
            )
        }
    }

    pub fn set_cross_at(&mut self, cross: Option<(f64, f64)>) -> BasicResult<()> {
        if let Some((x, y)) = cross {
            if !x.is_finite() || !y.is_finite() {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            self.cross_at_x = Some(x);
            self.cross_at_y = Some(y);
        } else {
            self.cross_at_x = None;
            self.cross_at_y = None;
        }
        Ok(())
    }

    pub fn set_graph_range(&mut self, range: Option<(f64, f64, f64, f64)>) -> BasicResult<()> {
        let Some((xmin, xmax, ymin, ymax)) = range else {
            self.graph_range = None;
            return Ok(());
        };
        if !self.has_explicit_scale()
            || !xmin.is_finite()
            || !xmax.is_finite()
            || !ymin.is_finite()
            || !ymax.is_finite()
            || xmax <= xmin
            || ymax <= ymin
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let (sxmin, sxmax, symin, symax) = self.scale_bounds();
        let eps = 1e-12;
        if xmin < sxmin - eps || xmax > sxmax + eps || ymin < symin - eps || ymax > symax + eps {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.graph_range = Some((xmin, xmax, ymin, ymax));
        Ok(())
    }

    pub fn graph_plot_bounds(&self) -> BasicResult<(f64, f64, f64, f64)> {
        if !self.has_explicit_scale() {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        if let Some(range) = self.graph_range {
            return Ok(range);
        }
        let (sxmin, sxmax, symin, symax) = self.scale_bounds();
        let (xmin, xmax) = self.graph_x_axis_range.unwrap_or((sxmin, sxmax));
        let (ymin, ymax) = self.graph_y_axis_range.unwrap_or((symin, symax));
        Ok((
            xmin.min(xmax),
            xmin.max(xmax),
            ymin.min(ymax),
            ymin.max(ymax),
        ))
    }

    pub fn graph_effective_pixel_width(&self, xmin: f64, xmax: f64, y: f64) -> usize {
        let (x0, _) = self.user_to_canvas(xmin, y);
        let (x1, _) = self.user_to_canvas(xmax, y);
        (x1 - x0).unsigned_abs().max(1) as usize
    }

    pub fn x_axis_auto_spacing(&self, xmin: f64, xmax: f64, orientation: i32) -> f64 {
        if !xmin.is_finite() || !xmax.is_finite() || xmin == xmax {
            return 1.0;
        }
        let (minimum, maximum) = (xmin.min(xmax), xmin.max(xmax));
        let y = self.cross_at_y.unwrap_or(0.0);
        let crossing = self.cross_at_x.unwrap_or(0.0);
        let center = if (minimum..=maximum).contains(&crossing) {
            crossing
        } else {
            minimum
        };
        let (start, end) = self.x_axis_canvas_span(y, minimum, maximum, self.scale_border());
        automatic_axis_spacing(
            minimum,
            maximum,
            center,
            (i64::from(end) - i64::from(start) + 1).max(1) as f64,
            orientation != 0,
        )
    }

    pub fn y_axis_auto_spacing(&self, ymin: f64, ymax: f64) -> f64 {
        if !ymin.is_finite() || !ymax.is_finite() || ymin == ymax {
            return 1.0;
        }
        let (minimum, maximum) = (ymin.min(ymax), ymin.max(ymax));
        let x = self.cross_at_x.unwrap_or(0.0);
        let crossing = self.cross_at_y.unwrap_or(0.0);
        let center = if (minimum..=maximum).contains(&crossing) {
            crossing
        } else {
            minimum
        };
        let (start, end) = self.y_axis_canvas_span(x, minimum, maximum, self.scale_border());
        automatic_axis_spacing(
            minimum,
            maximum,
            center,
            (i64::from(end) - i64::from(start) + 1).max(1) as f64,
            true,
        )
    }

    pub fn draw_x_axis(
        &mut self,
        tic: f64,
        xmin: f64,
        xmax: f64,
        explicit_range: bool,
        label_side: i32,
        orientation: i32,
        force_scientific_labels: bool,
        subdivisions: i32,
    ) -> BasicResult<()> {
        let y = self.cross_at_y.unwrap_or(0.0);
        let border = self.scale_border();
        let viewport_width = self.w_right - self.w_left + 1;
        if !self.has_explicit_scale()
            || !tic.is_finite()
            || !xmin.is_finite()
            || !xmax.is_finite()
            || xmin == xmax
            || border < 0
            || border * 2 >= viewport_width
            || !matches!(orientation, 0 | 1 | 2)
            || subdivisions < 1
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.buffer_dirty = true;
        let left = xmin.min(xmax);
        let right = xmin.max(xmax);
        let (axis_start, axis_end) = self.x_axis_canvas_span(y, left, right, border);
        let (_, y_pixel) = self.user_to_canvas(0.0, y);
        let mut mask_phase = 0;
        if axis_start <= axis_end {
            for x in axis_start..=axis_end {
                if self.over_y_axis_label(x, y_pixel) {
                    continue;
                }
                self.draw_masked_axis_pixel(x, y_pixel, &mut mask_phase);
            }
        }
        self.x_axis_label_bboxes.clear();
        if tic != 0.0 {
            let show_labels = label_side >= 0;
            let labels_below = label_side == 0;
            self.draw_x_axis_ticks(
                y,
                tic.abs(),
                left,
                right,
                axis_start,
                axis_end,
                labels_below,
                show_labels,
                orientation,
                force_scientific_labels,
                subdivisions,
                &mut mask_phase,
            );
        }
        if explicit_range {
            self.graph_x_axis_range = Some((left, right));
        }
        Ok(())
    }

    pub fn draw_y_axis(
        &mut self,
        tic: f64,
        ymin: f64,
        ymax: f64,
        explicit_range: bool,
        label_side: i32,
        force_scientific_labels: bool,
        subdivisions: i32,
    ) -> BasicResult<()> {
        let x = self.cross_at_x.unwrap_or(0.0);
        let border = self.scale_border();
        let viewport_height = self.w_bottom - self.w_top + 1;
        if !self.has_explicit_scale()
            || !tic.is_finite()
            || !ymin.is_finite()
            || !ymax.is_finite()
            || ymin == ymax
            || border < 0
            || border * 2 >= viewport_height
            || subdivisions < 1
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.buffer_dirty = true;
        let bottom = ymin.min(ymax);
        let top = ymin.max(ymax);
        let (axis_start, axis_end) = self.y_axis_canvas_span(x, bottom, top, border);
        let (x_pixel, _) = self.user_to_canvas(x, 0.0);
        let mut mask_phase = 0;
        if axis_start <= axis_end {
            for y in axis_start..=axis_end {
                if self.over_x_axis_label(x_pixel, y) {
                    continue;
                }
                self.draw_masked_axis_pixel(x_pixel, y, &mut mask_phase);
            }
        }
        self.y_axis_label_bboxes.clear();
        if tic != 0.0 {
            let show_labels = label_side >= 0;
            let labels_left = label_side == 0;
            self.draw_y_axis_ticks(
                x,
                tic.abs(),
                bottom,
                top,
                axis_start,
                axis_end,
                labels_left,
                show_labels,
                force_scientific_labels,
                subdivisions,
                &mut mask_phase,
            );
        }
        if explicit_range {
            self.graph_y_axis_range = Some((bottom, top));
        }
        Ok(())
    }

    pub fn move_to(&mut self, x: f64, y: f64) {
        let (cx, cy) = self.user_to_canvas(x, y);
        self.cursor_x = cx;
        self.cursor_y = self.canvas_y_to_logical(cy);
        self.cursor_user_x = x;
        self.cursor_user_y = y;
    }

    pub fn set_cursor_from_logical_screen(&mut self, x: i32, y: i32) {
        let canvas_y = self.height as i32 - 1 - y;
        self.set_cursor_from_canvas(x, canvas_y);
    }

    pub fn logical_screen_to_user(&self, x: i32, y: i32) -> (f64, f64) {
        let canvas_y = self.height as i32 - 1 - y;
        self.canvas_to_user(x, canvas_y)
    }

    pub fn plot(&mut self, x: f64, y: f64, color: Option<i32>) {
        let (cx, cy) = self.user_to_canvas(x, y);
        self.buffer_dirty = true;
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        self.draw_brush(cx, cy, color);
        self.cursor_x = cx;
        self.cursor_y = self.canvas_y_to_logical(cy);
        self.cursor_user_x = x;
        self.cursor_user_y = y;
    }

    pub fn draw_to(&mut self, x: f64, y: f64, color: Option<i32>) {
        let start = (self.cursor_x, self.logical_y_to_canvas(self.cursor_y));
        let end = self.user_to_canvas(x, y);
        self.buffer_dirty = true;
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        self.line_canvas(start.0, start.1, end.0, end.1, color);
        self.cursor_x = end.0;
        self.cursor_y = self.canvas_y_to_logical(end.1);
        self.cursor_user_x = x;
        self.cursor_user_y = y;
    }

    pub fn line_between(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, color: Option<i32>) {
        let p1 = self.user_to_canvas(x1, y1);
        let p2 = self.user_to_canvas(x2, y2);
        self.buffer_dirty = true;
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        self.line_canvas(p1.0, p1.1, p2.0, p2.1, color);
        self.cursor_x = p2.0;
        self.cursor_y = self.canvas_y_to_logical(p2.1);
        self.cursor_user_x = x2;
        self.cursor_user_y = y2;
    }

    pub fn line_between_with_mask_phase(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        color: Option<i32>,
        mask_phase: u8,
        skip_first_pixel: bool,
    ) -> (u8, bool) {
        let p1 = self.user_to_canvas(x1, y1);
        let p2 = self.user_to_canvas(x2, y2);
        if skip_first_pixel && p1 == p2 {
            return (mask_phase, false);
        }
        self.buffer_dirty = true;
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        let next_phase =
            self.line_canvas_phase(p1.0, p1.1, p2.0, p2.1, color, mask_phase, skip_first_pixel);
        self.cursor_x = p2.0;
        self.cursor_y = self.canvas_y_to_logical(p2.1);
        self.cursor_user_x = x2;
        self.cursor_user_y = y2;
        (next_phase, p1 != p2 || !skip_first_pixel)
    }

    pub fn rectangle(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        color: Option<i32>,
        filled: bool,
    ) {
        let (ax, ay) = self.user_to_canvas(x1, y1);
        let (bx, by) = if filled && x1 == x2 && y1 == y2 {
            (ax, ay)
        } else {
            self.user_to_canvas(x2, y2)
        };
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        let min_x = ax.min(bx);
        let max_x = ax.max(bx);
        let min_y = ay.min(by);
        let max_y = ay.max(by);
        self.buffer_dirty = true;
        if filled {
            self.fill_canvas_rect(min_x, min_y, max_x, max_y, color);
        } else {
            self.line_canvas(min_x, min_y, max_x, min_y, color);
            self.line_canvas(max_x, min_y, max_x, max_y, color);
            self.line_canvas(max_x, max_y, min_x, max_y, color);
            self.line_canvas(min_x, max_y, min_x, min_y, color);
        }
    }

    pub fn filled_rectangle_unscaled(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        color: Option<i32>,
    ) -> bool {
        if self.scale.is_some() {
            return false;
        }
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        let ax = round_unscaled_canvas_coord(x1) + self.origin_x;
        let ay = self.height as i32 - 1 - (round_unscaled_canvas_coord(y1) + self.origin_y);
        let (bx, by) = if x1 == x2 && y1 == y2 {
            (ax, ay)
        } else {
            (
                round_unscaled_canvas_coord(x2) + self.origin_x,
                self.height as i32 - 1 - (round_unscaled_canvas_coord(y2) + self.origin_y),
            )
        };
        self.buffer_dirty = true;
        self.fill_canvas_rect(ax, ay, bx, by, color);
        true
    }

    pub fn triangle(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        color: Option<i32>,
        filled: bool,
    ) {
        let p0 = self.user_to_canvas(x0, y0);
        let p1 = self.user_to_canvas(x1, y1);
        let p2 = self.user_to_canvas(x2, y2);
        self.buffer_dirty = true;
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        if filled {
            self.filled_triangle_canvas(p0, p1, p2, color);
        } else {
            let phase = self.line_canvas_phase(p0.0, p0.1, p1.0, p1.1, color, 0, false);
            let phase = self.line_canvas_phase(p1.0, p1.1, p2.0, p2.1, color, phase, true);
            self.line_canvas_phase(p2.0, p2.1, p0.0, p0.1, color, phase, true);
        }
        self.cursor_x = p2.0;
        self.cursor_y = self.canvas_y_to_logical(p2.1);
        self.cursor_user_x = x2;
        self.cursor_user_y = y2;
    }

    pub fn textured_rect(
        &mut self,
        texture: &Texture,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        uv: Option<(f64, f64, f64, f64)>,
    ) -> BasicResult<()> {
        self.textured_rect_with_transparency(texture, x0, y0, x1, y1, uv, None)
    }

    /// Draw a textured rectangle, optionally skipping the same color number
    /// as SPRITE. The key is compared with the original wrapped texel.
    #[allow(clippy::too_many_arguments)]
    pub fn textured_rect_with_transparency(
        &mut self,
        texture: &Texture,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        uv: Option<(f64, f64, f64, f64)>,
        transparent: Option<i32>,
    ) -> BasicResult<()> {
        let (u0, v0, u1, v1) =
            uv.unwrap_or((0.0, 0.0, texture.width as f64, texture.height as f64));
        if [x0, y0, x1, y1, u0, v0, u1, v1]
            .iter()
            .any(|value| !value.is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let points = [self.user_to_canvas(x0, y0), self.user_to_canvas(x1, y1)];
        // Exact integer edge products let the rectangle share the original
        // two-triangle UV arithmetic, while visiting each pixel only once.
        let bounds = [u0, v0, u1, v1];
        let key = transparent.map(resolve_color_number);
        let point = !self.filters.active() || self.filters.unfiltered_rect(points, bounds);
        if points
            .iter()
            .all(|&(x, y)| x.unsigned_abs() <= 1 << 20 && y.unsigned_abs() <= 1 << 20)
            && (point || self.draw_filtered_rect::<false>(texture, points, bounds, key, 1.0))
        {
            self.buffer_dirty = true;
            if point {
                let uv = (u0, v0, u1, v1);
                match key {
                    Some(key) => self.textured_rect_canvas::<true>(texture, points, uv, key),
                    None => self.textured_rect_canvas::<false>(texture, points, uv, 0),
                }
            }
            self.cursor_x = points[0].0;
            self.cursor_y = self.canvas_y_to_logical(points[1].1);
            self.cursor_user_x = x0;
            self.cursor_user_y = y1;
            return Ok(());
        }
        self.textured_quad_with_transparency(
            texture,
            x0,
            y0,
            u0,
            v0,
            x1,
            y0,
            u1,
            v0,
            x1,
            y1,
            u1,
            v1,
            x0,
            y1,
            u0,
            v1,
            transparent,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn textured_quad(
        &mut self,
        texture: &Texture,
        x0: f64,
        y0: f64,
        u0: f64,
        v0: f64,
        x1: f64,
        y1: f64,
        u1: f64,
        v1: f64,
        x2: f64,
        y2: f64,
        u2: f64,
        v2: f64,
        x3: f64,
        y3: f64,
        u3: f64,
        v3: f64,
    ) -> BasicResult<()> {
        self.textured_quad_with_transparency(
            texture, x0, y0, u0, v0, x1, y1, u1, v1, x2, y2, u2, v2, x3, y3, u3, v3, None,
        )
    }

    /// Draw two affine triangles with an optional SPRITE-style color key.
    /// Validate both halves before changing the image or cursor.
    #[allow(clippy::too_many_arguments)]
    pub fn textured_quad_with_transparency(
        &mut self,
        texture: &Texture,
        x0: f64,
        y0: f64,
        u0: f64,
        v0: f64,
        x1: f64,
        y1: f64,
        u1: f64,
        v1: f64,
        x2: f64,
        y2: f64,
        u2: f64,
        v2: f64,
        x3: f64,
        y3: f64,
        u3: f64,
        v3: f64,
        transparent: Option<i32>,
    ) -> BasicResult<()> {
        if [
            x0, y0, u0, v0, x1, y1, u1, v1, x2, y2, u2, v2, x3, y3, u3, v3,
        ]
        .iter()
        .any(|value| !value.is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.textured_triangle_with_transparency(
            texture,
            x0,
            y0,
            u0,
            v0,
            x1,
            y1,
            u1,
            v1,
            x2,
            y2,
            u2,
            v2,
            transparent,
        )?;
        self.textured_triangle_with_transparency(
            texture,
            x0,
            y0,
            u0,
            v0,
            x2,
            y2,
            u2,
            v2,
            x3,
            y3,
            u3,
            v3,
            transparent,
        )?;
        self.cursor_user_x = x3;
        self.cursor_user_y = y3;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn textured_triangle(
        &mut self,
        texture: &Texture,
        x0: f64,
        y0: f64,
        u0: f64,
        v0: f64,
        x1: f64,
        y1: f64,
        u1: f64,
        v1: f64,
        x2: f64,
        y2: f64,
        u2: f64,
        v2: f64,
    ) -> BasicResult<()> {
        self.textured_triangle_with_transparency(
            texture, x0, y0, u0, v0, x1, y1, u1, v1, x2, y2, u2, v2, None,
        )
    }

    /// Draw an affine textured triangle, skipping original texels equal to
    /// the optional SPRITE-style color key. Drawing/collision state is kept.
    #[allow(clippy::too_many_arguments)]
    pub fn textured_triangle_with_transparency(
        &mut self,
        texture: &Texture,
        x0: f64,
        y0: f64,
        u0: f64,
        v0: f64,
        x1: f64,
        y1: f64,
        u1: f64,
        v1: f64,
        x2: f64,
        y2: f64,
        u2: f64,
        v2: f64,
        transparent: Option<i32>,
    ) -> BasicResult<()> {
        if [x0, y0, u0, v0, x1, y1, u1, v1, x2, y2, u2, v2]
            .iter()
            .any(|value| !value.is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let p0 = self.user_to_canvas(x0, y0);
        let p1 = self.user_to_canvas(x1, y1);
        let p2 = self.user_to_canvas(x2, y2);
        self.buffer_dirty = true;
        let vertices = [
            TexturedVertex {
                x: p0.0,
                y: p0.1,
                u: u0,
                v: v0,
            },
            TexturedVertex {
                x: p1.0,
                y: p1.1,
                u: u1,
                v: v1,
            },
            TexturedVertex {
                x: p2.0,
                y: p2.1,
                u: u2,
                v: v2,
            },
        ];
        let key = transparent.map(resolve_color_number);
        if let Some(filtered) = self.filters.affine(texture, key, vertices) {
            if key.is_some() {
                if let Some(plane) = filtered.keyed_bilinear() {
                    self.textured_triangle_canvas::<true>(&plane, vertices, Texture::HOLE);
                } else {
                    self.textured_triangle_canvas::<true>(&filtered, vertices, Texture::HOLE);
                }
            } else if self.filters.bilinear {
                self.textured_triangle_canvas::<false>(&filtered.opaque::<true>(), vertices, 0);
            } else {
                self.textured_triangle_canvas::<false>(&filtered.opaque::<false>(), vertices, 0);
            }
        } else if let Some(key) = key {
            self.textured_triangle_canvas::<true>(&texture.texels(), vertices, key);
        } else {
            self.textured_triangle_canvas::<false>(&texture.texels(), vertices, 0);
        }
        self.cursor_x = p2.0;
        self.cursor_y = self.canvas_y_to_logical(p2.1);
        self.cursor_user_x = x2;
        self.cursor_user_y = y2;
        Ok(())
    }

    /// Draw a two-sided textured triangle with perspective-correct UV and RGB.
    ///
    /// Vertices are `[x, y, q, u, v, red, green, blue]`. Positive inverse depth
    /// `q`, continuous ORIGIN/SCALE coordinates, viewport clipping and the
    /// caller's x-major depth buffer follow `gouraud_triangle`. UV coordinates
    /// are measured in wrapped texels. RGB modulates the sampled texture, with
    /// 255 meaning unchanged; it is perspective-interpolated, then clamped to
    /// 0..255 before multiplication and final rounding. When all vertex RGBs
    /// are white, the sampled texel is used directly without modulation.
    /// MASK, PENWIDTH, INK and collision state are preserved. A valid no-op
    /// still moves the cursor.
    pub fn perspective_textured_triangle(
        &mut self,
        texture: &Texture,
        vertices: [[f64; 8]; 3],
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        self.perspective_textured_triangle_with_transparency(
            texture,
            vertices,
            depth,
            depth_width,
            depth_height,
            None,
        )
    }

    /// Like `perspective_textured_triangle`, with an optional SPRITE-style
    /// color key. Matching source texels skip RGB modulation and leave both
    /// the destination color and its depth unchanged.
    pub fn perspective_textured_triangle_with_transparency(
        &mut self,
        texture: &Texture,
        vertices: [[f64; 8]; 3],
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
        transparent: Option<i32>,
    ) -> BasicResult<()> {
        self.perspective_textured_polygon(
            texture,
            vertices,
            [[0, 1, 2]],
            depth,
            depth_width,
            depth_height,
            transparent,
        )
    }

    /// Draw triangles (0,1,2) and (0,2,3), using the same contract as
    /// `perspective_textured_triangle`. Both triangles are validated before any
    /// mutation. A nonpositive q at any vertex skips the entire quad, and a
    /// successful call always finishes the cursor at the fourth input vertex.
    pub fn perspective_textured_quad(
        &mut self,
        texture: &Texture,
        vertices: [[f64; 8]; 4],
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        self.perspective_textured_quad_with_transparency(
            texture,
            vertices,
            depth,
            depth_width,
            depth_height,
            None,
        )
    }

    /// Like `perspective_textured_quad`, with the same color-key contract as
    /// `perspective_textured_triangle_with_transparency`. Both triangles are
    /// still validated before drawing, including fully transparent textures.
    pub fn perspective_textured_quad_with_transparency(
        &mut self,
        texture: &Texture,
        vertices: [[f64; 8]; 4],
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
        transparent: Option<i32>,
    ) -> BasicResult<()> {
        self.perspective_textured_polygon(
            texture,
            vertices,
            [[0, 1, 2], [0, 2, 3]],
            depth,
            depth_width,
            depth_height,
            transparent,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn perspective_textured_polygon<const V: usize, const T: usize>(
        &mut self,
        texture: &Texture,
        vertices: [[f64; 8]; V],
        triangles: [[usize; 3]; T],
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
        transparent: Option<i32>,
    ) -> BasicResult<()> {
        self.validate_depth_buffer(depth, depth_width, depth_height)?;
        let polygon = self.prepare_perspective_textured_polygon(vertices, triangles)?;
        let transparent = transparent.map(resolve_color_number);
        self.draw_texture_batch(
            texture,
            polygon.triangles.iter().flatten(),
            transparent,
            depth,
        );
        self.move_depth_primitive_cursor(polygon.endpoint);
        Ok(())
    }

    pub(crate) fn prepare_perspective_texture_mesh<const V: usize, const T: usize>(
        &self,
        mut faces: impl Iterator<Item = BasicResult<[[f64; 8]; V]>>,
        face_triangles: [[usize; 3]; T],
    ) -> BasicResult<PreparedTextureMesh> {
        let mut triangles = Vec::new();
        let mut endpoint = None;
        // Preparation can fail even with finite input, so finish the entire
        // mesh before writing any color or depth.
        faces.try_for_each(|face| {
            let polygon = self.prepare_perspective_textured_polygon(face?, face_triangles)?;
            triangles
                .try_reserve(polygon.triangles.iter().flatten().count())
                .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
            triangles.extend(polygon.triangles.into_iter().flatten());
            endpoint = Some(polygon.endpoint);
            Ok::<_, BasicError>(())
        })?;
        Ok(PreparedTextureMesh {
            triangles,
            endpoint,
        })
    }

    pub(crate) fn draw_prepared_perspective_texture_mesh(
        &mut self,
        texture: &Texture,
        mesh: PreparedTextureMesh,
        cutout: bool,
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        self.validate_depth_buffer(depth, depth_width, depth_height)?;
        let key = cutout.then_some(Texture::HOLE);
        self.draw_texture_batch(texture, mesh.triangles.iter(), key, depth);
        if let Some(endpoint) = mesh.endpoint {
            self.move_depth_primitive_cursor(endpoint);
        }
        Ok(())
    }

    // One dispatch per complete polygon or mesh. Small primitives take
    // the serial path and never allocate band storage or wake workers.
    fn draw_texture_batch<'a>(
        &mut self,
        texture: &Texture,
        triangles: impl Iterator<Item = &'a PreparedPerspectiveTextureTriangle> + Clone + Sync,
        key: Option<u32>,
        depth: &mut [f64],
    ) {
        if self.filters.active() {
            if triangles.clone().next().is_none() {
                return;
            }
            let filtered = self.filters.perspective(texture, key);
            self.draw_sampled_batch(&filtered, triangles, Some(Texture::HOLE), depth);
        } else {
            self.draw_sampled_batch(&texture.texels(), triangles, key, depth);
        }
    }

    fn draw_sampled_batch<'a>(
        &mut self,
        texture: &(impl Sampler + Sync),
        triangles: impl Iterator<Item = &'a PreparedPerspectiveTextureTriangle> + Clone + Sync,
        key: Option<u32>,
        depth: &mut [f64],
    ) {
        let mut extent = bands::Extent::default();
        for t in triangles.clone() {
            let r = &t.raster;
            extent.add(r.left, r.right, r.bottom, r.top);
        }
        if !extent.draw(self, depth, bands::TEXTURE, |band| {
            for triangle in triangles.clone() {
                if triangle.raster.top >= band.bottom && triangle.raster.bottom <= band.top {
                    Self::draw_prepared_texture_triangle(band, texture, *triangle, key);
                }
            }
        }) {
            for triangle in triangles {
                Self::draw_prepared_texture_triangle(
                    &mut (&mut *self, &mut *depth),
                    texture,
                    *triangle,
                    key,
                );
            }
        }
    }

    pub(crate) fn validate_depth_buffer(
        &self,
        depth: &[f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        let expected_len = depth_width
            .checked_mul(depth_height)
            .ok_or_else(|| BasicError::new(ErrorCode::InvalidValue))?;
        if depth_width == 0
            || depth_height == 0
            || depth_width != self.width
            || depth_height != self.height
            || depth.len() != expected_len
            || self.buffer.len() != expected_len
        {
            return Err(BasicError::new(ErrorCode::InvalidValue));
        }
        Ok(())
    }

    fn prepare_perspective_textured_polygon<const V: usize, const T: usize>(
        &self,
        vertices: [[f64; 8]; V],
        triangles: [[usize; 3]; T],
    ) -> BasicResult<PreparedPerspectiveTexturePolygon<T>> {
        let endpoint = (vertices[V - 1][0], vertices[V - 1][1]);
        let vertices = self.map_depth_vertices(vertices)?;
        let mut prepared = [None; T];
        let drawable = vertices.iter().all(|vertex| vertex[2] > 0.0);
        for (entry, indices) in prepared.iter_mut().zip(triangles) {
            let triangle = indices.map(|index| vertices[index]);
            let white = triangle
                .iter()
                .all(|vertex| vertex[5..].iter().all(|channel| *channel == 255.0));
            let raster = if white {
                self.prepare_perspective_texture::<false>(triangle)?
            } else {
                self.prepare_perspective_texture::<true>(triangle)?
            };
            if drawable {
                *entry = raster.map(|raster| PreparedPerspectiveTextureTriangle { raster, white });
            }
        }
        Ok(PreparedPerspectiveTexturePolygon {
            triangles: prepared,
            endpoint,
        })
    }

    fn draw_prepared_texture_triangle(
        target: &mut impl bands::Target,
        texture: &impl Sampler,
        triangle: PreparedPerspectiveTextureTriangle,
        transparent: Option<u32>,
    ) {
        let PreparedPerspectiveTextureTriangle { raster, white } = triangle;
        // Neutral lighting is an exact identity even when RGB interpolation
        // would drift. Use the sampled texel directly on this path.
        match (white, transparent) {
            (true, None) => {
                Self::raster_perspective_texture::<false, false>(target, texture, raster, 0)
            }
            (false, None) => {
                Self::raster_perspective_texture::<true, false>(target, texture, raster, 0)
            }
            (true, Some(key)) => {
                Self::raster_perspective_texture::<false, true>(target, texture, raster, key)
            }
            (false, Some(key)) => {
                Self::raster_perspective_texture::<true, true>(target, texture, raster, key)
            }
        }
    }

    fn move_depth_primitive_cursor(&mut self, endpoint: (f64, f64)) {
        let (cx, cy) = self.user_to_canvas(endpoint.0, endpoint.1);
        self.cursor_x = cx;
        self.cursor_y = (self.height as i32 - 1).saturating_sub(cy);
        self.cursor_user_x = endpoint.0;
        self.cursor_user_y = endpoint.1;
    }

    fn prepare_perspective_texture<const MODULATE: bool>(
        &self,
        vertices: [[f64; 8]; 3],
    ) -> BasicResult<Option<PerspectiveTextureRaster>> {
        let [a, b, c] = vertices;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let attributes = vertices.map(|vertex| {
            [
                vertex[2],
                vertex[3] * vertex[2],
                vertex[4] * vertex[2],
                if MODULATE { vertex[5] * vertex[2] } else { 0.0 },
                if MODULATE { vertex[6] * vertex[2] } else { 0.0 },
                if MODULATE { vertex[7] * vertex[2] } else { 0.0 },
            ]
        });
        if !area.is_finite() || attributes.iter().flatten().any(|value| !value.is_finite()) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        if vertices.iter().any(|vertex| vertex[2] <= 0.0) || area.abs() < 1e-8 {
            return Ok(None);
        }
        let [xmin, xmax, ymin, ymax] = self.depth_viewport();
        let left = a[0].min(b[0]).min(c[0]).floor().max(xmin);
        let right = a[0].max(b[0]).max(c[0]).floor().min(xmax);
        let bottom = a[1].min(b[1]).min(c[1]).floor().max(ymin);
        let top = a[1].max(b[1]).max(c[1]).floor().min(ymax);
        if left > right || bottom > top {
            return Ok(None);
        }
        let inverse_area = 1.0 / area;
        let dx0 = (b[1] - c[1]) * inverse_area;
        let dy0 = (c[0] - b[0]) * inverse_area;
        let dx1 = (c[1] - a[1]) * inverse_area;
        let dy1 = (a[0] - c[0]) * inverse_area;
        let weight_dx = [dx0, dx1, -dx0 - dx1];
        let weight_dy = [dy0, dy1, -dy0 - dy1];
        let w0 = ((c[0] - b[0]) * (bottom + 0.5 - b[1]) - (c[1] - b[1]) * (left + 0.5 - b[0]))
            * inverse_area;
        let w1 = ((a[0] - c[0]) * (bottom + 0.5 - c[1]) - (a[1] - c[1]) * (left + 0.5 - c[0]))
            * inverse_area;
        let row_weights = [w0, w1, 1.0 - w0 - w1];
        let weighted = |weights: [f64; 3], component: usize| {
            attributes[0][component] * weights[0]
                + attributes[1][component] * weights[1]
                + attributes[2][component] * weights[2]
        };
        let attribute_dx = std::array::from_fn(|component| weighted(weight_dx, component));
        let attribute_dy = std::array::from_fn(|component| weighted(weight_dy, component));
        let row_attributes = std::array::from_fn(|component| weighted(row_weights, component));
        if weight_dx
            .iter()
            .chain(weight_dy.iter())
            .chain(row_weights.iter())
            .chain(attribute_dx.iter())
            .chain(attribute_dy.iter())
            .chain(row_attributes.iter())
            .any(|value| !value.is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok(Some(PerspectiveTextureRaster {
            left: left as usize,
            right: right as usize,
            bottom: bottom as usize,
            top: top as usize,
            weight_dx,
            weight_dy,
            row_weights,
            attribute_dx,
            attribute_dy,
            row_attributes,
        }))
    }

    fn perspective_values_are_bounded<const MODULATE: bool>(r: &PerspectiveTextureRaster) -> bool {
        let components = if MODULATE { 6 } else { 3 };
        // At most 2^20 ordered additions per axis; bounded initial values and
        // deltas keep generated values below 1e110, including rounding error.
        r.right - r.left < (1 << 20)
            && r.top - r.bottom < (1 << 20)
            && [&r.row_attributes, &r.attribute_dx, &r.attribute_dy]
                .iter()
                .all(|values| values[..components].iter().all(|value| value.abs() < 1e100))
    }

    fn raster_perspective_texture<const MODULATE: bool, const TRANSPARENT: bool>(
        target: &mut impl bands::Target,
        texture: &impl Sampler,
        raster: PerspectiveTextureRaster,
        transparent: u32,
    ) {
        if Self::perspective_values_are_bounded::<MODULATE>(&raster) {
            #[cfg(target_arch = "x86_64")]
            if std::arch::is_x86_feature_detected!("avx") {
                // SAFETY: the feature was checked once for this triangle.
                unsafe {
                    Self::raster_perspective_texture_avx::<MODULATE, TRANSPARENT>(
                        target,
                        texture,
                        raster,
                        transparent,
                    );
                }
                return;
            }
            Self::raster_perspective_texture_checked::<MODULATE, TRANSPARENT, true>(
                target,
                texture,
                raster,
                transparent,
            );
        } else {
            Self::raster_perspective_texture_checked::<MODULATE, TRANSPARENT, false>(
                target,
                texture,
                raster,
                transparent,
            );
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[inline]
    #[target_feature(enable = "avx")]
    unsafe fn modulate_texture_rgb_avx(texel: u32, light: &[f64; 5]) -> u32 {
        use std::arch::x86_64::*;
        let zero = _mm_setzero_si128();
        // BSWAP places red, green, and blue in the same lanes as the light.
        let bytes = _mm_cvtsi32_si128(texel.swap_bytes() as i32);
        let words = _mm_unpacklo_epi8(bytes, zero);
        let samples = _mm256_cvtepi32_pd(_mm_unpacklo_epi16(words, zero));
        // SAFETY: entries 1..5 are in bounds. The first lane is discarded.
        let light = unsafe { _mm256_loadu_pd(light.as_ptr().add(1)) };
        let normalized = _mm256_min_pd(
            _mm256_max_pd(light, _mm256_setzero_pd()),
            _mm256_set1_pd(255.0),
        );
        let product = _mm256_mul_pd(samples, normalized);
        let scaled = _mm256_mul_pd(product, _mm256_set1_pd(1.0 / 255.0));
        let channels = _mm256_cvttpd_epi32(_mm256_add_pd(scaled, _mm256_set1_pd(0.5)));
        let words = _mm_packs_epi32(channels, channels);
        let bytes = _mm_packus_epi16(words, words);
        (_mm_cvtsi128_si32(bytes) as u32).swap_bytes() & 0x00ff_ffff
    }

    #[inline(always)]
    fn modulate_texture_rgb<const VECTOR_RGB: bool>(texel: u32, interpolated: &[f64; 5]) -> u32 {
        #[cfg(target_arch = "x86_64")]
        if VECTOR_RGB {
            // SAFETY: only the AVX triangle entry point enables VECTOR_RGB.
            return unsafe { Self::modulate_texture_rgb_avx(texel, interpolated) };
        }
        let channels: [u32; 3] = std::array::from_fn(|channel| {
            let sample = ((texel >> (16 - 8 * channel)) & 255) as f64;
            let light = interpolated[channel + 2].clamp(0.0, 255.0);
            // After rounding to a byte, these two normalizations
            // have identical transitions for every product in 0..=65025.
            u32::from((sample * light * (1.0 / 255.0) + 0.5) as u8)
        });
        (channels[0] << 16) | (channels[1] << 8) | channels[2]
    }

    fn raster_perspective_texture_checked<
        const MODULATE: bool,
        const TRANSPARENT: bool,
        const FINITE_VALUES: bool,
    >(
        target: &mut impl bands::Target,
        texture: &impl Sampler,
        raster: PerspectiveTextureRaster,
        transparent: u32,
    ) {
        Self::raster_perspective_texture_kernel::<MODULATE, TRANSPARENT, FINITE_VALUES, false>(
            target,
            texture,
            raster,
            transparent,
            None,
        );
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx")]
    unsafe fn raster_perspective_texture_avx<const MODULATE: bool, const TRANSPARENT: bool>(
        target: &mut impl bands::Target,
        texture: &impl Sampler,
        raster: PerspectiveTextureRaster,
        transparent: u32,
    ) {
        Self::raster_perspective_texture_kernel::<MODULATE, TRANSPARENT, true, true>(
            target,
            texture,
            raster,
            transparent,
            None,
        );
    }

    #[inline(always)]
    fn raster_perspective_texture_kernel<
        const MODULATE: bool,
        const TRANSPARENT: bool,
        const FINITE_VALUES: bool,
        const VECTOR_RGB: bool,
    >(
        target: &mut impl bands::Target,
        texture: &impl Sampler,
        raster: PerspectiveTextureRaster,
        transparent: u32,
        shadow: Option<&receivers::Receiver<'_>>,
    ) {
        let PerspectiveTextureRaster {
            left,
            right,
            bottom,
            top,
            weight_dx,
            weight_dy,
            mut row_weights,
            attribute_dx,
            attribute_dy,
            mut row_attributes,
        } = raster;
        // Monomorphization removes RGB interpolation and color arithmetic
        // entirely from the unmodulated inner loop; q/UV and depth stay shared.
        let components = if MODULATE { 6 } else { 3 };
        let interpolated_components = if MODULATE { 5 } else { 2 };
        let mut wrote_pixel = false;
        let Some((bottom, top)) = bands::clip_rows(
            target,
            bottom,
            top,
            &mut row_weights,
            weight_dy,
            &mut row_attributes,
            attribute_dy,
        ) else {
            return;
        };
        for y in bottom..=top {
            let mut span_left = left as f64;
            let mut span_right = right as f64;
            for edge in 0..3 {
                let slope = weight_dx[edge];
                if slope.abs() < 1e-12 {
                    if row_weights[edge] < -1e-9 {
                        span_left = 1.0;
                        span_right = 0.0;
                        break;
                    }
                } else {
                    let boundary = left as f64 + (-1e-9 - row_weights[edge]) / slope;
                    if slope > 0.0 {
                        span_left = span_left.max(boundary);
                    } else {
                        span_right = span_right.min(boundary);
                    }
                }
            }
            let span_left = span_left.ceil();
            let span_right = span_right.floor();
            if span_left <= span_right
                && span_left.is_finite()
                && span_right.is_finite()
                && row_weights.iter().all(|value| value.is_finite())
            {
                let start_x = span_left as usize;
                let end_x = span_right as usize;
                let skipped = (start_x - left) as f64;
                let mut values: [f64; 6] = std::array::from_fn(|component| {
                    row_attributes[component] + skipped * attribute_dx[component]
                });
                let canvas_row = target.row(y);
                for x in start_x..=end_x {
                    let depth_cell = target.depth(x, y);
                    let old_q = *depth_cell;
                    // Only finite positive q reaches the depth decision. If
                    // |old_q| dominates q and the floor, positive old_q already
                    // occludes and negative old_q makes both thresholds negative.
                    let tolerance = 1e-9 * values[0].max(1e-12);
                    if (FINITE_VALUES || values[..components].iter().all(|value| value.is_finite()))
                        && values[0] > 0.0
                        && !(values[0] <= old_q + tolerance)
                    {
                        let inverse_q = 1.0 / values[0];
                        let mut interpolated = [
                            values[1] * inverse_q,
                            values[2] * inverse_q,
                            values[3] * inverse_q,
                            values[4] * inverse_q,
                            values[5] * inverse_q,
                        ];
                        // Bounded values times an inverse <=1e100 stay below
                        // 1e210. Otherwise retain the original finite checks.
                        if (FINITE_VALUES && inverse_q <= 1e100)
                            || interpolated[..interpolated_components]
                                .iter()
                                .all(|value| value.is_finite())
                        {
                            let texel = texture.perspective_texel(
                                interpolated[0],
                                interpolated[1],
                                inverse_q,
                                &attribute_dx,
                                &attribute_dy,
                            );
                            // Reject holes before lighting, depth or ID writes.
                            // The opaque instantiation removes this branch.
                            if !TRANSPARENT || texel != transparent {
                                if let Some(shadow) = shadow {
                                    let lit = [interpolated[2], interpolated[3], interpolated[4]];
                                    let rgb = shadow.shade(x, y, values[0], lit, || {
                                        std::array::from_fn(|i| {
                                            (row_weights[i] + (x - left) as f64 * weight_dx[i])
                                                * inverse_q
                                        })
                                    });
                                    interpolated[2..].copy_from_slice(&rgb);
                                }
                                let color = if MODULATE {
                                    Self::modulate_texture_rgb::<VECTOR_RGB>(texel, &interpolated)
                                } else {
                                    texel
                                };
                                *depth_cell = values[0];
                                target.write_depth_pixel(canvas_row + x, color, values[0]);
                                wrote_pixel = true;
                            }
                        }
                    }
                    for component in 0..components {
                        values[component] += attribute_dx[component];
                    }
                }
            }
            for edge in 0..3 {
                row_weights[edge] += weight_dy[edge];
            }
            for component in 0..components {
                row_attributes[component] += attribute_dy[component];
            }
        }
        if wrote_pixel {
            target.dirty();
        }
    }

    #[cfg(test)]
    fn raster_perspective_texture_original_oracle<const MODULATE: bool, const TRANSPARENT: bool>(
        &mut self,
        texture: &Texture,
        raster: PerspectiveTextureRaster,
        depth: &mut [f64],
        depth_height: usize,
        transparent: u32,
    ) {
        let PerspectiveTextureRaster {
            left,
            right,
            bottom,
            top,
            weight_dx,
            weight_dy,
            mut row_weights,
            attribute_dx,
            attribute_dy,
            mut row_attributes,
        } = raster;
        // Monomorphization removes RGB interpolation and color arithmetic
        // entirely from the unmodulated inner loop; q/UV and depth stay shared.
        let components = if MODULATE { 6 } else { 3 };
        let interpolated_components = if MODULATE { 5 } else { 2 };
        let mut wrote_pixel = false;
        for y in bottom..=top {
            let mut span_left = left as f64;
            let mut span_right = right as f64;
            for edge in 0..3 {
                let slope = weight_dx[edge];
                if slope.abs() < 1e-12 {
                    if row_weights[edge] < -1e-9 {
                        span_left = 1.0;
                        span_right = 0.0;
                        break;
                    }
                } else {
                    let boundary = left as f64 + (-1e-9 - row_weights[edge]) / slope;
                    if slope > 0.0 {
                        span_left = span_left.max(boundary);
                    } else {
                        span_right = span_right.min(boundary);
                    }
                }
            }
            let span_left = span_left.ceil();
            let span_right = span_right.floor();
            if span_left <= span_right
                && span_left.is_finite()
                && span_right.is_finite()
                && row_weights.iter().all(|value| value.is_finite())
            {
                let start_x = span_left as usize;
                let end_x = span_right as usize;
                let skipped = (start_x - left) as f64;
                let mut values: [f64; 6] = std::array::from_fn(|component| {
                    row_attributes[component] + skipped * attribute_dx[component]
                });
                let canvas_row = (self.height - 1 - y) * self.width;
                for x in start_x..=end_x {
                    let depth_index = x * depth_height + y;
                    let old_q = depth[depth_index];
                    let tolerance = 1e-9 * values[0].abs().max(old_q.abs()).max(1e-12);
                    if values[..components].iter().all(|value| value.is_finite())
                        && values[0] > 0.0
                        && !(values[0] <= old_q + tolerance)
                    {
                        let inverse_q = 1.0 / values[0];
                        let interpolated = [
                            values[1] * inverse_q,
                            values[2] * inverse_q,
                            values[3] * inverse_q,
                            values[4] * inverse_q,
                            values[5] * inverse_q,
                        ];
                        if interpolated[..interpolated_components]
                            .iter()
                            .all(|value| value.is_finite())
                        {
                            let texel = texture.sample_wrapped(interpolated[0], interpolated[1]);
                            // Test the original texel, before lighting changes
                            // its RGB. Opaque instantiations remove this branch.
                            if !TRANSPARENT || texel != transparent {
                                let color = if MODULATE {
                                    let channels: [u32; 3] = std::array::from_fn(|channel| {
                                        let sample = ((texel >> (16 - 8 * channel)) & 255) as f64;
                                        let light = interpolated[channel + 2].clamp(0.0, 255.0);
                                        (sample * light / 255.0 + 0.5) as u32
                                    });
                                    (channels[0] << 16) | (channels[1] << 8) | channels[2]
                                } else {
                                    texel
                                };
                                depth[depth_index] = values[0];
                                self.buffer[canvas_row + x] = color;
                                wrote_pixel = true;
                            }
                        }
                    }
                    for component in 0..components {
                        values[component] += attribute_dx[component];
                    }
                }
            }
            for edge in 0..3 {
                row_weights[edge] += weight_dy[edge];
            }
            for component in 0..components {
                row_attributes[component] += attribute_dy[component];
            }
        }
        if wrote_pixel {
            self.buffer_dirty = true;
        }
    }

    /// Draw a two-sided Gouraud triangle with perspective-correct display RGB.
    ///
    /// Each vertex is `[x, y, q, red, green, blue]`, where `q` is positive
    /// inverse camera depth and RGB is already tone-mapped, normally 0..255.
    /// The caller clips the near plane; any nonpositive vertex q is a no-op.
    /// Pixel centres are sampled at `(x + .5, y + .5)`. Larger q wins, with a
    /// relative 1e-9 tolerance. RGB is clamped and rounded after interpolation.
    ///
    /// Coordinates use ORIGIN/SCALE with continuous subpixel positions.
    /// MASK and PENWIDTH do not affect this filled raster operation.
    /// The current viewport clips both colour and depth writes. `depth` must
    /// have the screen's dimensions, in x-major order: `x * height + y`.
    /// Colours are full 24-bit RGB, without palette-index interpretation or an
    /// alpha byte. Like PLOT, this does not change sprite ownership/collisions.
    /// INK is preserved; after success the cursor is the third input vertex,
    /// including degenerate, clipped or completely occluded triangles.
    /// Invalid dimensions/nonfinite inputs are rejected before any mutation.
    pub fn gouraud_triangle(
        &mut self,
        vertices: [[f64; 6]; 3],
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        self.validate_depth_buffer(depth, depth_width, depth_height)?;
        let endpoint = (vertices[2][0], vertices[2][1]);
        let vertices = self.map_depth_vertices(vertices)?;
        self.gouraud_triangle_raster::<true>(vertices, depth, depth_height)?;
        self.move_depth_primitive_cursor(endpoint);
        Ok(())
    }

    pub(crate) fn flat_depth_triangle(
        &mut self,
        vertices: [[f64; 3]; 3],
        color: Option<i32>,
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        self.validate_depth_buffer(depth, depth_width, depth_height)?;
        let endpoint = (vertices[2][0], vertices[2][1]);
        if let Some(raster) = self.prepare_flat_raster(vertices)? {
            let color = color
                .map(resolve_color_number)
                .unwrap_or(self.current_color);
            Self::raster_depth_scalar(&mut (&mut *self, depth), raster, color, None);
        }
        self.move_depth_primitive_cursor(endpoint);
        Ok(())
    }

    /// Draw a one-pixel Gouraud segment into the same depth buffer as triangles.
    ///
    /// Scan the inclusive range of pixels along the major axis, sampling at
    /// their centers clamped to the segment. Floor the minor coordinate or
    /// split coverage across adjacent centers with SCREEN ANTIALIAS. Interpolate
    /// inverse depth and depth-weighted RGB in projected screen distance.
    pub fn gouraud_line(
        &mut self,
        vertices: [[f64; 6]; 2],
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        self.validate_depth_buffer(depth, depth_width, depth_height)?;
        let endpoint = (vertices[1][0], vertices[1][1]);
        let vertices = self.map_depth_vertices(vertices)?;
        if self.antialias {
            self.draw_gouraud_line::<true>(vertices, depth, depth_height)?;
        } else {
            self.draw_gouraud_line::<false>(vertices, depth, depth_height)?;
        }
        self.move_depth_primitive_cursor(endpoint);
        Ok(())
    }

    fn draw_gouraud_line<const AA: bool>(
        &mut self,
        vertices: [[f64; 6]; 2],
        depth: &mut [f64],
        depth_height: usize,
    ) -> BasicResult<()> {
        // For bounded endpoints, each interpolated component is within
        // 2e120 and q stays above 1e-61 (interpolation starts at the
        // nearer endpoint). All RGB quotients are therefore finite. Only
        // extreme inputs need to stage pixels until validation completes.
        if vertices
            .iter()
            .all(|v| v[2] >= 1e-60 && v.iter().all(|component| component.abs() <= 1e60))
        {
            self.raster_gouraud_line::<AA, true>(vertices, depth, depth_height)
        } else {
            self.raster_gouraud_line::<AA, false>(vertices, depth, depth_height)
        }
    }

    fn raster_gouraud_line<const AA: bool, const BOUNDED: bool>(
        &mut self,
        mut vertices: [[f64; 6]; 2],
        depth: &mut [f64],
        depth_height: usize,
    ) -> BasicResult<()> {
        let dx = vertices[1][0] - vertices[0][0];
        let dy = vertices[1][1] - vertices[0][1];
        if !dx.is_finite() || !dy.is_finite() {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let major = usize::from(dy.abs() > dx.abs());
        let minor = 1 - major;
        // A zero-length segment keeps the nearer point. Equal depth keeps A.
        if vertices[0][major] > vertices[1][major]
            || (dx == 0.0 && dy == 0.0 && vertices[0][2] < vertices[1][2])
        {
            vertices.swap(0, 1);
        }
        let [a, b] = vertices;
        let [attrs_a, attrs_b] = vertices.map(depth_weighted_rgb);
        let attribute_delta: [f64; 4] = std::array::from_fn(|i| attrs_b[i] - attrs_a[i]);
        if attrs_a
            .iter()
            .chain(&attrs_b)
            .chain(&attribute_delta)
            .any(|value| !value.is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        if a[2] <= 0.0 || b[2] <= 0.0 {
            return Ok(());
        }

        let [xmin, xmax, ymin, ymax] = self.depth_viewport();
        let low = [xmin, ymin];
        let high = [xmax, ymax];
        let first = a[major].floor().max(low[major]);
        let last = b[major].floor().min(high[major]);
        let fringe = if AA { 0.5 } else { 0.0 };
        if first > last
            || (a[minor].max(b[minor]) + fringe).floor() < low[minor]
            || (a[minor].min(b[minor]) - fringe).floor() > high[minor]
        {
            return Ok(());
        }
        let (first, last) = (first as usize, last as usize);
        let mut pixels = Vec::new();
        if !BOUNDED {
            pixels
                .try_reserve_exact((last - first + 1) * if AA { 2 } else { 1 })
                .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
        }
        let mut paint = |pixel: DepthLinePixel| {
            let DepthLinePixel {
                x,
                y,
                q,
                rgb,
                coverage,
            } = pixel;
            let depth_index = x * depth_height + y;
            if depth_wins(q, depth[depth_index]) {
                depth[depth_index] = q;
                let canvas_row = (self.height - 1 - y) * self.width;
                let index = canvas_row + x;
                let background = self.buffer[index];
                self.write_depth_pixel(index, rgb, q);
                if AA {
                    // Fog belongs to the stroke, not the existing background.
                    self.buffer[index] = antialias::blend(self.buffer[index], background, coverage);
                }
                self.buffer_dirty = true;
            }
        };
        let span = b[major] - a[major];
        let minor_delta = b[minor] - a[minor];
        for index in first..=last {
            let t = if span == 0.0 {
                0.0
            } else {
                ((index as f64 + 0.5).clamp(a[major], b[major]) - a[major]) / span
            };
            // Work from the nearer endpoint to avoid cancellation near either end.
            let interpolate = |start: f64, end: f64, delta: f64| {
                if t <= 0.5 {
                    start + delta * t
                } else {
                    end - delta * (1.0 - t)
                }
            };
            let position = interpolate(a[minor], b[minor], minor_delta);
            if !BOUNDED && !position.is_finite() {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            let (other, fraction) = if AA {
                let centre = if span > 0.0 { position - 0.5 } else { position };
                let other = centre.floor();
                let fraction = if span > 0.0 {
                    ((centre - other) * 256.0 + 0.5) as u32
                } else {
                    0
                };
                if other + 1.0 < low[minor]
                    || other > high[minor]
                    || (other < low[minor] && fraction == 0)
                {
                    continue;
                }
                (other, fraction)
            } else {
                // Both clip limits are integers. After this half-open check
                // the cast below already gives the containing pixel.
                if position < low[minor] || position >= high[minor] + 1.0 {
                    continue;
                }
                (position, 0)
            };
            let [q, r, g, b] =
                std::array::from_fn(|i| interpolate(attrs_a[i], attrs_b[i], attribute_delta[i]));
            let channels = [r / q, g / q, b / q];
            if !BOUNDED
                && (!q.is_finite()
                    || q <= 0.0
                    || channels.iter().any(|channel| !channel.is_finite()))
            {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            let rgb = rounded_rgb(channels);
            let mut push = |coordinate: f64, coverage| {
                if !AA || (coverage != 0 && coordinate >= low[minor] && coordinate <= high[minor]) {
                    let mut xy = [0; 2];
                    xy[major] = index;
                    xy[minor] = coordinate as usize;
                    let pixel = DepthLinePixel {
                        x: xy[0],
                        y: xy[1],
                        q,
                        rgb,
                        coverage,
                    };
                    if BOUNDED {
                        paint(pixel);
                    } else {
                        pixels.push(pixel);
                    }
                }
            };
            push(other, if AA { 256 - fraction } else { 0 });
            if AA {
                push(other + 1.0, fraction);
            }
        }
        if !BOUNDED {
            pixels.into_iter().for_each(paint);
        }
        Ok(())
    }

    pub(crate) fn prepare_gouraud_mesh(
        &self,
        mut faces: impl Iterator<Item = BasicResult<[[f64; 6]; 3]>>,
        face_count: usize,
    ) -> BasicResult<PreparedGouraudMesh> {
        let mut triangles = Vec::new();
        triangles
            .try_reserve_exact(face_count)
            .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
        let mut endpoint = None;
        // Every face must be valid before any face can write color or depth.
        faces.try_for_each(|face| {
            let vertices = face?;
            if let Some(raster) = self.prepare_gouraud_raster(self.map_depth_vertices(vertices)?)? {
                triangles
                    .try_reserve(1)
                    .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
                triangles.push(raster);
            }
            endpoint = Some((vertices[2][0], vertices[2][1]));
            Ok::<_, BasicError>(())
        })?;
        Ok(PreparedGouraudMesh {
            triangles,
            endpoint,
        })
    }

    pub(crate) fn draw_prepared_gouraud_mesh(
        &mut self,
        mesh: PreparedGouraudMesh,
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        self.validate_depth_buffer(depth, depth_width, depth_height)?;
        let mut extent = bands::Extent::default();
        for r in &mesh.triangles {
            extent.add(r.left, r.right, r.bottom, r.top);
        }
        // On AVX machines a handful of large, unshadowed triangles
        // already use a vector kernel able to split long spans.
        #[cfg(target_arch = "x86_64")]
        let use_vectors = mesh.triangles.len() <= 16
            && !self.mesh_effects.active()
            && std::arch::is_x86_feature_detected!("avx");
        #[cfg(not(target_arch = "x86_64"))]
        let use_vectors = false;
        if use_vectors
            || !extent.draw(self, depth, bands::GOURAUD, |band| {
                for r in &mesh.triangles {
                    if r.top >= band.bottom && r.bottom <= band.top {
                        Self::raster_depth_scalar(band, *r, 0, None);
                    }
                }
            })
        {
            for raster in mesh.triangles {
                self.raster_gouraud::<true>(raster, depth, depth_height);
            }
        }
        if let Some(endpoint) = mesh.endpoint {
            self.move_depth_primitive_cursor(endpoint);
        }
        Ok(())
    }

    pub(crate) fn prepare_flat_mesh(
        &self,
        mut faces: impl Iterator<Item = BasicResult<([[f64; 3]; 3], [f64; 3])>>,
        face_count: usize,
    ) -> BasicResult<PreparedFlatMesh> {
        let mut triangles = Vec::new();
        triangles
            .try_reserve_exact(face_count)
            .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
        let mut endpoint = None;
        // Validate every triangle before touching either buffer.
        faces.try_for_each(|face| {
            let (vertices, color) = face?;
            if color
                .iter()
                .any(|channel| !channel.is_finite() || *channel < 0.0)
            {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            if let Some(raster) = self.prepare_flat_raster(vertices)? {
                triangles
                    .try_reserve(1)
                    .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
                triangles.push((raster, rounded_rgb(color)));
            }
            endpoint = Some((vertices[2][0], vertices[2][1]));
            Ok::<_, BasicError>(())
        })?;
        Ok(PreparedFlatMesh {
            triangles,
            endpoint,
        })
    }

    pub(crate) fn draw_prepared_flat_mesh(
        &mut self,
        mesh: PreparedFlatMesh,
        depth: &mut [f64],
        depth_width: usize,
        depth_height: usize,
    ) -> BasicResult<()> {
        self.validate_depth_buffer(depth, depth_width, depth_height)?;
        let mut extent = bands::Extent::default();
        for (r, _) in &mesh.triangles {
            extent.add(r.left, r.right, r.bottom, r.top);
        }
        if !extent.draw(self, depth, bands::FLAT, |band| {
            for &(r, color) in &mesh.triangles {
                if r.top >= band.bottom && r.bottom <= band.top {
                    Self::raster_depth_scalar(band, r, color, None);
                }
            }
        }) {
            for (raster, color) in mesh.triangles {
                Self::raster_depth_scalar(&mut (&mut *self, &mut *depth), raster, color, None);
            }
        }
        if let Some(endpoint) = mesh.endpoint {
            self.move_depth_primitive_cursor(endpoint);
        }
        Ok(())
    }

    #[inline]
    fn map_depth_vertices<const V: usize, const N: usize>(
        &self,
        vertices: [[f64; V]; N],
    ) -> BasicResult<[[f64; V]; N]> {
        // Check the whole batch without a branch per attribute. Shadow
        // receivers carry many attributes, normally all finite.
        if !vertices
            .as_flattened()
            .iter()
            .fold(true, |valid, v| valid & v.is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let vertices = vertices.map(|mut vertex| {
            if let Some(scale) = self.scale {
                let (left, bottom, sx, sy) = self.scale_canvas_geometry(scale);
                vertex[0] = left + (vertex[0] - scale.xmin) * sx;
                vertex[1] = self.height as f64 - 1.0 - bottom + (vertex[1] - scale.ymin) * sy;
            } else {
                vertex[0] += self.origin_x as f64;
                vertex[1] += self.origin_y as f64;
            }
            vertex
        });
        // Only X and Y changed and translating finite coordinates by
        // an i32 origin alone cannot overflow a double.
        if self.scale.is_some()
            && vertices
                .iter()
                .any(|v| !v[0].is_finite() || !v[1].is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok(vertices)
    }

    // Keep the Linux x86-64 Gouraud kernels together in their own executable section.
    #[cfg_attr(all(target_os = "linux", target_arch = "x86_64"), inline(never))]
    #[cfg_attr(
        all(target_os = "linux", target_arch = "x86_64"),
        unsafe(link_section = ".avlgouraud")
    )]
    fn gouraud_triangle_raster<const ACCELERATED: bool>(
        &mut self,
        vertices: [[f64; 6]; 3],
        depth: &mut [f64],
        depth_height: usize,
    ) -> BasicResult<()> {
        if let Some(raster) = self.prepare_gouraud_raster(vertices)? {
            self.raster_gouraud::<ACCELERATED>(raster, depth, depth_height);
        }
        Ok(())
    }

    // The single-triangle path can keep preparation and painting in the same
    // call. Meshes retain prepared rasters until every face has been validated.
    #[inline(always)]
    fn prepare_gouraud_raster(
        &self,
        vertices: [[f64; 6]; 3],
    ) -> BasicResult<Option<DepthRaster<4>>> {
        let attributes = vertices.map(depth_weighted_rgb);
        self.prepare_depth_raster(vertices, attributes)
    }

    #[inline]
    fn prepare_flat_raster(&self, vertices: [[f64; 3]; 3]) -> BasicResult<Option<DepthRaster<1>>> {
        let mapped = self.map_depth_vertices(vertices)?;
        self.prepare_depth_raster(mapped, mapped.map(|vertex| [vertex[2]]))
    }

    #[inline(always)]
    fn prepare_depth_raster<const V: usize, const ATTRS: usize>(
        &self,
        vertices: [[f64; V]; 3],
        attributes: [[f64; ATTRS]; 3],
    ) -> BasicResult<Option<DepthRaster<ATTRS>>> {
        let [a, b, c] = vertices;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if !area.is_finite() || attributes.iter().flatten().any(|value| !value.is_finite()) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        if vertices.iter().any(|vertex| vertex[2] <= 0.0) || area.abs() < 1e-8 {
            return Ok(None);
        }

        let [xmin, xmax, ymin, ymax] = self.depth_viewport();
        let left = a[0].min(b[0]).min(c[0]).floor().max(xmin);
        let right = a[0].max(b[0]).max(c[0]).floor().min(xmax);
        let bottom = a[1].min(b[1]).min(c[1]).floor().max(ymin);
        let top = a[1].max(b[1]).max(c[1]).floor().min(ymax);
        if left > right || bottom > top {
            return Ok(None);
        }
        let left = left as usize;
        let right = right as usize;
        let bottom = bottom as usize;
        let top = top as usize;

        let inverse_area = 1.0 / area;
        let dx0 = (b[1] - c[1]) * inverse_area;
        let dy0 = (c[0] - b[0]) * inverse_area;
        let dx1 = (c[1] - a[1]) * inverse_area;
        let dy1 = (a[0] - c[0]) * inverse_area;
        let weight_dx = [dx0, dx1, -dx0 - dx1];
        let weight_dy = [dy0, dy1, -dy0 - dy1];
        let w0 = ((c[0] - b[0]) * (bottom as f64 + 0.5 - b[1])
            - (c[1] - b[1]) * (left as f64 + 0.5 - b[0]))
            * inverse_area;
        let w1 = ((a[0] - c[0]) * (bottom as f64 + 0.5 - c[1])
            - (a[1] - c[1]) * (left as f64 + 0.5 - c[0]))
            * inverse_area;
        let row_weights = [w0, w1, 1.0 - w0 - w1];
        let weighted = |weights: [f64; 3], component: usize| {
            attributes[0][component] * weights[0]
                + attributes[1][component] * weights[1]
                + attributes[2][component] * weights[2]
        };
        let attribute_dx: [f64; ATTRS] =
            std::array::from_fn(|component| weighted(weight_dx, component));
        let attribute_dy: [f64; ATTRS] =
            std::array::from_fn(|component| weighted(weight_dy, component));
        let row_attributes: [f64; ATTRS] =
            std::array::from_fn(|component| weighted(row_weights, component));
        if weight_dx
            .iter()
            .chain(weight_dy.iter())
            .chain(row_weights.iter())
            .chain(attribute_dx.iter())
            .chain(attribute_dy.iter())
            .chain(row_attributes.iter())
            .any(|value| !value.is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }

        Ok(Some(DepthRaster {
            left,
            right,
            bottom,
            top,
            weight_dx,
            weight_dy,
            row_weights,
            attribute_dx,
            attribute_dy,
            row_attributes,
        }))
    }

    #[inline(always)]
    fn raster_gouraud<const ACCELERATED: bool>(
        &mut self,
        raster: DepthRaster<4>,
        depth: &mut [f64],
        depth_height: usize,
    ) {
        debug_assert_eq!(depth_height, self.height);
        #[cfg(target_arch = "x86_64")]
        if ACCELERATED
            && !self.mesh_effects.active()
            && gouraud::should_vectorize(
                raster.right - raster.left + 1,
                raster.top - raster.bottom + 1,
            )
        {
            let rows = gouraud::Rows {
                left: raster.left,
                right: raster.right,
                bottom: raster.bottom,
                top: raster.top,
                weight_dx: raster.weight_dx,
                weight_dy: raster.weight_dy,
                weights: raster.row_weights,
                attribute_dx: raster.attribute_dx,
                attribute_dy: raster.attribute_dy,
                attributes: raster.row_attributes,
            };
            if gouraud::draw(&mut self.buffer, depth, self.width, depth_height, rows) {
                self.buffer_dirty = true;
            }
            return;
        }
        Self::raster_depth_scalar(&mut (&mut *self, depth), raster, 0, None);
    }

    #[inline(always)]
    fn raster_depth_scalar<const ATTRS: usize>(
        target: &mut impl bands::Target,
        raster: DepthRaster<ATTRS>,
        flat_color: u32,
        shadow: Option<&receivers::Receiver<'_>>,
    ) {
        let DepthRaster {
            left,
            right,
            bottom,
            top,
            weight_dx,
            weight_dy,
            mut row_weights,
            attribute_dx,
            attribute_dy,
            mut row_attributes,
        } = raster;
        let mut wrote_pixel = false;
        let Some((bottom, top)) = bands::clip_rows(
            target,
            bottom,
            top,
            &mut row_weights,
            weight_dy,
            &mut row_attributes,
            attribute_dy,
        ) else {
            return;
        };
        for y in bottom..=top {
            let mut span_left = left as f64;
            let mut span_right = right as f64;
            for edge in 0..3 {
                let slope = weight_dx[edge];
                if slope.abs() < 1e-12 {
                    if row_weights[edge] < -1e-9 {
                        span_left = 1.0;
                        span_right = 0.0;
                        break;
                    }
                } else {
                    let boundary = left as f64 + (-1e-9 - row_weights[edge]) / slope;
                    if slope > 0.0 {
                        span_left = span_left.max(boundary);
                    } else {
                        span_right = span_right.min(boundary);
                    }
                }
            }
            let span_left = span_left.ceil();
            let span_right = span_right.floor();
            if span_left <= span_right
                && span_left.is_finite()
                && span_right.is_finite()
                && row_weights.iter().all(|value| value.is_finite())
            {
                let start_x = span_left as usize;
                let end_x = span_right as usize;
                let skipped = (start_x - left) as f64;
                let mut values: [f64; ATTRS] = std::array::from_fn(|component| {
                    row_attributes[component] + skipped * attribute_dx[component]
                });
                let canvas_row = target.row(y);
                if let Some(receiver) = shadow.filter(|_| ATTRS == 1) {
                    wrote_pixel |= receiver.flat_span(
                        target,
                        canvas_row,
                        y,
                        start_x,
                        end_x,
                        values[0],
                        attribute_dx[0],
                        flat_color,
                    );
                } else {
                    for x in start_x..=end_x {
                        let depth_cell = target.depth(x, y);
                        if values.iter().all(|value| value.is_finite())
                            && values[0] > 0.0
                            && depth_wins(values[0], *depth_cell)
                        {
                            let rgb = if ATTRS == 1 {
                                Some(flat_color)
                            } else {
                                let inverse_q = 1.0 / values[0];
                                let channels = [
                                    values[1] * inverse_q,
                                    values[2] * inverse_q,
                                    values[3] * inverse_q,
                                ];
                                channels.iter().all(|channel| channel.is_finite()).then(|| {
                                    let rgb = if let Some(shadow) = shadow {
                                        shadow.shade(x, y, values[0], channels, || {
                                            std::array::from_fn(|i| {
                                                (row_weights[i] + (x - left) as f64 * weight_dx[i])
                                                    * inverse_q
                                            })
                                        })
                                    } else {
                                        channels
                                    };
                                    rounded_rgb(rgb)
                                })
                            };
                            if let Some(rgb) = rgb {
                                *depth_cell = values[0];
                                target.write_depth_pixel(canvas_row + x, rgb, values[0]);
                                wrote_pixel = true;
                            }
                        }
                        for component in 0..ATTRS {
                            values[component] += attribute_dx[component];
                        }
                    }
                }
            }
            for edge in 0..3 {
                row_weights[edge] += weight_dy[edge];
            }
            for component in 0..ATTRS {
                row_attributes[component] += attribute_dy[component];
            }
        }
        if wrote_pixel {
            target.dirty();
        }
    }

    pub fn circle(
        &mut self,
        x: f64,
        y: f64,
        radius: f64,
        color: Option<i32>,
        filled: bool,
    ) -> BasicResult<()> {
        self.circle_arc(x, y, radius, color, filled, None, None, 1.0)
    }

    pub fn circle_arc(
        &mut self,
        x: f64,
        y: f64,
        radius: f64,
        color: Option<i32>,
        filled: bool,
        start_angle: Option<f64>,
        end_angle: Option<f64>,
        aspect: f64,
    ) -> BasicResult<()> {
        if radius <= 0.0 || aspect <= 0.0 || !radius.is_finite() || !aspect.is_finite() {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let (cx, cy) = self.user_to_canvas(x, y);
        let (rx, ry) = self.scaled_radii(radius, aspect);
        self.buffer_dirty = true;
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        let full_circle = match (start_angle, end_angle) {
            (Some(start), Some(end)) => (end - start).abs() >= std::f64::consts::TAU,
            _ => true,
        };
        let (start_angle, end_angle) = if full_circle {
            (0.0, std::f64::consts::TAU)
        } else {
            let start = start_angle.unwrap().rem_euclid(std::f64::consts::TAU);
            let mut end = end_angle.unwrap().rem_euclid(std::f64::consts::TAU);
            if end < start {
                end += std::f64::consts::TAU;
            }
            (start, end)
        };
        if filled {
            let Some((clip_left, clip_right, clip_top, clip_bottom)) = self.drawable_bounds()
            else {
                return Ok(());
            };
            let y_start = (cy as f64 - ry).trunc() as i32;
            let y_end = (cy as f64 + ry).trunc() as i32;
            let draw_top = y_start.max(clip_top);
            let draw_bottom = y_end.min(clip_bottom);
            if draw_top > draw_bottom {
                return Ok(());
            }
            let inv_ry = 1.0 / ry;
            if full_circle {
                // A pair of symmetric rows shares one clipped span. Start at the
                // nearest visible row, even when the centre is outside the viewport.
                let first = cy.abs_diff(cy.clamp(draw_top, draw_bottom));
                let last = cy.abs_diff(draw_top).max(cy.abs_diff(draw_bottom));
                let rows = i64::from(draw_top)..=i64::from(draw_bottom);
                for offset in first..=last {
                    let dy = f64::from(offset) * inv_ry;
                    let span = (1.0 - dy.powi(2)).max(0.0).sqrt() * rx;
                    let left = ((cx as f64 - span).trunc() as i32).max(clip_left);
                    let right = ((cx as f64 + span).trunc() as i32).min(clip_right);
                    if left > right {
                        continue;
                    }
                    let mut paint = |y: i64| {
                        if rows.contains(&y) {
                            let row = y as usize * self.width;
                            let pixels =
                                &mut self.buffer[row + left as usize..=row + right as usize];
                            // Keep wide stores even in builds optimized for code size.
                            let (blocks, tail) = pixels.as_chunks_mut::<8>();
                            blocks.fill([color; 8]);
                            tail.fill(color);
                        }
                    };
                    paint(i64::from(cy) - i64::from(offset));
                    if offset != 0 {
                        paint(i64::from(cy) + i64::from(offset));
                    }
                }
            } else {
                let inv_rx = 1.0 / rx;
                for y in draw_top..=draw_bottom {
                    let dy = y as f64 - cy as f64;
                    let span = (1.0 - (dy * inv_ry).powi(2)).max(0.0).sqrt() * rx;
                    let x_left = (cx as f64 - span).trunc() as i32;
                    let x_right = (cx as f64 + span).trunc() as i32;
                    let left = x_left.max(clip_left);
                    let right = x_right.min(clip_right);
                    if left > right {
                        continue;
                    }
                    let ndy = dy * inv_ry;
                    let row = y as usize * self.width;
                    let pixels = &mut self.buffer[row + left as usize..=row + right as usize];
                    Self::fill_sector_row(
                        pixels,
                        f64::from(left) - f64::from(cx),
                        inv_rx,
                        ndy,
                        start_angle,
                        end_angle,
                        color,
                    );
                }
            }
        } else if self.antialias {
            self.antialiased_arc((x, y), (rx, ry), start_angle, end_angle, color);
        } else if full_circle && self.mask == 255 && rx == ry {
            self.solid_circle(cx, cy, rx, color);
        } else {
            let steps = ((rx.max(ry) * std::f64::consts::TAU).ceil() as usize).clamp(16, 20_000);
            let total = end_angle - start_angle;
            let mut previous: Option<(i32, i32)> = None;
            for i in 0..=steps {
                let angle = start_angle + total * (i as f64 / steps as f64);
                let (sin, cos) = angle.sin_cos();
                let px = round_unscaled_canvas_coord(f64::from(cx) + rx * cos);
                let py = round_unscaled_canvas_coord(f64::from(cy) + ry * sin);
                if let Some((lx, ly)) = previous {
                    if lx != px || ly != py {
                        if lx.abs_diff(px) <= 1 && ly.abs_diff(py) <= 1 {
                            // A one-step segment uses only the first two mask
                            // bits. A solid stroke already painted its first dot.
                            if self.mask != 255 && self.mask & 1 != 0 {
                                self.draw_brush(lx, ly, color);
                            }
                            if self.mask & 2 != 0 {
                                self.draw_brush(px, py, color);
                            }
                        } else {
                            self.line_canvas(lx, ly, px, py, color);
                        }
                    }
                } else {
                    self.draw_brush(px, py, color);
                }
                previous = Some((px, py));
            }
        }
        Ok(())
    }

    pub fn fill(&mut self, x: f64, y: f64, color: Option<i32>) {
        let (sx, sy) = self.user_to_canvas(x, y);
        let color = color
            .map(resolve_color_number)
            .unwrap_or(self.current_color);
        let Some((bound_left, bound_right, bound_top, bound_bottom)) = self.drawable_bounds()
        else {
            return;
        };
        if sx < bound_left || sx > bound_right || sy < bound_top || sy > bound_bottom {
            return;
        }
        let target = self.buffer[sy as usize * self.width + sx as usize];
        if target == color {
            return;
        }
        self.buffer_dirty = true;
        let mut stack = Vec::with_capacity(64);
        stack.push((sx, sy));
        while let Some((seed_x, y)) = stack.pop() {
            let row = y as usize * self.width;
            if self.buffer[row + seed_x as usize] != target {
                continue;
            }
            let mut left = seed_x;
            while left > bound_left && self.buffer[row + left as usize - 1] == target {
                left -= 1;
            }
            let mut right = seed_x;
            while right < bound_right && self.buffer[row + right as usize + 1] == target {
                right += 1;
            }
            self.buffer[row + left as usize..row + right as usize + 1].fill(color);
            if y > bound_top {
                self.enqueue_fill_runs(left, right, y - 1, target, &mut stack);
            }
            if y < bound_bottom {
                self.enqueue_fill_runs(left, right, y + 1, target, &mut stack);
            }
        }
    }

    pub fn locate(&mut self, col: i32, row: i32) {
        self.text_col = col;
        self.text_row = row;
    }

    pub fn set_font(&mut self, font: FontKind) {
        let (current_width, _) = font_dimensions(self.font);
        let (new_width, _) = font_dimensions(font);
        if current_width > new_width {
            self.text_col = ((self.text_col as f64) * 2.0).ceil() as i32;
        } else if current_width < new_width {
            self.text_col = ((self.text_col as f64) / 2.0).ceil() as i32;
        }
        self.font = font;
    }

    pub fn set_text_transparent(&mut self, transparent: bool) {
        self.text_transparent = transparent;
    }

    pub fn text_transparent(&self) -> bool {
        self.text_transparent
    }

    pub fn text_columns(&self) -> i32 {
        let (cell_w, _) = font_dimensions(self.font);
        (self.width as i32 / cell_w).max(1)
    }

    pub fn set_ldir(&mut self, angle: f64) -> BasicResult<()> {
        if !angle.is_finite() {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.ldir = angle.rem_euclid(360.0);
        Ok(())
    }

    pub fn gprint(&mut self, text: &str, ink: Option<i32>, paper: Option<i32>) {
        if text.is_empty() {
            return;
        }
        let color = ink.map(resolve_color_number).unwrap_or(self.current_color);
        let paper = self.text_background_color(paper);
        let (cell_w, cell_h) = font_dimensions(self.font);
        let x = i64::from(self.text_col) * i64::from(cell_w);
        let y = i64::from(self.text_row) * i64::from(cell_h);
        self.buffer_dirty = true;
        let end = self.draw_horizontal_text(text, x, y, color, paper, true);
        self.text_col = (end / i64::from(cell_w)) as i32;
    }

    pub fn label(&mut self, text: &str, ink: Option<i32>, paper: Option<i32>) {
        if text.is_empty() {
            return;
        }
        let color = ink.map(resolve_color_number).unwrap_or(self.current_color);
        let paper = self.text_background_color(paper);
        let canvas_y = self.logical_y_to_canvas(self.cursor_y);
        self.buffer_dirty = true;
        if self.ldir == 0.0 {
            let end = self.draw_horizontal_text(
                text,
                i64::from(self.cursor_x),
                i64::from(canvas_y),
                color,
                paper,
                false,
            );
            self.set_cursor_from_canvas(
                end.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                canvas_y,
            );
            return;
        }
        let (cell_w, _) = font_dimensions(self.font);
        let radians = -self.ldir.to_radians();
        let cos_a = radians.cos();
        let sin_a = radians.sin();
        let dx = cell_w as f64 * cos_a;
        let dy = cell_w as f64 * sin_a;
        let mut x = self.cursor_x as f64;
        let mut y = f64::from(canvas_y);
        if let Some(bg) = paper.filter(|_| self.ldir % 90.0 != 0.0) {
            (x, y) = self.draw_opaque_rotated_label(text, (x, y), (cos_a, sin_a), color, bg);
        } else {
            for ch in text.chars() {
                self.draw_rotated_glyph(x, y, cos_a, sin_a, ch, color, paper);
                x += dx;
                y += dy;
            }
        }
        self.set_cursor_from_canvas(x.round() as i32, y.round() as i32);
    }

    pub fn capture_screen(&self) -> String {
        let mut out = format!("{}x{}:", self.width, self.height);
        for rgb in &self.buffer {
            out.push_str(&format!("{rgb:06x}"));
        }
        out
    }

    pub fn testchr(&self, col: i32, row: i32) -> Option<char> {
        let (cell_w, cell_h) = font_dimensions(self.font);
        let x = col.checked_mul(cell_w)?;
        let y = row.checked_mul(cell_h)?;
        let x2 = x.checked_add(cell_w)?;
        let y2 = y.checked_add(cell_h)?;
        if x < 0 || y < 0 || x2 > self.width as i32 || y2 > self.height as i32 {
            return None;
        }

        // Read the two-color cell once. Either color can be the ink.
        let origin = y as usize * self.width + x as usize;
        let first_color = self.buffer[origin];
        let mut other_color = None;
        let mut pattern = [0u32; 16];
        for (dy, bits) in pattern.iter_mut().enumerate() {
            let start = origin + dy * self.width;
            for &color in &self.buffer[start..start + cell_w as usize] {
                *bits <<= 1;
                if color != first_color {
                    if *other_color.get_or_insert(color) != color {
                        return None;
                    }
                    *bits |= 1;
                }
            }
        }
        if other_color.is_none() {
            // SPACE, NBSP and soft hyphen all have blank bitmaps.
            return Some(' ');
        }

        let row_mask = (1u32 << cell_w) - 1;
        let inverse = pattern.map(|row| row ^ row_mask);
        let mut found = None;
        for &ch in glyph_chars(self.font) {
            let Some(rows) = glyph_rows(self.font, ch) else {
                continue;
            };
            if rows == pattern || rows == inverse {
                if found.is_some() {
                    return None;
                }
                found = Some(ch);
            }
        }
        found
    }

    pub fn restore_screen(&mut self, screen: &str) -> BasicResult<()> {
        let (w, h, pixels) = parse_gscr(screen)?;
        if w != self.width || h != self.height {
            return Err(BasicError::new(ErrorCode::InvalidValue));
        }
        self.buffer.copy_from_slice(&pixels);
        self.mesh_effects.clear_ids(0..pixels.len());
        self.owner.fill(0);
        self.buffer_dirty = true;
        Ok(())
    }

    pub fn capture_sprite(&self, x1: f64, y1: f64, x2: f64, y2: f64) -> String {
        let (ax, ay) = self.user_to_canvas(x1, y1);
        let (bx, by) = self.user_to_canvas(x2, y2);
        let min_x = ax.min(bx);
        let max_x = ax.max(bx);
        let min_y = ay.min(by);
        let max_y = ay.max(by);
        let width = (max_x - min_x + 1).max(0) as usize;
        let height = (max_y - min_y + 1).max(0) as usize;
        let mut out = format!("{width}x{height}:");
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                out.push_str(&format!("{:06x}", self.get_canvas_pixel(x, y).unwrap_or(0)));
            }
        }
        out
    }

    pub fn draw_sprite(
        &mut self,
        sprite: &str,
        x: f64,
        y: f64,
        transparent: Option<i32>,
        sprite_id: Option<i32>,
        hittest_only: bool,
    ) -> BasicResult<()> {
        self.draw_sprite_with_alpha(sprite, x, y, transparent, sprite_id, hittest_only, 1.0)
    }

    /// Uniform opacity affects the image only. The sprite's collision shape
    /// contains pixels with nonzero source alpha that survive the color key.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_sprite_with_alpha(
        &mut self,
        sprite: &str,
        x: f64,
        y: f64,
        transparent: Option<i32>,
        sprite_id: Option<i32>,
        hittest_only: bool,
        alpha: f64,
    ) -> BasicResult<()> {
        alpha::validate_alpha(alpha)?;
        self.draw_sprite_image(
            SpriteImage::decode(sprite)?,
            x,
            y,
            transparent,
            sprite_id,
            hittest_only,
            alpha,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_sprite_image(
        &mut self,
        image: SpriteImage,
        x: f64,
        y: f64,
        transparent: Option<i32>,
        sprite_id: Option<i32>,
        hittest_only: bool,
        alpha: f64,
    ) -> BasicResult<()> {
        let id = sprite_id.unwrap_or(0);
        if id < 0 {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.reset_sprite_hits();
        if sprite_id == Some(0) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        if id > 0 && !hittest_only {
            self.sprite_delete(id);
        }
        let sprite = SpriteMemory {
            image,
            transparent: transparent.map(resolve_color_number),
            alpha,
            footprint: SpriteFootprint::default(),
        };
        self.blit_sprite(sprite, id, x, y, hittest_only);
        Ok(())
    }

    fn reset_sprite_hits(&mut self) {
        self.hit = false;
        self.hit_color = false;
        self.hit_sprite = false;
        self.hit_color_rgb = 0;
        self.hit_id = 0;
    }

    fn blit_sprite(&mut self, mut sprite: SpriteMemory, id: i32, x: f64, y: f64, hittest: bool) {
        if hittest && self.collision_mode == 0 {
            return;
        }
        self.buffer_dirty |= !hittest && sprite.alpha > 0.0;
        let pos = self.user_to_canvas(x, y);
        if sprite.image.0.rgba {
            self.draw_sprite_pixels::<true, true>(&mut sprite, id, pos, hittest);
        } else if sprite.alpha == 1.0 {
            self.draw_sprite_pixels::<false, false>(&mut sprite, id, pos, hittest);
        } else {
            self.draw_sprite_pixels::<true, false>(&mut sprite, id, pos, hittest);
        }
        if !hittest && id > 0 {
            self.sprites.insert(id, sprite);
        }
    }

    fn draw_sprite_pixels<const BLEND: bool, const RGBA: bool>(
        &mut self,
        sprite: &mut SpriteMemory,
        id: i32,
        (left, bottom): (i32, i32),
        hittest: bool,
    ) {
        let image = &sprite.image.0;
        if image.data.is_empty() {
            return;
        }
        let Some((x0, x1, y0, y1)) = self.drawable_bounds() else {
            return;
        };
        // Clip once in wide coordinates, including when the anchor is at
        // either i32 limit. Both source and canvas rows run top to bottom.
        let left = i64::from(left);
        let end = i64::from(bottom) + 1;
        let top = end - image.height as i64;
        let x0 = left.max(i64::from(x0));
        let x1 = (left + image.width as i64).min(i64::from(x1) + 1);
        let y0 = top.max(i64::from(y0));
        let y1 = end.min(i64::from(y1) + 1);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        sprite.footprint = SpriteFootprint {
            column: (x0 - left) as usize,
            row: (y0 - top) as usize,
            width: (x1 - x0) as usize,
            height: (y1 - y0) as usize,
            canvas: y0 as usize * self.width + x0 as usize,
        };
        let alpha = sprite.alpha;
        let detect_color = matches!(self.collision_mode, 1 | 3);
        let detect_sprite = matches!(self.collision_mode, 2 | 3);
        // An unkeyed RGB sprite with collisions disabled is a row copy.
        // Keep ownership even in COLMODE 0 for later HITTEST calls.
        if !BLEND && !detect_color && !detect_sprite && sprite.transparent.is_none() {
            for (start, row, count) in sprite.footprint.rows(image, self.width) {
                self.buffer[row..row + count].copy_from_slice(&image.data[start..start + count]);
                if id > 0 {
                    self.owner[row..row + count].fill(id);
                }
            }
            return;
        }
        for (start, row, count) in sprite.footprint.rows(image, self.width) {
            for (col, &pixel) in image.data[start..start + count].iter().enumerate() {
                let (rgb, source_alpha) = if RGBA {
                    (pixel >> 8, pixel as u8)
                } else {
                    (pixel, 255)
                };
                if source_alpha == 0 || Some(rgb) == sprite.transparent {
                    continue;
                }
                let idx = row + col;
                if detect_color {
                    let current = self.buffer[idx];
                    let color_hit = match self.collision_color {
                        Some(filter) => current == filter,
                        None => current != self.background_color,
                    };
                    if color_hit {
                        self.hit = true;
                        self.hit_color = true;
                        if self.hit_color_rgb == 0 {
                            self.hit_color_rgb = current;
                        }
                    }
                }
                if detect_sprite && self.owner[idx] != 0 && self.owner[idx] != id {
                    self.hit = true;
                    self.hit_sprite = true;
                    if self.hit_id == 0 {
                        self.hit_id = self.owner[idx];
                    }
                    if hittest && !detect_color {
                        return;
                    }
                    continue;
                }
                if !hittest {
                    if !BLEND || (RGBA && source_alpha == 255 && alpha == 1.0) {
                        self.buffer[idx] = rgb;
                    } else if RGBA && alpha == 1.0 {
                        self.buffer[idx] =
                            alpha::blend_rgba_pixel(rgb, self.buffer[idx], source_alpha);
                    } else if alpha > 0.0 {
                        let pixel_opacity = if RGBA {
                            alpha * (f64::from(source_alpha) / 255.0)
                        } else {
                            alpha
                        };
                        self.buffer[idx] = alpha::blend_rgb(rgb, self.buffer[idx], pixel_opacity);
                    }
                    if id > 0 {
                        self.owner[idx] = id;
                    }
                }
            }
        }
    }

    pub fn sprite_move(
        &mut self,
        id: i32,
        x: f64,
        y: f64,
        transparent: Option<i32>,
    ) -> BasicResult<()> {
        self.sprite_move_with_alpha(id, x, y, transparent, None)
    }

    /// Omitted opacity preserves the value registered by SPRITE or MOVE.
    pub fn sprite_move_with_alpha(
        &mut self,
        id: i32,
        x: f64,
        y: f64,
        transparent: Option<i32>,
        alpha: Option<f64>,
    ) -> BasicResult<()> {
        if let Some(alpha) = alpha {
            alpha::validate_alpha(alpha)?;
        }
        let Some(mut sprite) = self.take_sprite(id) else {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        };
        if let Some(key) = transparent {
            sprite.transparent = Some(resolve_color_number(key));
        }
        if let Some(alpha) = alpha {
            sprite.alpha = alpha;
        }
        self.reset_sprite_hits();
        self.blit_sprite(sprite, id, x, y, false);
        Ok(())
    }

    fn take_sprite(&mut self, id: i32) -> Option<SpriteMemory> {
        let mut sprite = self.sprites.remove(&id)?;
        let area = std::mem::take(&mut sprite.footprint);
        for (_, row, count) in area.rows(&sprite.image.0, self.width) {
            for owner in &mut self.owner[row..row + count] {
                // A later sprite may now own this pixel.
                *owner = if *owner == id { 0 } else { *owner };
            }
        }
        Some(sprite)
    }

    pub fn sprite_delete(&mut self, id: i32) {
        self.take_sprite(id);
    }

    pub fn colmode(&mut self, mode: i32) -> BasicResult<()> {
        if !(0..=3).contains(&mode) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        self.collision_mode = mode;
        Ok(())
    }

    pub fn colcolor(&mut self, color: Option<i32>) {
        self.collision_color = color.map(resolve_color_number);
    }

    pub fn colreset(&mut self) {
        self.owner.fill(0);
        self.reset_sprite_hits();
    }

    pub fn test(&self, x: f64, y: f64) -> i32 {
        let (cx, cy) = self.user_to_canvas(x, y);
        self.get_canvas_pixel(cx, cy).unwrap_or(0) as i32
    }

    pub fn hit(&self) -> i32 {
        if self.hit { -1 } else { 0 }
    }

    pub fn hitcolor(&self) -> i32 {
        self.hit_color_rgb as i32
    }

    pub fn hitsprite(&self) -> i32 {
        if self.hit_sprite { -1 } else { 0 }
    }

    pub fn hitid(&self) -> i32 {
        self.hit_id
    }

    pub fn buffer(&self) -> &[u32] {
        &self.buffer
    }

    pub(crate) fn buffer_dirty(&self) -> bool {
        self.buffer_dirty
    }

    pub(crate) fn clear_buffer_dirty(&mut self) {
        self.buffer_dirty = false;
    }

    pub fn xpos(&self) -> f64 {
        self.cursor_user_x
    }

    pub fn ypos(&self) -> f64 {
        self.cursor_user_y
    }

    pub fn hpos(&self) -> i32 {
        self.text_col
    }

    pub fn vpos(&self) -> i32 {
        self.text_row
    }

    pub fn save_png(&self, path: &Path) -> BasicResult<()> {
        gscr::save_png(path, self.width, self.height, &self.buffer, Encoding::Rgb)
    }

    pub fn save_gscr_png(screen: &str, path: &Path) -> BasicResult<()> {
        let image = Image::parse(screen)?;
        gscr::save_png(
            path,
            image.width,
            image.height,
            &image.pixels()?,
            image.encoding,
        )
    }

    pub fn load_png_to_gscr(path: &Path) -> BasicResult<String> {
        gscr::load_png(path, Encoding::Rgb)
    }

    pub fn load_png_to_gscr_rgba(path: &Path) -> BasicResult<String> {
        gscr::load_png(path, Encoding::Rgba)
    }

    pub(crate) fn image_dimensions(source: &str) -> BasicResult<(usize, usize)> {
        let image = Image::parse(source)?;
        if image.width == 0 || image.height == 0 {
            return Err(BasicError::new(ErrorCode::InvalidValue));
        }
        image.validate_hex()?;
        Ok((image.width, image.height))
    }

    pub fn crop_gscr(
        source: &str,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
    ) -> BasicResult<String> {
        Image::parse(source)?.crop(x, y, width, height)
    }

    fn scaled_point(&self, scale: Scale, x: f64, y: f64) -> (f64, f64) {
        let (left, bottom, sx, sy) = self.scale_canvas_geometry(scale);
        (left + (x - scale.xmin) * sx, bottom - (y - scale.ymin) * sy)
    }

    fn user_to_canvas(&self, x: f64, y: f64) -> (i32, i32) {
        if let Some(scale) = self.scale {
            let (cx, cy) = self.scaled_point(scale, x, y);
            (round_scaled_canvas_coord(cx), round_scaled_canvas_coord(cy))
        } else {
            let cx = round_unscaled_canvas_coord(x).saturating_add(self.origin_x);
            let logical_y = round_unscaled_canvas_coord(y).saturating_add(self.origin_y);
            (cx, (self.height as i32 - 1).saturating_sub(logical_y))
        }
    }

    fn set_cursor_from_canvas(&mut self, canvas_x: i32, canvas_y: i32) {
        self.cursor_x = canvas_x;
        self.cursor_y = self.canvas_y_to_logical(canvas_y);
        let (user_x, user_y) = self.canvas_to_user(canvas_x, canvas_y);
        self.cursor_user_x = user_x;
        self.cursor_user_y = user_y;
    }

    fn canvas_to_user(&self, canvas_x: i32, canvas_y: i32) -> (f64, f64) {
        if let Some(scale) = self.scale {
            let (left, bottom, sx, sy) = self.scale_canvas_geometry(scale);
            (
                normalize_user_coord(scale.xmin + (canvas_x as f64 - left) / sx),
                normalize_user_coord(scale.ymin + (bottom - canvas_y as f64) / sy),
            )
        } else {
            let logical_x = canvas_x - self.origin_x;
            let logical_y = self.height as i32 - 1 - canvas_y - self.origin_y;
            (
                normalize_user_coord(logical_x as f64),
                normalize_user_coord(logical_y as f64),
            )
        }
    }

    fn scaled_radii(&self, radius: f64, aspect: f64) -> (f64, f64) {
        if let Some(scale) = self.scale {
            let (_, _, sx, sy) = self.scale_canvas_geometry(scale);
            (radius * aspect * sx, radius * sy)
        } else {
            (radius * aspect, radius)
        }
    }

    fn scale_canvas_geometry(&self, scale: Scale) -> (f64, f64, f64, f64) {
        let usable_width = self.w_right - self.w_left - 2 * scale.border;
        let usable_height = self.w_bottom - self.w_top - 2 * scale.border;
        let left = (self.w_left + scale.border) as f64;
        let bottom = (self.w_bottom - scale.border) as f64;
        let sx = usable_width as f64 / (scale.xmax - scale.xmin);
        let sy = usable_height as f64 / (scale.ymax - scale.ymin);
        (left, bottom, sx, sy)
    }

    fn reset_graph_ranges(&mut self) {
        self.graph_range = None;
        self.graph_x_axis_range = None;
        self.graph_y_axis_range = None;
    }

    fn reset_viewport(&mut self) {
        self.w_left = 0;
        self.w_top = 0;
        self.w_right = self.width as i32 - 1;
        self.w_bottom = self.height as i32 - 1;
    }

    fn draw_x_axis_ticks(
        &mut self,
        y: f64,
        tic: f64,
        xmin: f64,
        xmax: f64,
        axis_start: i32,
        axis_end: i32,
        labels_below: bool,
        show_labels: bool,
        orientation: i32,
        force_scientific_labels: bool,
        subdivisions: i32,
        mask_phase: &mut u8,
    ) {
        const TIC_LENGTH: i32 = 8;
        const SUB_TIC_LENGTH: i32 = 3;
        let labels_below = labels_below || !show_labels;
        let direction = if labels_below { -1 } else { 1 };
        let axis_span = (axis_end - axis_start + 1).max(1) as f64;
        let crossing = self.cross_at_x.unwrap_or(0.0);
        let (center_tick, intersection_pixel) = if crossing >= xmin && crossing <= xmax {
            (
                crossing,
                Some(self.axis_x_tick_pixel(crossing, y, xmin, xmax)),
            )
        } else {
            (xmin, None)
        };
        let Some((_, label_tic, label_center)) =
            axis_label_tick_grid(xmin, xmax, center_tick, tic, axis_span)
        else {
            return;
        };
        let ticks = build_axis_ticks(xmin, xmax, label_center, label_tic, axis_span);
        if ticks.is_empty() {
            return;
        }
        let labels = format_axis_tick_labels(&ticks, tic, force_scientific_labels);
        let mut seen = HashSet::new();
        let mut horizontal = Vec::new();
        let mut vertical = Vec::new();
        for (index, (&x, label)) in ticks.iter().zip(labels).enumerate() {
            let cx = self.axis_x_tick_pixel(x, y, xmin, xmax);
            let is_intersection = intersection_pixel.is_some_and(|pixel| (cx - pixel).abs() < 2);
            if !seen.insert(cx) && !is_intersection {
                continue;
            }
            let (_, cy) = self.user_to_canvas(x, y);
            let width = label.chars().count() as i32 * 8;
            let label_x = if is_intersection {
                intersection_pixel.unwrap_or(cx) + 4
            } else {
                cx - width / 2
            };
            let label_y = if labels_below { cy + 5 } else { cy - 18 };
            horizontal.push(AxisLabelCandidate {
                index,
                text: label.clone(),
                bbox: (label_x, label_y, label_x + width - 1, label_y + 15),
                x: label_x,
                y: label_y,
                angle: 0,
                intersection: is_intersection,
            });
            let center_x = if is_intersection {
                intersection_pixel.unwrap_or(cx) + 10
            } else {
                cx
            };
            let (pivot_x, pivot_y, angle) = if labels_below {
                (center_x + 6, cy + 5, -90)
            } else {
                (center_x - 6, cy - 5, 90)
            };
            let bbox = if labels_below {
                (pivot_x - 15, pivot_y, pivot_x, pivot_y + width - 1)
            } else {
                (pivot_x, pivot_y - width + 1, pivot_x + 15, pivot_y)
            };
            vertical.push(AxisLabelCandidate {
                index,
                text: label,
                bbox,
                x: pivot_x,
                y: pivot_y,
                angle,
                intersection: is_intersection,
            });
        }
        let Some((left, right, top, bottom)) = self.drawable_bounds() else {
            return;
        };
        let bounds = (left, top, right, bottom);
        let anchor = axis_label_anchor(&ticks, label_center);
        let (mut horizontal_plan, horizontal_stride) = select_axis_labels(
            &horizontal,
            ticks.len(),
            anchor,
            bounds,
            &self.y_axis_label_bboxes,
        );
        let (mut vertical_plan, vertical_stride) = select_axis_labels(
            &vertical,
            ticks.len(),
            anchor,
            bounds,
            &self.y_axis_label_bboxes,
        );
        // A nearby label can cross the perpendicular axis without its tick
        // being the intersection. Omit only the text, keeping the chosen stride.
        let perpendicular_x = self.user_to_canvas(crossing, y).0;
        horizontal_plan
            .retain(|label| !(label.bbox.0 <= perpendicular_x && perpendicular_x <= label.bbox.2));
        vertical_plan
            .retain(|label| !(label.bbox.0 <= perpendicular_x && perpendicular_x <= label.bbox.2));
        let use_vertical = orientation == 1
            || (orientation == 2
                && vertical_plan.len() > horizontal_plan.len()
                && vertical_plan.len() >= (horizontal_plan.len() * 2).saturating_sub(2));
        let (plan, stride) = if use_vertical {
            (vertical_plan, vertical_stride)
        } else {
            (horizontal_plan, horizontal_stride)
        };
        let effective_tic = label_tic * stride as f64;
        let effective_center = ticks[anchor];
        let mut seen_subticks = HashSet::new();
        for x in axis_sub_ticks(
            xmin,
            xmax,
            effective_center,
            effective_tic,
            subdivisions,
            axis_span,
        ) {
            let cx = self.axis_x_tick_pixel(x, y, xmin, xmax);
            if !seen_subticks.insert(cx) {
                continue;
            }
            let (_, cy) = self.user_to_canvas(x, y);
            for step in 1..=SUB_TIC_LENGTH {
                if !self.over_y_axis_label(cx, cy + direction * step) {
                    self.draw_masked_axis_pixel(cx, cy + direction * step, mask_phase);
                }
            }
        }
        let mut seen_marks = HashSet::new();
        for (index, &x) in ticks.iter().enumerate() {
            if index.abs_diff(anchor) % stride != 0 {
                continue;
            }
            let cx = self.axis_x_tick_pixel(x, y, xmin, xmax);
            if !seen_marks.insert(cx) {
                continue;
            }
            let (_, cy) = self.user_to_canvas(x, y);
            for step in 1..=TIC_LENGTH {
                if !self.over_y_axis_label(cx, cy + direction * step) {
                    self.draw_masked_axis_pixel(cx, cy + direction * step, mask_phase);
                }
            }
        }
        if !show_labels {
            return;
        }
        for label in plan {
            if label.angle == 0 {
                self.draw_axis_label(label.x, label.y, &label.text);
            } else {
                self.draw_axis_label_at_angle(label.x, label.y, &label.text, label.angle);
            }
            self.x_axis_label_bboxes.push(label.bbox);
        }
    }

    fn draw_y_axis_ticks(
        &mut self,
        x: f64,
        tic: f64,
        ymin: f64,
        ymax: f64,
        axis_start: i32,
        axis_end: i32,
        labels_left: bool,
        show_labels: bool,
        force_scientific_labels: bool,
        subdivisions: i32,
        mask_phase: &mut u8,
    ) {
        const TIC_LENGTH: i32 = 8;
        const SUB_TIC_LENGTH: i32 = 3;
        let labels_left = labels_left || !show_labels;
        let direction = if labels_left { 1 } else { -1 };
        let axis_span = (axis_end - axis_start + 1).max(1) as f64;
        let crossing = self.cross_at_y.unwrap_or(0.0);
        let (center_tick, intersection_pixel) = if crossing >= ymin && crossing <= ymax {
            (
                crossing,
                Some(self.axis_y_tick_pixel(crossing, x, ymin, ymax)),
            )
        } else {
            (ymin, None)
        };
        let Some((_, label_tic, label_center)) =
            axis_label_tick_grid(ymin, ymax, center_tick, tic, axis_span)
        else {
            return;
        };
        let ticks = build_axis_ticks(ymin, ymax, label_center, label_tic, axis_span);
        if ticks.is_empty() {
            return;
        }
        let labels = format_axis_tick_labels(&ticks, tic, force_scientific_labels);
        let mut seen = HashSet::new();
        let mut candidates = Vec::new();
        for (index, (&y, label)) in ticks.iter().zip(labels).enumerate() {
            let cy = self.axis_y_tick_pixel(y, x, ymin, ymax);
            let is_intersection = intersection_pixel.is_some_and(|pixel| (cy - pixel).abs() < 2);
            if !seen.insert(cy) && !is_intersection {
                continue;
            }
            let (cx, _) = self.user_to_canvas(x, y);
            if is_intersection {
                continue;
            }
            let width = label.chars().count() as i32 * 8;
            let label_x = if labels_left {
                cx - TIC_LENGTH - 4 - width + 5
            } else {
                cx + TIC_LENGTH
            };
            candidates.push(AxisLabelCandidate {
                index,
                text: label,
                bbox: (label_x, cy - 6, label_x + width - 1, cy + 9),
                x: label_x,
                y: cy - 6,
                angle: 0,
                intersection: false,
            });
        }
        let Some((left, right, top, bottom)) = self.drawable_bounds() else {
            return;
        };
        let bounds = (left, top, right, bottom);
        let anchor = axis_label_anchor(&ticks, label_center);
        let (mut plan, stride) = select_axis_labels(
            &candidates,
            ticks.len(),
            anchor,
            bounds,
            &self.x_axis_label_bboxes,
        );
        let perpendicular_y = self.user_to_canvas(x, crossing).1;
        plan.retain(|label| !(label.bbox.1 <= perpendicular_y && perpendicular_y <= label.bbox.3));
        let effective_tic = label_tic * stride as f64;
        let effective_center = ticks[anchor];
        let mut seen_subticks = HashSet::new();
        for y in axis_sub_ticks(
            ymin,
            ymax,
            effective_center,
            effective_tic,
            subdivisions,
            axis_span,
        ) {
            let cy = self.axis_y_tick_pixel(y, x, ymin, ymax);
            if !seen_subticks.insert(cy) {
                continue;
            }
            let (cx, _) = self.user_to_canvas(x, y);
            for step in 0..SUB_TIC_LENGTH {
                if !self.over_x_axis_label(cx + direction * step, cy) {
                    self.draw_masked_axis_pixel(cx + direction * step, cy, mask_phase);
                }
            }
        }
        let mut seen_marks = HashSet::new();
        for (index, &y) in ticks.iter().enumerate() {
            if index.abs_diff(anchor) % stride != 0 {
                continue;
            }
            let cy = self.axis_y_tick_pixel(y, x, ymin, ymax);
            if !seen_marks.insert(cy) {
                continue;
            }
            let (cx, _) = self.user_to_canvas(x, y);
            for step in 0..TIC_LENGTH {
                if !self.over_x_axis_label(cx + direction * step, cy) {
                    self.draw_masked_axis_pixel(cx + direction * step, cy, mask_phase);
                }
            }
        }
        if !show_labels {
            return;
        }
        for label in plan {
            self.draw_axis_label(label.x, label.y, &label.text);
            self.y_axis_label_bboxes.push(label.bbox);
        }
    }

    pub fn scale_border(&self) -> i32 {
        self.scale.map(|scale| scale.border).unwrap_or(0)
    }

    fn is_physical_scale(&self) -> bool {
        self.scale.is_some_and(|scale| {
            scale.border == 0
                && scale.xmin.abs() < 1e-9
                && scale.ymin.abs() < 1e-9
                && (scale.xmax - (self.width.saturating_sub(1) as f64)).abs() < 1e-9
                && (scale.ymax - (self.height.saturating_sub(1) as f64)).abs() < 1e-9
        })
    }

    fn x_axis_canvas_span(&self, y: f64, xmin: f64, xmax: f64, border: i32) -> (i32, i32) {
        let left = self.w_left + border;
        let right = self.w_right - border;
        if self.is_physical_scale() {
            return (left, right);
        }
        let (x0, _) = self.user_to_canvas(xmin, y);
        let (x1, _) = self.user_to_canvas(xmax, y);
        (x0.min(x1).max(left), x0.max(x1).min(right))
    }

    fn y_axis_canvas_span(&self, x: f64, ymin: f64, ymax: f64, border: i32) -> (i32, i32) {
        let top = self.w_top + border;
        let bottom = self.w_bottom - border;
        if self.is_physical_scale() {
            return (top, bottom);
        }
        let (_, y0) = self.user_to_canvas(x, ymin);
        let (_, y1) = self.user_to_canvas(x, ymax);
        (y0.min(y1).max(top), y0.max(y1).min(bottom))
    }

    fn axis_x_tick_pixel(&self, x: f64, y: f64, xmin: f64, xmax: f64) -> i32 {
        if self.is_physical_scale() {
            let border = self.scale_border();
            let left = self.w_left + border;
            let right = self.w_right - border;
            return left
                + round_scaled_canvas_coord((x - xmin) * (right - left) as f64 / (xmax - xmin));
        }
        self.user_to_canvas(x, y).0
    }

    fn axis_y_tick_pixel(&self, y: f64, x: f64, ymin: f64, ymax: f64) -> i32 {
        if self.is_physical_scale() {
            let border = self.scale_border();
            let top = self.w_top + border;
            let bottom = self.w_bottom - border;
            return bottom
                - round_scaled_canvas_coord((y - ymin) * (bottom - top) as f64 / (ymax - ymin));
        }
        self.user_to_canvas(x, y).1
    }

    fn draw_masked_axis_pixel(&mut self, x: i32, y: i32, mask_phase: &mut u8) {
        if ((self.mask >> (*mask_phase & 7)) & 1) != 0 {
            self.set_canvas_pixel(x, y, self.current_color);
        }
        *mask_phase = mask_phase.wrapping_add(1);
    }

    fn over_x_axis_label(&self, x: i32, y: i32) -> bool {
        self.x_axis_label_bboxes
            .iter()
            .any(|&(x0, y0, x1, y1)| x0 <= x && x <= x1 && y0 <= y && y <= y1)
    }

    fn over_y_axis_label(&self, x: i32, y: i32) -> bool {
        self.y_axis_label_bboxes
            .iter()
            .any(|&(x0, y0, x1, y1)| x0 <= x && x <= x1 && y0 <= y && y <= y1)
    }

    fn draw_axis_label(&mut self, x: i32, y: i32, label: &str) {
        let saved_font = self.font;
        self.font = FontKind::Small;
        self.draw_horizontal_text(
            label,
            i64::from(x),
            i64::from(y),
            self.current_color,
            None,
            false,
        );
        self.font = saved_font;
    }

    fn draw_axis_label_at_angle(&mut self, x: i32, y: i32, label: &str, ldir: i32) {
        if ldir == 0 {
            self.draw_axis_label(x, y, label);
            return;
        }
        let saved_font = self.font;
        self.font = FontKind::Small;
        let (cell_w, _) = font_dimensions(self.font);
        let radians = -(ldir as f64).to_radians();
        let cos_a = radians.cos();
        let sin_a = radians.sin();
        let dx = cell_w as f64 * cos_a;
        let dy = cell_w as f64 * sin_a;
        let mut px = x as f64;
        let mut py = y as f64;
        for ch in label.chars() {
            self.draw_rotated_glyph(px, py, cos_a, sin_a, ch, self.current_color, None);
            px += dx;
            py += dy;
        }
        self.font = saved_font;
    }

    fn logical_y_to_canvas(&self, y: i32) -> i32 {
        self.height as i32 - 1 - y
    }

    fn canvas_y_to_logical(&self, y: i32) -> i32 {
        self.height as i32 - 1 - y
    }

    fn filled_triangle_canvas(
        &mut self,
        p0: (i32, i32),
        p1: (i32, i32),
        p2: (i32, i32),
        color: u32,
    ) {
        let mut pts = [p0, p1, p2];
        pts.sort_by_key(|point| point.1);
        let [(x0, y0), (x1, y1), (x2, y2)] = pts;
        if y0 == y2 {
            return;
        }
        let Some((left, right, top, bottom)) = self.drawable_bounds() else {
            return;
        };
        let unclipped = pts
            .iter()
            .all(|(x, y)| *x >= left && *x <= right && *y >= top && *y <= bottom);

        if y1 == y2 {
            self.fill_flat_bottom_triangle((x0, y0), (x1, y1), (x2, y2), color, unclipped);
        } else if y0 == y1 {
            self.fill_flat_top_triangle((x0, y0), (x1, y1), (x2, y2), color, unclipped);
        } else {
            let split_x =
                x0 + floor_div_i64((x2 - x0) as i64 * (y1 - y0) as i64, (y2 - y0) as i64) as i32;
            self.fill_flat_bottom_triangle((x0, y0), (x1, y1), (split_x, y1), color, unclipped);
            self.fill_flat_top_triangle((x1, y1), (split_x, y1), (x2, y2), color, unclipped);
        }
    }

    fn fill_flat_bottom_triangle(
        &mut self,
        a: (i32, i32),
        b: (i32, i32),
        c: (i32, i32),
        color: u32,
        unclipped: bool,
    ) {
        let (ax, ay) = a;
        let (bx, by) = b;
        let (cx, _) = c;
        let dy = by - ay;
        if dy == 0 {
            return;
        }
        const SHIFT: i64 = 16;
        let dx1 = floor_div_i64(((bx - ax) as i64) << SHIFT, dy as i64);
        let dx2 = floor_div_i64(((cx - ax) as i64) << SHIFT, dy as i64);
        let mut x1_fp = (ax as i64) << SHIFT;
        let mut x2_fp = (ax as i64) << SHIFT;
        if unclipped {
            let mut row = ay as usize * self.width;
            for _ in ay..=by {
                let left = (x1_fp >> SHIFT).min(x2_fp >> SHIFT) as usize;
                let right = (x1_fp >> SHIFT).max(x2_fp >> SHIFT) as usize + 1;
                self.buffer[row + left..row + right].fill(color);
                row += self.width;
                x1_fp += dx1;
                x2_fp += dx2;
            }
            return;
        }
        let Some((_, _, draw_top, draw_bottom)) = self.drawable_bounds() else {
            return;
        };
        let start_y = ay.max(draw_top);
        let end_y = by.min(draw_bottom);
        if start_y > end_y {
            return;
        }
        let skipped = (start_y - ay) as i64;
        x1_fp += dx1 * skipped;
        x2_fp += dx2 * skipped;
        for y in start_y..=end_y {
            self.fill_scanline_visible(y, x1_fp >> SHIFT, x2_fp >> SHIFT, color);
            x1_fp += dx1;
            x2_fp += dx2;
        }
    }

    fn fill_flat_top_triangle(
        &mut self,
        a: (i32, i32),
        b: (i32, i32),
        c: (i32, i32),
        color: u32,
        unclipped: bool,
    ) {
        let (ax, ay) = a;
        let (bx, _) = b;
        let (cx, cy) = c;
        let dy = cy - ay;
        if dy == 0 {
            return;
        }
        const SHIFT: i64 = 16;
        let dx1 = floor_div_i64(((cx - ax) as i64) << SHIFT, dy as i64);
        let dx2 = floor_div_i64(((cx - bx) as i64) << SHIFT, dy as i64);
        let mut x1_fp = (ax as i64) << SHIFT;
        let mut x2_fp = (bx as i64) << SHIFT;
        if unclipped {
            let mut row = ay as usize * self.width;
            for _ in ay..=cy {
                let left = (x1_fp >> SHIFT).min(x2_fp >> SHIFT) as usize;
                let right = (x1_fp >> SHIFT).max(x2_fp >> SHIFT) as usize + 1;
                self.buffer[row + left..row + right].fill(color);
                row += self.width;
                x1_fp += dx1;
                x2_fp += dx2;
            }
            return;
        }
        let Some((_, _, draw_top, draw_bottom)) = self.drawable_bounds() else {
            return;
        };
        let start_y = ay.max(draw_top);
        let end_y = cy.min(draw_bottom);
        if start_y > end_y {
            return;
        }
        let skipped = (start_y - ay) as i64;
        x1_fp += dx1 * skipped;
        x2_fp += dx2 * skipped;
        for y in start_y..=end_y {
            self.fill_scanline_visible(y, x1_fp >> SHIFT, x2_fp >> SHIFT, color);
            x1_fp += dx1;
            x2_fp += dx2;
        }
    }

    // At fixed y, atan2 is monotone across a scanline. Each combination
    // of wrap, lower test and upper test occupies a single interval.
    // Find its end by bisection, retaining the original angle comparisons
    // even at either boundary or on the row through the centre.
    fn fill_sector_row(
        pixels: &mut [u32],
        dx: f64,
        inv_rx: f64,
        ndy: f64,
        start: f64,
        end: f64,
        color: u32,
    ) {
        let region = |i: usize| {
            let raw = ndy.atan2((dx + i as f64) * inv_rx);
            let wrap = raw < start;
            let angle = if wrap {
                raw + std::f64::consts::TAU
            } else {
                raw
            };
            (wrap, angle >= start, angle <= end)
        };
        if pixels.len() < 4 || !inv_rx.is_finite() {
            for (i, pixel) in pixels.iter_mut().enumerate() {
                if let (_, true, true) = region(i) {
                    *pixel = color;
                }
            }
            return;
        }
        let last = region(pixels.len() - 1);
        let mut first = 0;
        let mut current = region(first);
        while current != last {
            let mut lo = first + 1;
            let mut hi = pixels.len() - 1;
            let mut next = last;
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                let sample = region(mid);
                if sample == current {
                    lo = mid + 1;
                } else {
                    hi = mid;
                    next = sample;
                }
            }
            if let (_, true, true) = current {
                pixels[first..hi].fill(color);
            }
            first = hi;
            current = next;
        }
        if let (_, true, true) = last {
            pixels[first..].fill(color);
        }
    }

    fn fill_scanline_visible(&mut self, y: i32, x1: i64, x2: i64, color: u32) {
        let mut left = x1.min(x2);
        let mut right = x1.max(x2);
        left = left.max(0).max(self.w_left as i64);
        right = right.min(self.width as i64 - 1).min(self.w_right as i64);
        if left > right {
            return;
        }
        let row = y as usize * self.width;
        let start = row + left as usize;
        let end = row + right as usize + 1;
        self.buffer[start..end].fill(color);
    }

    fn textured_rect_canvas<const TRANSPARENT: bool>(
        &mut self,
        texture: &Texture,
        points: [(i32, i32); 2],
        uv: (f64, f64, f64, f64),
        transparent: u32,
    ) {
        let texture = texture.texels();
        let [(x0, y0), (x1, y1)] = points;
        if x0 == x1 || y0 == y1 {
            return;
        }
        let (u0, v0, u1, v1) = uv;
        let vertices = rect_vertices(points, [u0, v0, u1, v1]);
        let triangles = [
            [vertices[0], vertices[1], vertices[2]],
            [vertices[0], vertices[2], vertices[3]],
        ];
        let area = edge_function(vertices[0], vertices[1], x1 as f64, y1 as f64);
        let left = x0.min(x1).max(0).max(self.w_left);
        let right = (x0.max(x1) - 1)
            .min(self.width as i32 - 1)
            .min(self.w_right);
        let top = y0.min(y1).max(0).max(self.w_top);
        let bottom = (y0.max(y1) - 1)
            .min(self.height as i32 - 1)
            .min(self.w_bottom);
        if left > right || top > bottom {
            return;
        }
        let sample = |v: &[TexturedVertex; 3], px, py| {
            let l0 = edge_function(v[1], v[2], px, py) / area;
            let l1 = edge_function(v[2], v[0], px, py) / area;
            let l2 = edge_function(v[0], v[1], px, py) / area;
            let u = v[0].u * l0 + v[1].u * l1 + v[2].u * l2;
            let tv = v[0].v * l0 + v[1].v * l1 + v[2].v * l2;
            texture.sample_wrapped(u, tv)
        };
        // Thin wall strips have long vertical spans. Each destination pixel
        // is independent, so choosing columns preserves the original image
        // while making the selected triangle invariant in the inner loop.
        if right - left < 8 {
            for x in left..=right {
                let px = x as f64 + 0.5;
                let second_at = |y: i32| {
                    let py = y as f64 + 0.5;
                    let diagonal = edge_function(vertices[0], vertices[2], px, py);
                    if area > 0.0 {
                        diagonal >= 0.0
                    } else {
                        diagonal <= 0.0
                    }
                };
                let first_second = second_at(top);
                let mut boundary = bottom + 1;
                if top < bottom && second_at(bottom) != first_second {
                    let mut low = top + 1;
                    let mut high = bottom;
                    while low < high {
                        let middle = low + (high - low) / 2;
                        if second_at(middle) == first_second {
                            low = middle + 1;
                        } else {
                            high = middle;
                        }
                    }
                    boundary = low;
                }
                for (span_top, span_end, second) in [
                    (top, boundary, first_second),
                    (boundary, bottom + 1, !first_second),
                ] {
                    let v = &triangles[usize::from(second)];
                    for y in span_top..span_end {
                        let py = y as f64 + 0.5;
                        let row = y as usize * self.width;
                        let texel = sample(v, px, py);
                        if !TRANSPARENT || texel != transparent {
                            self.buffer[row + x as usize] = texel;
                        }
                    }
                }
            }
            return;
        }
        if right - left + 1 >= 32
            && self.copy_unit_texture_rows::<TRANSPARENT>(
                texture,
                points,
                uv,
                [(left, top), (right, bottom)],
                transparent,
            )
        {
            return;
        }
        // Large point-sampled rectangles reuse the row and column maps
        // used for opacity. Only ambiguous texels need the triangle weights.
        if self.draw_mapped_rect::<TRANSPARENT>(
            texture,
            [x0, y0, x1, y1],
            [u0, v0, u1, v1],
            transparent,
            |px, py| {
                let edge = edge_function(vertices[0], vertices[2], px, py);
                let second = if area > 0.0 { edge >= 0.0 } else { edge <= 0.0 };
                sample(&triangles[usize::from(second)], px, py)
            },
        ) {
            return;
        }
        for y in top..=bottom {
            let py = y as f64 + 0.5;
            let row = y as usize * self.width;
            // The diagonal predicate is monotone across this integer rectangle.
            // Locate its change with the original edge calculation, preserving
            // which triangle owns every pixel, including the diagonal itself.
            let second_at = |x: i32| {
                let px = x as f64 + 0.5;
                let diagonal = edge_function(vertices[0], vertices[2], px, py);
                // The second triangle owns the diagonal, matching the last
                // write of TQUAD. Its UVs equal the first triangle's there.
                if area > 0.0 {
                    diagonal >= 0.0
                } else {
                    diagonal <= 0.0
                }
            };
            let first_second = second_at(left);
            let mut boundary = right + 1;
            if left < right && second_at(right) != first_second {
                let mut low = left + 1;
                let mut high = right;
                while low < high {
                    let middle = low + (high - low) / 2;
                    if second_at(middle) == first_second {
                        low = middle + 1;
                    } else {
                        high = middle;
                    }
                }
                boundary = low;
            }
            for (span_left, span_end, second) in [
                (left, boundary, first_second),
                (boundary, right + 1, !first_second),
            ] {
                let v = &triangles[usize::from(second)];
                for x in span_left..span_end {
                    let px = x as f64 + 0.5;
                    let texel = sample(v, px, py);
                    if !TRANSPARENT || texel != transparent {
                        self.buffer[row + x as usize] = texel;
                    }
                }
            }
        }
    }

    fn copy_unit_texture_rows<const TRANSPARENT: bool>(
        &mut self,
        texture: Texels<'_>,
        points: [(i32, i32); 2],
        uv: (f64, f64, f64, f64),
        visible: [(i32, i32); 2],
        transparent: u32,
    ) -> bool {
        let [(x0, y0), (x1, y1)] = points;
        if x1 <= x0 || y0 <= y1 {
            return false;
        }
        let (u0, v0, u1, v1) = uv;
        let (Some(u), Some(v)) = (
            unit_texel_origin(u0, u1, x1 - x0),
            unit_texel_origin(v0, v1, y0 - y1),
        ) else {
            return false;
        };
        let [(left, top), (right, bottom)] = visible;
        let width = (right - left + 1) as usize;
        let height = (bottom - top + 1) as usize;
        let source_x = u + i64::from(left - x0);
        // V increases upwards. Both pixel buffers store rows top to bottom.
        let source_y = texture.height as i64 - v - i64::from(y0 - top);
        if source_x < 0
            || source_y < 0
            || source_x + width as i64 > texture.width as i64
            || source_y + height as i64 > texture.height as i64
        {
            return false;
        }
        for row in 0..height {
            let src = (source_y as usize + row) * texture.width + source_x as usize;
            let dst = (top as usize + row) * self.width + left as usize;
            let source = &texture.pixels[src..src + width];
            let dest = &mut self.buffer[dst..dst + width];
            if TRANSPARENT {
                for (d, &s) in dest.iter_mut().zip(source) {
                    *d = if s == transparent { *d } else { s };
                }
            } else {
                dest.copy_from_slice(source);
            }
        }
        true
    }

    fn textured_triangle_canvas<const TRANSPARENT: bool>(
        &mut self,
        texture: &impl Sampler,
        v: [TexturedVertex; 3],
        transparent: u32,
    ) {
        let area = edge_function(v[0], v[1], v[2].x as f64, v[2].y as f64);
        if area.abs() < f64::EPSILON {
            return;
        }
        let left = v
            .iter()
            .map(|vertex| vertex.x)
            .min()
            .unwrap()
            .max(0)
            .max(self.w_left);
        let right = v
            .iter()
            .map(|vertex| vertex.x)
            .max()
            .unwrap()
            // Pixel centres lie half a pixel beyond these integer bounds.
            .saturating_sub(1)
            .min(self.width as i32 - 1)
            .min(self.w_right);
        let top = v
            .iter()
            .map(|vertex| vertex.y)
            .min()
            .unwrap()
            .max(0)
            .max(self.w_top);
        let bottom = v
            .iter()
            .map(|vertex| vertex.y)
            .max()
            .unwrap()
            .saturating_sub(1)
            .min(self.height as i32 - 1)
            .min(self.w_bottom);
        if left > right || top > bottom {
            return;
        }
        let positive = area > 0.0;
        let exact = use_texture_span(v, left, right);
        for y in top..=bottom {
            let py = y as f64 + 0.5;
            let row = y as usize * self.width;
            for x in texture_span::<false>(v, y, left, right, exact) {
                let px = x as f64 + 0.5;
                let w0 = edge_function(v[1], v[2], px, py);
                let w1 = edge_function(v[2], v[0], px, py);
                let w2 = edge_function(v[0], v[1], px, py);
                if !exact {
                    let inside = if positive {
                        w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0
                    } else {
                        w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0
                    };
                    if !inside {
                        continue;
                    }
                }
                let l0 = w0 / area;
                let l1 = w1 / area;
                let l2 = w2 / area;
                let u = v[0].u * l0 + v[1].u * l1 + v[2].u * l2;
                let tv = v[0].v * l0 + v[1].v * l1 + v[2].v * l2;
                let texel = texture.texel(u, tv);
                if !TRANSPARENT || texel != transparent {
                    self.buffer[row + x as usize] = texel;
                }
            }
        }
    }

    fn fill_canvas_rect(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: u32) {
        if x1 == x2 && y1 == y2 {
            self.set_canvas_pixel(x1, y1, color);
            return;
        }
        let left = x1.min(x2);
        let right = x1.max(x2);
        let top = y1.min(y2);
        let bottom = y1.max(y2);
        if left > right || top > bottom {
            return;
        }
        if left >= 0
            && top >= 0
            && right < self.width as i32
            && bottom < self.height as i32
            && left >= self.w_left
            && right <= self.w_right
            && top >= self.w_top
            && bottom <= self.w_bottom
        {
            self.fill_canvas_rect_unclipped(
                left as usize,
                top as usize,
                right as usize + 1,
                bottom as usize,
                color,
            );
            return;
        }

        let left = left.max(0).max(self.w_left);
        let right = right.min(self.width as i32 - 1).min(self.w_right);
        let top = top.max(0).max(self.w_top);
        let bottom = bottom.min(self.height as i32 - 1).min(self.w_bottom);
        if left > right || top > bottom {
            return;
        }
        self.fill_canvas_rect_unclipped(
            left as usize,
            top as usize,
            right as usize + 1,
            bottom as usize,
            color,
        );
    }

    fn fill_canvas_rect_unclipped(
        &mut self,
        left: usize,
        top: usize,
        right: usize,
        bottom: usize,
        color: u32,
    ) {
        let width = right - left;
        let height = bottom + 1 - top;
        if left == 0 && right == self.width {
            let start = top * self.width;
            let end = (bottom + 1) * self.width;
            self.buffer[start..end].fill(color);
            return;
        }
        if width <= 4 && height <= 4 {
            let mut row_start = top * self.width + left;
            for _ in top..=bottom {
                let mut offset = row_start;
                let end = offset + width;
                while offset < end {
                    self.buffer[offset] = color;
                    offset += 1;
                }
                row_start += self.width;
            }
            return;
        }

        let mut row_start = top * self.width + left;
        for _ in top..=bottom {
            self.buffer[row_start..row_start + width].fill(color);
            row_start += self.width;
        }
    }

    fn enqueue_fill_runs(
        &self,
        left: i32,
        right: i32,
        y: i32,
        target: u32,
        stack: &mut Vec<(i32, i32)>,
    ) {
        let row = y as usize * self.width;
        let mut x = left;
        while x <= right {
            while x <= right && self.buffer[row + x as usize] != target {
                x += 1;
            }
            if x > right {
                break;
            }
            stack.push((x, y));
            while x <= right && self.buffer[row + x as usize] == target {
                x += 1;
            }
        }
    }

    fn line_canvas(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        self.line_canvas_phase(x0, y0, x1, y1, color, 0, false);
    }

    fn line_canvas_phase(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
        pixel_index: u8,
        skip_first_pixel: bool,
    ) -> u8 {
        if self.antialias {
            return self.antialiased_line((x0, y0), (x1, y1), color, pixel_index, skip_first_pixel);
        }
        // A Bresenham segment cannot leave its endpoint bounding box.
        if self.pen_width == 1 && self.in_drawable_bounds(x0, y0) && self.in_drawable_bounds(x1, y1)
        {
            let a = (x0, y0);
            let b = (x1, y1);
            if self.mask == 255 {
                self.visible_line::<false>(a, b, color, pixel_index, skip_first_pixel)
            } else {
                self.visible_line::<true>(a, b, color, pixel_index, skip_first_pixel)
            }
        } else {
            self.integer_line((x0, y0), (x1, y1), color, pixel_index, skip_first_pixel)
        }
    }

    // Only the masked variant advances a rotating pattern in the inner loop.
    fn visible_line<const MASKED: bool>(
        &mut self,
        (x0, y0): (i32, i32),
        (x1, y1): (i32, i32),
        color: u32,
        phase: u8,
        skip_first: bool,
    ) -> u8 {
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        let stride = self.width as isize;
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { stride } else { -stride };
        let (major, minor, step, drift) = if dx >= dy {
            (dx, dy, sx, sy)
        } else {
            (dy, dx, sy, sx)
        };
        let mut pos = y0 as isize * stride + x0 as isize;
        let next = ((u32::from(phase) + major as u32 + u32::from(!skip_first)) & 7) as u8;
        let mut bits = self.mask.rotate_right(u32::from(phase));
        if !skip_first {
            if !MASKED || bits & 1 != 0 {
                self.buffer[pos as usize] = color;
            }
            bits = bits.rotate_right(1);
        }
        if !MASKED && dx == 0 {
            // The start was handled above. A solid column can visit the
            // remaining pixels in any order. Reversing small groups reduces
            // cache contention at the row strides of 640 and 1280 modes.
            const ROWS: isize = 5;
            for _ in 0..dy as isize / ROWS {
                pos += ROWS * sy;
                for i in 0..ROWS {
                    self.buffer[(pos - i * sy) as usize] = color;
                }
            }
            for _ in 0..dy as isize % ROWS {
                pos += sy;
                self.buffer[pos as usize] = color;
            }
            return next;
        }
        // Advance the error by two steps at a time. If the slope is at
        // least 1/2 there is always one drift in the pair. The remainder
        // decides whether there is another. Keep the strict tie at halfway.
        let (pair_step, remainder) = if minor >= major - minor {
            (2 * step + drift, minor - (major - minor))
        } else {
            (2 * step, 2 * minor)
        };
        let mut error = major / 2;
        for _ in 0..major / 2 {
            let middle = pos + step + if error < minor { drift } else { 0 };
            pos += pair_step;
            error -= remainder;
            if error < 0 {
                error += major;
                pos += drift;
            }
            if !MASKED || bits & 1 != 0 {
                self.buffer[middle as usize] = color;
            }
            if !MASKED || bits & 2 != 0 {
                self.buffer[pos as usize] = color;
            }
            bits = bits.rotate_right(2);
        }
        if major & 1 != 0 && (!MASKED || bits & 1 != 0) {
            self.buffer[y1 as usize * self.width + x1 as usize] = color;
        }
        next
    }

    fn integer_line(
        &mut self,
        (mut x0, mut y0): (i32, i32),
        (x1, y1): (i32, i32),
        color: u32,
        mut pixel_index: u8,
        skip_first_pixel: bool,
    ) -> u8 {
        let dx = (x1 as i64 - x0 as i64).abs();
        let dy = (y1 as i64 - y0 as i64).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx - dy;
        let mut first_pixel = true;
        loop {
            let consume_pixel = !(skip_first_pixel && first_pixel);
            if consume_pixel {
                if ((self.mask >> (pixel_index & 7)) & 1) != 0 {
                    self.draw_brush(x0, y0, color);
                }
                pixel_index = pixel_index.wrapping_add(1);
            }
            first_pixel = false;
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = err * 2;
            if e2 > -dy {
                err -= dy;
                x0 += sx;
            }
            if e2 < dx {
                err += dx;
                y0 += sy;
            }
        }
        pixel_index & 7
    }

    fn draw_brush(&mut self, x: i32, y: i32, color: u32) {
        match self.pen_width {
            1 => self.set_canvas_pixel(x, y, color),
            2 => self.square_brush::<2>(x, y, color),
            _ => self.square_brush::<4>(x, y, color),
        }
    }

    fn square_brush<const WIDTH: usize>(&mut self, x: i32, y: i32, color: u32) {
        let half = (WIDTH / 2) as i32;
        let left = x.saturating_sub(half);
        let top = y.saturating_sub(half);
        let right = x.saturating_add(half - 1);
        let bottom = y.saturating_add(half - 1);
        if self.in_drawable_bounds(left, top) && self.in_drawable_bounds(right, bottom) {
            // Fixed-size rows use a single wide store for each row of the brush.
            let mut row = top as usize * self.width + left as usize;
            for _ in 0..WIDTH {
                self.buffer[row..row + WIDTH].fill(color);
                row += self.width;
            }
        } else {
            self.fill_canvas_rect(left, top, right, bottom, color);
        }
    }

    fn draw_opaque_rotated_label(
        &mut self,
        text: &str,
        (origin_x, origin_y): (f64, f64),
        (cos_a, sin_a): (f64, f64),
        ink: u32,
        paper: u32,
    ) -> (f64, f64) {
        let (w, h) = font_dimensions(self.font);
        let advance_x = f64::from(w) * cos_a;
        let advance_y = f64::from(w) * sin_a;
        let down_x = -f64::from(h) * sin_a;
        let down_y = f64::from(h) * cos_a;
        // Font pixels are centred on integers, so the cell starts half a pixel
        // before the first centre in both font coordinates.
        let corner_x = (sin_a - cos_a) * 0.5;
        let corner_y = -(sin_a + cos_a) * 0.5;
        let min_x = corner_x + advance_x.min(0.0) + down_x.min(0.0);
        let max_x = corner_x + advance_x.max(0.0) + down_x.max(0.0);
        let min_y = corner_y + advance_y.min(0.0) + down_y.min(0.0);
        let max_y = corner_y + advance_y.max(0.0) + down_y.max(0.0);

        let (mut x, mut y) = (origin_x, origin_y);
        let mut first_col = 0.0;
        for ch in text.chars() {
            let left = self.w_left.max((x + min_x).floor() as i32);
            let right = self.w_right.min((x + max_x).ceil() as i32);
            let top = self.w_top.max((y + min_y).floor() as i32);
            let bottom = self.w_bottom.min((y + max_y).ceil() as i32);
            if left <= right && top <= bottom {
                if let Some(rows) = glyph_rows(self.font, ch).or_else(|| glyph_rows(self.font, '□'))
                {
                    // Map screen pixels back to the font. Using one origin for
                    // the whole label makes adjacent cells share the same edge.
                    for py in top..=bottom {
                        let delta_y = f64::from(py) - origin_y;
                        let offset = py as usize * self.width;
                        for px in left..=right {
                            let delta_x = f64::from(px) - origin_x;
                            let col = (delta_x * cos_a + delta_y * sin_a + 0.5) - first_col;
                            let row = -delta_x * sin_a + delta_y * cos_a + 0.5;
                            if col >= 0.0 && col < f64::from(w) && row >= 0.0 && row < f64::from(h)
                            {
                                let mask = 1 << (w - 1 - col as i32);
                                self.buffer[offset + px as usize] =
                                    if rows[row as usize] & mask != 0 {
                                        ink
                                    } else {
                                        paper
                                    };
                            }
                        }
                    }
                }
            }
            x += advance_x;
            y += advance_y;
            first_col += f64::from(w);
        }
        (x, y)
    }

    fn draw_horizontal_text(
        &mut self,
        text: &str,
        mut x: i64,
        y: i64,
        ink: u32,
        paper: Option<u32>,
        text_mode: bool,
    ) -> i64 {
        let bounds = if text_mode {
            (0, self.width as i32 - 1, 0, self.height as i32 - 1)
        } else {
            (self.w_left, self.w_right, self.w_top, self.w_bottom)
        };
        let (left, right, top, bottom) = bounds;
        let (w, h) = font_dimensions(self.font);
        let advance = i64::from(w);
        if y < i64::from(top - (h - 1)) || y > i64::from(bottom) || x > i64::from(right) {
            return x + text.chars().count() as i64 * advance;
        }

        let full_height = y >= i64::from(top) && y <= i64::from(bottom - (h - 1));
        let available = (i64::from(right) + 1 - x) as usize;
        // Byte length is an upper bound on the number of Unicode cells.
        // A label that passes this check needs no per-character clipping.
        if full_height && x >= i64::from(left) && text.len().saturating_mul(w as usize) <= available
        {
            let row_start = y as usize * self.width;
            for ch in text.chars() {
                self.draw_whole_horizontal_glyph(
                    row_start + x as usize,
                    ch,
                    w as usize,
                    ink,
                    paper,
                );
                x += advance;
            }
        } else {
            for ch in text.chars() {
                if full_height && x >= i64::from(left) && x <= i64::from(right - (w - 1)) {
                    let start = y as usize * self.width + x as usize;
                    self.draw_whole_horizontal_glyph(start, ch, w as usize, ink, paper);
                } else if x >= i64::from(left - (w - 1)) && x <= i64::from(right) {
                    if let Some(rows) =
                        glyph_rows(self.font, ch).or_else(|| glyph_rows(self.font, '□'))
                    {
                        self.draw_clipped_glyph_rows(
                            (x as i32, y as i32),
                            bounds,
                            w,
                            rows,
                            ink,
                            paper,
                        );
                    }
                }
                x += advance;
            }
        }
        x
    }

    #[inline]
    fn draw_whole_horizontal_glyph(
        &mut self,
        start: usize,
        ch: char,
        width: usize,
        ink: u32,
        paper: Option<u32>,
    ) {
        let Some(rows) = glyph_rows(self.font, ch).or_else(|| glyph_rows(self.font, '□')) else {
            return;
        };
        let dst = &mut self.buffer[start..];
        if let Some(bg) = paper {
            match self.font {
                FontKind::Small => Self::write_opaque_rows::<8>(dst, self.width, rows, ink, bg),
                FontKind::Big => Self::write_opaque_rows::<16>(dst, self.width, rows, ink, bg),
            }
        } else {
            for (row, &bits) in rows.iter().enumerate() {
                let offset = row * self.width;
                Self::write_ink_bits(&mut dst[offset..offset + width], bits, ink);
            }
        }
    }

    fn draw_rotated_glyph(
        &mut self,
        x: f64,
        y: f64,
        cos_a: f64,
        sin_a: f64,
        ch: char,
        ink: u32,
        paper: Option<u32>,
    ) {
        let (w, _) = font_dimensions(self.font);
        let Some(rows) = glyph_rows(self.font, ch).or_else(|| glyph_rows(self.font, '□')) else {
            return;
        };
        for (row_idx, bits) in rows.iter().enumerate() {
            let row = row_idx as f64;
            let row_base_x = x - row * sin_a;
            let row_base_y = y + row * cos_a;
            for col_idx in 0..w {
                let on = (bits >> (w - 1 - col_idx)) & 1 != 0;
                let color = if on {
                    ink
                } else if let Some(bg) = paper {
                    bg
                } else {
                    continue;
                };
                let col = col_idx as f64;
                let px = (row_base_x + col * cos_a).round() as i32;
                let py = (row_base_y + col * sin_a).round() as i32;
                self.set_canvas_pixel(px, py, color);
            }
        }
    }

    fn draw_clipped_glyph_rows(
        &mut self,
        (x, y): (i32, i32),
        (left, right, top, bottom): (i32, i32, i32, i32),
        width: i32,
        rows: &[u32],
        ink: u32,
        paper: Option<u32>,
    ) {
        let x0 = x.max(left);
        let x1 = x.saturating_add(width - 1).min(right);
        let y0 = y.max(top);
        let y1 = y.saturating_add(rows.len() as i32 - 1).min(bottom);
        if x0 > x1 || y0 > y1 {
            return;
        }

        let visible_width = (x1 - x0 + 1) as usize;
        // Bit zero in the cropped row represents the rightmost visible pixel.
        let shift = width - 1 - (x1 - x);
        let mask = (1u32 << visible_width) - 1;
        let start = y0 as usize * self.width + x0 as usize;
        let visible_rows = &rows[(y0 - y) as usize..=(y1 - y) as usize];
        for (row, &bits) in visible_rows.iter().enumerate() {
            let offset = start + row * self.width;
            let pixels = &mut self.buffer[offset..offset + visible_width];
            let visible_bits = (bits >> shift) & mask;
            if let Some(bg) = paper {
                for (bit, pixel) in pixels.iter_mut().rev().enumerate() {
                    *pixel = if visible_bits & (1 << bit) != 0 {
                        ink
                    } else {
                        bg
                    };
                }
            } else {
                Self::write_ink_bits(pixels, visible_bits, ink);
            }
        }
    }

    #[inline]
    fn write_ink_bits(pixels: &mut [u32], mut bits: u32, ink: u32) {
        while bits != 0 {
            let col = pixels.len() - 1 - bits.trailing_zeros() as usize;
            pixels[col] = ink;
            bits &= bits - 1; // Clear the ink pixel just drawn.
        }
    }

    fn write_opaque_rows<const WIDTH: usize>(
        dst: &mut [u32],
        stride: usize,
        rows: &[u32],
        ink: u32,
        paper: u32,
    ) {
        for (row, &bits) in rows.iter().enumerate() {
            let start = row * stride;
            // The low bit is the rightmost pixel in each font row.
            for (bit, pixel) in dst[start..start + WIDTH].iter_mut().rev().enumerate() {
                *pixel = if bits & (1 << bit) != 0 { ink } else { paper };
            }
        }
    }

    fn text_background_color(&self, paper: Option<i32>) -> Option<u32> {
        match paper {
            Some(color) if color < 0 => None,
            Some(color) => Some(resolve_color_number(color)),
            None if self.text_transparent => None,
            None => Some(self.background_color),
        }
    }

    fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32
    }

    fn in_drawable_bounds(&self, x: i32, y: i32) -> bool {
        self.in_bounds(x, y)
            && x >= self.w_left
            && x <= self.w_right
            && y >= self.w_top
            && y <= self.w_bottom
    }

    fn drawable_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let left = self.w_left.max(0);
        let right = self.w_right.min(self.width as i32 - 1);
        let top = self.w_top.max(0);
        let bottom = self.w_bottom.min(self.height as i32 - 1);
        (left <= right && top <= bottom).then_some((left, right, top, bottom))
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        if self.in_bounds(x, y) {
            Some(y as usize * self.width + x as usize)
        } else {
            None
        }
    }

    fn set_canvas_pixel(&mut self, x: i32, y: i32, color: u32) {
        if self.in_drawable_bounds(x, y) {
            let idx = y as usize * self.width + x as usize;
            self.buffer[idx] = color;
        }
    }

    fn get_canvas_pixel(&self, x: i32, y: i32) -> Option<u32> {
        self.index(x, y).map(|idx| self.buffer[idx])
    }
}

#[inline]
fn depth_weighted_rgb([_, _, q, r, g, b]: [f64; 6]) -> [f64; 4] {
    [q, r * q, g * q, b * q]
}

#[inline]
fn depth_wins(q: f64, old_q: f64) -> bool {
    let tolerance = 1e-9 * q.abs().max(old_q.abs()).max(1e-12);
    // Negated <= preserves the BASIC comparison for caller buffers
    // initialized with negative infinity or NaN too.
    !(q <= old_q + tolerance)
}

#[inline]
fn rounded_rgb(channels: [f64; 3]) -> u32 {
    // The saturating cast also clamps the rounded value to the byte range.
    let [red, green, blue] = channels.map(|channel| u32::from((channel + 0.5) as u8));
    (red << 16) | (green << 8) | blue
}

pub fn rgb_number(r: i32, g: i32, b: i32) -> BasicResult<i32> {
    if !(0..=255).contains(&r) || !(0..=255).contains(&g) || !(0..=255).contains(&b) {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    Ok((r << 16) | (g << 8) | b)
}

fn floor_div_i64(numerator: i64, denominator: i64) -> i64 {
    numerator.div_euclid(denominator)
}

/// Integer texel offset for a forward 1:1 mapping sampled at pixel centres.
fn unit_texel_origin(start: f64, end: f64, extent: i32) -> Option<i64> {
    if end != start + f64::from(extent) {
        return None;
    }
    let offset = start.round();
    // The rectangle rasterizer has exact edge numerators and area. Its three
    // rounded weights, products and two sums can shift a sample across a texel
    // boundary. Include rounding of the unit-scale endpoint in the margin.
    let roundoff = 8.0 * f64::EPSILON * start.abs().max(end.abs()).max(1.0);
    let distance_to_boundary = 0.5 - (start - offset).abs();
    (distance_to_boundary > roundoff).then_some(offset as i64)
}

fn rect_vertices(
    [(x0, y0), (x1, y1)]: [(i32, i32); 2],
    [u0, v0, u1, v1]: [f64; 4],
) -> [TexturedVertex; 4] {
    [
        (x0, y0, u0, v0),
        (x1, y0, u1, v0),
        (x1, y1, u1, v1),
        (x0, y1, u0, v1),
    ]
    .map(|(x, y, u, v)| TexturedVertex { x, y, u, v })
}

#[inline]
fn use_texture_span(v: [TexturedVertex; 3], left: i32, right: i32) -> bool {
    // On short rows, two intersections cost more than testing each pixel.
    right.saturating_sub(left) >= 12
        && v.iter()
            .all(|v| v.x.unsigned_abs() <= 1 << 20 && v.y.unsigned_abs() <= 1 << 20)
}

// At half-integer y no vertex lies on the scanline. Under the coordinate
// bound, each intersection is an integer plus an exact half-integer
// product divided by dy. A non-tie is at least 1/(2*abs(dy)) >= 2^-22
// away from a pixel center. Rounding here is below 2^-30, and a tie is
// exactly representable. Outside the bound, use the per-pixel edge tests.
#[inline(always)]
fn texture_span<const BLENDED: bool>(
    [a, b, c]: [TexturedVertex; 3],
    y: i32,
    left: i32,
    right: i32,
    exact: bool,
) -> std::ops::RangeInclusive<i32> {
    if !exact {
        return left..=right;
    }
    let at = |p: TexturedVertex, q: TexturedVertex| {
        let dx = f64::from(q.x) - f64::from(p.x);
        let dy = f64::from(q.y) - f64::from(p.y);
        f64::from(p.x) + (f64::from(y) + 0.5 - f64::from(p.y)) * dx / dy
    };
    // At y + 0.5 exactly one vertex is on the other side of the row.
    let (u, v) = if (a.y > y) == (b.y > y) {
        (at(c, a), at(c, b))
    } else if (a.y > y) == (c.y > y) {
        (at(b, a), at(b, c))
    } else {
        (at(a, b), at(a, c))
    };
    // A pixel at x is sampled at x + 0.5. Opaque triangles own both
    // endpoints. Blended ones own only the left edge, even on a diagonal.
    let first = |x: f64| -(bilinear::floor(0.5 - x) as i32);
    let last = if BLENDED {
        first(u.max(v)) - 1
    } else {
        bilinear::floor(u.max(v) - 0.5) as i32
    };
    left.max(first(u.min(v)))..=right.min(last)
}

fn edge_function(a: TexturedVertex, b: TexturedVertex, x: f64, y: f64) -> f64 {
    (x - a.x as f64) * (b.y - a.y) as f64 - (y - a.y as f64) * (b.x - a.x) as f64
}

pub fn resolve_color_number(color: i32) -> u32 {
    const COLORS: [u32; 32] = [
        0x000000, 0xffffff, 0xff0000, 0x008000, 0x0000ff, 0xffff00, 0xff00ff, 0x00ffff, 0xff8c00,
        0x800080, 0xa52a2a, 0x808080, 0x90ee90, 0xadd8e6, 0xd3d3d3, 0x9370db, 0xe0ffff, 0xff69b4,
        0xffd700, 0x4b0082, 0xee82ee, 0x4682b4, 0xfa8072, 0xf0e68c, 0xffc0cb, 0x808000, 0x00ff00,
        0x000080, 0x008080, 0xd2b48c, 0x800000, 0xfffff0,
    ];
    if color >= 0 && (color as usize) < COLORS.len() {
        COLORS[color as usize]
    } else {
        color as u32 & 0x00ff_ffff
    }
}

fn nice_axis_spacing(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return raw;
    }
    let unit = 10.0_f64.powf(raw.log10().floor());
    if !unit.is_finite() || unit <= 0.0 {
        return raw;
    }
    for factor in [1.0, 2.0, 5.0, 10.0] {
        let spacing = unit * factor;
        if raw / unit <= factor * (1.0 + 1e-12) && spacing.is_finite() {
            return spacing;
        }
    }
    raw
}

fn automatic_axis_spacing(
    minimum: f64,
    maximum: f64,
    center: f64,
    pixel_span: f64,
    vertical: bool,
) -> f64 {
    let span = maximum - minimum;
    if !minimum.is_finite()
        || !maximum.is_finite()
        || !center.is_finite()
        || !span.is_finite()
        || span <= 0.0
        || !pixel_span.is_finite()
        || pixel_span <= 0.0
    {
        return 1.0;
    }
    let target = span * (32.0 / pixel_span);
    let mut spacing = nice_axis_spacing(if target.is_finite() && target > 0.0 {
        target
    } else {
        span
    });
    if vertical {
        return spacing;
    }
    for _ in 0..16 {
        let ticks = build_axis_ticks(minimum, maximum, center, spacing, pixel_span);
        if ticks.is_empty() {
            break;
        }
        let labels = format_axis_tick_labels(&ticks, spacing, false);
        let required_pixels =
            (labels.iter().map(String::len).max().unwrap_or(0) * 8 + 10).max(32) as f64;
        if pixel_span * (spacing / span) + 1e-12 >= required_pixels {
            break;
        }
        let target = span * (required_pixels / pixel_span);
        let next = nice_axis_spacing(if target.is_finite() && target > 0.0 {
            target
        } else {
            span
        });
        if next <= spacing {
            break;
        }
        spacing = next;
    }
    spacing
}

fn axis_ticks_too_dense(
    min_value: f64,
    max_value: f64,
    tick_spacing: f64,
    pixel_span: f64,
    min_pixels_between_ticks: f64,
) -> bool {
    if tick_spacing <= 0.0 {
        return false;
    }
    let logical_span = max_value - min_value;
    if logical_span <= 0.0 {
        return false;
    }
    let pixels_per_tick = pixel_span.max(1.0) * (tick_spacing / logical_span);
    pixels_per_tick < min_pixels_between_ticks
}

// Classify lattice indexes before adding the center: subtracting a large
// coordinate afterwards can turn a principal tick into a duplicate minor tick.
fn axis_sub_ticks(
    minimum: f64,
    maximum: f64,
    center: f64,
    spacing: f64,
    subdivisions: i32,
    pixel_span: f64,
) -> Vec<f64> {
    if subdivisions <= 1
        || !minimum.is_finite()
        || !maximum.is_finite()
        || maximum <= minimum
        || !center.is_finite()
        || !spacing.is_finite()
        || spacing <= 0.0
        || !pixel_span.is_finite()
        || pixel_span <= 0.0
    {
        return Vec::new();
    }
    let sub_spacing = spacing / subdivisions as f64;
    if !sub_spacing.is_finite()
        || sub_spacing <= 0.0
        || axis_ticks_too_dense(minimum, maximum, sub_spacing, pixel_span, 6.0)
    {
        return Vec::new();
    }
    let start = ((minimum - center) / sub_spacing - 1e-12).ceil();
    let end = ((maximum - center) / sub_spacing + 1e-12).floor();
    if !start.is_finite()
        || !end.is_finite()
        || start > end
        || start < i64::MIN as f64
        || end >= i64::MAX as f64
    {
        return Vec::new();
    }
    (start as i64..=end as i64)
        .filter(|index| index % i64::from(subdivisions) != 0)
        .map(|index| center + index as f64 * sub_spacing)
        .collect()
}

// Bound the marks and label candidates independently of the requested density.
// The reduced grid remains an integer multiple of the requested tick spacing.
fn axis_label_tick_grid(
    min_value: f64,
    max_value: f64,
    center_tick: f64,
    tic: f64,
    pixel_span: f64,
) -> Option<(bool, f64, f64)> {
    let dense = axis_ticks_too_dense(min_value, max_value, tic, pixel_span, 9.0);
    if !dense {
        return Some((false, tic, center_tick));
    }
    let label_tic = tic * (((max_value - min_value) * (9.0 / pixel_span)) / tic).ceil();
    if !label_tic.is_finite() || label_tic <= 0.0 {
        return None;
    }
    Some((true, label_tic, center_tick))
}

fn build_axis_ticks(
    min_value: f64,
    max_value: f64,
    center_tick: f64,
    tick_spacing: f64,
    pixel_span: f64,
) -> Vec<f64> {
    if tick_spacing <= 0.0 || max_value < min_value {
        return Vec::new();
    }

    let n_start = ((min_value - center_tick) / tick_spacing - 1e-12).ceil();
    let n_end = ((max_value - center_tick) / tick_spacing + 1e-12).floor();
    if !n_start.is_finite() || !n_end.is_finite() || n_start > n_end {
        return Vec::new();
    }

    let pixel_span = pixel_span.max(1.0).round();
    let logical_span = max_value - min_value;
    let units_per_pixel = logical_span / pixel_span;
    let mut stride = 1.0;
    if units_per_pixel > tick_spacing {
        stride = (units_per_pixel / tick_spacing).ceil();
    }

    let max_ticks = 32.0_f64.max(pixel_span * 4.0);
    let est_count = ((n_end - n_start) / stride).floor() + 1.0;
    if est_count > max_ticks {
        stride *= (est_count / max_ticks).ceil();
    }

    let mut ticks = Vec::new();
    let mut has_center_tick = false;
    let mut n = n_start;
    let guard_limit = max_ticks as usize + 4;
    while n <= n_end + 0.5 && ticks.len() < guard_limit {
        if n.abs() < 0.5 {
            has_center_tick = true;
        }
        ticks.push(center_tick + n * tick_spacing);
        n += stride;
    }

    if n_start <= 0.0 && 0.0 <= n_end && !has_center_tick {
        ticks.push(center_tick);
        ticks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    }

    ticks
}

// Unscaled coordinates round halfway away from zero. The guard keeps the
// float just below 0.5 from rounding up when the signed half is added.
#[inline]
fn round_unscaled_canvas_coord(value: f64) -> i32 {
    if value.abs() < 0.5 {
        0
    } else {
        (value + 0.5_f64.copysign(value)) as i32
    }
}

// Python's round() uses ties-to-even. Scaled coordinates must use the same
// rule so exact half-pixels land on the same inclusive canvas pixel.
fn round_scaled_canvas_coord(value: f64) -> i32 {
    value.round_ties_even() as i32
}

fn normalize_user_coord(value: f64) -> f64 {
    let rounded = value.round();
    if (value - rounded).abs() < 1e-9 {
        rounded
    } else {
        value
    }
}

type AxisLabelBox = (i32, i32, i32, i32);

#[derive(Clone, Debug)]
struct AxisLabelCandidate {
    index: usize,
    text: String,
    bbox: AxisLabelBox,
    x: i32,
    y: i32,
    angle: i32,
    intersection: bool,
}

fn axis_label_boxes_conflict(a: AxisLabelBox, b: AxisLabelBox) -> bool {
    const GAP: i32 = 10;
    !(a.2 + GAP < b.0 || b.2 + GAP < a.0 || a.3 + GAP < b.1 || b.3 + GAP < a.1)
}

fn axis_label_anchor(values: &[f64], crossing: f64) -> usize {
    values
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (**a - crossing).abs().total_cmp(&(**b - crossing).abs()))
        .map_or(0, |(index, _)| index)
}

fn select_axis_labels(
    candidates: &[AxisLabelCandidate],
    tick_count: usize,
    anchor: usize,
    bounds: AxisLabelBox,
    other_boxes: &[AxisLabelBox],
) -> (Vec<AxisLabelCandidate>, usize) {
    let visible: Vec<_> = candidates
        .iter()
        .filter(|label| {
            let b = label.bbox;
            b.0 >= bounds.0
                && b.1 >= bounds.1
                && b.2 <= bounds.2
                && b.3 <= bounds.3
                && !other_boxes
                    .iter()
                    .any(|&other| axis_label_boxes_conflict(b, other))
        })
        .collect();
    for stride in 1..=tick_count.max(1) {
        let mut selected: Vec<_> = visible
            .iter()
            .copied()
            .filter(|label| !label.intersection && label.index.abs_diff(anchor) % stride == 0)
            .collect();
        let collision = selected.iter().enumerate().any(|(index, label)| {
            selected[..index]
                .iter()
                .any(|other| axis_label_boxes_conflict(label.bbox, other.bbox))
        });
        if collision {
            continue;
        }
        for label in visible
            .iter()
            .copied()
            .filter(|label| label.intersection && label.index.abs_diff(anchor) % stride == 0)
        {
            if !selected
                .iter()
                .any(|other| axis_label_boxes_conflict(label.bbox, other.bbox))
            {
                selected.push(label);
            }
        }
        selected.sort_by_key(|label| label.index);
        return (selected.into_iter().cloned().collect(), stride);
    }
    (Vec::new(), tick_count.max(1))
}

fn format_axis_tick_labels(values: &[f64], tic: f64, force_scientific: bool) -> Vec<String> {
    let values: Vec<_> = values
        .iter()
        .map(|&value| {
            if value.abs() <= tic.abs() * 1e-9 {
                0.0
            } else {
                value
            }
        })
        .collect();
    let tolerance = tic.abs() * 0.001;
    let format_values = |scientific: bool, precision: usize| -> Vec<String> {
        values
            .iter()
            .map(|&value| {
                if value == 0.0 {
                    return "0".to_string();
                }
                let raw = if scientific {
                    format!("{value:.precision$E}")
                } else {
                    format!("{value:.precision$}")
                };
                let (mantissa, exponent) = raw
                    .split_once('E')
                    .map_or((raw.as_str(), None), |(m, e)| (m, Some(e)));
                let mantissa = if mantissa.contains('.') {
                    mantissa.trim_end_matches('0').trim_end_matches('.')
                } else {
                    mantissa
                };
                let mantissa = if mantissa == "-0" { "0" } else { mantissa };
                match exponent {
                    Some(exponent) => {
                        format!("{mantissa}E{:+}", exponent.parse::<i32>().unwrap_or(0))
                    }
                    None => mantissa.to_string(),
                }
            })
            .collect()
    };
    let find_precision = |scientific: bool| -> (Vec<String>, bool) {
        let max_precision = if scientific { 16 } else { 15 };
        let mut labels = Vec::new();
        for precision in 0..=max_precision {
            labels = format_values(scientific, precision);
            let accurate = labels.iter().zip(&values).all(|(label, value)| {
                label.parse::<f64>().is_ok_and(|parsed| {
                    parsed.is_finite()
                        && (parsed - value).abs() <= tolerance.max(value.abs() * f64::EPSILON)
                })
            });
            let distinct = labels
                .windows(2)
                .zip(values.windows(2))
                .all(|(labels, values)| values[0] == values[1] || labels[0] != labels[1]);
            if accurate && distinct {
                return (labels, true);
            }
        }
        (labels, false)
    };
    let (scientific, _) = find_precision(true);
    if force_scientific {
        return scientific;
    }
    let (fixed, valid) = find_precision(false);
    let fixed_width = fixed.iter().map(String::len).max().unwrap_or(0);
    let scientific_width = scientific.iter().map(String::len).max().unwrap_or(0);
    if !valid || (fixed_width > 12 && scientific_width + 2 < fixed_width) {
        scientific
    } else {
        fixed
    }
}

#[cfg(test)]
#[path = "graphics/perspective_texture_tests.rs"]
mod perspective_texture_tests;

#[cfg(test)]
#[path = "graphics/texture_transparency_tests.rs"]
mod texture_transparency_tests;

#[cfg(test)]
#[path = "graphics/textured_rect_copy_tests.rs"]
mod textured_rect_copy_tests;

#[cfg(test)]
#[path = "graphics/sprite_move_tests.rs"]
mod sprite_move_tests;

#[path = "graphics/alpha.rs"]
mod alpha;
pub(crate) mod texture_rect_alpha;

#[cfg(test)]
#[path = "graphics/gouraud_tests.rs"]
mod gouraud_tests;

#[cfg(test)]
#[path = "graphics/alpha_tests.rs"]
mod alpha_tests;

#[cfg(test)]
#[path = "graphics/rgba_tests.rs"]
mod rgba_tests;

#[cfg(test)]
mod tests {
    use super::{
        Graphics, Texture, automatic_axis_spacing, axis_label_boxes_conflict,
        format_axis_tick_labels, nice_axis_spacing, resolve_color_number,
    };
    use crate::ErrorCode;

    #[test]
    fn gouraud_line_interpolates_rgb_with_inverse_depth_and_preserves_depth_ties() {
        let (width, height) = (16, 12);
        let mut graphics = Graphics::new_canvas(width, height);
        let mut depth = vec![0.0; width * height];
        let ink = graphics.current_color;
        let a = [2.5, 3.8, 1.0, 255.0, 0.0, 0.0];
        let b = [6.5, 3.8, 3.0, 0.0, 0.0, 255.0];
        graphics
            .gouraud_line([a, b], &mut depth, width, height)
            .unwrap();
        let row = (height - 1 - 3) * width;
        assert_eq!(depth[2 * height + 3], 1.0);
        assert_eq!(depth[4 * height + 3], 2.0);
        assert_eq!(depth[6 * height + 3], 3.0);
        assert_eq!(depth.iter().filter(|&&q| q > 0.0).count(), 5);
        assert_eq!(graphics.buffer[row + 2], 0xff0000);
        assert_eq!(graphics.buffer[row + 4], 0x4000bf);
        assert_eq!(graphics.buffer[row + 6], 0x0000ff);
        assert_eq!(graphics.current_color, ink);

        let before = graphics.buffer.clone();
        let same_depth = [b, a].map(|[x, y, q, _, _, _]| [x, y, q, 0.0, 255.0, 0.0]);
        graphics
            .gouraud_line(same_depth, &mut depth, width, height)
            .unwrap();
        assert_eq!(graphics.buffer, before);
        assert_eq!((graphics.cursor_user_x, graphics.cursor_user_y), (2.5, 3.8));
    }

    #[test]
    fn gouraud_line_clips_large_segments_and_draws_the_nearer_endpoint_when_degenerate() {
        let (width, height) = (16, 12);
        let mut graphics = Graphics::new_canvas(width, height);
        let mut depth = vec![0.0; width * height];
        graphics.set_origin(2, 1, Some((3, 7, 8, 2))).unwrap();
        graphics
            .gouraud_line(
                [
                    [2.8, -1e200, 1.0, 255.0, 0.0, 0.0],
                    [2.8, 1e200, 1.0, 0.0, 0.0, 255.0],
                ],
                &mut depth,
                width,
                height,
            )
            .unwrap();
        for y in 2..=8 {
            assert_eq!(depth[4 * height + y], 1.0);
        }
        assert_eq!(depth.iter().filter(|&&q| q > 0.0).count(), 7);

        graphics.set_scale(Some((0.0, 4.0, 0.0, 6.0, 0))).unwrap();
        graphics
            .gouraud_line(
                [
                    [4.0, 6.0, 2.0, 255.0, 0.0, 0.0],
                    [4.0, 6.0, 3.0, 0.0, 255.0, 0.0],
                ],
                &mut depth,
                width,
                height,
            )
            .unwrap();
        assert_eq!(depth[7 * height + 8], 3.0);
        assert_eq!(graphics.buffer[(height - 1 - 8) * width + 7], 0x00ff00);
        assert_eq!((graphics.cursor_user_x, graphics.cursor_user_y), (4.0, 6.0));
    }

    #[test]
    fn gouraud_line_invalid_derived_values_preserve_color_depth_and_cursor() {
        let (width, height) = (16, 12);
        let mut graphics = Graphics::new_canvas(width, height);
        let mut depth = vec![0.0; width * height];
        let before = graphics.buffer.clone();
        graphics.move_to(1.0, 2.0);
        for vertices in [
            [
                [2.5, 3.0, 1.0, 255.0, 0.0, 0.0],
                [6.5, 3.0, 2.0, f64::MAX, 0.0, 0.0],
            ],
            [
                [-f64::MAX, 3.0, 1.0, 255.0, 0.0, 0.0],
                [f64::MAX, 3.0, 1.0, 0.0, 0.0, 255.0],
            ],
        ] {
            let error = graphics
                .gouraud_line(vertices, &mut depth, width, height)
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument);
            assert_eq!(graphics.buffer, before);
            assert!(depth.iter().all(|&q| q == 0.0));
            assert_eq!((graphics.cursor_user_x, graphics.cursor_user_y), (1.0, 2.0));
        }
    }

    #[test]
    fn flat_mesh_matches_constant_gouraud_depth_and_clipping() {
        let (width, height) = (127, 91);
        let mut flat = Graphics::new_canvas(width, height);
        flat.set_origin(0, 0, Some((5, 116, 80, 7))).unwrap();
        let mut gouraud = flat.clone();
        let mut flat_depth = vec![0.0; width * height];
        let mut gouraud_depth = flat_depth.clone();
        let vertices = [
            [-12.5, 37.25, 0.4],
            [85.5, -12.0, 1.5],
            [142.25, 106.5, 0.95],
        ];
        let faces = [
            (vertices, [12.49, 47.5, 255.9]),
            // The identical depth of the second triangle must keep the first color.
            (vertices, [255.0, 0.0, 0.0]),
        ];
        let prepared = flat
            .prepare_flat_mesh(faces.into_iter().map(Ok), faces.len())
            .unwrap();
        flat.draw_prepared_flat_mesh(prepared, &mut flat_depth, width, height)
            .unwrap();

        for color in [[12.0, 48.0, 255.0], [255.0, 0.0, 0.0]] {
            let [r, g, b] = color;
            gouraud
                .gouraud_triangle(
                    vertices.map(|[x, y, q]| [x, y, q, r, g, b]),
                    &mut gouraud_depth,
                    width,
                    height,
                )
                .unwrap();
        }
        assert!(flat_depth.iter().any(|&q| q > 0.0));
        assert!(flat.buffer.contains(&0x0c30ff));
        assert_eq!(flat_depth, gouraud_depth);
        assert_eq!(flat.buffer, gouraud.buffer);
        assert_eq!((flat.cursor_user_x, flat.cursor_user_y), (142.25, 106.5));
    }

    fn assert_operation_marks_buffer_dirty(
        mut graphics: Graphics,
        label: &str,
        operation: impl FnOnce(&mut Graphics),
    ) {
        graphics.clear_buffer_dirty();
        let before = graphics.buffer.clone();
        operation(&mut graphics);
        let changed = before
            .iter()
            .zip(&graphics.buffer)
            .filter(|(old, new)| old != new)
            .count();
        assert!(changed > 0, "{label}: test operation changed no pixels");
        assert!(
            graphics.buffer_dirty(),
            "{label}: changed pixels without marking the buffer dirty"
        );
    }

    #[test]
    fn axis_label_format_preserves_small_steps_and_shared_precision() {
        assert_eq!(
            format_axis_tick_labels(
                &[-0.003, -0.002, -0.001, 0.0, 0.001, 0.002, 0.003],
                0.001,
                false
            ),
            vec!["-0.003", "-0.002", "-0.001", "0", "0.001", "0.002", "0.003"],
            "milliths"
        );
        assert_eq!(
            format_axis_tick_labels(
                &[-0.0025, -0.0015, -0.0005, 0.0005, 0.0015, 0.0025],
                0.001,
                false
            ),
            vec![
                "-0.0025", "-0.0015", "-0.0005", "0.0005", "0.0015", "0.0025"
            ],
            "offset_half_a_step"
        );
        assert_eq!(
            format_axis_tick_labels(
                &[
                    -0.3,
                    -0.2,
                    -0.1,
                    -2.7755575615628914e-17,
                    0.1,
                    0.2,
                    0.30000000000000004
                ],
                0.1,
                false
            ),
            vec!["-0.3", "-0.2", "-0.1", "0", "0.1", "0.2", "0.3"],
            "negative_zero_and_binary_residue"
        );
        assert_eq!(
            format_axis_tick_labels(
                &[-3e-20, -2e-20, -1e-20, 0.0, 1e-20, 2e-20, 3e-20],
                1e-20,
                true
            ),
            vec!["-3E-20", "-2E-20", "-1E-20", "0", "1E-20", "2E-20", "3E-20"],
            "tiny_explicit_scientific"
        );
        assert_eq!(
            format_axis_tick_labels(&[-2e-20, -1e-20, 0.0, 1e-20, 2e-20], 1e-20, false),
            vec!["-2E-20", "-1E-20", "0", "1E-20", "2E-20"],
            "tiny_automatic_scientific"
        );
        assert_eq!(
            format_axis_tick_labels(&[-0.0015, -0.0005, 0.0005, 0.0015], 0.001, true),
            vec!["-1.5E-3", "-5E-4", "5E-4", "1.5E-3"],
            "scientific_offset_half_a_step"
        );
        assert_eq!(
            format_axis_tick_labels(&[1000.0, 1000.001, 1000.002, 1000.003], 0.001, false),
            vec!["1000", "1000.001", "1000.002", "1000.003"],
            "large_nearby_values_keep_distinct_digits"
        );
        assert_eq!(
            format_axis_tick_labels(&[-0.0], 0.1, true),
            vec!["0"],
            "scientific_signed_zero"
        );
    }

    #[test]
    fn automatic_axis_spacing_matches_shared_numeric_contract() {
        // Same independent expectations as Python tests/axis_spacing_cases.json.
        for (minimum, maximum, center, pixels, vertical, expected) in [
            (-1.0, 1.0, 0.0, 600.0, false, 0.2),
            (-1.0, 1.0, 0.0, 400.0, false, 0.5),
            (0.0, 0.01, 0.0, 600.0, false, 0.001),
            (0.0, 1000000.0, 0.0, 600.0, false, 200000.0),
            (0.0, 1000000.0, 0.0, 600.0, true, 100000.0),
            (-0.003, 0.003, 0.0005, 600.0, false, 0.001),
            (-0.003, 0.003, 0.0005, 600.0, true, 0.0005),
            (12345.6789, 12345.6809, 12345.6799, 600.0, false, 0.0005),
            (1000.0, 1000.02, 1001.0, 600.0, false, 0.005),
        ] {
            let step = automatic_axis_spacing(minimum, maximum, center, pixels, vertical);
            assert!((step / expected - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn automatic_axis_spacing_uses_nice_steps_and_accounts_for_label_width() {
        assert_eq!(nice_axis_spacing(0.11), 0.2);
        assert_eq!(nice_axis_spacing(2.0 + 1e-13), 2.0);
        assert_eq!(nice_axis_spacing(2.1), 5.0);
        assert_eq!(automatic_axis_spacing(-1.0, 1.0, 0.0, 600.0, false), 0.2);
        assert_eq!(automatic_axis_spacing(0.0, 639.0, 0.0, 640.0, false), 50.0);
        assert_eq!(
            automatic_axis_spacing(1000.0, 1000.02, 1000.0, 600.0, false),
            0.005
        );
        assert_eq!(
            automatic_axis_spacing(1000.0, 1000.02, 1000.0, 600.0, true),
            0.002
        );
        for (minimum, maximum, center, pixels) in [
            (0.0, 0.0, 0.0, 640.0),
            (1.0, -1.0, 0.0, 640.0),
            (f64::NAN, 1.0, 0.0, 640.0),
            (0.0, f64::INFINITY, 0.0, 640.0),
            (0.0, 1.0, f64::NAN, 640.0),
            (0.0, 1.0, 0.0, 0.0),
            (0.0, 1.0, 0.0, f64::INFINITY),
        ] {
            assert_eq!(
                automatic_axis_spacing(minimum, maximum, center, pixels, false),
                1.0
            );
        }
        for maximum in [f64::from_bits(1), 1e-300, 1e300, f64::MAX] {
            for vertical in [false, true] {
                let spacing = automatic_axis_spacing(0.0, maximum, 0.0, 640.0, vertical);
                assert!(
                    spacing.is_finite() && spacing > 0.0,
                    "maximum={maximum}, spacing={spacing}"
                );
            }
        }
    }

    #[test]
    fn axis_extremely_dense_ticks_keep_bounded_marks_independently_of_labels() {
        let (dense, spacing, center) =
            super::axis_label_tick_grid(0.0, 1e308, 0.0, 1e300, 600.0).unwrap();
        assert!(dense);
        assert!((spacing / 1.5e306 - 1.0).abs() < 1e-12);
        assert_eq!(center, 0.0);
        for tic in [0.01, 1e-50] {
            let mut horizontal = Graphics::new(640);
            horizontal
                .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20)))
                .unwrap();
            let mut hidden_horizontal = horizontal.clone();
            horizontal
                .draw_x_axis(tic, -1.0, 1.0, false, 0, 0, false, 2)
                .unwrap();
            hidden_horizontal
                .draw_x_axis(tic, -1.0, 1.0, false, -1, 0, false, 2)
                .unwrap();
            assert!((2..=80).contains(&horizontal.x_axis_label_bboxes.len()));
            assert!(hidden_horizontal.x_axis_label_bboxes.is_empty());
            for (index, &bbox) in horizontal.x_axis_label_bboxes.iter().enumerate() {
                for &other in &horizontal.x_axis_label_bboxes[..index] {
                    assert!(!axis_label_boxes_conflict(bbox, other));
                }
            }
            let (_, cy) = horizontal.user_to_canvas(0.0, 0.0);
            let mut mark_count = 0;
            for x in 0..640 {
                let mark = horizontal.get_canvas_pixel(x, cy - 8);
                mark_count += usize::from(mark != Some(0));
                assert_eq!(
                    hidden_horizontal.get_canvas_pixel(x, cy - 1),
                    horizontal.get_canvas_pixel(x, cy - 1)
                );
                assert_eq!(hidden_horizontal.get_canvas_pixel(x, cy - 8), mark);
            }
            assert!((horizontal.x_axis_label_bboxes.len()..=80).contains(&mark_count));
            let mut vertical = Graphics::new(640);
            vertical
                .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20)))
                .unwrap();
            let mut hidden_vertical = vertical.clone();
            vertical
                .draw_y_axis(tic, -1.0, 1.0, false, 0, false, 2)
                .unwrap();
            hidden_vertical
                .draw_y_axis(tic, -1.0, 1.0, false, -1, false, 2)
                .unwrap();
            assert!((2..=60).contains(&vertical.y_axis_label_bboxes.len()));
            assert!(hidden_vertical.y_axis_label_bboxes.is_empty());
            let (cx, _) = vertical.user_to_canvas(0.0, 0.0);
            let mut mark_count = 0;
            for y in 0..480 {
                let mark = vertical.get_canvas_pixel(cx + 7, y);
                mark_count += usize::from(mark != Some(0));
                assert_eq!(
                    hidden_vertical.get_canvas_pixel(cx + 1, y),
                    vertical.get_canvas_pixel(cx + 1, y)
                );
                assert_eq!(hidden_vertical.get_canvas_pixel(cx + 7, y), mark);
            }
            assert!((vertical.y_axis_label_bboxes.len()..=60).contains(&mark_count));
        }
    }

    #[test]
    fn dense_axis_labels_set_major_cadence_and_subdivide_final_intervals() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_scale(Some((-1.0, 1.0, -0.75, 0.75, 20)))
            .unwrap();
        graphics.set_cross_at(Some((-0.1, 0.3))).unwrap();
        graphics.move_to(0.23, -0.17);
        let cursor = (graphics.xpos(), graphics.ypos());
        graphics
            .draw_x_axis(0.1, -1.0, 1.0, false, 0, 0, false, 2)
            .unwrap();
        assert_eq!(graphics.x_axis_label_bboxes.len(), 10);
        for (index, &bbox) in graphics.x_axis_label_bboxes.iter().enumerate() {
            for &other in &graphics.x_axis_label_bboxes[..index] {
                assert!(!axis_label_boxes_conflict(bbox, other));
            }
        }
        // The 0.2 cadence stays centered at CROSSAT; midway ticks are short.
        for x in [-0.3, -0.1, 0.1] {
            let (cx, cy) = graphics.user_to_canvas(x, 0.3);
            assert_eq!(graphics.get_canvas_pixel(cx, cy - 8), Some(0xffffff));
        }
        for x in [-0.2, 0.0] {
            let (cx, cy) = graphics.user_to_canvas(x, 0.3);
            assert_eq!(graphics.get_canvas_pixel(cx, cy - 3), Some(0xffffff));
            assert_eq!(graphics.get_canvas_pixel(cx, cy - 8), Some(0));
        }
        graphics
            .draw_y_axis(0.1, -0.75, 0.75, false, 0, false, 2)
            .unwrap();
        for &x in &graphics.x_axis_label_bboxes {
            for &y in &graphics.y_axis_label_bboxes {
                assert!(!axis_label_boxes_conflict(x, y));
            }
        }
        assert_eq!((graphics.xpos(), graphics.ypos()), cursor);
    }

    #[test]
    fn axis_major_cadence_survives_hidden_labels_and_boundary_omissions() {
        for orientation in [0, 1, 2] {
            let mut visible = Graphics::new(640);
            visible
                .set_scale(Some((-1.0, 1.0, -0.75, 0.75, 20)))
                .unwrap();
            visible.set_cross_at(Some((-0.1, 0.3))).unwrap();
            let mut hidden = visible.clone();
            visible
                .draw_x_axis(0.1, -1.0, 1.0, false, 0, orientation, false, 1)
                .unwrap();
            hidden
                .draw_x_axis(0.1, -1.0, 1.0, false, -1, orientation, false, 1)
                .unwrap();
            let (_, cy) = visible.user_to_canvas(0.0, 0.3);
            for x in 0..640 {
                for dy in 1..=8 {
                    assert_eq!(
                        visible.get_canvas_pixel(x, cy - dy),
                        hidden.get_canvas_pixel(x, cy - dy)
                    );
                }
            }
            assert!(hidden.x_axis_label_bboxes.is_empty());
        }
        let mut graphics = Graphics::new(640);
        let pi = std::f64::consts::PI;
        graphics.set_scale(Some((-pi, pi, -1.0, 1.0, 20))).unwrap();
        graphics
            .draw_x_axis(pi / 2.0, -pi, pi, false, 0, 0, false, 1)
            .unwrap();
        assert_eq!(graphics.x_axis_label_bboxes.len(), 4);
        let (cx, cy) = graphics.user_to_canvas(-pi, 0.0);
        assert_eq!(graphics.get_canvas_pixel(cx, cy - 8), Some(0xffffff));
    }

    #[test]
    fn axis_dense_subdivisions_are_optional_short_and_between_final_majors() {
        let mut plain = Graphics::new(640);
        plain.set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20))).unwrap();
        let mut subdivided = plain.clone();
        plain
            .draw_x_axis(0.01, -1.0, 1.0, false, 0, 0, false, 1)
            .unwrap();
        subdivided
            .draw_x_axis(0.01, -1.0, 1.0, false, 0, 0, false, 2)
            .unwrap();
        assert_eq!(plain.x_axis_label_bboxes, subdivided.x_axis_label_bboxes);
        let (_, cy) = plain.user_to_canvas(0.0, 0.0);
        let mut major_count = 0;
        let mut minor_count = 0;
        for x in 0..640 {
            let major = plain.get_canvas_pixel(x, cy - 8);
            assert_eq!(major, subdivided.get_canvas_pixel(x, cy - 8));
            assert_eq!(plain.get_canvas_pixel(x, cy - 3), major);
            major_count += usize::from(major != Some(0));
            if subdivided.get_canvas_pixel(x, cy - 3) != Some(0) && major == Some(0) {
                minor_count += 1;
            }
        }
        assert!(major_count > 2 && minor_count > 2);
        let (cx, cy) = plain.user_to_canvas(0.09, 0.0);
        assert_eq!(plain.get_canvas_pixel(cx, cy - 3), Some(0));
        assert_eq!(subdivided.get_canvas_pixel(cx, cy - 3), Some(0xffffff));
        assert_eq!(subdivided.get_canvas_pixel(cx, cy - 8), Some(0));
        assert!(axis_label_boxes_conflict((0, 0, 31, 15), (41, 0, 72, 15)));
        assert!(!axis_label_boxes_conflict((0, 0, 31, 15), (42, 0, 73, 15)));
    }

    #[test]
    fn axis_subticks_exclude_principals_before_adding_large_offsets() {
        for (minimum, maximum, center, spacing, count) in [
            (1e10, 1e10 + 1.0, 1e10 + 0.5, 0.1, 10),
            (12345.6789, 12345.6809, 12345.6799, 0.0002, 10),
            (12345.6789, 12345.6809, 12345.6799, 0.0005, 4),
        ] {
            let minors = super::axis_sub_ticks(minimum, maximum, center, spacing, 2, 600.0);
            assert_eq!(minors.len(), count, "center={center}, spacing={spacing}");
            let majors = super::build_axis_ticks(minimum, maximum, center, spacing, 600.0);
            assert!(minors.iter().all(|value| !majors.contains(value)));
            assert!(minors.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(
                super::axis_sub_ticks(minimum, maximum, center, spacing, 1000, 600.0).is_empty()
            );
        }
    }

    #[test]
    fn axis_labels_avoid_perpendicular_lines_for_both_sides_and_drawing_orders() {
        for crossing in [None, Some((-0.1, 0.25))] {
            for side in [0, 1] {
                for orientation in [0, 1, 2] {
                    for x_first in [false, true] {
                        let mut graphics = Graphics::new(640);
                        graphics
                            .set_scale(Some((-1.0, 1.0, -0.75, 0.75, 20)))
                            .unwrap();
                        graphics.set_cross_at(crossing).unwrap();
                        let (cross_x, cross_y) = crossing.unwrap_or((0.0, 0.0));
                        let (px, py) = graphics.user_to_canvas(cross_x, cross_y);
                        for horizontal in [x_first, !x_first] {
                            if horizontal {
                                graphics
                                    .draw_x_axis(
                                        0.01,
                                        -1.0,
                                        1.0,
                                        false,
                                        side,
                                        orientation,
                                        false,
                                        1,
                                    )
                                    .unwrap();
                                assert!(!graphics.x_axis_label_bboxes.is_empty());
                                assert!(
                                    graphics
                                        .x_axis_label_bboxes
                                        .iter()
                                        .all(|b| px < b.0 || px > b.2)
                                );
                            } else {
                                graphics
                                    .draw_y_axis(0.01, -0.75, 0.75, false, side, false, 1)
                                    .unwrap();
                                assert!(!graphics.y_axis_label_bboxes.is_empty());
                                assert!(
                                    graphics
                                        .y_axis_label_bboxes
                                        .iter()
                                        .all(|b| py < b.1 || py > b.3)
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn axis_crossing_anchor_keeps_dense_major_cadence() {
        for orientation in [1, 2] {
            let mut graphics = Graphics::new(640);
            graphics
                .set_scale(Some((-1.0, 1.0, -0.75, 0.75, 20)))
                .unwrap();
            graphics.set_cross_at(Some((-0.1, 0.3))).unwrap();
            graphics
                .draw_x_axis(0.01, -1.0, 1.0, false, 0, orientation, false, 1)
                .unwrap();
            let (cross_x, cy) = graphics.user_to_canvas(-0.1, 0.3);
            assert_eq!(graphics.x_axis_label_bboxes.len(), 22);
            assert!(
                graphics
                    .x_axis_label_bboxes
                    .iter()
                    .all(|b| cross_x < b.0 || cross_x > b.2)
            );
            let marks = (0..640)
                .filter(|&x| graphics.get_canvas_pixel(x, cy - 8) == Some(0xffffff))
                .count();
            assert_eq!(marks, 23);
            let (tick_x, _) = graphics.user_to_canvas(-0.1, 0.3);
            assert_eq!(graphics.get_canvas_pixel(tick_x, cy - 8), Some(0xffffff));
        }
    }

    #[test]
    fn axis_label_protection_uses_real_lines_with_physical_scale_and_explicit_ranges() {
        let setup = || {
            let mut graphics = Graphics::new(640);
            graphics
                .set_origin(13, 17, Some((100, 500, 400, 80)))
                .unwrap();
            graphics
                .set_scale(Some((0.0, 639.0, 0.0, 479.0, 0)))
                .unwrap();
            graphics.set_cross_at(Some((130.0, 200.0))).unwrap();
            graphics
        };
        let mut horizontal = setup();
        let (real_x, real_y) = horizontal.user_to_canvas(130.0, 200.0);
        assert_ne!(
            real_x,
            horizontal.axis_x_tick_pixel(130.0, 200.0, 100.0, 200.0)
        );
        horizontal
            .draw_x_axis(10.0, 100.0, 200.0, true, 0, 0, false, 1)
            .unwrap();
        assert!(!horizontal.x_axis_label_bboxes.is_empty());
        assert!(
            horizontal
                .x_axis_label_bboxes
                .iter()
                .all(|b| real_x < b.0 || real_x > b.2)
        );
        let tick_x = horizontal.axis_x_tick_pixel(120.0, 200.0, 100.0, 200.0);
        assert_eq!(
            horizontal.get_canvas_pixel(tick_x, real_y - 8),
            Some(0xffffff)
        );

        let mut vertical = setup();
        assert_ne!(
            real_y,
            vertical.axis_y_tick_pixel(200.0, 130.0, 100.0, 200.0)
        );
        vertical
            .draw_y_axis(10.0, 100.0, 200.0, true, 0, false, 1)
            .unwrap();
        assert!(!vertical.y_axis_label_bboxes.is_empty());
        assert!(
            vertical
                .y_axis_label_bboxes
                .iter()
                .all(|b| real_y < b.1 || real_y > b.3)
        );
        let tick_y = vertical.axis_y_tick_pixel(140.0, 130.0, 100.0, 200.0);
        assert_eq!(
            vertical.get_canvas_pixel(real_x + 7, tick_y),
            Some(0xffffff)
        );
    }

    #[test]
    fn axis_reduction_prefers_crossing_over_zero_at_both_density_stages() {
        for tic in [0.1, 0.01] {
            let (_, spacing, center) =
                super::axis_label_tick_grid(-1.0, 1.0, -0.1, tic, 600.0).unwrap();
            assert_eq!(center, -0.1);
            let ticks = super::build_axis_ticks(-1.0, 1.0, center, spacing, 600.0);
            let anchor = super::axis_label_anchor(&ticks, center);
            assert!((ticks[anchor] - center).abs() < 1e-12);
        }
        assert_eq!(super::axis_label_anchor(&[-0.2, -0.1, 0.0, 0.1], -0.1), 1);
        assert_eq!(super::axis_label_anchor(&[], -0.1), 0);
    }

    #[test]
    fn axis_major_marks_remain_symmetric_about_crossing_with_hidden_labels() {
        let collect_marks = |horizontal: bool, tic, side, orientation| {
            let mut graphics = Graphics::new(640);
            graphics
                .set_scale(Some((-1.0, 1.0, -0.75, 0.75, 20)))
                .unwrap();
            graphics.set_cross_at(Some((-0.1, 0.3))).unwrap();
            let (cx, cy) = graphics.user_to_canvas(-0.1, 0.3);
            let (marks, cross_pixel) = if horizontal {
                graphics
                    .draw_x_axis(tic, -1.0, 1.0, false, side, orientation, false, 1)
                    .unwrap();
                let row = cy + if side == 1 { 8 } else { -8 };
                let marks = (0..640)
                    .filter(|&x| graphics.get_canvas_pixel(x, row) == Some(0xffffff))
                    .collect::<Vec<_>>();
                (marks, cx)
            } else {
                graphics
                    .draw_y_axis(tic, -0.75, 0.75, false, side, false, 1)
                    .unwrap();
                let column = cx + if side == 1 { -7 } else { 7 };
                let marks = (0..480)
                    .filter(|&y| graphics.get_canvas_pixel(column, y) == Some(0xffffff))
                    .collect::<Vec<_>>();
                (marks, cy)
            };
            if side < 0 {
                assert!(graphics.x_axis_label_bboxes.is_empty());
                assert!(graphics.y_axis_label_bboxes.is_empty());
            }
            let anchor = marks
                .iter()
                .position(|&pixel| pixel == cross_pixel)
                .expect("the crossing keeps a full main mark");
            assert!(anchor > 0 && anchor + 1 < marks.len());
            let before = cross_pixel - marks[anchor - 1];
            let after = marks[anchor + 1] - cross_pixel;
            assert!(
                (before - after).abs() <= 1,
                "asymmetric crossing neighbors: {before} vs {after}"
            );
            let intervals: Vec<_> = marks.windows(2).map(|pair| pair[1] - pair[0]).collect();
            assert!(intervals.iter().max().unwrap() - intervals.iter().min().unwrap() <= 1);
            marks
        };
        for orientation in [0, 1, 2] {
            for tic in [0.1, 0.01] {
                let visible = collect_marks(true, tic, 0, orientation);
                assert_eq!(visible, collect_marks(true, tic, -1, orientation));
                collect_marks(true, tic, 1, orientation);
            }
        }
        for tic in [0.05, 0.01] {
            let visible = collect_marks(false, tic, 0, 0);
            assert_eq!(visible, collect_marks(false, tic, -1, 0));
            collect_marks(false, tic, 1, 0);
        }
    }

    #[test]
    fn axis_outside_crossing_keeps_lower_endpoint_anchor_for_both_axes() {
        let mut horizontal = Graphics::new(640);
        horizontal
            .set_scale(Some((1000.0, 1000.02, -1.0, 1.0, 20)))
            .unwrap();
        horizontal.set_cross_at(Some((1001.0, 0.0))).unwrap();
        horizontal
            .draw_x_axis(0.001, 1000.0, 1000.02, false, 0, 0, false, 1)
            .unwrap();
        let (x, y) = horizontal.user_to_canvas(1000.0, 0.0);
        assert_eq!(horizontal.get_canvas_pixel(x, y - 8), Some(0xffffff));
        assert_eq!(horizontal.x_axis_label_bboxes.first().unwrap().0, 4);

        let mut vertical = Graphics::new(640);
        vertical
            .set_scale(Some((-1.0, 1.0, -0.75, 0.75, 20)))
            .unwrap();
        vertical.set_cross_at(Some((0.0, 2.0))).unwrap();
        vertical
            .draw_y_axis(0.05, -0.75, 0.75, false, 0, false, 1)
            .unwrap();
        let (x, y) = vertical.user_to_canvas(0.0, -0.75);
        assert_eq!(vertical.get_canvas_pixel(x + 7, y), Some(0xffffff));
    }

    #[test]
    fn automatic_axis_orientation_uses_approximately_twice_the_labels() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_scale(Some((1000.0, 1000.02, -1.0, 1.0, 20)))
            .unwrap();
        graphics
            .draw_x_axis(0.001, 1000.0, 1000.02, false, 0, 0, false, 1)
            .unwrap();
        let horizontal_count = graphics.x_axis_label_bboxes.len();
        assert!(horizontal_count > 0);
        let mut automatic = Graphics::new(640);
        automatic
            .set_scale(Some((1000.0, 1000.02, -1.0, 1.0, 20)))
            .unwrap();
        automatic
            .draw_x_axis(0.001, 1000.0, 1000.02, false, 0, 2, false, 1)
            .unwrap();
        assert!(automatic.x_axis_label_bboxes.len() >= horizontal_count * 2);
        assert!(
            automatic
                .x_axis_label_bboxes
                .iter()
                .all(|&(x0, _, x1, _)| x1 - x0 + 1 == 16)
        );
        let mut short = Graphics::new(640);
        short.set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20))).unwrap();
        short
            .draw_x_axis(0.5, -1.0, 1.0, false, 0, 2, false, 1)
            .unwrap();
        assert!(!short.x_axis_label_bboxes.is_empty());
        assert!(
            short
                .x_axis_label_bboxes
                .iter()
                .all(|&(_, y0, _, y1)| y1 - y0 + 1 == 16)
        );
    }

    #[test]
    fn automatic_axis_orientation_allows_two_boundary_omissions_and_keeps_ties_horizontal() {
        let render = |orientation, tic, cross_x| {
            let mut graphics = Graphics::new(640);
            graphics
                .set_scale(Some((-1.0, 1.0, -0.75, 0.75, 20)))
                .unwrap();
            graphics.set_cross_at(Some((cross_x, 0.3))).unwrap();
            graphics
                .draw_x_axis(tic, -1.0, 1.0, false, 0, orientation, false, 2)
                .unwrap();
            graphics
        };
        for (cross_x, horizontal_count) in [(-0.1, 10), (0.0, 11)] {
            let horizontal = render(0, 0.1, cross_x);
            let vertical = render(1, 0.1, cross_x);
            let automatic = render(2, 0.1, cross_x);
            assert_eq!(horizontal.x_axis_label_bboxes.len(), horizontal_count);
            assert_eq!(vertical.x_axis_label_bboxes.len(), 20);
            assert_eq!(automatic.x_axis_label_bboxes, vertical.x_axis_label_bboxes);
            assert_eq!(automatic.buffer, vertical.buffer);
        }

        let horizontal = render(0, 0.5, 0.0);
        let vertical = render(1, 0.5, 0.0);
        let automatic = render(2, 0.5, 0.0);
        assert!(!horizontal.x_axis_label_bboxes.is_empty());
        assert_eq!(
            horizontal.x_axis_label_bboxes.len(),
            vertical.x_axis_label_bboxes.len()
        );
        assert_eq!(
            automatic.x_axis_label_bboxes,
            horizontal.x_axis_label_bboxes
        );
        assert_eq!(automatic.buffer, horizontal.buffer);
    }

    #[test]
    fn tiny_axis_steps_keep_subticks_and_nonzero_labels() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_scale(Some((-3e-20, 3e-20, -1.0, 1.0, 30)))
            .unwrap();
        graphics
            .draw_x_axis(1e-20, -3e-20, 3e-20, false, 0, 0, true, 2)
            .unwrap();
        let (cx, cy) = graphics.user_to_canvas(0.5e-20, 0.0);
        assert_eq!(graphics.get_canvas_pixel(cx, cy - 3), Some(0xffffff));
        assert!(graphics.x_axis_label_bboxes.len() >= 5);
    }

    #[test]
    fn clg_discards_axis_label_boxes_before_drawing_a_new_scene() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_scale(Some((-1.0, 1.0, -0.75, 0.75, 20)))
            .unwrap();
        graphics.set_cross_at(Some((-0.1, 0.3))).unwrap();
        graphics
            .draw_x_axis(0.1, -1.0, 1.0, false, 0, 0, false, 2)
            .unwrap();
        graphics
            .draw_y_axis(0.1, -0.75, 0.75, false, 0, false, 2)
            .unwrap();
        assert!(!graphics.x_axis_label_bboxes.is_empty());
        assert!(!graphics.y_axis_label_bboxes.is_empty());
        graphics.clg();
        assert!(graphics.x_axis_label_bboxes.is_empty());
        assert!(graphics.y_axis_label_bboxes.is_empty());

        let mut fresh = Graphics::new(640);
        for target in [&mut graphics, &mut fresh] {
            target
                .set_scale(Some((-0.003, 0.003, -0.003, 0.003, 40)))
                .unwrap();
            target.set_cross_at(Some((0.0, 0.0))).unwrap();
            target
                .draw_x_axis(0.001, -0.003, 0.003, false, 0, 0, false, 2)
                .unwrap();
            target
                .draw_y_axis(0.001, -0.003, 0.003, false, 0, false, 2)
                .unwrap();
        }
        assert_eq!(graphics.buffer, fresh.buffer);
        assert_eq!(graphics.x_axis_label_bboxes, fresh.x_axis_label_bboxes);
        assert_eq!(graphics.y_axis_label_bboxes, fresh.y_axis_label_bboxes);
    }

    #[test]
    fn axis_without_ticks_clears_previous_label_boxes() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20)))
            .unwrap();
        graphics
            .draw_x_axis(0.5, -1.0, 1.0, false, 0, 0, false, 1)
            .unwrap();
        graphics
            .draw_y_axis(0.5, -1.0, 1.0, false, 0, false, 1)
            .unwrap();
        assert!(!graphics.x_axis_label_bboxes.is_empty());
        assert!(!graphics.y_axis_label_bboxes.is_empty());
        graphics
            .draw_x_axis(0.0, -1.0, 1.0, false, 0, 0, false, 1)
            .unwrap();
        assert!(graphics.x_axis_label_bboxes.is_empty());
        graphics
            .draw_y_axis(0.0, -1.0, 1.0, false, 0, false, 1)
            .unwrap();
        assert!(graphics.y_axis_label_bboxes.is_empty());
    }

    #[test]
    fn y_axis_keeps_exposed_tick_pixels_and_mask_phase() {
        for (tic, subdivisions, expected_phase) in [(0.1, 1, 23), (0.2, 2, 18)] {
            let mut graphics = Graphics::new(640);
            graphics
                .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20)))
                .unwrap();
            graphics.set_mask(Some(170)).unwrap();
            let (cx, cy) = graphics.user_to_canvas(0.0, 0.1);
            // A label covers the first pixel of this main/minor tick only.
            graphics.x_axis_label_bboxes.push((cx, cy, cx, cy));
            let (start, end) = graphics.y_axis_canvas_span(0.0, 0.0, 0.2, 20);
            let mut phase = 0;
            graphics.draw_y_axis_ticks(
                0.0,
                tic,
                0.0,
                0.2,
                start,
                end,
                true,
                false,
                false,
                subdivisions,
                &mut phase,
            );
            assert_eq!(graphics.get_canvas_pixel(cx, cy), Some(0));
            assert_eq!(graphics.get_canvas_pixel(cx + 2, cy), Some(0xffffff));
            assert_eq!(phase, expected_phase);
        }
    }

    #[test]
    fn crossing_outside_range_anchors_label_cadence_at_first_tick() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_scale(Some((1000.0, 1000.02, -1.0, 1.0, 20)))
            .unwrap();
        graphics.set_cross_at(Some((1001.0, 0.0))).unwrap();
        graphics
            .draw_x_axis(0.001, 1000.0, 1000.02, false, 0, 0, false, 1)
            .unwrap();
        // "1000" is 32 pixels wide, centred on the first tick at x=20.
        assert_eq!(graphics.x_axis_label_bboxes.first().unwrap().0, 4);
        assert!(graphics.x_axis_label_bboxes.len() > 1);
    }

    #[test]
    fn scale_rejects_non_ascending_or_unusable_ranges() {
        let mut graphics = Graphics::new(640);

        for scale in [
            (0.0, 639.0, 479.0, 0.0, 0),
            (639.0, 0.0, 0.0, 479.0, 0),
            (0.0, 0.0, 0.0, 479.0, 0),
            (0.0, 639.0, 1.0, 1.0, 0),
            (f64::NAN, 639.0, 0.0, 479.0, 0),
            (0.0, f64::INFINITY, 0.0, 479.0, 0),
            (0.0, 639.0, 0.0, 479.0, 240),
        ] {
            assert!(graphics.set_scale(Some(scale)).is_err(), "scale={scale:?}");
        }

        graphics
            .set_scale(Some((0.0, 639.0, 0.0, 479.0, 0)))
            .unwrap();
    }

    #[test]
    fn ldir_preserves_fractional_degrees_and_normalizes_the_angle() {
        let mut graphics = Graphics::new(640);

        graphics.set_ldir(22.5).unwrap();
        assert_eq!(graphics.ldir, 22.5);

        graphics.set_ldir(382.5).unwrap();
        assert_eq!(graphics.ldir, 22.5);

        graphics.set_ldir(-12.75).unwrap();
        assert_eq!(graphics.ldir, 347.25);

        graphics.set_ldir(90.0).unwrap();
        assert_eq!(graphics.ldir, 90.0);

        for angle in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let error = graphics.set_ldir(angle).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument);
            assert_eq!(graphics.ldir, 90.0);
        }
    }

    #[test]
    fn offscreen_text_cells_advance_without_wrapping_onto_the_canvas() {
        let mut graphics = Graphics::new_canvas(32, 32);
        for (col, row) in [(536_870_912, 0), (-536_870_912, 0), (0, 268_435_456)] {
            graphics.locate(col, row);
            graphics.gprint("Aé", Some(0xffcccc), Some(0xffff00));
            assert_eq!((graphics.text_col, graphics.text_row), (col + 2, row));
            assert!(graphics.buffer.iter().all(|&pixel| pixel == 0));
        }
    }

    #[test]
    fn horizontal_glyph_clipping_preserves_the_visible_ink_and_paper() {
        use crate::fonts::{FontKind, font_dimensions, glyph_rows};

        let mut graphics = Graphics::new_canvas(32, 32);
        graphics.set_origin(0, 0, Some((8, 23, 23, 8))).unwrap();
        let background = 0x123456;
        let ink = 0xfedcba;
        for font in [FontKind::Small, FontKind::Big] {
            graphics.set_font(font);
            let (w, h) = font_dimensions(font);
            let glyph = glyph_rows(font, 'R').unwrap();
            for paper in [None, Some(0x086420)] {
                for (x, y) in [(1, 3), (21, 3), (1, 22), (21, 22), (8 - w, 8), (8, 24)] {
                    graphics.buffer.fill(background);
                    graphics.draw_horizontal_text(
                        "R",
                        i64::from(x),
                        i64::from(y),
                        ink,
                        paper,
                        false,
                    );
                    for py in 0..32 {
                        for px in 0..32 {
                            let (col, row) = (px - x, py - y);
                            let expected = if (8..=23).contains(&px)
                                && (8..=23).contains(&py)
                                && (0..w).contains(&col)
                                && (0..h).contains(&row)
                            {
                                if glyph[row as usize] & (1 << (w - 1 - col)) != 0 {
                                    ink
                                } else {
                                    paper.unwrap_or(background)
                                }
                            } else {
                                background
                            };
                            assert_eq!(
                                graphics.get_canvas_pixel(px, py),
                                Some(expected),
                                "{font:?}, glyph at ({x},{y}), pixel ({px},{py})"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn opaque_diagonal_label_covers_the_entire_strip_up_to_the_viewport_edge() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(0, 0, Some((200, 236, 320, 220)))
            .unwrap();
        graphics.move_to(200.0, 279.0);
        graphics.set_ldir(45.0).unwrap();
        graphics.label("        ", None, Some(0xabcdef));

        // The anchor is (200, 200) on the canvas. At 45 degrees, moving
        // along the label changes dx-dy, and moving down it changes dx+dy.
        // A strip of 64 by 16 pixel centres spans 0..=89 and 0..=21 in
        // these integer diagonals, including the joins between the spaces.
        for py in 150..220 {
            for px in 195..265 {
                let (dx, dy) = (px - 200, py - 200);
                let inside =
                    (0..=89).contains(&(dx - dy)) && (0..=21).contains(&(dx + dy)) && px <= 236;
                let expected = if inside { 0xabcdef } else { 0 };
                assert_eq!(
                    graphics.get_canvas_pixel(px, py),
                    Some(expected),
                    "({px}, {py})"
                );
            }
        }
    }

    #[test]
    fn fractional_ldir_keeps_label_cursor_at_the_rendered_canvas_endpoint() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20)))
            .unwrap();
        graphics.move_to(0.0, 0.0);
        graphics.set_ldir(22.5).unwrap();

        let (start_x, start_y) = graphics.user_to_canvas(0.0, 0.0);
        let radians = -22.5_f64.to_radians();
        let expected_canvas = (
            (start_x as f64 + 8.0 * radians.cos()).round() as i32,
            (start_y as f64 + 8.0 * radians.sin()).round() as i32,
        );

        graphics.label("A", Some(1), Some(-1));

        assert_eq!(
            (
                graphics.cursor_x,
                graphics.logical_y_to_canvas(graphics.cursor_y)
            ),
            expected_canvas
        );
        assert_eq!(
            (graphics.xpos(), graphics.ypos()),
            graphics.canvas_to_user(expected_canvas.0, expected_canvas.1)
        );
    }

    #[test]
    fn empty_label_preserves_the_exact_graphics_cursor_with_scale() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_scale(Some((-2.0, 2.0, -1.5, 1.5, 10)))
            .unwrap();
        graphics.move_to(0.123, 0.456);
        let before = (
            graphics.cursor_x,
            graphics.cursor_y,
            graphics.xpos(),
            graphics.ypos(),
        );

        graphics.label("", Some(1), Some(-1));

        assert_eq!(
            (
                graphics.cursor_x,
                graphics.cursor_y,
                graphics.xpos(),
                graphics.ypos(),
            ),
            before
        );
    }

    #[test]
    fn scale_maps_inside_the_active_viewport_and_ignores_origin() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(37, 53, Some((100, 399, 379, 180)))
            .unwrap();

        graphics
            .set_scale(Some((
                -std::f64::consts::PI,
                std::f64::consts::PI,
                -1.0,
                1.0,
                20,
            )))
            .unwrap();

        assert_eq!((graphics.origin_x, graphics.origin_y), (37, 53));
        assert_eq!(
            (
                graphics.w_left,
                graphics.w_right,
                graphics.w_top,
                graphics.w_bottom,
            ),
            (100, 399, 100, 299)
        );
        assert_eq!(
            graphics.user_to_canvas(-std::f64::consts::PI, -1.0),
            (120, 279)
        );
        assert_eq!(
            graphics.user_to_canvas(std::f64::consts::PI, 1.0),
            (379, 120)
        );
        assert_eq!(graphics.user_to_canvas(0.0, 0.0), (250, 200));
        assert_eq!(graphics.scale_border(), 20);

        graphics
            .set_graph_range(Some((-1.0, 1.0, -0.5, 0.5)))
            .unwrap();
        graphics
            .set_origin(11, 13, Some((20, 220, 300, 100)))
            .unwrap();

        assert!(graphics.has_explicit_scale());
        assert_eq!(
            graphics.scale_bounds(),
            (-std::f64::consts::PI, std::f64::consts::PI, -1.0, 1.0)
        );
        assert_eq!(graphics.scale_border(), 20);
        assert_eq!((graphics.origin_x, graphics.origin_y), (11, 13));
        assert_eq!(
            (
                graphics.w_left,
                graphics.w_right,
                graphics.w_top,
                graphics.w_bottom,
            ),
            (20, 220, 179, 379)
        );
        assert_eq!(
            graphics.user_to_canvas(-std::f64::consts::PI, -1.0),
            (40, 359)
        );
        assert_eq!(
            graphics.user_to_canvas(std::f64::consts::PI, 1.0),
            (200, 199)
        );
        assert_eq!(graphics.user_to_canvas(0.0, 0.0), (120, 279));
        assert_eq!((graphics.xpos(), graphics.ypos()), (0.0, 0.0));
        assert_eq!(
            graphics.graph_plot_bounds().unwrap(),
            (-std::f64::consts::PI, std::f64::consts::PI, -1.0, 1.0)
        );
    }

    #[test]
    fn unscaled_pixel_rounding_matches_round_including_half_neighbors() {
        let check = |x: f64| {
            assert_eq!(
                super::round_unscaled_canvas_coord(x),
                x.round() as i32,
                "{x}"
            )
        };
        for n in (0..=1280).chain([i32::MAX - 1, i32::MAX]) {
            let half = f64::from(n) + 0.5;
            for x in [half.next_down(), half, half.next_up()] {
                check(x);
                check(-x);
            }
        }
        for x in [
            0.,
            -0.,
            1e100,
            -1e100,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ] {
            check(x);
        }
    }

    #[test]
    fn scale_mapping_rounds_exact_half_pixels_to_even_like_python() {
        let mut graphics = Graphics::new(640);
        graphics.set_origin(99, -77, Some((10, 15, 9, 4))).unwrap();
        graphics.set_scale(Some((0.0, 10.0, 0.0, 10.0, 0))).unwrap();

        assert_eq!(graphics.user_to_canvas(1.0, 1.0), (10, 474));
        assert_eq!(graphics.user_to_canvas(3.0, 3.0), (12, 474));
        assert_eq!(graphics.user_to_canvas(5.0, 5.0), (12, 472));
    }

    #[test]
    fn scale_reset_restores_the_saved_origin_and_viewport() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(37, 53, Some((100, 399, 379, 180)))
            .unwrap();
        graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20)))
            .unwrap();
        graphics.move_to(0.0, 0.0);
        let saved_canvas = (
            graphics.cursor_x,
            graphics.logical_y_to_canvas(graphics.cursor_y),
        );

        graphics.set_scale(None).unwrap();

        assert!(!graphics.has_explicit_scale());
        assert_eq!((graphics.origin_x, graphics.origin_y), (37, 53));
        assert_eq!(
            (
                graphics.w_left,
                graphics.w_right,
                graphics.w_top,
                graphics.w_bottom,
            ),
            (100, 399, 100, 299)
        );
        assert_eq!(
            (
                graphics.cursor_x,
                graphics.logical_y_to_canvas(graphics.cursor_y),
            ),
            saved_canvas
        );
        assert_eq!((graphics.xpos(), graphics.ypos()), (213.0, 226.0));
        assert_eq!(graphics.user_to_canvas(213.0, 226.0), saved_canvas);
    }

    #[test]
    fn scale_border_is_validated_against_the_active_viewport() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(0, 0, Some((100, 200, 200, 120)))
            .unwrap();

        assert!(
            graphics
                .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 40)))
                .is_err()
        );
        graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 39)))
            .unwrap();
    }

    #[test]
    fn origin_rejects_viewport_too_small_for_scale_without_changing_state() {
        let mut graphics = Graphics::new(640);
        graphics.set_origin(7, 9, Some((20, 600, 450, 10))).unwrap();
        graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 30)))
            .unwrap();
        graphics.move_to(0.5, -0.5);
        let saved_state = (
            graphics.origin_x,
            graphics.origin_y,
            graphics.w_left,
            graphics.w_right,
            graphics.w_top,
            graphics.w_bottom,
            graphics.cursor_x,
            graphics.cursor_y,
            graphics.xpos(),
            graphics.ypos(),
            graphics.user_to_canvas(-1.0, -1.0),
            graphics.user_to_canvas(1.0, 1.0),
        );

        assert!(
            graphics
                .set_origin(99, 88, Some((100, 160, 160, 100)))
                .is_err()
        );

        assert_eq!(
            (
                graphics.origin_x,
                graphics.origin_y,
                graphics.w_left,
                graphics.w_right,
                graphics.w_top,
                graphics.w_bottom,
                graphics.cursor_x,
                graphics.cursor_y,
                graphics.xpos(),
                graphics.ypos(),
                graphics.user_to_canvas(-1.0, -1.0),
                graphics.user_to_canvas(1.0, 1.0),
            ),
            saved_state
        );
        assert_eq!(graphics.scale_bounds(), (-1.0, 1.0, -1.0, 1.0));
        assert_eq!(graphics.scale_border(), 30);
    }

    #[test]
    fn viewport_scale_drives_cursor_inverse_radii_graph_width_and_axes() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(91, 73, Some((40, 240, 300, 100)))
            .unwrap();
        graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 10)))
            .unwrap();

        assert_eq!(graphics.logical_screen_to_user(140, 200), (0.0, 0.0));
        graphics.set_cursor_from_logical_screen(140, 200);
        assert_eq!((graphics.xpos(), graphics.ypos()), (0.0, 0.0));
        assert_eq!(graphics.scaled_radii(0.5, 2.0), (90.0, 45.0));
        assert_eq!(graphics.graph_effective_pixel_width(-1.0, 1.0, 0.0), 180);
        assert_eq!(graphics.x_axis_canvas_span(0.0, -1.0, 1.0, 10), (50, 230));
        assert_eq!(graphics.y_axis_canvas_span(0.0, -1.0, 1.0, 10), (189, 369));
        assert_eq!(graphics.axis_x_tick_pixel(-1.0, 0.0, -1.0, 1.0), 50);
        assert_eq!(graphics.axis_x_tick_pixel(1.0, 0.0, -1.0, 1.0), 230);
        assert_eq!(graphics.axis_y_tick_pixel(-1.0, 0.0, -1.0, 1.0), 369);
        assert_eq!(graphics.axis_y_tick_pixel(1.0, 0.0, -1.0, 1.0), 189);
    }

    #[test]
    fn explicit_physical_scale_axes_stay_inside_the_active_viewport() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(0, 0, Some((40, 240, 300, 100)))
            .unwrap();
        graphics
            .set_scale(Some((0.0, 639.0, 0.0, 479.0, 0)))
            .unwrap();

        assert_eq!(graphics.x_axis_canvas_span(0.0, -5.0, 5.0, 0), (40, 240));
        assert_eq!(graphics.y_axis_canvas_span(0.0, -5.0, 5.0, 0), (179, 379));
        assert_eq!(graphics.axis_x_tick_pixel(-5.0, 0.0, -5.0, 5.0), 40);
        assert_eq!(graphics.axis_x_tick_pixel(5.0, 0.0, -5.0, 5.0), 240);
        assert_eq!(graphics.axis_y_tick_pixel(-5.0, 0.0, -5.0, 5.0), 379);
        assert_eq!(graphics.axis_y_tick_pixel(5.0, 0.0, -5.0, 5.0), 179);
    }

    #[test]
    fn screen_state_reset_clears_composed_origin_viewport_and_scale() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(37, 53, Some((100, 399, 379, 180)))
            .unwrap();
        graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20)))
            .unwrap();

        graphics.reset_window_state_preserving_buffer();

        assert!(!graphics.has_explicit_scale());
        assert_eq!((graphics.origin_x, graphics.origin_y), (0, 0));
        assert_eq!(
            (
                graphics.w_left,
                graphics.w_right,
                graphics.w_top,
                graphics.w_bottom,
            ),
            (0, 639, 0, 479)
        );
        assert_eq!(graphics.scale_bounds(), (0.0, 639.0, 0.0, 479.0));
        assert_eq!(graphics.scale_border(), 0);
    }

    #[test]
    fn fill_colors_enclosed_area_without_crossing_border() {
        let mut graphics = Graphics::new(640);
        graphics.rectangle(10.0, 10.0, 20.0, 20.0, Some(2), false);
        graphics.fill(15.0, 15.0, Some(3));

        assert_eq!(
            graphics.get_canvas_pixel(15, 464),
            Some(resolve_color_number(3))
        );
        assert_eq!(
            graphics.get_canvas_pixel(10, 464),
            Some(resolve_color_number(2))
        );
        assert_eq!(graphics.get_canvas_pixel(9, 464), Some(0));
    }

    #[test]
    fn fill_respects_the_active_viewport() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(0, 0, Some((100, 200, 200, 100)))
            .unwrap();
        graphics.fill(150.0, 150.0, Some(0x010203));

        let color = resolve_color_number(0x010203);
        assert_eq!(graphics.get_canvas_pixel(100, 279), Some(color));
        assert_eq!(graphics.get_canvas_pixel(200, 379), Some(color));
        assert_eq!(graphics.get_canvas_pixel(99, 329), Some(0));
        assert_eq!(graphics.get_canvas_pixel(201, 329), Some(0));
        assert_eq!(graphics.get_canvas_pixel(150, 278), Some(0));
        assert_eq!(graphics.get_canvas_pixel(150, 380), Some(0));
    }

    #[test]
    fn unit_filled_rect_respects_origin_viewport_scale_color_and_cursor() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(7, 9, Some((100, 200, 200, 100)))
            .unwrap();
        graphics.move_to(12.0, 34.0);
        let cursor = (graphics.xpos(), graphics.ypos());
        let explicit_color = resolve_color_number(0x010203);

        graphics.clear_buffer_dirty();
        assert!(graphics.filled_rectangle_unscaled(143.1, 141.1, 143.4, 141.4, Some(0x010203)));
        assert_eq!(graphics.get_canvas_pixel(150, 329), Some(explicit_color));
        assert!(graphics.buffer_dirty());
        assert_eq!((graphics.xpos(), graphics.ypos()), cursor);

        graphics.set_ink(6);
        graphics.set_mask(Some(0)).unwrap();
        graphics.set_pen_width(4).unwrap();
        graphics.clear_buffer_dirty();
        assert!(graphics.filled_rectangle_unscaled(160.0, 150.0, 160.0, 150.0, None));
        let implicit_color = resolve_color_number(6);
        let point = (167, 320);
        assert_eq!(
            graphics.get_canvas_pixel(point.0, point.1),
            Some(implicit_color)
        );
        for py in (point.1 - 1)..=(point.1 + 1) {
            for px in (point.0 - 1)..=(point.0 + 1) {
                if (px, py) != point {
                    assert_eq!(graphics.get_canvas_pixel(px, py), Some(0));
                }
            }
        }
        assert!(graphics.buffer_dirty());
        assert_eq!((graphics.xpos(), graphics.ypos()), cursor);

        graphics.clear_buffer_dirty();
        assert!(graphics.filled_rectangle_unscaled(0.0, 0.0, 0.0, 0.0, Some(4)));
        assert_eq!(graphics.get_canvas_pixel(7, 470), Some(0));
        assert!(graphics.buffer_dirty());
        assert_eq!((graphics.xpos(), graphics.ypos()), cursor);

        graphics.set_scale(Some((0.0, 10.0, 0.0, 10.0, 0))).unwrap();
        let scaled_cursor = (graphics.xpos(), graphics.ypos());
        assert!(!graphics.filled_rectangle_unscaled(5.0, 5.0, 5.0, 5.0, Some(5)));
        graphics.rectangle(5.0, 5.0, 5.0, 5.0, Some(5), true);
        assert_eq!(graphics.test(5.0, 5.0), resolve_color_number(5) as i32);
        assert_eq!((graphics.xpos(), graphics.ypos()), scaled_cursor);
    }

    #[test]
    fn explicit_rgb_components_do_not_alias_palette_indexes() {
        let mut graphics = Graphics::new(640);

        graphics.set_ink_rgb(0, 0, 13).unwrap();
        graphics.plot(10.0, 10.0, None);
        assert_eq!(graphics.test(10.0, 10.0), 0x00000d);

        graphics.set_ink(13);
        graphics.plot(11.0, 10.0, None);
        assert_eq!(graphics.test(11.0, 10.0), resolve_color_number(13) as i32);
    }

    #[test]
    fn plot_with_wide_pen_preserves_existing_brush_footprint() {
        for width in [2, 4] {
            let mut graphics = Graphics::new(640);
            graphics.set_pen_width(width).unwrap();
            graphics.plot(30.0, 40.0, Some(5));

            let color = resolve_color_number(5);
            let x = 30;
            let y = graphics.height as i32 - 1 - 40;
            let padding = width / 2;
            let left = x - padding;
            let right = x + padding - 1;
            let top = y - padding;
            let bottom = y + padding - 1;

            for py in (top - 1)..=(bottom + 1) {
                for px in (left - 1)..=(right + 1) {
                    let expected = if (left..=right).contains(&px) && (top..=bottom).contains(&py) {
                        Some(color)
                    } else {
                        Some(0)
                    };
                    assert_eq!(
                        graphics.get_canvas_pixel(px, py),
                        expected,
                        "pen width {width}, pixel ({px},{py})"
                    );
                }
            }
        }
    }

    #[test]
    fn texture_wrapping_preserves_negative_fractional_and_extreme_coordinates() {
        let boundary = 2f64.powi(63);
        let coordinates = [
            f64::NEG_INFINITY,
            -f64::MAX,
            -boundary - 2048.0,
            -boundary,
            -boundary + 1024.0,
            -1024.25,
            -32.0,
            -1.0,
            -0.01,
            -0.0,
            0.0,
            0.99,
            1.0,
            31.99,
            32.0,
            1024.25,
            boundary - 1024.0,
            boundary,
            boundary + 2048.0,
            f64::MAX,
            f64::INFINITY,
            f64::NAN,
        ];
        let mut state = 0x3141_5926_5358_9793u64;
        for size in [1, 2, 3, 4, 7, 8, 16, 31, 32, 33, 256, 384, 1024] {
            let texture = Texture {
                mipmaps: Default::default(),
                width: size,
                height: 3,
                pixels: (0..size as u32 * 3).collect(),
            };
            for value in coordinates.into_iter().chain((0..4096).map(|_| {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                f64::from_bits(state)
            })) {
                let expected = value.floor().rem_euclid(size as f64) as usize;
                assert_eq!(
                    Texture::wrapped_coordinate(value, size),
                    expected,
                    "size {size}, UV {value:?}"
                );
                for (u, v) in [(value, value), (value, 1.25), (0.5, value)] {
                    let col = u.floor().rem_euclid(size as f64) as usize;
                    let row = 2 - v.floor().rem_euclid(3.0) as usize;
                    assert_eq!(
                        texture.sample_wrapped(u, v),
                        (row * size + col) as u32,
                        "size {size}, UV ({u:?}, {v:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn textured_rect_matches_quad_uvs_clipping_and_cursor() {
        let texture = Texture {
            mipmaps: Default::default(),
            width: 32,
            height: 3,
            pixels: (0..96)
                .map(|i| if i % 7 == 0 { 0xff00ff } else { i * 0x020503 })
                .collect(),
        };
        for transform in 0..3 {
            let mut initial = Graphics::new(640);
            initial.buffer.fill(0x123456);
            initial.owner.fill(17);
            initial.current_color = 0xa173c5;
            initial.mask = 0x5a;
            initial.pen_width = 7;
            if transform == 1 {
                initial.set_origin(3, -4, Some((5, 47, 55, 3))).unwrap();
            } else if transform == 2 {
                initial.set_scale(Some((0.0, 100.0, 0.0, 75.0, 0))).unwrap();
            }
            for [x0, y0, x1, y1] in [
                [10.4, 11.7, 27.3, 40.2],
                [27.3, 11.7, 10.4, 40.2],
                [10.4, 40.2, 27.3, 11.7],
                [27.3, 40.2, 10.4, 11.7],
                [18.0, 4.0, 19.0, 57.0],
                [10.1, 10.1, 10.4, 30.0],
                [-9.8, -3.1, 30.4, 33.9],
                [-1_100_000.0, 12.0, 30.0, 30.0],
            ] {
                for uv in [
                    None,
                    Some((-35.25, -6.75, 95.5, 11.0)),
                    Some((11.5, 0.125, 11.5, 3.0)),
                    Some((f64::MAX, -f64::MAX, -f64::MAX, f64::MAX)),
                ] {
                    for key in [None, Some(6)] {
                        let mut actual = initial.clone();
                        let mut expected = initial.clone();
                        actual
                            .textured_rect_with_transparency(&texture, x0, y0, x1, y1, uv, key)
                            .unwrap();
                        let (u0, v0, u1, v1) = uv.unwrap_or((0.0, 0.0, 32.0, 3.0));
                        expected
                            .textured_quad_with_transparency(
                                &texture, x0, y0, u0, v0, x1, y0, u1, v0, x1, y1, u1, v1, x0, y1,
                                u0, v1, key,
                            )
                            .unwrap();
                        assert_eq!(
                            actual.buffer, expected.buffer,
                            "transform {transform}, rectangle {x0},{y0},{x1},{y1}, UV {uv:?}, key {key:?}"
                        );
                        assert_eq!(actual.owner, expected.owner);
                        assert_eq!(
                            (actual.xpos(), actual.ypos()),
                            (expected.xpos(), expected.ypos())
                        );
                        assert_eq!(actual.buffer_dirty(), expected.buffer_dirty());
                        assert_eq!(actual.current_color, initial.current_color);
                        assert_eq!(actual.mask, initial.mask);
                        assert_eq!(actual.pen_width, initial.pen_width);
                    }
                }
            }
        }
    }

    #[test]
    fn textured_rect_maps_full_texture_with_bottom_origin() {
        let texture = Texture::from_gscr("2x2:ff000000ff000000ffffffff").unwrap();
        let mut graphics = Graphics::new(640);

        graphics
            .textured_rect(&texture, 10.0, 10.0, 30.0, 30.0, None)
            .unwrap();

        assert_eq!(graphics.test(15.0, 15.0), 0x0000ff);
        assert_eq!(graphics.test(25.0, 15.0), 0xffffff);
        assert_eq!(graphics.test(15.0, 25.0), 0xff0000);
        assert_eq!(graphics.test(25.0, 25.0), 0x00ff00);
    }

    #[test]
    fn drawing_operations_mark_the_buffer_dirty() {
        assert_operation_marks_buffer_dirty(Graphics::new(640), "plot", |graphics| {
            graphics.set_pen_width(4).unwrap();
            graphics.plot(40.0, 50.0, Some(2));
        });
        assert_operation_marks_buffer_dirty(Graphics::new(640), "line", |graphics| {
            graphics.set_pen_width(4).unwrap();
            graphics.line_between(10.0, 20.0, 200.0, 130.0, Some(3));
        });
        assert_operation_marks_buffer_dirty(Graphics::new(640), "filled rectangle", |graphics| {
            graphics.rectangle(20.0, 30.0, 180.0, 120.0, Some(4), true);
        });
        assert_operation_marks_buffer_dirty(Graphics::new(640), "filled triangle", |graphics| {
            graphics.triangle(10.0, 10.0, 220.0, 80.0, 90.0, 240.0, Some(5), true);
        });
        assert_operation_marks_buffer_dirty(Graphics::new(640), "filled circle", |graphics| {
            graphics
                .circle_arc(200.0, 200.0, 70.0, Some(6), true, Some(0.2), Some(4.0), 1.4)
                .unwrap();
        });
        assert_operation_marks_buffer_dirty(Graphics::new(640), "text", |graphics| {
            graphics.locate(3, 4);
            graphics.gprint("Damage", Some(7), Some(0));
        });
        assert_operation_marks_buffer_dirty(Graphics::new(640), "rotated text", |graphics| {
            graphics.move_to(180.0, 200.0);
            graphics.set_ldir(37.0).unwrap();
            graphics.label("Rotated", Some(8), Some(-1));
        });
        assert_operation_marks_buffer_dirty(Graphics::new(640), "sprite", |graphics| {
            graphics
                .draw_sprite(
                    "3x2:112233aabbccddeeff445566778899010203",
                    300.0,
                    200.0,
                    None,
                    None,
                    false,
                )
                .unwrap();
        });
        assert_operation_marks_buffer_dirty(Graphics::new(640), "texture", |graphics| {
            let texture = Texture::from_gscr("2x2:ff000000ff000000ffffffff").unwrap();
            graphics
                .textured_rect(&texture, 250.0, 100.0, 410.0, 270.0, None)
                .unwrap();
        });

        let mut enclosed = Graphics::new(640);
        enclosed.rectangle(20.0, 20.0, 120.0, 120.0, Some(2), false);
        assert_operation_marks_buffer_dirty(enclosed, "flood fill", |graphics| {
            graphics.fill(60.0, 60.0, Some(9));
        });

        let mut uncleared = Graphics::new(640);
        uncleared.rectangle(20.0, 20.0, 120.0, 120.0, Some(2), true);
        assert_operation_marks_buffer_dirty(uncleared, "clear graphics", Graphics::clg);
    }

    #[test]
    fn mode_preserves_scale_on_the_new_full_viewport() {
        let mut graphics = Graphics::new(640);
        graphics
            .set_origin(37, 53, Some((100, 399, 379, 180)))
            .unwrap();
        graphics
            .set_scale(Some((-1.0, 1.0, -2.0, 2.0, 20)))
            .unwrap();

        graphics.set_mode(1024).unwrap();

        assert_eq!((graphics.width, graphics.height), (1024, 768));
        assert_eq!(graphics.buffer.len(), 1024 * 768);
        assert_eq!(graphics.owner.len(), 1024 * 768);
        assert_eq!((graphics.origin_x, graphics.origin_y), (0, 0));
        assert_eq!(
            (
                graphics.w_left,
                graphics.w_top,
                graphics.w_right,
                graphics.w_bottom,
            ),
            (0, 0, 1023, 767)
        );
        assert!(graphics.has_explicit_scale());
        assert_eq!(graphics.scale_bounds(), (-1.0, 1.0, -2.0, 2.0));
        assert_eq!(graphics.scale_border(), 20);
        assert_eq!(graphics.user_to_canvas(-1.0, -2.0), (20, 747));
        assert_eq!(graphics.user_to_canvas(1.0, 2.0), (1003, 20));
        assert_eq!((graphics.xpos(), graphics.ypos()), (0.0, 0.0));
    }

    #[test]
    fn mode_rejects_unusable_scale_border_without_changing_state() {
        let mut graphics = Graphics::new(1024);
        graphics
            .set_origin(7, 9, Some((100, 900, 700, 100)))
            .unwrap();
        graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 240)))
            .unwrap();
        graphics.move_to(0.5, -0.5);
        let buffer_address = graphics.buffer.as_ptr();
        let owner_address = graphics.owner.as_ptr();
        let state = (
            (graphics.width, graphics.height),
            (graphics.origin_x, graphics.origin_y),
            (
                graphics.w_left,
                graphics.w_top,
                graphics.w_right,
                graphics.w_bottom,
            ),
            (
                graphics.cursor_x,
                graphics.cursor_y,
                graphics.xpos(),
                graphics.ypos(),
            ),
            graphics.scale_bounds(),
            graphics.scale_border(),
        );

        let error = graphics.set_mode(640).unwrap_err();

        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(graphics.buffer.as_ptr(), buffer_address);
        assert_eq!(graphics.owner.as_ptr(), owner_address);
        assert_eq!(
            (
                (graphics.width, graphics.height),
                (graphics.origin_x, graphics.origin_y),
                (
                    graphics.w_left,
                    graphics.w_top,
                    graphics.w_right,
                    graphics.w_bottom,
                ),
                (
                    graphics.cursor_x,
                    graphics.cursor_y,
                    graphics.xpos(),
                    graphics.ypos(),
                ),
                graphics.scale_bounds(),
                graphics.scale_border(),
            ),
            state
        );
    }

    #[test]
    fn same_size_resets_preserve_the_presented_buffer_allocation() {
        let mut graphics = Graphics::new(640);
        let buffer_address = graphics.buffer.as_ptr();
        graphics.plot(10.0, 10.0, Some(2));

        graphics.reset_state();
        assert_eq!(graphics.buffer.as_ptr(), buffer_address);
        assert!(graphics.buffer.iter().all(|pixel| *pixel == 0));

        graphics.set_paper(3);
        graphics.set_mode(640).unwrap();
        assert_eq!(graphics.buffer.as_ptr(), buffer_address);
        assert!(
            graphics
                .buffer
                .iter()
                .all(|pixel| *pixel == resolve_color_number(3))
        );
    }

    #[test]
    fn save_gscr_png_preserves_arbitrary_encoded_dimensions_and_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.png");
        let screen = "3x2:010203112233abcdef000000ffffff445566";

        Graphics::save_gscr_png(screen, &path).unwrap();

        assert_eq!(Graphics::load_png_to_gscr(&path).unwrap(), screen);
    }
}

#[cfg(test)]
mod textured_rect_span_oracle_tests {
    use super::*;

    fn reference_textured_rect_canvas<const TRANSPARENT: bool>(
        graphics: &mut Graphics,
        texture: &Texture,
        points: [(i32, i32); 2],
        uv: (f64, f64, f64, f64),
        transparent: u32,
    ) {
        let [(x0, y0), (x1, y1)] = points;
        if x0 == x1 || y0 == y1 {
            return;
        }
        let (u0, v0, u1, v1) = uv;
        let vertices = [
            TexturedVertex {
                x: x0,
                y: y0,
                u: u0,
                v: v0,
            },
            TexturedVertex {
                x: x1,
                y: y0,
                u: u1,
                v: v0,
            },
            TexturedVertex {
                x: x1,
                y: y1,
                u: u1,
                v: v1,
            },
            TexturedVertex {
                x: x0,
                y: y1,
                u: u0,
                v: v1,
            },
        ];
        let triangles = [
            [vertices[0], vertices[1], vertices[2]],
            [vertices[0], vertices[2], vertices[3]],
        ];
        let area = edge_function(vertices[0], vertices[1], x1 as f64, y1 as f64);
        let left = x0.min(x1).max(0).max(graphics.w_left);
        let right = (x0.max(x1) - 1)
            .min(graphics.width as i32 - 1)
            .min(graphics.w_right);
        let top = y0.min(y1).max(0).max(graphics.w_top);
        let bottom = (y0.max(y1) - 1)
            .min(graphics.height as i32 - 1)
            .min(graphics.w_bottom);
        for y in top..=bottom {
            let py = y as f64 + 0.5;
            let row = y as usize * graphics.width;
            for x in left..=right {
                let px = x as f64 + 0.5;
                let diagonal = edge_function(vertices[0], vertices[2], px, py);
                // The second triangle owns the diagonal, matching the last
                // write of TQUAD. Its UVs equal the first triangle's there.
                let second = if area > 0.0 {
                    diagonal >= 0.0
                } else {
                    diagonal <= 0.0
                };
                let v = &triangles[usize::from(second)];
                let l0 = edge_function(v[1], v[2], px, py) / area;
                let l1 = edge_function(v[2], v[0], px, py) / area;
                let l2 = edge_function(v[0], v[1], px, py) / area;
                let u = v[0].u * l0 + v[1].u * l1 + v[2].u * l2;
                let tv = v[0].v * l0 + v[1].v * l1 + v[2].v * l2;
                let texel = texture.sample_wrapped(u, tv);
                if !TRANSPARENT || texel != transparent {
                    graphics.buffer[row + x as usize] = texel;
                }
            }
        }
    }

    fn check<const TRANSPARENT: bool>(
        texture: &Texture,
        points: [(i32, i32); 2],
        uv: (f64, f64, f64, f64),
        viewport: (i32, i32, i32, i32),
        case: usize,
    ) {
        let mut actual = Graphics::new_canvas(67, 53);
        actual.buffer.fill(0x123456);
        actual.owner.fill(17);
        actual.current_color = 0xa173c5;
        actual.mask = 0x5a;
        actual.pen_width = 7;
        (actual.w_left, actual.w_right, actual.w_top, actual.w_bottom) = viewport;
        let mut expected = actual.clone();
        actual.textured_rect_canvas::<TRANSPARENT>(texture, points, uv, 0xff00ff);
        reference_textured_rect_canvas::<TRANSPARENT>(&mut expected, texture, points, uv, 0xff00ff);
        assert_eq!(
            actual.buffer, expected.buffer,
            "case {case}, points {points:?}, UV {uv:?}, viewport {viewport:?}, transparent {TRANSPARENT}"
        );
        assert_eq!(actual.owner, expected.owner);
        assert_eq!(actual.buffer_dirty, expected.buffer_dirty);
        assert_eq!(actual.current_color, expected.current_color);
        assert_eq!(actual.mask, expected.mask);
        assert_eq!(actual.pen_width, expected.pen_width);
    }

    #[test]
    fn narrow_columns_and_horizontal_spans_match_original_at_width_thresholds() {
        let texture = Texture {
            mipmaps: Default::default(),
            width: 7,
            height: 5,
            pixels: (0..35)
                .map(|i| if i % 7 == 0 { 0xff00ff } else { i * 0x020503 })
                .collect(),
        };
        let mut case = 0;
        for width in 1..=12 {
            for height in [1, 2, 8, 9, 51, 1000] {
                for flips in 0..4 {
                    let (x0, x1) = if flips & 1 == 0 {
                        (2, 2 + width)
                    } else {
                        (2 + width, 2)
                    };
                    let (y0, y1) = if flips & 2 == 0 {
                        (3, 3 + height)
                    } else {
                        (3 + height, 3)
                    };
                    // Tall clipped rectangles also exercise spans for which
                    // the diagonal never changes triangle within the viewport.
                    for viewport in [(0, 66, 0, 52), (5, 58, 7, 45), (0, 8, 0, 52)] {
                        let points = [(x0, y0), (x1, y1)];
                        let uv = (-35.25, -6.75, 95.5, 11.0);
                        check::<false>(&texture, points, uv, viewport, case);
                        check::<true>(&texture, points, uv, viewport, case);
                        case += 1;
                    }
                }
            }
        }
        assert_eq!(case, 864);
    }

    #[test]
    fn seeded_rect_spans_match_original_pixels_including_clipped_extremes() {
        let mut rectangles = vec![
            [(2, 3), (3, 40)],
            [(2, 3), (4, 40)],
            [(2, 3), (10, 40)],
            [(2, 3), (11, 40)],
            [(2, 3), (12, 40)],
            [(2, 3), (50, 40)],
            [(50, 3), (2, 40)],
            [(2, 40), (50, 3)],
            [(50, 40), (2, 3)],
            [(-17, -11), (89, 66)],
            [(-1_048_576, -1_048_576), (1_048_576, 1_048_576)],
            [(1_048_576, -1_048_576), (-1_048_576, 1_048_576)],
            [(-1_048_576, 1_048_576), (1_048_576, -1_048_576)],
            [(1_048_576, 1_048_576), (-1_048_576, -1_048_576)],
            [(-1_048_576, 17), (1_048_576, 18)],
            [(17, -1_048_576), (18, 1_048_576)],
            [(5, 3), (5, 40)],
            [(5, 3), (40, 3)],
            [(-30, -30), (-1, -1)],
            [(70, 56), (99, 80)],
        ];
        let mut state = 0x4d59_5df4_d0f3_3173u64;
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 32) as u32
        };
        for _ in 0..128 {
            rectangles.push([
                ((next() % 131) as i32 - 32, (next() % 115) as i32 - 32),
                ((next() % 131) as i32 - 32, (next() % 115) as i32 - 32),
            ]);
        }
        let uv_cases = [
            (0.0, 0.0, 32.0, 3.0),
            (-35.25, -6.75, 95.5, 11.0),
            (11.5, 0.125, 11.5, 3.0),
            (0.5, 0.5, 67.5, 53.5),
            (
                f64::from_bits(1.0f64.to_bits() - 1),
                -0.5,
                f64::from_bits(32.0f64.to_bits() + 1),
                7.5,
            ),
            (f64::MAX, -f64::MAX, -f64::MAX, f64::MAX),
        ];
        for (width, height) in [(32, 3), (7, 5)] {
            let texture = Texture {
                mipmaps: Default::default(),
                width,
                height,
                pixels: (0..width * height)
                    .map(|i| {
                        if i % 7 == 0 {
                            0xff00ff
                        } else {
                            (i as u32 * 0x020503) & 0xffffff
                        }
                    })
                    .collect(),
            };
            for viewport in [
                (0, 66, 0, 52),
                (5, 58, 7, 45),
                (0, 8, 0, 52),
                (70, 80, 4, 9),
            ] {
                for (case, points) in rectangles.iter().enumerate() {
                    let uv = uv_cases[case % uv_cases.len()];
                    check::<false>(&texture, *points, uv, viewport, case);
                    check::<true>(&texture, *points, uv, viewport, case);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "graphics/perspective_texture_finite_tests.rs"]
mod perspective_texture_finite_tests;
