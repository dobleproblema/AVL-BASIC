use std::ffi::c_void;
use std::mem::size_of;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow, DEVMODEW, ENUM_CURRENT_SETTINGS,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};

/// Nominal refresh interval of the display containing most of the window.
pub(super) fn interval(window: *mut c_void) -> Option<Duration> {
    if window.is_null() {
        return None;
    }

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromWindow(HWND(window), MONITOR_DEFAULTTONEAREST);
        // cbSize tells Win32 to write the extended structure and its device name.
        if !GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()).as_bool()
            || !EnumDisplaySettingsW(
                PCWSTR(info.szDevice.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
            .as_bool()
        {
            return None;
        }
    }

    if mode.dmDisplayFrequency <= 1 {
        return None;
    }
    Duration::from_secs(1)
        .checked_div(mode.dmDisplayFrequency)
        .filter(|interval| !interval.is_zero())
}
