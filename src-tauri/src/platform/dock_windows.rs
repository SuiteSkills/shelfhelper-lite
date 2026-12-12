//! Docking on Windows: the window registers as an "app bar", the same
//! mechanism the taskbar uses. Windows then reserves a strip down the right
//! edge of the screen, and other windows (even maximized) fit beside it
//! instead of covering it. Same approach as FolderHelper, on the other edge.

use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::Shell::{
    SHAppBarMessage, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER, WM_APP};

fn appbar_data(hwnd: isize) -> APPBARDATA {
    // SAFETY: APPBARDATA is a plain C struct; all-zero is a valid starting value.
    let mut abd: APPBARDATA = unsafe { zeroed() };
    abd.cbSize = size_of::<APPBARDATA>() as u32;
    abd.hWnd = hwnd as HWND;
    abd.uCallbackMessage = WM_APP + 0x52;
    abd
}

fn frame_bounds(hwnd: isize) -> Option<RECT> {
    let mut r: RECT = unsafe { zeroed() };
    // SAFETY: passing a valid window handle and a correctly sized RECT.
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd as HWND,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut r as *mut RECT as *mut _,
            size_of::<RECT>() as u32,
        )
    };
    (hr == 0).then_some(r)
}

/// The width the window looks on screen (without Windows' invisible resize border).
pub fn visible_width(hwnd: isize) -> Option<i32> {
    frame_bounds(hwnd).map(|r| r.right - r.left)
}

/// Size of the invisible border on each side (left, top, right, bottom).
fn invisible_border(hwnd: isize) -> (i32, i32, i32, i32) {
    let mut full: RECT = unsafe { zeroed() };
    // SAFETY: valid window handle and correctly sized RECT.
    let got_full = unsafe { GetWindowRect(hwnd as HWND, &mut full) != 0 };
    let Some(seen) = frame_bounds(hwnd).filter(|_| got_full) else {
        return (0, 0, 0, 0);
    };
    let clamp = |v: i32| v.clamp(0, 32);
    (
        clamp(seen.left - full.left),
        clamp(seen.top - full.top),
        clamp(full.right - seen.right),
        clamp(full.bottom - seen.bottom),
    )
}

/// Reserves a strip `width` pixels wide down the right edge of the screen the
/// window is on, and moves the window into it. Safe to call again (for a new width).
pub fn dock_right(hwnd: isize, width: i32) -> Result<(), String> {
    let mut abd = appbar_data(hwnd);
    // SAFETY: Win32 calls with a valid window handle and correctly sized structs.
    unsafe {
        // Registering twice just returns FALSE; that's fine when re-docking.
        SHAppBarMessage(ABM_NEW, &mut abd);

        let monitor = MonitorFromWindow(hwnd as HWND, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            SHAppBarMessage(ABM_REMOVE, &mut abd);
            return Err("Could not find the screen this window is on.".into());
        }
        let screen = info.rcMonitor;

        abd.uEdge = ABE_RIGHT;
        abd.rc = RECT { left: screen.right - width, top: screen.top, right: screen.right, bottom: screen.bottom };
        // Windows adjusts the strip around the taskbar and other side bars.
        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        abd.rc.left = abd.rc.right - width;
        SHAppBarMessage(ABM_SETPOS, &mut abd);

        // Make the window bigger by its invisible border so the visible part
        // fills the strip exactly.
        let (bl, bt, br, bb) = invisible_border(hwnd);
        let r = abd.rc;
        SetWindowPos(
            hwnd as HWND,
            std::ptr::null_mut(),
            r.left - bl,
            r.top - bt,
            (r.right - r.left) + bl + br,
            (r.bottom - r.top) + bt + bb,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    Ok(())
}

/// Gives the reserved strip back to the other windows.
pub fn undock(hwnd: isize) {
    let mut abd = appbar_data(hwnd);
    // SAFETY: as above. Removing an unregistered window is harmless.
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut abd);
    }
}

/// Keeps the window off the taskbar (and Alt+Tab): the tray icon stands in
/// for it. A "tool window" style sticks through title-bar and docking changes,
/// unlike the taskbar's own hide-this-button call, which Windows forgets.
pub fn hide_from_taskbar(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE,
        WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };
    // SAFETY: reading and writing the extended style of a valid window handle.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd as HWND, GWL_EXSTYLE);
        let want = (ex & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize;
        if want != ex {
            SetWindowLongPtrW(hwnd as HWND, GWL_EXSTYLE, want);
            SetWindowPos(
                hwnd as HWND,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}
