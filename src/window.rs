use crate::console;
use crate::error::{BasicError, BasicResult, ErrorCode};
use crate::graphics::Graphics;
use crate::keyboard::{
    function_key_code, BACKSPACE, DELETE, DOWN, END, ENTER, ESCAPE, F1, F12, HOME, INSERT, LEFT,
    PAGE_DOWN, PAGE_UP, RIGHT, TAB, UP,
};
#[cfg(target_os = "linux")]
use minifb::Icon;
use minifb::{
    InputCallback, Key, KeyRepeat, MouseButton, MouseMode, ScaleMode, Window, WindowOptions,
};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
#[cfg(any(windows, test))]
use std::ffi::c_void;
use std::fmt;
#[cfg(target_os = "linux")]
use std::io::Cursor;
use std::rc::Rc;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
use std::time::{Duration, Instant};

mod fullscreen;
use fullscreen::FullscreenController;
#[cfg(target_os = "linux")]
mod confinement_linux;
#[cfg(all(windows, test))]
mod confinement_tests;
#[cfg(target_os = "linux")]
mod console_monitor_linux;
#[cfg(windows)]
mod console_monitor_windows;
#[cfg(windows)]
mod cursor_windows;
#[cfg(windows)]
mod dxgi;
#[cfg(target_os = "linux")]
mod input_repeat_linux;
#[cfg(target_os = "linux")]
mod linux_present;
#[cfg(windows)]
mod monitor_refresh;
#[cfg(target_os = "linux")]
mod monitor_refresh_linux;
#[cfg(windows)]
mod sync_windows;

const INPUT_EVENT_QUEUE_LIMIT: usize = 4096;

/// Physical destination used by minifb's proportional presentation. This is
/// deliberately independent of Graphics::SCALE, which maps BASIC coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationViewport {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl PresentationViewport {
    pub fn fit(logical: (usize, usize), physical: (usize, usize)) -> Option<Self> {
        let (lw, lh) = logical;
        let (pw, ph) = physical;
        if lw == 0 || lh == 0 || pw == 0 || ph == 0 {
            return None;
        }
        // Match minifb's float arithmetic and integer truncation on both
        // Win32 and X11; a different rounding rule can displace the mouse.
        let aspect = lw as f32 / lh as f32;
        let (width, height) = if aspect > pw as f32 / ph as f32 {
            (pw, ((pw as f32 / aspect) as usize).max(1).min(ph))
        } else {
            (((ph as f32 * aspect) as usize).max(1).min(pw), ph)
        };
        Some(Self {
            x: (pw - width) / 2,
            y: (ph - height) / 2,
            width,
            height,
        })
    }

    /// Returns a physical graphics-buffer pixel, with a top-left origin.
    /// Margins and points outside the window are not canvas pixels.
    pub fn canvas_pixel(self, point: (f32, f32), logical: (usize, usize)) -> Option<(i32, i32)> {
        let (x, y) = (
            point.0 as f64 - self.x as f64,
            point.1 as f64 - self.y as f64,
        );
        if !x.is_finite()
            || !y.is_finite()
            || x < 0.0
            || y < 0.0
            || x >= self.width as f64
            || y >= self.height as f64
        {
            return None;
        }
        Some((
            (x * logical.0 as f64 / self.width as f64).floor() as i32,
            (y * logical.1 as f64 / self.height as f64).floor() as i32,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsInputEvent {
    Character(char),
    Special(u8),
}

#[derive(Default)]
struct GraphicsInputQueue {
    events: VecDeque<(GraphicsInputEvent, bool)>,
    high_surrogate: Option<(u32, bool)>,
}

impl GraphicsInputQueue {
    fn push(&mut self, event: GraphicsInputEvent, is_repeat: bool) {
        if self.events.len() >= INPUT_EVENT_QUEUE_LIMIT {
            self.events.pop_front();
        }
        self.events.push_back((event, is_repeat));
    }

    fn take_event(&mut self) -> Option<GraphicsInputEvent> {
        self.events.pop_front().map(|(event, _)| event)
    }

    fn take_press(&mut self) -> Option<GraphicsInputEvent> {
        while let Some((event, is_repeat)) = self.events.pop_front() {
            if !is_repeat {
                return Some(event);
            }
        }
        None
    }

    fn clear(&mut self) {
        self.events.clear();
        self.high_surrogate = None;
    }

    fn push_text(&mut self, codepoint: u32, is_repeat: bool) {
        // Win32 WM_CHAR supplies UTF-16 code units. Other backends can
        // supply a Unicode scalar directly.
        let high_surrogate = self.high_surrogate.take();
        let (scalar, is_repeat) = match codepoint {
            0xd800..=0xdbff => {
                self.high_surrogate = Some((codepoint, is_repeat));
                return;
            }
            0xdc00..=0xdfff => {
                let Some((high, high_is_repeat)) = high_surrogate else {
                    return;
                };
                (
                    0x10000 + ((high - 0xd800) << 10) + (codepoint - 0xdc00),
                    is_repeat || high_is_repeat,
                )
            }
            _ => (codepoint, is_repeat),
        };
        // Enter, Backspace and Tab can also generate text messages. They
        // already enter the queue as special keys through set_key_state.
        if let Some(character) = char::from_u32(scalar).filter(|ch| !ch.is_control()) {
            self.push(GraphicsInputEvent::Character(character), is_repeat);
        }
    }
}

type SharedGraphicsInput = Rc<RefCell<GraphicsInputQueue>>;

#[cfg(target_os = "linux")]
struct LinuxEditorRepeat {
    enabled: Rc<Cell<bool>>,
    previous: bool,
}

#[cfg(target_os = "linux")]
impl Drop for LinuxEditorRepeat {
    fn drop(&mut self) {
        self.enabled.set(self.previous);
    }
}

#[derive(Default)]
struct FullscreenShortcut {
    alt_keys: Cell<u8>,
    enter_down: Cell<bool>,
    requested: Cell<bool>,
}

struct GraphicsInputCallback {
    input: SharedGraphicsInput,
    shortcut: Rc<FullscreenShortcut>,
}

// minifb's Win32 scancode table does not report LeftAlt/RightAlt.
// GetKeyState, unlike GetAsyncKeyState, observes the keyboard state at the
// message currently being dispatched, including a complete queued chord.
#[cfg(all(windows, not(test)))]
fn callback_native_alt_down() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetKeyState(key: i32) -> i16;
    }
    unsafe { (GetKeyState(0x12) as u16 & 0x8000) != 0 }
}

#[cfg(any(not(windows), test))]
fn callback_native_alt_down() -> bool {
    false
}

#[cfg(windows)]
use cursor_windows::keyboard_message_is_repeat;

#[cfg(not(windows))]
fn keyboard_message_is_repeat() -> bool {
    false
}

impl InputCallback for GraphicsInputCallback {
    fn add_char(&mut self, codepoint: u32) {
        self.input
            .borrow_mut()
            .push_text(codepoint, keyboard_message_is_repeat());
    }

    fn set_key_state(&mut self, key: Key, pressed: bool) {
        let alt_bit = match key {
            Key::LeftAlt => 1,
            Key::RightAlt => 2,
            _ => 0,
        };
        if alt_bit != 0 {
            if pressed {
                self.shortcut
                    .alt_keys
                    .set(self.shortcut.alt_keys.get() | alt_bit);
            } else {
                self.shortcut
                    .alt_keys
                    .set(self.shortcut.alt_keys.get() & !alt_bit);
            }
            return;
        }
        if matches!(key, Key::Enter | Key::NumPadEnter) {
            let was_down = self.shortcut.enter_down.replace(pressed);
            if pressed && (self.shortcut.alt_keys.get() != 0 || callback_native_alt_down()) {
                if !was_down {
                    self.shortcut.requested.set(true);
                }
                return;
            }
        }
        if pressed {
            if let Some(code) = special_key_code(key) {
                self.input.borrow_mut().push(
                    GraphicsInputEvent::Special(code),
                    keyboard_message_is_repeat(),
                );
            }
        }
    }
}

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[derive(Default)]
struct FrameCoalescer {
    interval: Option<Duration>,
    next_monitor_check: Option<Instant>,
    last_submit: Option<Instant>,
    pending: bool,
    pixels: Vec<u32>,
}

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
impl FrameCoalescer {
    fn within_interval(&self, now: Instant) -> bool {
        self.last_submit
            .zip(self.interval)
            .is_some_and(|(last, interval)| now.saturating_duration_since(last) < interval)
    }

    fn update_interval(&mut self, now: Instant, read_interval: impl FnOnce() -> Option<Duration>) {
        if self.next_monitor_check.is_none_or(|next| now >= next) {
            self.interval = read_interval();
            self.next_monitor_check = Some(now + Duration::from_secs(1));
        }
    }

    fn defer(&mut self, graphics: &Graphics) {
        if graphics.buffer_dirty() || !self.pending {
            // The live canvas can change before the event pump next presents.
            let pixels = graphics.buffer();
            if self.pixels.len() == pixels.len() {
                self.pixels.copy_from_slice(pixels);
            } else {
                self.pixels.clear();
                self.pixels.extend_from_slice(pixels);
            }
        }
        self.pending = true;
    }
}

pub struct GraphicsWindow {
    // Cursor callback removal/restoration must happen while the HWND is alive.
    #[cfg(windows)]
    cursor: cursor_windows::CursorController,
    // The presenter's separate connection must be dropped before the window.
    #[cfg(target_os = "linux")]
    linux_presenter: Option<linux_present::LinuxPresenter>,
    #[cfg(target_os = "linux")]
    linux_blit_pending: bool,
    #[cfg(target_os = "linux")]
    pointer_confinement: confinement_linux::State,
    // Restore the wire converters before minifb closes their X11 display.
    #[cfg(target_os = "linux")]
    input_repeat_filter: Option<input_repeat_linux::InputRepeatFilter>,
    #[cfg(windows)]
    dxgi: Option<dxgi::Presenter>,
    window: Window,
    // minifb can retain this buffer if it has to paint a deferred frame with GDI.
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    coalescer: FrameCoalescer,
    width: usize,
    height: usize,
    mouse: MouseSnapshot,
    wheel_events: Vec<MouseWheelEvent>,
    mouse_cursor_visible: bool,
    pointer_confinement_suspended: bool,
    // Whether the optional native request is armed, including a refused grab.
    pointer_confinement_requested: bool,
    pointer_confinement_failed: bool,
    input: SharedGraphicsInput,
    ctrl_c_down: bool,
    fullscreen: FullscreenController,
    fullscreen_requested: bool,
    presentation_dirty: bool,
    last_physical_size: (usize, usize),
    fullscreen_shortcut: Rc<FullscreenShortcut>,
}

#[derive(Debug, Clone, Default)]
pub struct MouseSnapshot {
    pub x: i32,
    pub y: i32,
    pub left: bool,
    pub right: bool,
    pub event: String,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MouseWheelEvent {
    pub x: i32,
    pub y: i32,
    pub delta: f64,
}

#[derive(Clone, Copy, Debug, Default)]
struct CtrlCState {
    foreground: bool,
    down: bool,
}

impl fmt::Debug for GraphicsWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphicsWindow")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("open", &self.window.is_open())
            .finish()
    }
}

