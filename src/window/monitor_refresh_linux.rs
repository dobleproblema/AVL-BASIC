use minifb::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::Duration;
use x11rb::protocol::randr::{ConnectionExt as RandrExt, ModeFlag, ModeInfo, SetConfig};
use x11rb::protocol::xproto::{ConnectionExt, Rectangle};
use x11rb::rust_connection::RustConnection;

/// Nominal interval of the active RandR output containing most of the canvas.
pub(super) fn interval(window: &Window) -> Option<Duration> {
    let id = match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok()?,
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => return None,
    };
    // Keep the probe independent of minifb's event connection. A stale XID or
    // missing extension can then be treated as an unknown refresh rate.
    let (conn, _) = RustConnection::connect(None).ok()?;
    let version = conn.randr_query_version(1, 3).ok()?.reply().ok()?;
    if (version.major_version, version.minor_version) < (1, 3) {
        return None;
    }
    let geometry = conn.get_geometry(id).ok()?.reply().ok()?;
    let position = conn
        .translate_coordinates(id, geometry.root, 0, 0)
        .ok()?
        .reply()
        .ok()?;
    if !position.same_screen {
        return None;
    }
    let canvas = Rectangle {
        x: position.dst_x,
        y: position.dst_y,
        width: geometry.width,
        height: geometry.height,
    };

    let resources = conn
        .randr_get_screen_resources_current(geometry.root)
        .ok()?
        .reply()
        .ok()?;
    let mut best = (0, None);
    for crtc in resources.crtcs {
        let output = conn
            .randr_get_crtc_info(crtc, resources.config_timestamp)
            .ok()?
            .reply()
            .ok()?;
        if output.status != SetConfig::SUCCESS {
            return None;
        }
        if output.mode == 0 || output.outputs.is_empty() {
            continue;
        }
        let area = overlap(
            canvas,
            Rectangle {
                x: output.x,
                y: output.y,
                width: output.width,
                height: output.height,
            },
        );
        if area > best.0 {
            best = (area, Some(output.mode));
        } else if area == best.0 {
            best.1 = None;
        }
    }
    let id = best.1?;
    let mode = resources.modes.iter().find(|mode| mode.id == id)?;
    mode_interval(mode)
}

fn overlap(a: Rectangle, b: Rectangle) -> i64 {
    let overlap_axis = |a: i16, a_size: u16, b: i16, b_size: u16| {
        let (a, b) = (i64::from(a), i64::from(b));
        ((a + i64::from(a_size)).min(b + i64::from(b_size)) - a.max(b)).max(0)
    };
    overlap_axis(a.x, a.width, b.x, b.width) * overlap_axis(a.y, a.height, b.y, b.height)
}

fn mode_interval(mode: &ModeInfo) -> Option<Duration> {
    let mut lines = f64::from(mode.vtotal);
    if mode.mode_flags.contains(ModeFlag::INTERLACE) {
        lines /= 2.0;
    }
    if mode.mode_flags.contains(ModeFlag::DOUBLE_SCAN) {
        lines *= 2.0;
    }
    let hz = f64::from(mode.dot_clock) / (f64::from(mode.htotal) * lines);
    (hz.is_finite() && hz > 1.0).then(|| Duration::from_secs_f64(hz.recip()))
}
