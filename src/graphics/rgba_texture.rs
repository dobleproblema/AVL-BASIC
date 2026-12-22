//! Affine RGBA images use the same pixel centers and shared-edge rule as
//! ALPHA polygons. Neither sampler nor blending is selected in an RGB loop.
use super::*;

struct RgbaPlane<'a, const LINEAR: bool> {
    image: Texels<'a>,
    scale: [f64; 2],
    key: Option<u32>,
}

impl<const LINEAR: bool> Sampler for RgbaPlane<'_, LINEAR> {
    #[inline(always)]
    fn texel(&self, u: f64, v: f64) -> u32 {
        let (u, v) = (u * self.scale[0], v * self.scale[1]);
        if LINEAR {
            return bilinear::sample_rgba(self.image, u, v, self.key);
        }
        keyed(self.image.sample_wrapped(u, v), self.key)
    }
}

#[inline]
pub(super) fn keyed(color: u32, key: Option<u32>) -> u32 {
    if key == Some(color & 0xffffff) {
        0
    } else {
        color
    }
}

#[inline]
pub(super) fn composite(dst: &mut u32, color: u32, alpha: f64) -> bool {
    let a = (color >> 24) as u8;
    if a == 0 {
        return false;
    }
    *dst = if alpha != 1.0 {
        alpha::blend_rgb(color, *dst, alpha * (f64::from(a) / 255.0))
    } else if a == 255 {
        color & 0xffffff
    } else {
        alpha::blend_rgba_pixel(color, *dst, a)
    };
    true
}

impl Graphics {
    pub(crate) fn rgba_rect(
        &mut self,
        texture: &Texture,
        [x0, y0, x1, y1]: [f64; 4],
        uv: Option<(f64, f64, f64, f64)>,
        transparent: Option<i32>,
        alpha: f64,
    ) -> BasicResult<()> {
        let (u0, v0, u1, v1) =
            uv.unwrap_or((0.0, 0.0, texture.width as f64, texture.height as f64));
        alpha::validate_alpha(alpha)?;
        if [x0, y0, x1, y1, u0, v0, u1, v1]
            .iter()
            .any(|v| !v.is_finite())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let points = [self.user_to_canvas(x0, y0), self.user_to_canvas(x1, y1)];
        if alpha > 0.0 {
            let uv = [u0, v0, u1, v1];
            let key = transparent.map(resolve_color_number);
            if !self.draw_filtered_rect::<true>(texture, points, uv, key, alpha) {
                let [a, b, c, d] = rect_vertices(points, uv);
                self.draw_rgba_triangle(texture, [a, b, c], key, alpha);
                self.draw_rgba_triangle(texture, [a, c, d], key, alpha);
            }
        }
        self.cursor_x = points[0].0;
        self.cursor_y = self.canvas_y_to_logical(points[1].1);
        self.cursor_user_x = x0;
        self.cursor_user_y = y1;
        Ok(())
    }

    pub(crate) fn rgba_polygon<const N: usize>(
        &mut self,
        texture: &Texture,
        vertices: [[f64; 4]; N],
        transparent: Option<i32>,
        alpha: f64,
    ) -> BasicResult<()> {
        debug_assert!(N == 3 || N == 4);
        alpha::validate_alpha(alpha)?;
        if vertices.iter().flatten().any(|v| !v.is_finite()) {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let points = vertices.map(|[x, y, u, v]| {
            let (x, y) = self.user_to_canvas(x, y);
            TexturedVertex { x, y, u, v }
        });
        if alpha > 0.0 {
            let key = transparent.map(resolve_color_number);
            self.draw_rgba_triangle(texture, [points[0], points[1], points[2]], key, alpha);
            if N == 4 {
                self.draw_rgba_triangle(texture, [points[0], points[2], points[3]], key, alpha);
            }
        }
        self.cursor_x = points[N - 1].x;
        self.cursor_y = self.canvas_y_to_logical(points[N - 1].y);
        self.cursor_user_x = vertices[N - 1][0];
        self.cursor_user_y = vertices[N - 1][1];
        Ok(())
    }

    fn draw_rgba_triangle(
        &mut self,
        texture: &Texture,
        vertices: [TexturedVertex; 3],
        key: Option<u32>,
        alpha: f64,
    ) {
        let filter = self.filters.rgba(texture, key, vertices);
        let (image, scale) = filter.rgba_plane();
        // The color key was already applied when building the mip levels.
        let key = if scale == [1., 1.] { key } else { None };
        let blend = |dst: &mut u32, color| composite(dst, color, alpha);
        if self.filters.bilinear {
            let plane = RgbaPlane::<true> { image, scale, key };
            self.raster_blended_triangle(&plane, vertices, blend);
        } else {
            let plane = RgbaPlane::<false> { image, scale, key };
            self.raster_blended_triangle(&plane, vertices, blend);
        }
    }
}
