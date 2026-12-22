//! Windows flip-model presentation. BASIC keeps rendering into its CPU framebuffer.
mod runtime;

use super::{cursor_windows::physical_client_size, PresentationViewport};
use crate::error::{BasicError, BasicResult, ErrorCode};
use crate::graphics::Graphics;
use crate::interpreter::profile::FrameWait;
use minifb::Window;
use runtime::Runtime;
use windows::core::{w, Error, Interface, Result};
use windows::Win32::Foundation::{
    GetLastError, ERROR_CLASS_ALREADY_EXISTS, E_INVALIDARG, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::{Common::*, *};
use windows::Win32::Graphics::Gdi::{GetStockObject, UpdateWindow, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

// Own the layout checks next to the native APIs that read through a raw pointer.
// Graphics.width and .height are public and may have been changed by a Rust caller.
pub(super) struct Frame<'a> {
    pixels: &'a [u32],
    logical: (usize, usize),
    row_bytes: u32,
}

impl<'a> Frame<'a> {
    pub(super) fn new(graphics: &'a Graphics) -> BasicResult<Self> {
        Self::from_pixels(graphics.buffer(), (graphics.width, graphics.height))
    }

    pub(super) fn from_pixels(pixels: &'a [u32], logical: (usize, usize)) -> BasicResult<Self> {
        let (width, height) = logical;
        if pixels.is_empty()
            || height > i32::MAX as usize
            || width.checked_mul(height) != Some(pixels.len())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        let row_bytes = width
            .checked_mul(size_of::<u32>())
            .and_then(|bytes| u32::try_from(bytes).ok())
            .ok_or_else(|| BasicError::new(ErrorCode::InvalidArgument))?;
        Ok(Self {
            pixels,
            logical: (width, height),
            row_bytes,
        })
    }
}

struct SurfaceWindow(HWND);

unsafe extern "system" fn surface_window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(window, message, wparam, lparam)
}

impl SurfaceWindow {
    fn new(parent: HWND, size: (usize, usize)) -> Result<Self> {
        // A stock black brush covers the child until the compositor shows its first flip.
        let name = w!("AVLBasicDxgiSurface");
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(surface_window_proc),
                hInstance: instance,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: name,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                name,
                None,
                WS_CHILD | WS_DISABLED,
                0,
                0,
                size.0 as i32,
                size.1 as i32,
                Some(parent),
                None,
                Some(instance),
                None,
            )
            .map(Self)
        }
    }
}

impl Drop for SurfaceWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

// Windows can switch an idle window from a hardware overlay to desktop
// composition. Their DPI filters give thin lines different weights. Supply
// both with a 1:1 image and keep minifb coordinates for the HWND and input.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SurfaceSize {
    client: (usize, usize),
    buffer: (usize, usize),
}

impl SurfaceSize {
    fn new(
        client: (usize, usize),
        logical: (usize, usize),
        pixels: impl FnOnce() -> Option<(usize, usize)>,
    ) -> Self {
        // Leave the proportional fullscreen viewport and its sampling alone.
        let buffer = if client == logical {
            pixels().unwrap_or(client)
        } else {
            client
        };
        Self { client, buffer }
    }

    fn destination(
        self,
        logical: (usize, usize),
    ) -> (PresentationViewport, D2D1_INTERPOLATION_MODE) {
        if self.client == logical {
            // DPI rounding can alter the aspect by one pixel. Fill both axes exactly.
            let (width, height) = self.buffer;
            (
                PresentationViewport {
                    x: 0,
                    y: 0,
                    width,
                    height,
                },
                D2D1_INTERPOLATION_MODE_LINEAR,
            )
        } else {
            (
                PresentationViewport::fit(logical, self.client).unwrap(),
                D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            )
        }
    }
}

pub(super) struct Presenter {
    chain: IDXGISwapChain1,
    gpu: ID3D11DeviceContext,
    draw: ID2D1DeviceContext,
    canvas: ID2D1Bitmap1,
    // The flip chain must release its association before destroying its HWND.
    surface: SurfaceWindow,
    logical: (usize, usize),
    parent: HWND,
    size: SurfaceSize,
    dxgi: IDXGIDevice1,
    synchronized: bool,
    surface_shown: bool,
    // Must outlive all D3D/D2D interfaces above.
    _runtime: Runtime,
}

