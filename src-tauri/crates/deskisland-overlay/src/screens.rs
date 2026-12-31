use crate::model::{Display, Placement};
use std::mem::size_of;
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
            Gdi::{
                ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
            },
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                EnumWindows, GetClassNameW, GetClientRect, GetShellWindow, GetWindowLongW,
                GetWindowRect, IsIconic, IsWindowVisible, GWL_EXSTYLE, MONITORINFOF_PRIMARY,
                WS_EX_TOOLWINDOW,
            },
        },
    },
};

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub display: Display,
    pub bounds: RECT,
    pub placement: Placement,
}

pub fn connected() -> Vec<Screen> {
    let mut screens: Vec<Screen> = Vec::new();
    // EnumDisplayMonitors is synchronous. The callback only borrows our vector during this call.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_screen),
            LPARAM(std::ptr::from_mut(&mut screens) as isize),
        );
    }
    screens.sort_by_key(|screen| {
        (
            !screen.display.primary,
            screen.bounds.left,
            screen.bounds.top,
        )
    });
    screens
}

unsafe extern "system" fn collect_screen(
    handle: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) }.as_bool() {
        return true.into();
    }
    let mut dpi = 96;
    let mut vertical_dpi = 96;
    let _ = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical_dpi) };
    let monitors = unsafe { &mut *(data.0 as *mut Vec<Screen>) };
    let device = String::from_utf16_lossy(&info.szDevice);
    let id = device.trim_end_matches('\0').to_owned();
    let number = id.strip_prefix(r"\\.\DISPLAY").unwrap_or(&id);
    let bounds = info.monitorInfo.rcMonitor;
    let work = info.monitorInfo.rcWork;
    let primary = info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0;
    let label = format!(
        "显示器 {number} · {} × {}{}",
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        if primary { "（主屏幕）" } else { "" }
    );
    monitors.push(Screen {
        display: Display { id, label, primary },
        bounds,
        placement: Placement {
            center_x: work.left + (work.right - work.left) / 2,
            top: work.top,
            width: work.right - work.left,
            dpi,
        },
    });
    true.into()
}

impl Screen {
    pub fn fullscreen(&self) -> bool {
        self.coverage().fullscreen
    }

    /// 观察紧凑浮层的中心。屏幕中央的聊天小窗不应让全屏视频顶部重新出现浮层。
    pub fn coverage(&self) -> Coverage {
        let mut probe = FullscreenProbe {
            bounds: self.bounds,
            coverage: Coverage {
                anchor: POINT {
                    x: self.placement.center_x,
                    y: self.placement.top + (26 * self.placement.dpi / 96) as i32,
                },
                window: None,
                fullscreen: false,
            },
        };
        // Find the front window on this display, even when another monitor has focus.
        unsafe {
            let _ = EnumWindows(
                Some(check_window),
                LPARAM(std::ptr::from_mut(&mut probe) as isize),
            );
        }
        probe.coverage
    }
}

#[derive(Clone, Copy)]
pub struct Coverage {
    anchor: POINT,
    /// 仅用于和后续 Windows 事件的来源匹配，窗口可能已销毁。
    pub window: Option<isize>,
    pub fullscreen: bool,
}

impl Coverage {
    pub fn contains_anchor(&self, frame: RECT) -> bool {
        frame.left <= self.anchor.x
            && self.anchor.x < frame.right
            && frame.top <= self.anchor.y
            && self.anchor.y < frame.bottom
    }
}

struct FullscreenProbe {
    bounds: RECT,
    coverage: Coverage,
}

impl FullscreenProbe {
    fn record(&mut self, window: isize, rect: RECT) {
        let screen = self.bounds;
        self.coverage.window = Some(window);
        self.coverage.fullscreen = rect.left <= screen.left
            && rect.right >= screen.right
            && rect.top <= screen.top
            && rect.bottom >= screen.bottom;
    }
}

unsafe extern "system" fn check_window(window: HWND, data: LPARAM) -> BOOL {
    unsafe {
        if !IsWindowVisible(window).as_bool()
            || IsIconic(window).as_bool()
            || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
            || window == GetShellWindow()
        {
            return true.into();
        }
        let probe = &mut *(data.0 as *mut FullscreenProbe);
        // 用外框确定哪扇窗口在最前（包括标题栏），仅用客户区判断是否全屏。
        let mut frame = RECT::default();
        if GetWindowRect(window, &mut frame).is_err() || !probe.coverage.contains_anchor(frame) {
            return true.into();
        }
        let mut rect = RECT::default();
        let mut origin = POINT::default();
        if GetClientRect(window, &mut rect).is_err()
            || !ClientToScreen(window, &mut origin).as_bool()
        {
            return true.into();
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return true.into();
        }
        let mut class = [0; 64];
        let length = GetClassNameW(window, &mut class);
        let name = String::from_utf16_lossy(&class[..length as usize]);
        if matches!(
            name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return true.into();
        }
        let client = RECT {
            left: origin.x,
            top: origin.y,
            right: origin.x + rect.right,
            bottom: origin.y + rect.bottom,
        };
        probe.record(window.0 as isize, client);
        false.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_maximized_work_area_is_not_a_fullscreen_client() {
        let bounds = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let mut probe = FullscreenProbe {
            bounds,
            coverage: Coverage {
                anchor: POINT { x: -960, y: 26 },
                window: None,
                fullscreen: false,
            },
        };
        assert!(!probe.coverage.contains_anchor(RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080
        }));
        assert!(!probe.coverage.contains_anchor(RECT {
            left: -1200,
            top: 300,
            right: -720,
            bottom: 780
        }));
        assert!(probe.coverage.contains_anchor(bounds));
        probe.record(
            1,
            RECT {
                bottom: 1032,
                ..bounds
            },
        );
        assert!(!probe.coverage.fullscreen);
        assert_eq!(probe.coverage.window, Some(1));
        probe.record(2, bounds);
        assert!(probe.coverage.fullscreen);
        assert_eq!(probe.coverage.window, Some(2));
    }

    #[test]
    #[ignore = "requires an interactive Windows session"]
    fn report_desktop_geometry() {
        let monitors = connected();
        assert!(!monitors.is_empty());
        assert!(monitors[0].display.primary);
        for monitor in monitors {
            assert!(monitor.placement.width > 0);
            println!(
                "{} @ {} DPI, fullscreen={}",
                monitor.display.label,
                monitor.placement.dpi,
                monitor.fullscreen()
            );
        }
    }
}
