//! Display monitors, ordered left to right.

use std::ptr::{null, null_mut};

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};

use crate::grid::Rect;

#[derive(Clone, Copy)]
pub struct Monitor {
    handle: HMONITOR,
    /// The whole monitor, taskbar included, in physical pixels.
    pub rect: RECT,
    /// The part not covered by the taskbar.
    pub work: RECT,
}

impl Monitor {
    pub fn area(&self) -> Rect {
        let r = self.rect;
        Rect::new(r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64)
    }
}

/// All monitors, left to right, then top to bottom.
pub fn all() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut handles as *mut _ as LPARAM) };
    let mut monitors: Vec<Monitor> = handles.into_iter().filter_map(info).collect();
    monitors.sort_by_key(|m| (m.rect.left, m.rect.top));
    monitors
}

/// Index of the monitor showing `point`, or the nearest one.
pub fn index_at(monitors: &[Monitor], (x, y): (i32, i32)) -> usize {
    let handle = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    monitors.iter().position(|m| m.handle == handle).unwrap_or(0)
}

unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    (*(data as *mut Vec<HMONITOR>)).push(handle);
    1
}

fn info(handle: HMONITOR) -> Option<Monitor> {
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    let ok = unsafe { GetMonitorInfoW(handle, &mut info) } != 0;
    ok.then_some(Monitor { handle, rect: info.rcMonitor, work: info.rcWork })
}