impl Presenter {
    pub(super) fn new(window: &Window, logical: (usize, usize)) -> Result<Self> {
        let parent = HWND(window.get_window_handle());
        let size = SurfaceSize::new(window.get_size(), logical, || {
            physical_client_size(parent.0)
        });
        unsafe {
            let runtime = Runtime::load()?;
            let (device, gpu) = runtime.device()?;
            let dxgi: IDXGIDevice1 = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            require_uncapped_presentation(&factory)?;
            // Flip-model and GDI cannot safely alternate on one HWND. Keep minifb's
            // window for input and fallback; disabled children forward input to it.
            let surface = SurfaceWindow::new(parent, size.client)?;
            let format = DXGI_FORMAT_B8G8R8A8_UNORM;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.buffer.0 as u32,
                Height: size.buffer.1 as u32,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForHwnd(&device, surface.0, &desc, None, None)?;
            factory.MakeWindowAssociation(parent, DXGI_MWA_NO_ALT_ENTER)?;
            // The runtime moves into the presenter below. Release temporary COM owners
            // before its first fallible target setup can tear that presenter down.
            drop(factory);
            drop(device);
            dxgi.SetMaximumFrameLatency(3)?;
            let draw = runtime
                .drawing_device(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            draw.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let canvas = draw.CreateBitmap(
                D2D_SIZE_U {
                    width: logical.0 as u32,
                    height: logical.1 as u32,
                },
                None,
                0,
                &props,
            )?;
            let result = Self {
                chain,
                gpu,
                draw,
                canvas,
                surface,
                logical,
                parent,
                size,
                dxgi,
                synchronized: false,
                surface_shown: false,
                _runtime: runtime,
            };
            result.set_target()?;
            Ok(result)
        }
    }

    fn set_target(&self) -> Result<()> {
        unsafe {
            if self.size.buffer != self.logical {
                let surface: IDXGISurface = self.chain.GetBuffer(0)?;
                let target = self.draw.CreateBitmapFromDxgiSurface(&surface, None)?;
                self.draw.SetTarget(&target);
            }
        }
        Ok(())
    }

    fn resize(&mut self, size: SurfaceSize) -> Result<()> {
        unsafe {
            self.draw.SetTarget(None);
            self.chain.ResizeBuffers(
                0,
                size.buffer.0 as u32,
                size.buffer.1 as u32,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING,
            )?;
            SetWindowPos(
                self.surface.0,
                None,
                0,
                0,
                size.client.0 as i32,
                size.client.1 as i32,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE,
            )?;
        }
        self.size = size;
        self.set_target()
    }

    pub(super) fn present(
        &mut self,
        frame: Frame<'_>,
        size: (usize, usize),
        sync: bool,
        wait: impl FrameWait,
    ) -> Result<()> {
        // The GPU reads the entire destination texture, including when the two
        // shapes have the same area. A different valid canvas uses minifb's blit.
        if frame.logical != self.logical {
            return Err(E_INVALIDARG.into());
        }
        if size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        let size = SurfaceSize::new(size, self.logical, || physical_client_size(self.parent.0));
        if self.size != size {
            self.resize(size)?;
        }
        let pitch = frame.row_bytes;
        let src = frame.pixels.as_ptr().cast();
        unsafe {
            if self.synchronized != sync {
                self.dxgi.SetMaximumFrameLatency(if sync { 1 } else { 3 })?;
                self.synchronized = sync;
            }
            if size.buffer == self.logical {
                let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
                self.gpu.UpdateSubresource(&back, 0, None, src, pitch, 0);
            } else {
                let (viewport, interpolation) = size.destination(self.logical);
                let region = D2D_RECT_F {
                    left: viewport.x as f32,
                    top: viewport.y as f32,
                    right: (viewport.x + viewport.width) as f32,
                    bottom: (viewport.y + viewport.height) as f32,
                };
                self.canvas.CopyFromMemory(None, src, pitch)?;
                self.draw.BeginDraw();
                if size.client != self.logical {
                    self.draw.Clear(Some(&D2D1_COLOR_F {
                        r: 0.,
                        g: 0.,
                        b: 0.,
                        a: 1.,
                    }));
                }
                self.draw
                    .DrawBitmap(&self.canvas, Some(&region), 1., interpolation, None, None);
                self.draw.EndDraw(None, None)?;
            }
            if sync {
                wait.during(|| self.chain.Present(1, DXGI_PRESENT(0))).ok()
            } else {
                self.chain.Present(0, DXGI_PRESENT_ALLOW_TEARING).ok()
            }?;
            if !self.surface_shown {
                // Keep the black parent visible until a frame is ready for the child.
                let _ = ShowWindow(self.surface.0, SW_SHOWNOACTIVATE);
                let _ = UpdateWindow(self.surface.0);
                self.surface_shown = true;
            }
        }
        Ok(())
    }
}

// Preserve uncapped FRAME on systems whose flip queues can otherwise throttle to vblank.
unsafe fn require_uncapped_presentation(factory: &IDXGIFactory2) -> Result<()> {
    let factory: IDXGIFactory5 = factory.cast()?;
    let mut supported = 0u32;
    factory.CheckFeatureSupport(
        DXGI_FEATURE_PRESENT_ALLOW_TEARING,
        (&mut supported as *mut u32).cast(),
        size_of::<u32>() as u32,
    )?;
    if supported != 0 {
        Ok(())
    } else {
        Err(DXGI_ERROR_UNSUPPORTED.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_blit_fills_the_client_without_changing_basic_dimensions() {
        for (logical, pixels) in [
            ((640, 480), (960, 720)),
            ((641, 481), (801, 601)),
            ((641, 480), (962, 720)),
        ] {
            let size = SurfaceSize::new(logical, logical, || Some(pixels));
            assert_eq!(size.client, logical);
            assert_eq!(size.buffer, pixels);
            let (view, filter) = size.destination(logical);
            assert_eq!((view.x, view.y), (0, 0));
            assert_eq!((view.width, view.height), pixels);
            assert_eq!(filter, D2D1_INTERPOLATION_MODE_LINEAR);
        }
    }

    #[test]
    fn native_or_unavailable_dpi_keeps_direct_upload() {
        let logical = (640, 480);
        for pixels in [None, Some(logical)] {
            let size = SurfaceSize::new(logical, logical, || pixels);
            assert_eq!(size.client, logical);
            assert_eq!(size.buffer, logical);
        }
    }

    #[test]
    fn fullscreen_keeps_its_proportional_nearest_neighbor_viewport() {
        let logical = (640, 480);
        let client = (1920, 1080);
        let size = SurfaceSize::new(client, logical, || panic!("unexpected DPI query"));
        assert_eq!(size.buffer, client);
        let (view, filter) = size.destination(logical);
        assert_eq!(
            (view.x, view.y, view.width, view.height),
            (240, 0, 1440, 1080)
        );
        assert_eq!(filter, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR);
    }
}
