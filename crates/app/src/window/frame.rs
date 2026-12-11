//! Adapted from accshift (MIT), https://github.com/klNuno/accshift
//!
//! The window's frame on Windows: undecorated, the app drawing its own title
//! bar, with the system's shadow, which is turned off before Windows 11:
//!
//! - with the shadow, the client area sits inside a hidden frame: resize
//!   borders left, right and bottom, one pixel per 96 dpi on top, so DWM
//!   draws the shadow and rounds the corners. The top resize band is the
//!   first `SM_CYFRAME` rows of the client area, outside the caption
//!   buttons;
//! - without it, the whole window is client area and its edges resize;
//! - maximized, the client area is the monitor's work area, a pixel short on
//!   the edge of an auto-hidden taskbar so it can still come up;
//! - Snap Layouts: the title bar's maximize button answers `HTMAXBUTTON`, so
//!   Windows 11 opens its flyout there;
//! - a display change or DWM restarting its composition may drop the
//!   window's pixels: [`take_content_lost`] tells the runner, which presents
//!   the whole frame again.
//!
//! winit gives an undecorated window no frame and no resize edges; this
//! takes those messages before its window procedure.

// An HWND is an opaque handle the system validates; nothing here
// dereferences it.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect, MonitorFromWindow,
    ScreenToClient,
};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::Shell::{ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAR, APPBARDATA, SHAppBarMessage};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWLP_WNDPROC, GetClientRect, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT, HTLEFT,
    HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, NCCALCSIZE_PARAMS, PostMessageW, SC_MAXIMIZE, SC_RESTORE,
    SM_CXFRAME, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYFRAME, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WM_DISPLAYCHANGE, WM_DWMCOMPOSITIONCHANGED, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
    WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_SYSCOMMAND, WNDPROC,
};

use super::caption;

/// The first Windows build numbered as Windows 11.
const FIRST_WINDOWS_11_BUILD: u32 = 22000;

/// The window procedure the frame replaced (winit's).
static PREVIOUS: AtomicIsize = AtomicIsize::new(0);
static SHADOW: AtomicBool = AtomicBool::new(false);
/// Set by a message after which the window's pixels may be gone.
static CONTENT_LOST: AtomicBool = AtomicBool::new(false);
/// The pointer is on the maximize button, which Windows owns as non-client.
static MAX_HOVER: AtomicBool = AtomicBool::new(false);
static MAX_PRESSED: AtomicBool = AtomicBool::new(false);
/// Repaints the window when that hover changes: egui sees no pointer there.
static WAKE: OnceLock<egui::Context> = OnceLock::new();

/// The registry's `CurrentBuildNumber`, read once.
fn windows_build() -> Option<u32> {
    static BUILD: OnceLock<Option<u32>> = OnceLock::new();
    *BUILD.get_or_init(|| {
        let mut text = [0u16; 16];
        let mut bytes = std::mem::size_of_val(&text) as u32;
        // SAFETY: REG_SZ into a buffer of `bytes` bytes, which it updates.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                windows_sys::w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
                windows_sys::w!("CurrentBuildNumber"),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                text.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != 0 {
            return None;
        }
        let len = (bytes as usize / 2).min(text.len());
        String::from_utf16_lossy(&text[..len]).trim_end_matches('\0').parse().ok()
    })
}

/// The system shadow (and its border) is drawn: Windows 11, or a build that
/// cannot be read. Windows 10 draws a thick frame instead, so it goes
/// without and the app draws its own edge.
pub fn shadow() -> bool {
    windows_build().is_none_or(|build| build >= FIRST_WINDOWS_11_BUILD)
}

/// The hidden frame around the client area at `dpi`: left, top, right,
/// bottom.
fn insets(dpi: u32) -> [i32; 4] {
    // SAFETY: plain metric lookups.
    let frame = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
    let top = (dpi as f32 / 96.0).round() as i32;
    [frame, top, frame, frame]
}

const EMPTY: RECT = RECT { left: 0, top: 0, right: 0, bottom: 0 };

fn monitor_info(monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR) -> Option<MONITORINFO> {
    if monitor.is_null() {
        return None;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: EMPTY, rcWork: EMPTY, dwFlags: 0 };
    // SAFETY: `info` is a MONITORINFO with its size set.
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info)
}

fn outer_rect(hwnd: HWND) -> Option<RECT> {
    let mut r = EMPTY;
    // SAFETY: live HWND, RECT out.
    (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
}

fn client_width(hwnd: HWND) -> Option<i32> {
    let mut r = EMPTY;
    // SAFETY: live HWND, RECT out.
    (unsafe { GetClientRect(hwnd, &mut r) } != 0).then_some(r.right - r.left)
}

fn dpi(hwnd: HWND) -> u32 {
    // SAFETY: live HWND.
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        dpi => dpi,
    }
}