impl GraphicsWindow {
    pub fn new(graphics: &Graphics) -> BasicResult<Self> {
        #[cfg(windows)]
        Self::validate_windows_frame(graphics)?;
        let mut window = Window::new(
            "AVL BASIC Graphics",
            graphics.width,
            graphics.height,
            WindowOptions {
                // Windowed presentation stays at its MODE size. Native
                // fullscreen transitions may still resize it programmatically.
                resize: false,
                scale_mode: ScaleMode::AspectRatioStretch,
                ..WindowOptions::default()
            },
        )
        .map_err(|err| BasicError::new(ErrorCode::Unsupported).with_detail(err.to_string()))?;
        set_embedded_window_icon(&mut window);
        // BASIC drawing commands already decide when to present (`FRAME` or
        // immediate mode). A minifb-side FPS cap here would sleep on every
        // event/buffer update and make PLOT-heavy programs unusably slow.
        window.set_target_fps(0);
        let input = SharedGraphicsInput::default();
        let fullscreen_shortcut = Rc::new(FullscreenShortcut::default());
        window.set_input_callback(Box::new(GraphicsInputCallback {
            input: input.clone(),
            shortcut: fullscreen_shortcut.clone(),
        }));
        let mut graphics_window = Self {
            #[cfg(windows)]
            cursor: cursor_windows::CursorController::new(&window)
                .map_err(|message| BasicError::new(ErrorCode::Unsupported).with_detail(message))?,
            #[cfg(target_os = "linux")]
            linux_presenter: None,
            #[cfg(target_os = "linux")]
            linux_blit_pending: true,
            #[cfg(target_os = "linux")]
            pointer_confinement: confinement_linux::State::default(),
            #[cfg(target_os = "linux")]
            input_repeat_filter: input_repeat_linux::InputRepeatFilter::new(&window),
            #[cfg(windows)]
            dxgi: dxgi::Presenter::new(&window, (graphics.width, graphics.height)).ok(),
            window,
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            coalescer: FrameCoalescer::default(),
            width: graphics.width,
            height: graphics.height,
            mouse: MouseSnapshot::default(),
            wheel_events: Vec::new(),
            mouse_cursor_visible: true,
            pointer_confinement_suspended: false,
            pointer_confinement_requested: false,
            pointer_confinement_failed: false,
            input,
            ctrl_c_down: false,
            fullscreen: FullscreenController::default(),
            fullscreen_requested: false,
            presentation_dirty: true,
            last_physical_size: (graphics.width, graphics.height),
            fullscreen_shortcut,
        };
        graphics_window.blit(graphics, false)?;
        graphics_window.clear_transient_input();
        Ok(graphics_window)
    }

    pub fn matches_size(&self, graphics: &Graphics) -> bool {
        self.width == graphics.width && self.height == graphics.height
    }

    /// Preserve the normal placement when MODE replaces the native window.
    pub(crate) fn position_for_recreation(&self) -> Option<(isize, isize)> {
        if !self.window.is_open() {
            return None;
        }
        self.fullscreen.windowed_position(&self.window)
    }

    pub(crate) fn restore_position(&mut self, position: (isize, isize)) -> BasicResult<()> {
        FullscreenController::set_position(&self.window, position)
            .map_err(|message| BasicError::new(ErrorCode::Unsupported).with_detail(message))?;
        self.poll_native_events();
        Ok(())
    }

    /// Select presentation without changing the logical drawing surface.
    pub fn set_fullscreen(&mut self, enabled: bool) -> BasicResult<()> {
        self.apply_fullscreen_transition(enabled)?;
        self.fullscreen_requested = enabled;
        Ok(())
    }

    pub fn fullscreen_requested(&self) -> bool {
        self.fullscreen_requested
    }

    /// Inherit a presentation preference without covering a debugger or console.
    pub(crate) fn set_fullscreen_request(&mut self, enabled: bool) {
        self.fullscreen_requested = enabled;
    }

    /// Resume the selected presentation after temporarily revealing the console.
    pub fn resume_fullscreen(&mut self) -> BasicResult<()> {
        if self.is_fullscreen() != self.fullscreen_requested {
            self.apply_fullscreen_transition(self.fullscreen_requested)?;
        }
        Ok(())
    }

