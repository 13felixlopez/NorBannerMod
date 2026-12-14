//! Exclusive zones, as Hyprland gives layer surfaces: each monitor's work
//! area is shrunk by the bar (on its side) and the frame (the other edges),
//! computed from the monitor's rectangle and set directly with
//! `SPI_SETWORKAREA`. Maximized windows, desktop icons and Windows' own
//! panels then stay inside the frame.
//!
//! This used to be four invisible AppBars per monitor, but Explorer kept
//! dropping or moving AppBar reservations on its own (waking, display and
//! DPI changes, other docks). Setting the work area directly leaves nothing
//! to negotiate: the shell follows `WM_DISPLAYCHANGE` and Windows' work-area
//! changes and sets it again when it is lost. The original work area is
//! saved before the first change (see `norbanner_shell::workarea`), so it
//! is put back on exit, or by the watchdog after a crash.

use norbanner_shell::workarea::{self, Reserve};
use windows::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect},
};

/// One monitor's reservation.
#[derive(Default)]
pub struct Exclusive {
    current: Option<(RECT, Reserve)>,
}

impl Exclusive {
    /// Reserves `reserve` (physical pixels) on the edges of `monitor`, or
    /// gives the monitor its own work area back with `None`. `force` sets it
    /// again even when unchanged (after Windows reset it).
    pub fn set(&mut self, monitor: RECT, reserve: Option<Reserve>, force: bool) {
        let Some(reserve) = reserve else {
            if let Some((monitor, _)) = self.current.take() {
                workarea::release(monitor);
            }
            return;
        };
        if !force && self.current == Some((monitor, reserve)) {
            return;
        }
        // The monitor moved or changed size: the old rectangle's saved work
        // area no longer applies.
        if let Some((old, _)) = self.current
            && old != monitor
        {
            workarea::release(old);
        }
        workarea::reserve(monitor, reserve);
        self.current = Some((monitor, reserve));
    }

    /// Whether Windows still keeps the reservation: the monitor's work area
    /// leaves at least the reserved strips free. Windows can reset it on
    /// its own (waking, a display or DPI change, Explorer restarting,
    /// another program), and then desktop icons and maximized windows go
    /// under the bar.
    pub fn holds(&self) -> bool {
        let Some((monitor, reserve)) = self.current else {
            return true;
        };
        // SAFETY: Read-only queries.
        let work = unsafe {
            let handle = MonitorFromRect(&raw const monitor, MONITOR_DEFAULTTONULL);
            if handle.is_invalid() {
                return true;
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(handle, &raw mut info).as_bool() || info.rcMonitor != monitor {
                return true;
            }
            info.rcWork
        };
        holds(monitor, reserve, work)
    }
}

/// Whether `work` leaves `reserve` free along the edges of `monitor`.
fn holds(monitor: RECT, reserve: Reserve, work: RECT) -> bool {
    work.left >= monitor.left + reserve.left
        && work.top >= monitor.top + reserve.top
        && work.right <= monitor.right - reserve.right
        && work.bottom <= monitor.bottom - reserve.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_work_area_no_longer_holds_the_bar() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1366,
            bottom: 768,
        };
        let reserve = Reserve {
            left: 66,
            top: 11,
            right: 11,
            bottom: 11,
        };
        let kept = RECT {
            left: 66,
            top: 11,
            right: 1355,
            bottom: 757,
        };
        assert!(holds(monitor, reserve, kept));
        // Windows' own taskbar strip on top of it is fine.
        assert!(holds(
            monitor,
            reserve,
            RECT {
                bottom: 709,
                ..kept
            }
        ));
        // The whole screen again: icons and windows go under the bar.
        assert!(!holds(monitor, reserve, monitor));
        assert!(!holds(monitor, reserve, RECT { left: 11, ..kept }));
    }
}
