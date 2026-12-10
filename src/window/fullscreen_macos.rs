use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send, MainThreadMarker};
use objc2_foundation::{NSPoint, NSRect};
use std::ptr;
use std::time::Duration;

// NSWindowStyleMaskBorderless and NSNormalWindowLevel.
const BORDERLESS: usize = 0;
const NORMAL_LEVEL: isize = 0;
// This combination lets the system reveal the menu bar and Dock at screen
// edges. AppKit only applies it while AVL BASIC is the active application.
const AUTO_HIDE_DOCK_AND_MENU: usize = (1 << 0) | (1 << 2);
const WINDOW_OCCLUSION_VISIBLE: usize = 1 << 1;

struct WindowedState {
    frame: NSRect,
    style: usize,
    level: isize,
    movable: Bool,
    presentation_options: usize,
}

#[derive(Default)]
pub(super) struct Controller {
    windowed: Option<WindowedState>,
}

fn native_window(window: &minifb::Window) -> Option<&AnyObject> {
    MainThreadMarker::new()?;
    // On macOS minifb's opaque handle is its OSXWindow (an NSWindow).
    // minifb owns it for the duration of this borrow.
    unsafe { window.get_window_handle().cast::<AnyObject>().as_ref() }
}

pub(in crate::window) fn refresh_interval(window: &minifb::Window) -> Option<Duration> {
    let window = native_window(window)?;
    let screen: *mut AnyObject = unsafe { msg_send![window, screen] };
    let screen = unsafe { screen.as_ref() }?;
    let fps: isize = unsafe { msg_send![screen, maximumFramesPerSecond] };
    Duration::from_secs(1)
        .checked_div(u32::try_from(fps).ok()?)
        .filter(|interval| !interval.is_zero())
}

pub(in crate::window) fn can_present(window: &minifb::Window) -> bool {
    if !window.is_open() {
        return false;
    }
    let Some(window) = native_window(window) else {
        return false;
    };
    unsafe {
        let minimized: Bool = msg_send![window, isMiniaturized];
        let occlusion_state: usize = msg_send![window, occlusionState];
        !minimized.as_bool() && occlusion_state & WINDOW_OCCLUSION_VISIBLE != 0
    }
}

pub(in crate::window) fn focus(window: &minifb::Window) {
    if !window.is_open() {
        return;
    }
    if let Some(window) = native_window(window) {
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let () = msg_send![window, makeKeyAndOrderFront: ptr::null::<AnyObject>()];
            let () = msg_send![app, activateIgnoringOtherApps: Bool::YES];
        }
    }
}

impl Controller {
    pub(super) fn is_fullscreen(&self) -> bool {
        self.windowed.is_some()
    }

    pub(super) fn windowed_position(&self, window: &minifb::Window) -> Option<(isize, isize)> {
        let frame = if let Some(state) = self.windowed.as_ref() {
            state.frame
        } else {
            let window = native_window(window)?;
            unsafe { msg_send![window, frame] }
        };
        // Use global AppKit points and the frame's top-left corner, so MODE
        // can replace the window without moving it to another monitor.
        Some((
            frame.origin.x as isize,
            (frame.origin.y + frame.size.height) as isize,
        ))
    }

    pub(super) fn set_position(
        window: &minifb::Window,
        position: (isize, isize),
    ) -> Result<(), String> {
        let window = native_window(window).ok_or("Could not access the macOS graphics window")?;
        let top_left = NSPoint::new(position.0 as f64, position.1 as f64);
        unsafe {
            let () = msg_send![window, setFrameTopLeftPoint: top_left];
        }
        Ok(())
    }

    pub(super) fn restore_desktop_on_close(&mut self) {
        if let Some(state) = self.windowed.take() {
            unsafe {
                let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                let () = msg_send![app, setPresentationOptions: state.presentation_options];
            }
        }
    }

    pub(super) fn set(&mut self, window: &minifb::Window, enabled: bool) -> Result<(), String> {
        if self.is_fullscreen() == enabled {
            return Ok(());
        }
        let open = window.is_open();
        let window = native_window(window).ok_or("Could not access the macOS graphics window")?;
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            if let Some(state) = self.windowed.take() {
                let () = msg_send![app, setPresentationOptions: state.presentation_options];
                if open {
                    let () = msg_send![window, setStyleMask: state.style];
                    let () = msg_send![window, setLevel: state.level];
                    let () = msg_send![window, setMovable: state.movable];
                    // Resize the retained window without drawing as part of the focus handoff.
                    let () = msg_send![window, setFrame: state.frame, display: Bool::NO];
                }
                return Ok(());
            }

            if !open {
                return Err("The macOS graphics window is closed".into());
            }
            let mut screen: *mut AnyObject = msg_send![window, screen];
            if screen.is_null() {
                screen = msg_send![class!(NSScreen), mainScreen];
            }
            if screen.is_null() {
                return Err("No macOS display is available for fullscreen".into());
            }
            let frame: NSRect = msg_send![screen, frame];
            self.windowed = Some(WindowedState {
                frame: msg_send![window, frame],
                style: msg_send![window, styleMask],
                level: msg_send![window, level],
                movable: msg_send![window, isMovable],
                presentation_options: msg_send![app, presentationOptions],
            });
            let () = msg_send![window, setStyleMask: BORDERLESS];
            let () = msg_send![window, setLevel: NORMAL_LEVEL];
            let () = msg_send![window, setMovable: Bool::NO];
            let () = msg_send![app, setPresentationOptions: AUTO_HIDE_DOCK_AND_MENU];
            let () = msg_send![window, setFrame: frame, display: Bool::YES];
        }
        Ok(())
    }
}