    fn apply_fullscreen_transition(&mut self, enabled: bool) -> BasicResult<()> {
        self.release_pointer_confinement();
        // Process pending native events before changing window styles or size.
        self.poll_native_events();
        self.fullscreen
            .set(&self.window, enabled)
            .map_err(|message| BasicError::new(ErrorCode::Unsupported).with_detail(message))?;
        self.presentation_dirty = true;
        self.poll_native_events();
        self.last_physical_size = self.window.get_size();
        #[cfg(windows)]
        self.cursor.refresh();
        self.update_pointer_confinement();
        Ok(())
    }

    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen.is_fullscreen()
    }

    pub fn physical_size(&self) -> (usize, usize) {
        self.window.get_size()
    }

    pub(crate) fn presentation_needs_refresh(&self) -> bool {
        // A console-side event pump must remain responsive if AppKit has
        // stopped supplying drawable textures to an inactive window.
        #[cfg(target_os = "macos")]
        if !self.window.is_active() {
            return false;
        }
        // A pending frame already holds the pixels to use on repaint.
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.coalescer.pending {
            return false;
        }
        self.presentation_dirty || self.physical_size() != self.last_physical_size
    }

    pub(crate) fn focus_console_before_close(&mut self) {
        #[cfg(target_os = "macos")]
        self.window.restore_console_focus();
        #[cfg(not(target_os = "macos"))]
        focus_console_window(Some(self));
    }

    pub fn is_active(&mut self) -> bool {
        self.window.is_active()
    }

    pub fn set_title(&mut self, title: &str) {
        self.poll_native_events();
        self.window.set_title(title);
    }

    pub fn presentation_viewport(&self) -> Option<PresentationViewport> {
        PresentationViewport::fit((self.width, self.height), self.physical_size())
    }

    pub fn suspend_fullscreen_for_console(&mut self) {
        self.suspend_pointer_confinement_for_console();
        if self.is_fullscreen() {
            // Keep the requested presentation so the next explicit graphics
            // operation can restore it; passive event pumping must not do so.
            if let Err(error) = self.apply_fullscreen_transition(false) {
                eprintln!("Fullscreen: {error}");
            }
        }
    }

    /// Apply a debugger's pending selection without requesting keyboard focus.
    fn resume_fullscreen_for_console(&mut self) {
        if let Err(error) = self.resume_fullscreen() {
            eprintln!("Fullscreen: {error}");
        }
    }

    fn blit(&mut self, graphics: &Graphics, synchronized: bool) -> BasicResult<()> {
        #[cfg(windows)]
        if self.present_dxgi(graphics, false, ())? {
            return Ok(());
        }
        #[cfg(windows)]
        Self::validate_windows_frame(graphics)?;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let now = Instant::now();
        Self::blit_with_minifb(
            &mut self.window,
            graphics.buffer(),
            graphics.width,
            graphics.height,
            synchronized,
        )?;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            self.coalescer.last_submit = (!synchronized).then_some(now);
        }
        #[cfg(target_os = "linux")]
        {
            self.linux_blit_pending = true;
        }
        Ok(())
    }

    fn blit_with_minifb(
        window: &mut Window,
        pixels: &[u32],
        width: usize,
        height: usize,
        _synchronized: bool,
    ) -> BasicResult<()> {
        #[cfg(target_os = "macos")]
        let result = window.update_with_buffer_display_sync(pixels, width, height, _synchronized);
        #[cfg(not(target_os = "macos"))]
        let result = window.update_with_buffer(pixels, width, height);
        result.map_err(|err| BasicError::new(ErrorCode::Unsupported).with_detail(err.to_string()))
    }

    #[cfg(windows)]
    fn validate_windows_frame(graphics: &Graphics) -> BasicResult<()> {
        let (width, height) = (graphics.width, graphics.height);
        if graphics.buffer().is_empty()
            || height > i32::MAX as usize
            || width > (u32::MAX as usize) / size_of::<u32>()
            || width.checked_mul(height) != Some(graphics.buffer().len())
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok(())
    }

    #[cfg(windows)]
    fn present_dxgi(
        &mut self,
        graphics: &Graphics,
        sync: bool,
        wait: impl crate::interpreter::profile::FrameWait,
    ) -> BasicResult<bool> {
        let frame = dxgi::Frame::new(graphics)?;
        let Some(presenter) = &mut self.dxgi else {
            return Ok(false);
        };
        let size = self.window.get_size();
        let started_at = Instant::now();
        if presenter.present(frame, size, sync, wait).is_err() {
            // Remove the flip surface before repainting the original window through GDI.
            self.dxgi = None;
            self.presentation_dirty = true;
            return Ok(false);
        }
        if size.0 != 0 && size.1 != 0 {
            self.coalescer.last_submit = Some(started_at);
        }
        self.window.update();
        Ok(true)
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    pub(crate) fn present_bare_frame(&mut self, graphics: &Graphics) -> BasicResult<MouseSnapshot> {
        #[cfg(windows)]
        if self.dxgi.is_none() {
            return self.present(graphics);
        }
        let now = Instant::now();
        #[cfg(windows)]
        self.coalescer.update_interval(now, || {
            monitor_refresh::interval(self.window.get_window_handle())
        });
        #[cfg(target_os = "macos")]
        self.coalescer
            .update_interval(now, || fullscreen::refresh_interval(&self.window));
        #[cfg(target_os = "linux")]
        self.coalescer
            .update_interval(now, || monitor_refresh_linux::interval(&self.window));
        if self.window.is_open()
            && !self.presentation_needs_refresh()
            && (graphics.buffer_dirty() || self.coalescer.pending)
            && self.coalescer.within_interval(now)
        {
            self.coalescer.defer(graphics);
            return Ok(self.pump_events());
        }
        self.present_frame(graphics, false)
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    pub(crate) fn present_bare_frame(&mut self, graphics: &Graphics) -> BasicResult<MouseSnapshot> {
        self.present(graphics)
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    pub(crate) fn has_pending_frame(&self) -> bool {
        self.coalescer.pending
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    pub(crate) fn present_pending_frame(&mut self, force: bool) -> BasicResult<bool> {
        if !self.coalescer.pending || !self.window.is_open() {
            return Ok(false);
        }
        let now = Instant::now();
        if !force && self.coalescer.within_interval(now) {
            return Ok(false);
        }
        let size = self.window.get_size();
        if size.0 == 0 || size.1 == 0 {
            return Ok(false);
        }
        #[cfg(target_os = "macos")]
        if !fullscreen::can_present(&self.window) {
            return Ok(false);
        }

        self.blit_pending_frame(size, now)?;
        #[cfg(windows)]
        {
            self.coalescer.pending = false;
        }
        #[cfg(target_os = "macos")]
        {
            // AppKit can process a minimize event inside the Metal update.
            self.coalescer.pending = !fullscreen::can_present(&self.window);
        }
        self.presentation_dirty = self.window.get_size() != size;
        #[cfg(target_os = "linux")]
        {
            // ConfigureNotify can replace the XImage during minifb's update.
            self.coalescer.pending = self.presentation_dirty;
        }
        self.last_physical_size = size;
        Ok(true)
    }

    #[cfg(windows)]
    fn blit_pending_frame(&mut self, size: (usize, usize), now: Instant) -> BasicResult<()> {
        let pixels = &self.coalescer.pixels;
        let frame = dxgi::Frame::from_pixels(pixels, (self.width, self.height))?;
        if self
            .dxgi
            .as_mut()
            .is_some_and(|presenter| presenter.present(frame, size, false, ()).is_ok())
        {
            self.coalescer.last_submit = Some(now);
        } else {
            self.dxgi = None;
            self.window
                .update_with_buffer(pixels, self.width, self.height)
                .map_err(|err| {
                    BasicError::new(ErrorCode::Unsupported).with_detail(err.to_string())
                })?;
        }
        Ok(())
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn blit_pending_frame(&mut self, _size: (usize, usize), now: Instant) -> BasicResult<()> {
        Self::blit_with_minifb(
            &mut self.window,
            &self.coalescer.pixels,
            self.width,
            self.height,
            false,
        )?;
        self.coalescer.last_submit = Some(now);
        #[cfg(target_os = "linux")]
        {
            self.linux_blit_pending = true;
        }
        self.capture_wheel();
        Ok(())
    }

    pub fn present(&mut self, graphics: &Graphics) -> BasicResult<MouseSnapshot> {
        let result = self.present_frame(graphics, false);
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            self.coalescer.last_submit = None;
        }
        result
    }

    fn present_frame(
        &mut self,
        graphics: &Graphics,
        synchronized: bool,
    ) -> BasicResult<MouseSnapshot> {
        if !self.window.is_open() {
            return Ok(self.mouse.clone());
        }
        let physical_size = self.window.get_size();
        self.presentation_dirty |= physical_size != self.last_physical_size;
        #[cfg(target_os = "macos")]
        if !synchronized
            && (graphics.buffer_dirty() || self.coalescer.pending)
            && !fullscreen::can_present(&self.window)
        {
            self.coalescer.defer(graphics);
            return Ok(self.pump_events());
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        let pending = std::mem::take(&mut self.coalescer.pending);
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        let pending = false;
        if synchronized || graphics.buffer_dirty() || self.presentation_dirty || pending {
            self.blit(graphics, synchronized)?;
            #[cfg(target_os = "macos")]
            if !synchronized && !fullscreen::can_present(&self.window) {
                self.coalescer.defer(graphics);
            }
            self.capture_wheel();
            // X11 processes ConfigureNotify after blitting. A resize during
            // that update replaces its image, so the next pump must repaint.
            self.presentation_dirty = self.window.get_size() != physical_size;
            self.last_physical_size = physical_size;
        } else {
            self.poll_native_events();
        }
        self.update_keyboard();
        Ok(self.update_mouse())
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn prepare_sync(&mut self) -> BasicResult<()> {
        if self.linux_blit_pending {
            // The old XPutImage and new Present use different connections.
            // Drain the former only after a real blit, never on steady frames.
            linux_present::sync_minifb(&self.window)
                .map_err(|message| BasicError::new(ErrorCode::Unsupported).with_detail(message))?;
            self.linux_blit_pending = false;
        }
        if self.linux_presenter.is_none() {
            self.linux_presenter = Some(
                linux_present::LinuxPresenter::new(&self.window).map_err(|message| {
                    BasicError::new(ErrorCode::Unsupported).with_detail(message)
                })?,
            );
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn disable_sync(&mut self) {
        self.linux_presenter = None;
        self.presentation_dirty = true;
    }

    /// Deliver the framebuffer through synchronized X11 Present.
    /// Only an explicit FRAME uses this path. Polling input never waits here.
    #[cfg(target_os = "linux")]
    pub(crate) fn present_synchronized(
        &mut self,
        graphics: &Graphics,
        wait: impl crate::interpreter::profile::FrameWait,
    ) -> BasicResult<MouseSnapshot> {
        self.poll_native_events();
        if !self.window.is_open() {
            return Ok(self.mouse.clone());
        }
        self.prepare_sync()?;
        let physical_size = self.window.get_size();
        let result = self.linux_presenter.as_mut().unwrap().present(
            graphics.buffer(),
            (graphics.width, graphics.height),
            physical_size,
            wait,
        );
        match result {
            Ok(()) => (),
            Err(message) => {
                // An outstanding pixmap may still belong to the server. Close
                // our connection rather than ever reusing it after a timeout.
                self.disable_sync();
                return Err(BasicError::new(ErrorCode::Unsupported).with_detail(message));
            }
        }
        self.coalescer.pending = false;
        self.coalescer.last_submit = None;
        self.poll_native_events();
        self.presentation_dirty = self.window.get_size() != physical_size;
        self.last_physical_size = physical_size;
        self.update_keyboard();
        Ok(self.update_mouse())
    }

    #[cfg(windows)]
    pub(crate) fn prepare_sync(&mut self) -> BasicResult<()> {
        if self.dxgi.is_some() {
            return Ok(());
        }
        sync_windows::prepare()
            .map_err(|message| BasicError::new(ErrorCode::Unsupported).with_detail(message))
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn disable_sync(&mut self) {}

    #[cfg(windows)]
    pub(crate) fn present_synchronized(
        &mut self,
        graphics: &Graphics,
        wait: impl crate::interpreter::profile::FrameWait,
    ) -> BasicResult<MouseSnapshot> {
        if !self.window.is_open() {
            return Ok(self.mouse.clone());
        }
        let physical_size = self.window.get_size();
        if self.present_dxgi(graphics, true, wait)? {
            self.coalescer.pending = false;
            self.coalescer.last_submit = None;
            self.capture_wheel();
            self.presentation_dirty = self.window.get_size() != physical_size;
            self.last_physical_size = physical_size;
            self.update_keyboard();
            return Ok(self.update_mouse());
        }
        let mouse = self.present(graphics)?;
        sync_windows::wait(&self.window, wait)
            .map_err(|message| BasicError::new(ErrorCode::Unsupported).with_detail(message))?;
        Ok(mouse)
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn prepare_sync(&mut self) -> BasicResult<()> {
        if self.window.supports_display_sync() {
            Ok(())
        } else {
            Err(BasicError::new(ErrorCode::Unsupported)
                .with_detail("Metal display synchronization is unavailable"))
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn present_synchronized(
        &mut self,
        graphics: &Graphics,
        _wait: impl crate::interpreter::profile::FrameWait,
    ) -> BasicResult<MouseSnapshot> {
        // Metal acquires the drawable during the blit. A clean framebuffer
        // still needs a submission to participate in display synchronization.
        self.present_frame(graphics, true)
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    pub(crate) fn prepare_sync(&mut self) -> BasicResult<()> {
        Err(BasicError::new(ErrorCode::Unsupported)
            .with_detail("SCREEN SYNC is unavailable on this platform"))
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    pub(crate) fn present_synchronized(
        &mut self,
        _graphics: &Graphics,
        _wait: impl crate::interpreter::profile::FrameWait,
    ) -> BasicResult<MouseSnapshot> {
        self.prepare_sync()?;
        unreachable!()
    }

    pub fn pump_events(&mut self) -> MouseSnapshot {
        if self.window.is_open() {
            self.poll_native_events();
            self.update_keyboard();
        }
        self.update_mouse()
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn pump_events_or_present_pending(&mut self) -> BasicResult<MouseSnapshot> {
        // The minifb blit already pumps events and collects wheel input.
        if self.present_pending_frame(false)? {
            self.update_keyboard();
            Ok(self.update_mouse())
        } else {
            Ok(self.pump_events())
        }
    }

    pub(crate) fn take_wheel_events(&mut self) -> Vec<MouseWheelEvent> {
        std::mem::take(&mut self.wheel_events)
    }

    pub(crate) fn discard_wheel_events(&mut self) {
        self.wheel_events.clear();
        #[cfg(windows)]
        self.cursor.take_wheel_delta();
    }

    fn poll_native_events(&mut self) {
        self.window.update();
        self.capture_wheel();
    }

    pub fn pump_lifecycle(&mut self, graphics: &Graphics) -> BasicResult<bool> {
        if self.window.is_open() {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let submitted = self.present_pending_frame(false)?;
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            let submitted = false;
            if !submitted {
                self.window.update();
            }
            self.update_fullscreen_shortcut();
            self.update_pointer_confinement();
            if self.presentation_needs_refresh() {
                let physical_size = self.window.get_size();
                self.blit(graphics, false)?;
                self.presentation_dirty = self.window.get_size() != physical_size;
                self.last_physical_size = physical_size;
            }
            self.clear_transient_input();
            self.mouse.event.clear();
        }
        Ok(self.window.is_open())
    }

    pub fn set_mouse_cursor_visible(&mut self, visible: bool) -> BasicResult<()> {
        #[cfg(windows)]
        self.cursor
            .set_visible(visible)
            .map_err(|message| BasicError::new(ErrorCode::Unsupported).with_detail(message))?;
        #[cfg(not(windows))]
        if self.mouse_cursor_visible != visible {
            self.window.set_cursor_visibility(visible);
        }
        self.mouse_cursor_visible = visible;
        self.update_pointer_confinement();
        Ok(())
    }

    pub fn mouse_cursor_visible(&self) -> bool {
        self.mouse_cursor_visible
    }

    /// A console/debugger can own interaction even if the graphics window
    /// remains fullscreen on another monitor. Passive event pumps must not
    /// reacquire the pointer until an explicit graphics operation resumes it.
    pub(crate) fn suspend_pointer_confinement_for_console(&mut self) {
        self.pointer_confinement_suspended = true;
        self.release_pointer_confinement();
    }

    pub(crate) fn resume_pointer_confinement_for_graphics(&mut self) {
        if !self.pointer_confinement_suspended {
            return;
        }
        self.pointer_confinement_suspended = false;
        self.update_pointer_confinement();
    }

    fn release_pointer_confinement(&mut self) {
        if !self.pointer_confinement_requested && !self.pointer_confinement_failed {
            return;
        }
        #[cfg(windows)]
        let result = self.cursor.release_confinement();
        #[cfg(target_os = "linux")]
        let result = self.pointer_confinement.release(&self.window);
        #[cfg(not(any(windows, target_os = "linux")))]
        let result: Result<(), String> = Ok(());
        if let Err(message) = result {
            self.report_pointer_confinement_failure(message);
        }
        self.pointer_confinement_requested = false;
    }

    fn report_pointer_confinement_failure(&mut self, message: String) {
        if !self.pointer_confinement_failed {
            eprintln!("Pointer confinement: {message}");
        }
        self.pointer_confinement_failed = true;
    }

    fn update_pointer_confinement(&mut self) {
        let enabled = self.window.is_open()
            && self.is_fullscreen()
            && !self.mouse_cursor_visible
            && !self.pointer_confinement_suspended
            && self.window.is_active();
        if !enabled {
            self.release_pointer_confinement();
            self.pointer_confinement_failed = false;
            return;
        }
        if self.pointer_confinement_failed {
            return;
        }
        // Win32 messages maintain geometry and release/reacquire on focus
        // changes. Do not reinstall that request for every drawing command.
        #[cfg(windows)]
        if self.pointer_confinement_requested {
            return;
        }
        #[cfg(windows)]
        let result = self.cursor.set_confinement((self.width, self.height), true);
        #[cfg(target_os = "linux")]
        let result = {
            let viewport = self.presentation_viewport();
            self.pointer_confinement
                .update(&self.window, viewport, true)
        };
        #[cfg(not(any(windows, target_os = "linux")))]
        let result: Result<(), String> = Ok(());
        if let Err(message) = result {
            self.report_pointer_confinement_failure(message);
            self.release_pointer_confinement();
        } else {
            self.pointer_confinement_requested = true;
        }
    }

    pub fn focus(&mut self) {
        // Process pending native events before activation and paint messages.
        self.poll_native_events();
        #[cfg(target_os = "macos")]
        fullscreen::focus(&self.window);
        #[cfg(not(target_os = "macos"))]
        focus_window_handle(self.window.get_window_handle());
        self.update_pointer_confinement();
    }

    fn clear_key_queue(&mut self) {
        self.input.borrow_mut().clear();
    }

    pub fn consume_pause_key(&mut self) -> bool {
        if self.input.borrow().events.is_empty() {
            return false;
        }
        self.clear_key_queue();
        true
    }

    pub fn clear_transient_input(&mut self) {
        self.clear_key_queue();
        self.fullscreen_shortcut.alt_keys.set(0);
        self.fullscreen_shortcut.enter_down.set(false);
        self.fullscreen_shortcut.requested.set(false);
        if self.window.is_open() {
            self.window.update();
            self.ctrl_c_down = self.ctrl_c_state().down;
        }
        self.discard_wheel_events();
        self.clear_key_queue();
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn settle_keyboard_before_console_focus(&mut self) {
        while self.window.is_open() {
            // Keep dispatching messages while the graphics window still owns
            // the focus, so every key-down seen by minifb also gets its key-up.
            self.window.update();
            self.clear_key_queue();

            #[cfg(windows)]
            let foreground = self.window.is_open() && self.ctrl_c_state().foreground;
            #[cfg(target_os = "linux")]
            let foreground = self.window.is_open() && self.window.is_active();
            if !foreground || self.window.get_keys().is_empty() {
                break;
            }

            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        self.clear_key_queue();
        self.ctrl_c_down = self.ctrl_c_state().down;
    }

    pub fn take_key_char(&mut self) -> Option<char> {
        self.input
            .borrow_mut()
            .take_press()
            .map(|event| match event {
                GraphicsInputEvent::Character(character) => character,
                GraphicsInputEvent::Special(code) => char::from(code),
            })
    }

    pub fn take_input_event(&mut self) -> Option<GraphicsInputEvent> {
        self.input.borrow_mut().take_event()
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn allow_key_repeats(&self) -> Option<impl Drop> {
        let enabled = self.input_repeat_filter.as_ref()?.allow_repeat();
        let previous = enabled.replace(true);
        Some(LinuxEditorRepeat { enabled, previous })
    }

    pub fn key_down_code(&self, code: u8) -> bool {
        let Some(key) = code_to_key(code) else {
            return false;
        };
        self.window.is_key_down(key)
    }

    pub fn is_open(&self) -> bool {
        self.window.is_open()
    }

    fn mouse_canvas_point(&self) -> Option<(i32, i32)> {
        self.window
            .get_unscaled_mouse_pos(MouseMode::Pass)
            .and_then(|point| {
                let viewport = self.presentation_viewport()?;
                let pixel = viewport.canvas_pixel(point, (self.width, self.height));
                #[cfg(windows)]
                if pixel.is_none() {
                    // A relative packet at a DPI-scaled clip boundary can
                    // virtualize to -1/width. Retry from the physical pointer;
                    // keep the ordinary mapping and real margins unchanged.
                    return self
                        .cursor
                        .canonical_client_pointer()
                        .and_then(|point| viewport.canvas_pixel(point, (self.width, self.height)));
                }
                pixel
            })
            .map(|(x, y)| (x, self.height as i32 - 1 - y))
    }

    fn capture_wheel(&mut self) {
        #[cfg(windows)]
        let delta = self.cursor.take_wheel_delta();
        #[cfg(not(windows))]
        let delta = self.window.get_scroll_wheel().map_or(0.0, |(_, y)| {
            // minifb's X11 backend reports both the press and release of a
            // wheel button. Either half can arrive in a separate update.
            #[cfg(target_os = "linux")]
            let y = y * 0.5;
            f64::from(y)
        });
        if delta.is_finite() && delta != 0.0 && self.window.is_open() {
            if let Some((x, y)) = self.mouse_canvas_point() {
                self.wheel_events.push(MouseWheelEvent { x, y, delta });
            }
        }
    }

    fn update_mouse(&mut self) -> MouseSnapshot {
        let previous = self.mouse.clone();
        let point = self.mouse_canvas_point();
        if let Some((x, y)) = point {
            self.mouse.x = x;
            self.mouse.y = y;
        } else {
            self.mouse.x = -1;
            self.mouse.y = -1;
        }
        self.mouse.left = point.is_some() && self.window.get_mouse_down(MouseButton::Left);
        self.mouse.right = point.is_some() && self.window.get_mouse_down(MouseButton::Right);
        let moved = self.mouse.x != previous.x || self.mouse.y != previous.y;
        self.mouse.event = if self.mouse.left && !previous.left {
            "LEFTDOWN".to_string()
        } else if !self.mouse.left && previous.left {
            "LEFTUP".to_string()
        } else if self.mouse.right && !previous.right {
            "RIGHTDOWN".to_string()
        } else if !self.mouse.right && previous.right {
            "RIGHTUP".to_string()
        } else if moved && self.mouse.left {
            "LEFTDRAG".to_string()
        } else if moved && self.mouse.right {
            "RIGHTDRAG".to_string()
        } else if moved {
            "MOVE".to_string()
        } else {
            String::new()
        };
        self.mouse.clone()
    }

    fn update_fullscreen_shortcut(&mut self) -> bool {
        // Capture the edge in InputCallback, rather than polling the final key
        // state: a complete press/release can arrive in one minifb update.
        let requested = self.fullscreen_shortcut.requested.replace(false);
        #[cfg(windows)]
        let maximize_requested = self.cursor.take_maximize_request();
        #[cfg(not(windows))]
        let maximize_requested = false;
        let active = self.window.is_active();
        if !active {
            // Alt-up may have gone to another app after Alt+Tab. Do not keep
            // suppressing ordinary Enter when this window becomes active again.
            self.fullscreen_shortcut.alt_keys.set(0);
            self.fullscreen_shortcut.enter_down.set(false);
        }
        if maximize_requested || (requested && active) {
            // A native maximize command explicitly requests ON, including when
            // activation is still queued. It wins over a coincident toggle.
            let enabled = maximize_requested || !self.is_fullscreen();
            if let Err(error) = self.set_fullscreen(enabled) {
                eprintln!("Fullscreen: {error}");
            }
        }
        // Only Alt+Enter consumes Enter. A title-bar action must not swallow a
        // normal Enter key that happens to arrive during the same update.
        requested && active
    }

    fn update_keyboard(&mut self) {
        self.update_fullscreen_shortcut();
        self.update_pointer_confinement();
        if self.update_ctrl_c_state() {
            self.clear_key_queue();
            return;
        }
        if self.ctrl_down() && !self.alt_down() && self.window.is_key_pressed(Key::C, KeyRepeat::No)
        {
            console::request_interrupt();
            self.clear_key_queue();
        }
    }

    fn update_ctrl_c_state(&mut self) -> bool {
        let state = self.ctrl_c_state();
        if !state.foreground {
            self.ctrl_c_down = state.down;
            return false;
        }
        let pressed = state.down && !self.ctrl_c_down;
        self.ctrl_c_down = state.down;
        if pressed {
            console::request_interrupt();
        }
        pressed
    }

    #[cfg(windows)]
    fn ctrl_c_state(&self) -> CtrlCState {
        #[link(name = "user32")]
        extern "system" {
            fn GetAsyncKeyState(v_key: i32) -> i16;
            fn GetForegroundWindow() -> *mut c_void;
        }

        const VK_CONTROL: i32 = 0x11;
        const VK_LCONTROL: i32 = 0xA2;
        const VK_RCONTROL: i32 = 0xA3;
        const VK_MENU: i32 = 0x12;
        const VK_C: i32 = 0x43;

        unsafe {
            let c = GetAsyncKeyState(VK_C) as u16;
            let ctrl = GetAsyncKeyState(VK_CONTROL) as u16;
            let left_ctrl = GetAsyncKeyState(VK_LCONTROL) as u16;
            let right_ctrl = GetAsyncKeyState(VK_RCONTROL) as u16;
            let alt = GetAsyncKeyState(VK_MENU) as u16;

            CtrlCState {
                foreground: GetForegroundWindow() == self.window.get_window_handle(),
                // Windows can report AltGr as Ctrl+Alt on layouts that use it.
                down: c & 0x8000 != 0
                    && (ctrl | left_ctrl | right_ctrl) & 0x8000 != 0
                    && alt & 0x8000 == 0,
            }
        }
    }

    #[cfg(not(windows))]
    fn ctrl_c_state(&self) -> CtrlCState {
        CtrlCState {
            foreground: true,
            down: self.ctrl_down() && !self.alt_down() && self.window.is_key_down(Key::C),
        }
    }

    fn ctrl_down(&self) -> bool {
        self.window.is_key_down(Key::LeftCtrl) || self.window.is_key_down(Key::RightCtrl)
    }

    fn alt_down(&self) -> bool {
        callback_native_alt_down()
            || self.window.is_key_down(Key::LeftAlt)
            || self.window.is_key_down(Key::RightAlt)
    }
}

impl Drop for GraphicsWindow {
    fn drop(&mut self) {
        self.release_pointer_confinement();
        #[cfg(windows)]
        self.cursor.release();
        #[cfg(target_os = "macos")]
        if !self.mouse_cursor_visible {
            self.window.set_cursor_visibility(true);
        }
        // Release the desktop presentation without resizing a Metal view
        // that is about to be destroyed.
        #[cfg(target_os = "macos")]
        self.fullscreen.restore_desktop_on_close();
        #[cfg(not(target_os = "macos"))]
        if self.window.is_open() && self.fullscreen.is_fullscreen() {
            self.window.update();
            let _ = self.fullscreen.set(&self.window, false);
        }
        #[cfg(target_os = "linux")]
        if let Err(error) = self.fullscreen.release_emulation(&self.window) {
            eprintln!("Fullscreen emulation cleanup: {error}");
        }
    }
}

#[cfg(windows)]
fn set_embedded_window_icon(window: &mut Window) {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
        fn LoadImageW(
            instance: *mut c_void,
            name: *const u16,
            image_type: u32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> *mut c_void;
        fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    const ICON_RESOURCE_ID: usize = 1;
    const IMAGE_ICON: u32 = 1;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;
    const SM_CXSMICON: i32 = 49;
    const SM_CYSMICON: i32 = 50;

    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let hwnd = window.get_window_handle();
        if instance.is_null() || hwnd.is_null() {
            return;
        }
        let resource = ICON_RESOURCE_ID as *const u16;
        let small = LoadImageW(
            instance,
            resource,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            0,
        );
        if !small.is_null() {
            let _ = SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small as isize);
        }
        let big = LoadImageW(
            instance,
            resource,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            0,
        );
        if !big.is_null() {
            let _ = SendMessageW(hwnd, WM_SETICON, ICON_BIG, big as isize);
        }
    }
}

#[cfg(target_os = "linux")]
fn set_embedded_window_icon(window: &mut Window) {
    let Some(argb) = embedded_linux_window_icon_argb() else {
        return;
    };
    if let Ok(icon) = Icon::try_from(argb.as_slice()) {
        window.set_icon(icon);
    }
}

#[cfg(target_os = "linux")]
fn embedded_linux_window_icon_argb() -> Option<Vec<u64>> {
    const ICONS: [&[u8]; 3] = [
        include_bytes!("../assets/linux/hicolor/32x32/apps/avl-basic.png"),
        include_bytes!("../assets/linux/hicolor/64x64/apps/avl-basic.png"),
        include_bytes!("../assets/linux/hicolor/128x128/apps/avl-basic.png"),
    ];
    let mut argb = Vec::new();
    for icon in ICONS {
        argb.extend(png_window_icon_argb(icon)?);
    }
    Some(argb)
}

#[cfg(target_os = "linux")]
fn png_window_icon_argb(png_bytes: &[u8]) -> Option<Vec<u64>> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut decoded = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut decoded).ok()?;
    let pixels = &decoded[..info.buffer_size()];
    let width = usize::try_from(info.width).ok()?;
    let height = usize::try_from(info.height).ok()?;
    if width == 0 || height == 0 {
        return None;
    }

    let pixel_count = width.checked_mul(height)?;
    let mut argb = Vec::with_capacity(pixel_count.checked_add(2)?);
    argb.push(width as u64);
    argb.push(height as u64);
    for index in 0..pixel_count {
        argb.push(png_pixel_to_argb(pixels, info.color_type, index)?);
    }
    Some(argb)
}

#[cfg(target_os = "linux")]
fn png_pixel_to_argb(pixels: &[u8], color_type: png::ColorType, index: usize) -> Option<u64> {
    let (red, green, blue, alpha) = match color_type {
        png::ColorType::Rgba => {
            let start = index.checked_mul(4)?;
            (
                *pixels.get(start)?,
                *pixels.get(start + 1)?,
                *pixels.get(start + 2)?,
                *pixels.get(start + 3)?,
            )
        }
        png::ColorType::Rgb => {
            let start = index.checked_mul(3)?;
            (
                *pixels.get(start)?,
                *pixels.get(start + 1)?,
                *pixels.get(start + 2)?,
                255,
            )
        }
        png::ColorType::GrayscaleAlpha => {
            let start = index.checked_mul(2)?;
            let gray = *pixels.get(start)?;
            (gray, gray, gray, *pixels.get(start + 1)?)
        }
        png::ColorType::Grayscale => {
            let gray = *pixels.get(index)?;
            (gray, gray, gray, 255)
        }
        png::ColorType::Indexed => return None,
    };
    Some(((alpha as u64) << 24) | ((red as u64) << 16) | ((green as u64) << 8) | blue as u64)
}

#[cfg(target_os = "macos")]
fn set_embedded_window_icon(_window: &mut Window) {
    use objc2::rc::{autoreleasepool, Allocated, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, MainThreadMarker};
    use std::ffi::c_void;
    use std::sync::Once;

    const ICON: &[u8] = include_bytes!("../assets/avl-basic.png");
    static SET_ICON: Once = Once::new();

    if MainThreadMarker::new().is_none() {
        return;
    }

    // minifb initializes NSApplication when the first window opens.
    SET_ICON.call_once(|| {
        autoreleasepool(|_| unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let data: Retained<AnyObject> = msg_send![
                class!(NSData),
                dataWithBytes: ICON.as_ptr().cast::<c_void>(),
                length: ICON.len()
            ];
            let image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
            let image: Option<Retained<AnyObject>> = msg_send![image, initWithData: &*data];
            if let Some(image) = image {
                let () = msg_send![app, setApplicationIconImage: &*image];
            }
        });
    });
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn set_embedded_window_icon(_window: &mut Window) {}

fn special_key_code(key: Key) -> Option<u8> {
    match key {
        Key::Enter | Key::NumPadEnter => Some(ENTER),
        Key::Left => Some(LEFT),
        Key::Right => Some(RIGHT),
        Key::Up => Some(UP),
        Key::Down => Some(DOWN),
        Key::Home => Some(HOME),
        Key::End => Some(END),
        Key::PageUp => Some(PAGE_UP),
        Key::PageDown => Some(PAGE_DOWN),
        Key::Insert => Some(INSERT),
        Key::Delete => Some(DELETE),
        Key::Tab => Some(TAB),
        Key::Backspace => Some(BACKSPACE),
        Key::Escape => Some(ESCAPE),
        Key::F1 => function_key_code(1),
        Key::F2 => function_key_code(2),
        Key::F3 => function_key_code(3),
        Key::F4 => function_key_code(4),
        Key::F5 => function_key_code(5),
        Key::F6 => function_key_code(6),
        Key::F7 => function_key_code(7),
        Key::F8 => function_key_code(8),
        Key::F9 => function_key_code(9),
        Key::F10 => function_key_code(10),
        Key::F11 => function_key_code(11),
        Key::F12 => function_key_code(12),
        _ => None,
    }
}

fn code_to_key(code: u8) -> Option<Key> {
    match code {
        b'a' | b'A' => Some(Key::A),
        b'b' | b'B' => Some(Key::B),
        b'c' | b'C' => Some(Key::C),
        b'd' | b'D' => Some(Key::D),
        b'e' | b'E' => Some(Key::E),
        b'f' | b'F' => Some(Key::F),
        b'g' | b'G' => Some(Key::G),
        b'h' | b'H' => Some(Key::H),
        b'i' | b'I' => Some(Key::I),
        b'j' | b'J' => Some(Key::J),
        b'k' | b'K' => Some(Key::K),
        b'l' | b'L' => Some(Key::L),
        b'm' | b'M' => Some(Key::M),
        b'n' | b'N' => Some(Key::N),
        b'o' | b'O' => Some(Key::O),
        b'p' | b'P' => Some(Key::P),
        b'q' | b'Q' => Some(Key::Q),
        b'r' | b'R' => Some(Key::R),
        b's' | b'S' => Some(Key::S),
        b't' | b'T' => Some(Key::T),
        b'u' | b'U' => Some(Key::U),
        b'v' | b'V' => Some(Key::V),
        b'w' | b'W' => Some(Key::W),
        b'x' | b'X' => Some(Key::X),
        b'y' | b'Y' => Some(Key::Y),
        b'z' | b'Z' => Some(Key::Z),
        b'0' => Some(Key::Key0),
        b'1' => Some(Key::Key1),
        b'2' => Some(Key::Key2),
        b'3' => Some(Key::Key3),
        b'4' => Some(Key::Key4),
        b'5' => Some(Key::Key5),
        b'6' => Some(Key::Key6),
        b'7' => Some(Key::Key7),
        b'8' => Some(Key::Key8),
        b'9' => Some(Key::Key9),
        b' ' => Some(Key::Space),
        ENTER => Some(Key::Enter),
        LEFT => Some(Key::Left),
        RIGHT => Some(Key::Right),
        UP => Some(Key::Up),
        DOWN => Some(Key::Down),
        HOME => Some(Key::Home),
        END => Some(Key::End),
        PAGE_UP => Some(Key::PageUp),
        PAGE_DOWN => Some(Key::PageDown),
        INSERT => Some(Key::Insert),
        DELETE => Some(Key::Delete),
        TAB => Some(Key::Tab),
        BACKSPACE => Some(Key::Backspace),
        ESCAPE => Some(Key::Escape),
        F1 => Some(Key::F1),
        code @ F1..=F12 => match code - F1 + 1 {
            2 => Some(Key::F2),
            3 => Some(Key::F3),
            4 => Some(Key::F4),
            5 => Some(Key::F5),
            6 => Some(Key::F6),
            7 => Some(Key::F7),
            8 => Some(Key::F8),
            9 => Some(Key::F9),
            10 => Some(Key::F10),
            11 => Some(Key::F11),
            12 => Some(Key::F12),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(windows)]
pub fn focus_console_window(graphics_window: Option<&mut GraphicsWindow>) {
    focus_console_window_impl(graphics_window, false);
}

#[cfg(windows)]
fn focus_console_window_impl(graphics_window: Option<&mut GraphicsWindow>, for_debugger: bool) {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleWindow() -> *mut c_void;
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetAncestor(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        fn GetClassNameW(hwnd: *mut c_void, class_name: *mut u16, max_count: i32) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn IsWindow(hwnd: *mut c_void) -> i32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
    }

    let console_window = unsafe { GetConsoleWindow() };
    let mut class_name = [0u16; 64];
    let class_len = unsafe {
        GetClassNameW(
            console_window,
            class_name.as_mut_ptr(),
            class_name.len() as i32,
        )
    };
    let class_name = &class_name[..class_len.max(0) as usize];
    const GA_ROOTOWNER: u32 = 3;
    let owner = unsafe { GetAncestor(console_window, GA_ROOTOWNER) };
    let visible_owner = (!owner.is_null()
        && unsafe { IsWindow(owner) != 0 && IsWindowVisible(owner) != 0 })
    .then_some(owner);
    // Resolve the visible host even if it already owns focus: skipping
    // activation must not make us lose its monitor identity.
    let target = console_activation_target(
        console_window,
        class_name,
        visible_owner,
        std::ptr::null_mut(),
    );
    if let Some(window) = graphics_window {
        window.suspend_pointer_confinement_for_console();
        // Settle keys before changing presentation or focus. Then read the
        // current monitor positions, since waiting for key-up can take time.
        window.settle_keyboard_before_console_focus();
        let keep_fullscreen = target.is_some_and(|target| {
            console_monitor_windows::console_is_separate(window.window.get_window_handle(), target)
        });
        if !keep_fullscreen {
            window.suspend_fullscreen_for_console();
        } else if for_debugger {
            window.resume_fullscreen_for_console();
        }
    }
    if let Some(target) = target {
        if target != unsafe { GetForegroundWindow() } {
            focus_window_handle(target);
        }
    }
}

#[cfg(windows)]
pub fn focus_console_window_for_debugger(graphics_window: Option<&mut GraphicsWindow>) {
    focus_console_window_impl(graphics_window, true);
}

#[cfg(any(windows, test))]
fn console_activation_target(
    console_window: *mut c_void,
    class_name: &[u16],
    visible_owner: Option<*mut c_void>,
    foreground: *mut c_void,
) -> Option<*mut c_void> {
    if console_window.is_null() {
        return None;
    }
    // A pseudoconsole's HWND is an internal helper, not the visible terminal.
    // Keep classic consoles and unresolved hosts on their existing path.
    let target = if class_name
        .iter()
        .copied()
        .eq("PseudoConsoleWindow".encode_utf16())
    {
        visible_owner
            .filter(|owner| !owner.is_null())
            .unwrap_or(console_window)
    } else {
        console_window
    };
    (target != foreground).then_some(target)
}

#[cfg(windows)]
fn focus_window_handle(hwnd: *mut c_void) {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
        fn BringWindowToTop(hwnd: *mut c_void) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, process_id: *mut u32) -> u32;
        fn SetActiveWindow(hwnd: *mut c_void) -> *mut c_void;
        fn SetFocus(hwnd: *mut c_void) -> *mut c_void;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn ShowWindow(hwnd: *mut c_void, cmd_show: i32) -> i32;
    }

    unsafe {
        if hwnd.is_null() {
            return;
        }

        let current_thread = GetCurrentThreadId();
        let foreground = GetForegroundWindow();
        let foreground_thread = if foreground.is_null() {
            0
        } else {
            GetWindowThreadProcessId(foreground, std::ptr::null_mut())
        };
        let attached = foreground_thread != 0
            && foreground_thread != current_thread
            && AttachThreadInput(current_thread, foreground_thread, 1) != 0;

        const SW_SHOW: i32 = 5;
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(hwnd);

        if attached {
            let _ = AttachThreadInput(current_thread, foreground_thread, 0);
        }
    }
}

#[cfg(not(windows))]
pub fn focus_console_window(graphics_window: Option<&mut GraphicsWindow>) {
    if let Some(window) = graphics_window {
        window.suspend_pointer_confinement_for_console();
        #[cfg(target_os = "linux")]
        console_monitor_linux::focus_console(window, false);
        #[cfg(not(target_os = "linux"))]
        window.suspend_fullscreen_for_console();
        #[cfg(target_os = "macos")]
        window.window.restore_console_focus();
    }
}

#[cfg(not(windows))]
pub fn focus_console_window_for_debugger(graphics_window: Option<&mut GraphicsWindow>) {
    #[cfg(target_os = "linux")]
    if let Some(window) = graphics_window {
        window.suspend_pointer_confinement_for_console();
        console_monitor_linux::focus_console(window, true);
    }
    #[cfg(not(target_os = "linux"))]
    focus_console_window(graphics_window);
}

#[cfg(not(any(windows, target_os = "macos")))]
fn focus_window_handle(_hwnd: *mut std::ffi::c_void) {}

#[cfg(test)]
mod tests {
    use super::{
        code_to_key, console_activation_target, special_key_code, GraphicsInputCallback,
        GraphicsInputEvent, PresentationViewport, SharedGraphicsInput, ENTER, LEFT,
    };
    use minifb::{InputCallback, Key};
    use std::ffi::c_void;

    #[test]
    fn fullscreen_viewport_preserves_aspect_and_maps_only_the_canvas() {
        let old = PresentationViewport::fit((640, 480), (1920, 1080)).unwrap();
        assert_eq!(
            old,
            PresentationViewport {
                x: 240,
                y: 0,
                width: 1440,
                height: 1080
            }
        );
        assert_eq!(old.canvas_pixel((239.0, 540.0), (640, 480)), None);
        assert_eq!(old.canvas_pixel((1680.0, 540.0), (640, 480)), None);
        assert_eq!(old.canvas_pixel((240.0, 0.0), (640, 480)), Some((0, 0)));
        assert_eq!(
            old.canvas_pixel((960.0, 540.0), (640, 480)),
            Some((320, 240))
        );
        assert_eq!(
            old.canvas_pixel((1679.0, 1079.0), (640, 480)),
            Some((639, 479))
        );
        let wide = PresentationViewport::fit((960, 540), (1920, 1080)).unwrap();
        assert_eq!(
            wide,
            PresentationViewport {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080
            }
        );
        assert_eq!(wide.canvas_pixel((1.0, 1.0), (960, 540)), Some((0, 0)));
        assert_eq!(wide.canvas_pixel((2.0, 2.0), (960, 540)), Some((1, 1)));
        assert_eq!(
            wide.canvas_pixel((1919.0, 1079.0), (960, 540)),
            Some((959, 539))
        );
    }

    #[test]
    fn presentation_viewport_handles_minimization_odd_sizes_and_letterboxing() {
        assert_eq!(PresentationViewport::fit((960, 540), (0, 0)), None);
        let wide = PresentationViewport::fit((960, 540), (800, 600)).unwrap();
        assert_eq!(
            wide,
            PresentationViewport {
                x: 0,
                y: 75,
                width: 800,
                height: 450
            }
        );
        assert_eq!(wide.canvas_pixel((400.0, 74.0), (960, 540)), None);
        assert_eq!(wide.canvas_pixel((400.0, 525.0), (960, 540)), None);
        assert_eq!(
            wide.canvas_pixel((400.0, 300.0), (960, 540)),
            Some((480, 270))
        );
        let odd = PresentationViewport::fit((640, 480), (1001, 701)).unwrap();
        assert!(odd.x * 2 + odd.width <= 1001);
        assert!(odd.y * 2 + odd.height <= 701);
        assert_eq!(odd.canvas_pixel((f32::NAN, 1.0), (640, 480)), None);
        assert_eq!(odd.canvas_pixel((-1.0, 1.0), (640, 480)), None);
    }

    /// Exercises the real Win32 window contract. Run explicitly on an unlocked
    /// desktop; ordinary unit-test runs must not open or minimize windows.
    #[cfg(windows)]
    #[test]
    #[ignore = "opens a Windows graphics window and changes its presentation"]
    fn fixed_window_policy_survives_fullscreen_and_minimize() {
        use super::GraphicsWindow;
        use crate::graphics::Graphics;
        use std::mem::size_of;
        use std::time::{Duration, Instant};

        #[repr(C)]
        #[derive(Default)]
        struct Rect {
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
        }

        #[repr(C)]
        #[derive(Default)]
        struct MonitorInfo {
            size: u32,
            monitor: Rect,
            work: Rect,
            flags: u32,
        }

        #[link(name = "user32")]
        extern "system" {
            fn GetWindowLongPtrW(window: *mut c_void, index: i32) -> isize;
            fn ShowWindow(window: *mut c_void, command: i32) -> i32;
            fn IsIconic(window: *mut c_void) -> i32;
            fn IsZoomed(window: *mut c_void) -> i32;
            fn SendMessageW(
                window: *mut c_void,
                message: u32,
                wparam: usize,
                lparam: isize,
            ) -> isize;
            fn MonitorFromWindow(window: *mut c_void, flags: u32) -> *mut c_void;
            fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
        }

        const GWL_STYLE: i32 = -16;
        const WS_THICKFRAME: isize = 0x0004_0000;
        const WS_MINIMIZEBOX: isize = 0x0002_0000;
        const WS_MAXIMIZEBOX: isize = 0x0001_0000;
        const SW_MINIMIZE: i32 = 6;
        const SW_RESTORE: i32 = 9;
        const MONITOR_DEFAULTTONEAREST: u32 = 2;

        fn wait_until(window: &mut GraphicsWindow, condition: impl Fn(&GraphicsWindow) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                window.window.update();
                if condition(window) {
                    return;
                }
                assert!(window.window.is_open(), "the test window was closed");
                assert!(Instant::now() < deadline, "window transition timed out");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        let mut graphics = Graphics::default();
        graphics.set_mode(960).unwrap();
        graphics.set_paper_rgb(11, 23, 47).unwrap();
        graphics.clg();
        graphics
            .circle(480.0, 270.0, 100.0, Some(0xff8040), false)
            .unwrap();
        let original_pixels = graphics.buffer().to_vec();
        let original_capture = graphics.capture_screen();
        let mut window = GraphicsWindow::new(&graphics).unwrap();
        assert!(!window.fullscreen_requested());
        window.set_fullscreen_request(true);
        assert!(window.fullscreen_requested());
        assert!(
            !window.is_fullscreen(),
            "inheriting a preference changed presentation"
        );
        window.set_fullscreen_request(false);
        window.set_title("AVL fixed-window policy verification");
        window.present(&graphics).unwrap();
        let handle = window.window.get_window_handle();
        let original_size = window.physical_size();
        let original_style = unsafe { GetWindowLongPtrW(handle, GWL_STYLE) };
        assert_eq!(original_style & WS_THICKFRAME, 0, "manual resize enabled");
        assert_ne!(
            original_style & WS_MAXIMIZEBOX,
            0,
            "fullscreen button unavailable"
        );
        assert_ne!(original_style & WS_MINIMIZEBOX, 0, "minimize unavailable");

        let mut monitor_info = MonitorInfo {
            size: size_of::<MonitorInfo>() as u32,
            ..MonitorInfo::default()
        };
        let monitor = unsafe { MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST) };
        assert!(!monitor.is_null());
        assert_ne!(unsafe { GetMonitorInfoW(monitor, &mut monitor_info) }, 0);
        let fullscreen_size = (
            (monitor_info.monitor.right - monitor_info.monitor.left) as usize,
            (monitor_info.monitor.bottom - monitor_info.monitor.top) as usize,
        );

        let original_position = window.position_for_recreation();
        for _ in 0..2 {
            // Exercise the native title-bar command, including its reserved
            // low bits and duplicate delivery. It must queue ON without letting
            // Windows maximize first or re-entering fullscreen from WNDPROC.
            unsafe {
                SendMessageW(handle, 0x0112, 0xf033, 0);
                SendMessageW(handle, 0x0112, 0xf030, 0);
            }
            assert!(
                !window.is_fullscreen(),
                "native callback changed presentation"
            );
            assert_eq!(unsafe { IsZoomed(handle) }, 0);
            assert_eq!(window.physical_size(), original_size);
            assert_eq!(window.position_for_recreation(), original_position);
            assert!(window.matches_size(&graphics));
            assert!(window
                .input
                .borrow()
                .events
                .iter()
                .all(|(event, _)| !matches!(event, GraphicsInputEvent::Special(ENTER))));
            assert!(
                !window.update_fullscreen_shortcut(),
                "a maximize command consumed an ordinary Enter key"
            );
            wait_until(&mut window, |w| w.physical_size() == fullscreen_size);
            assert!(window.is_fullscreen());
            assert!(window.fullscreen_requested());
            window.present(&graphics).unwrap();
            assert_eq!(graphics.buffer(), original_pixels.as_slice());
            assert_eq!(graphics.capture_screen(), original_capture);

            // Maximize is an explicit ON request, not a toggle. A duplicate
            // arriving while fullscreen wins over a simultaneous Alt+Enter.
            window.fullscreen_shortcut.requested.set(true);
            unsafe { SendMessageW(handle, 0x0112, 0xf030, 0) };
            let active = window.window.is_active();
            assert_eq!(window.update_fullscreen_shortcut(), active);
            assert!(window.is_fullscreen());
            assert!(window.fullscreen_requested());

            window.suspend_fullscreen_for_console();
            wait_until(&mut window, |w| w.physical_size() == original_size);
            assert!(!window.is_fullscreen());
            assert!(window.fullscreen_requested());
            window.pump_events();
            assert!(
                !window.is_fullscreen(),
                "passive pumping resumed fullscreen"
            );
            window.resume_fullscreen().unwrap();
            wait_until(&mut window, |w| w.physical_size() == fullscreen_size);
            assert!(window.is_fullscreen());
            assert!(window.fullscreen_requested());

            window.set_fullscreen(false).unwrap();
            wait_until(&mut window, |w| w.physical_size() == original_size);
            assert!(!window.is_fullscreen());
            assert!(!window.fullscreen_requested());
            assert_eq!(window.position_for_recreation(), original_position);
            window.resume_fullscreen().unwrap();
            assert!(!window.is_fullscreen(), "explicit OFF was not retained");
            assert_eq!(
                unsafe { GetWindowLongPtrW(handle, GWL_STYLE) },
                original_style,
                "fullscreen did not restore the fixed-size window style"
            );
            assert_eq!(graphics.buffer(), original_pixels.as_slice());
            assert_eq!(graphics.capture_screen(), original_capture);
        }

        // Read actual native state, rather than assuming the minimize style bit
        // alone guarantees that minimizing and restoring still work.
        window.window.update();
        unsafe { ShowWindow(handle, SW_MINIMIZE) };
        wait_until(&mut window, |_| unsafe { IsIconic(handle) != 0 });
        unsafe { ShowWindow(handle, SW_RESTORE) };
        wait_until(&mut window, |w| unsafe {
            IsIconic(handle) == 0 && w.physical_size() == original_size
        });
        window.present(&graphics).unwrap();
        assert_eq!(
            unsafe { GetWindowLongPtrW(handle, GWL_STYLE) },
            original_style
        );
        assert_eq!(graphics.buffer(), original_pixels.as_slice());
        assert_eq!(graphics.capture_screen(), original_capture);
    }

    #[test]
    fn fullscreen_shortcut_does_not_leak_enter_into_graphical_input() {
        let input = SharedGraphicsInput::default();
        let mut callback = GraphicsInputCallback {
            input: input.clone(),
            shortcut: Default::default(),
        };
        callback.set_key_state(Key::LeftAlt, true);
        callback.set_key_state(Key::Enter, true);
        callback.add_char('\r' as u32);
        callback.set_key_state(Key::Enter, false);
        callback.set_key_state(Key::LeftAlt, false);
        assert!(input.borrow().events.is_empty());
        assert!(callback.shortcut.requested.get());
        assert!(!callback.shortcut.enter_down.get());
        callback.set_key_state(Key::Enter, true);
        callback.add_char('\r' as u32);
        assert_eq!(
            input
                .borrow()
                .events
                .iter()
                .map(|&(event, _)| event)
                .collect::<Vec<_>>(),
            vec![GraphicsInputEvent::Special(ENTER)]
        );
    }

    #[cfg(target_os = "linux")]
    use super::embedded_linux_window_icon_argb;

    #[test]
    fn console_focus_resolves_only_a_pseudoconsole_owner() {
        let console = 1usize as *mut c_void;
        let host = 2usize as *mut c_void;
        let other = 3usize as *mut c_void;
        for (class, owner, expected) in [
            ("ConsoleWindowClass", Some(host), console),
            ("PseudoConsoleWindow", Some(host), host),
            ("PseudoConsoleWindow", None, console),
            ("PseudoConsoleWindow", Some(std::ptr::null_mut()), console),
            ("PseudoConsoleWindow", Some(console), console),
            ("", Some(host), console),
        ] {
            let class = class.encode_utf16().collect::<Vec<_>>();
            assert_eq!(
                console_activation_target(console, &class, owner, other),
                Some(expected)
            );
        }
    }

    #[test]
    fn console_focus_skips_only_the_exact_active_target() {
        let console = 1usize as *mut c_void;
        let host = 2usize as *mut c_void;
        let other = 3usize as *mut c_void;
        let pseudo = "PseudoConsoleWindow".encode_utf16().collect::<Vec<_>>();
        let classic = "ConsoleWindowClass".encode_utf16().collect::<Vec<_>>();
        assert_eq!(
            console_activation_target(console, &pseudo, Some(host), host),
            None
        );
        assert_eq!(
            console_activation_target(console, &classic, None, console),
            None
        );
        assert_eq!(
            console_activation_target(console, &pseudo, Some(host), other),
            Some(host)
        );
        assert_eq!(
            console_activation_target(console, &pseudo, Some(host), console),
            Some(host)
        );
        assert_eq!(
            console_activation_target(std::ptr::null_mut(), &pseudo, Some(host), other),
            None
        );
    }

    #[test]
    fn gui_arrow_codes_match_python_keydown_values() {
        assert_eq!(special_key_code(Key::Left), Some(28));
        assert_eq!(special_key_code(Key::Right), Some(29));
        assert_eq!(special_key_code(Key::Up), Some(30));
        assert_eq!(special_key_code(Key::Down), Some(31));
        assert_eq!(special_key_code(Key::F1), Some(128));
        assert_eq!(special_key_code(Key::F12), Some(139));
        assert_eq!(code_to_key(28), Some(Key::Left));
        assert_eq!(code_to_key(29), Some(Key::Right));
        assert_eq!(code_to_key(30), Some(Key::Up));
        assert_eq!(code_to_key(31), Some(Key::Down));
        assert_eq!(code_to_key(128), Some(Key::F1));
        assert_eq!(code_to_key(139), Some(Key::F12));
    }

    #[test]
    fn graphical_input_callback_preserves_unicode_and_edit_event_order() {
        let input = SharedGraphicsInput::default();
        let mut callback = GraphicsInputCallback {
            input: input.clone(),
            shortcut: Default::default(),
        };

        // These are the physical keys on Windows with the Spanish layout.
        callback.set_key_state(Key::RightBracket, true);
        callback.add_char('+' as u32);
        callback.set_key_state(Key::RightBracket, false);
        callback.set_key_state(Key::Left, true);
        callback.set_key_state(Key::Slash, true);
        callback.add_char('-' as u32);
        callback.add_char('ñ' as u32);
        callback.add_char('á' as u32);
        callback.set_key_state(Key::Enter, true);
        callback.add_char('\r' as u32);

        assert_eq!(
            input
                .borrow()
                .events
                .iter()
                .map(|&(event, _)| event)
                .collect::<Vec<_>>(),
            vec![
                GraphicsInputEvent::Character('+'),
                GraphicsInputEvent::Special(LEFT),
                GraphicsInputEvent::Character('-'),
                GraphicsInputEvent::Character('ñ'),
                GraphicsInputEvent::Character('á'),
                GraphicsInputEvent::Special(ENTER),
            ]
        );
    }

    #[test]
    fn graphical_input_combines_utf16_units_and_clears_partial_text() {
        let input = SharedGraphicsInput::default();
        let mut callback = GraphicsInputCallback {
            input: input.clone(),
            shortcut: Default::default(),
        };

        callback.add_char(0xd83d);
        assert!(input.borrow().events.is_empty());
        callback.add_char(0xde00);
        assert_eq!(
            input.borrow_mut().take_press(),
            Some(GraphicsInputEvent::Character('😀'))
        );
        callback.add_char(0xd83d);
        input.borrow_mut().clear();
        callback.add_char(0xde00);
        assert!(input.borrow().events.is_empty());
    }

    #[test]
    fn graphical_inkey_consumes_new_presses_and_the_editor_can_read_repeats() {
        use super::GraphicsInputQueue;

        let mut input = GraphicsInputQueue::default();
        let plus = GraphicsInputEvent::Character('+');
        let left = GraphicsInputEvent::Special(LEFT);
        input.push_text('+' as u32, false);
        input.push_text('+' as u32, true);
        input.push_text('+' as u32, false);
        input.push(left, false);
        input.push(left, true);
        assert_eq!(input.take_press(), Some(plus));
        assert_eq!(input.take_press(), Some(plus));
        assert_eq!(input.take_press(), Some(left));
        assert_eq!(input.take_press(), None);

        input.push_text('+' as u32, true);
        input.push(left, true);
        assert_eq!(input.take_event(), Some(plus));
        assert_eq!(input.take_event(), Some(left));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn embedded_linux_icon_contains_all_x11_sizes() {
        let argb = embedded_linux_window_icon_argb()
            .expect("the embedded Linux icons must be valid PNG files");
        let mut offset = 0;
        for size in [32usize, 64, 128] {
            assert_eq!(&argb[offset..offset + 2], &[size as u64, size as u64]);
            let pixels = &argb[offset + 2..offset + 2 + size * size];
            assert!(pixels.iter().any(|pixel| pixel >> 24 != 0));
            offset += 2 + size * size;
        }
        assert_eq!(offset, argb.len());
    }
}