fn maximized(hwnd: HWND) -> bool {
    // SAFETY: live HWND.
    unsafe { IsZoomed(hwnd) != 0 }
}

/// Puts the frame on `hwnd`, once.
pub fn install(hwnd: HWND, ctx: &egui::Context) {
    let _ = WAKE.set(ctx.clone());
    SHADOW.store(shadow(), Ordering::Relaxed);
    if PREVIOUS.load(Ordering::Relaxed) != 0 {
        return;
    }
    // SAFETY: replaces the procedure of a window this thread owns; the
    // previous one is stored before any message can reach the new one
    // (messages are dispatched on this thread). FRAMECHANGED then runs
    // WM_NCCALCSIZE through it, so the frame applies at once.
    unsafe {
        let previous = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, frame_proc as *const () as isize);
        PREVIOUS.store(previous, Ordering::Relaxed);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Whether a message since the last call may have dropped the window's
/// pixels. Windows does not always ask for a repaint then, and softbuffer
/// validates the whole window on each present, so the tiles a frame did not
/// touch would stay blank.
pub fn take_content_lost() -> bool {
    CONTENT_LOST.swap(false, Ordering::Relaxed)
}

/// The pointer is on the maximize button (Windows 11 shows its Snap Layouts
/// flyout there), drawn as hover.
pub fn maximize_hover() -> bool {
    MAX_HOVER.load(Ordering::Relaxed)
}

fn call_previous(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: PREVIOUS holds the procedure SetWindowLongPtrW returned.
    unsafe {
        let previous: WNDPROC = std::mem::transmute(PREVIOUS.load(Ordering::Relaxed));
        CallWindowProcW(previous, hwnd, msg, wparam, lparam)
    }
}

fn autohide_taskbar(edge: u32) -> bool {
    // SAFETY: an APPBARDATA with its size set; zero is valid for the rest.
    let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, uEdge: edge, ..unsafe { std::mem::zeroed() } };
    // SAFETY: as above.
    unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAR, &mut data) != 0 }
}

/// # Safety
/// `lparam` is the `NCCALCSIZE_PARAMS` of a `WM_NCCALCSIZE` with `wparam`
/// set.
unsafe fn nc_calc_size(hwnd: HWND, lparam: LPARAM) {
    // SAFETY: the caller's contract.
    let params = unsafe { &mut *(lparam as *mut NCCALCSIZE_PARAMS) };
    if maximized(hwnd) {
        // SAFETY: a RECT read by the system.
        let monitor = unsafe { MonitorFromRect(&params.rgrc[0], MONITOR_DEFAULTTONULL) };
        if let Some(info) = monitor_info(monitor) {
            let mut work = info.rcWork;
            if autohide_taskbar(ABE_BOTTOM) {
                work.bottom -= 1;
            }
            if autohide_taskbar(ABE_LEFT) {
                work.left += 1;
            }
            if autohide_taskbar(ABE_TOP) {
                work.top += 1;
            }
            if autohide_taskbar(ABE_RIGHT) {
                work.right -= 1;
            }
            params.rgrc[0] = work;
        }
    } else if SHADOW.load(Ordering::Relaxed) {
        let [left, top, right, bottom] = insets(dpi(hwnd));
        params.rgrc[0].left += left;
        params.rgrc[0].top += top;
        params.rgrc[0].right -= right;
        params.rgrc[0].bottom -= bottom;
    }
}

fn screen_point(lparam: LPARAM) -> POINT {
    POINT { x: (lparam & 0xffff) as u16 as i16 as i32, y: ((lparam >> 16) & 0xffff) as u16 as i16 as i32 }
}

fn client_point(hwnd: HWND, lparam: LPARAM) -> Option<(f64, f64)> {
    let mut p = screen_point(lparam);
    // SAFETY: live HWND, POINT in and out.
    (unsafe { ScreenToClient(hwnd, &mut p) } != 0).then_some((p.x as f64, p.y as f64))
}

/// The resize edge under the pointer, if any.
fn hit_test(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    if maximized(hwnd) {
        return None;
    }
    let dpi = dpi(hwnd);
    // SAFETY: plain metric lookups.
    let border_y = unsafe { GetSystemMetricsForDpi(SM_CYFRAME, dpi) };
    let on_buttons = client_point(hwnd, lparam).is_some_and(caption::on_buttons);
    if SHADOW.load(Ordering::Relaxed) {
        // The hidden frame takes the other sides; the top band is ours.
        let width = client_width(hwnd)?;
        let (x, y) = client_point(hwnd, lparam)?;
        let top = y >= 0.0 && y <= border_y as f64 && x >= 0.0 && x <= width as f64;
        return (top && !on_buttons).then_some(HTTOP);
    }
    // SAFETY: plain metric lookup.
    let border_x = unsafe { GetSystemMetricsForDpi(SM_CXFRAME, dpi) };
    let r = outer_rect(hwnd)?;
    let p = screen_point(lparam);
    let left = p.x < r.left + border_x;
    let right = p.x >= r.right - border_x;
    let top = p.y < r.top + border_y && !on_buttons;
    let bottom = p.y >= r.bottom - border_y;
    match (left, right, top, bottom) {
        (true, false, false, false) => Some(HTLEFT),
        (false, true, false, false) => Some(HTRIGHT),
        (false, false, true, false) => Some(HTTOP),
        (false, false, false, true) => Some(HTBOTTOM),
        (true, false, true, false) => Some(HTTOPLEFT),
        (false, true, true, false) => Some(HTTOPRIGHT),
        (true, false, false, true) => Some(HTBOTTOMLEFT),
        (false, true, false, true) => Some(HTBOTTOMRIGHT),
        _ => None,
    }
}

fn fullscreen(hwnd: HWND) -> bool {
    let Some(window) = outer_rect(hwnd) else { return false };
    // SAFETY: live HWND.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    monitor_info(monitor).is_some_and(|info| {
        let m = info.rcMonitor;
        (m.left, m.top, m.right, m.bottom) == (window.left, window.top, window.right, window.bottom)
    })
}

fn over_maximize_button(hwnd: HWND, lparam: LPARAM) -> bool {
    !fullscreen(hwnd) && client_point(hwnd, lparam).is_some_and(caption::on_maximize)
}

fn set_maximize_hover(hwnd: HWND, over: bool) {
    if MAX_HOVER.swap(over, Ordering::Relaxed) == over {
        return;
    }
    if !over {
        MAX_PRESSED.store(false, Ordering::Relaxed);
    } else {
        // WM_NCMOUSELEAVE once the pointer goes.
        let mut track = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE | TME_NONCLIENT,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: a TRACKMOUSEEVENT with its size set, for our window.
        unsafe { TrackMouseEvent(&mut track) };
    }
    if let Some(ctx) = WAKE.get() {
        ctx.request_repaint();
    }
}

fn toggle_maximize(hwnd: HWND) {
    let command = if maximized(hwnd) { SC_RESTORE } else { SC_MAXIMIZE };
    // SAFETY: posting to a window this thread owns.
    unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, command as WPARAM, 0) };
}

unsafe extern "system" fn frame_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if matches!(msg, WM_DISPLAYCHANGE | WM_DWMCOMPOSITIONCHANGED) {
        CONTENT_LOST.store(true, Ordering::Relaxed);
    }
    match msg {
        WM_NCCALCSIZE if wparam != 0 => {
            // SAFETY: WM_NCCALCSIZE with wparam set carries the params.
            unsafe { nc_calc_size(hwnd, lparam) };
            return 0;
        }
        WM_NCHITTEST => {
            if let Some(hit) = hit_test(hwnd, lparam) {
                return hit as LRESULT;
            }
            let below = call_previous(hwnd, msg, wparam, lparam);
            if below == HTCLIENT as LRESULT && over_maximize_button(hwnd, lparam) {
                return HTMAXBUTTON as LRESULT;
            }
            return below;
        }
        WM_NCMOUSEMOVE => {
            let over = wparam == HTMAXBUTTON as WPARAM;
            set_maximize_hover(hwnd, over);
            if over {
                return 0;
            }
        }
        WM_NCMOUSELEAVE => set_maximize_hover(hwnd, false),
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wparam == HTMAXBUTTON as WPARAM => {
            MAX_PRESSED.store(true, Ordering::Relaxed);
            return 0;
        }
        WM_NCLBUTTONUP if wparam == HTMAXBUTTON as WPARAM => {
            if MAX_PRESSED.swap(false, Ordering::Relaxed) {
                toggle_maximize(hwnd);
            }
            return 0;
        }
        WM_NCRBUTTONDOWN | WM_NCRBUTTONUP if wparam == HTMAXBUTTON as WPARAM => return 0,
        _ => {}
    }
    call_previous(hwnd, msg, wparam, lparam)
}
