use crate::model::*;
pub use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
pub use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn rect(a: Area) -> RECT {
    RECT {
        left: a.0,
        top: a.1,
        right: a.2,
        bottom: a.3,
    }
}
pub fn area(r: RECT) -> Area {
    Area(r.left, r.top, r.right, r.bottom)
}
pub fn cursor() -> Pt {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        Pt(p.x, p.y)
    }
}
pub fn scale(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + n.signum() * 48) / 96
}
pub fn dpi_at(p: Pt) -> u32 {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONEAREST);
        let (mut x, mut y) = (0, 0);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) >= 0 && x > 0 {
            x
        } else {
            GetDpiForSystem()
        }
    }
}
pub fn workarea(p: Pt, work: bool) -> Area {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONEAREST),
            &mut info,
        );
        area(if work { info.rcWork } else { info.rcMonitor })
    }
}
pub fn warning(hwnd: HWND, msg: &str) {
    unsafe {
        MessageBoxW(
            hwnd,
            wide(msg).as_ptr(),
            w!("PicoShot"),
            MB_ICONWARNING | MB_OK,
        );
    }
}
pub fn font(height: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            ANTIALIASED_QUALITY as _,
            0,
            w!("Microsoft YaHei UI"),
        )
    }
}
pub const TRAY: u32 = WM_APP + 1;
pub const COMMAND: u32 = WM_APP + 2;
pub const CLOSE: u32 = WM_APP + 3;
pub const CLICK: u32 = WM_APP + 5;
pub const RESTORE: u32 = WM_APP + 6;
pub const MONITORS: u32 = WM_APP + 7;
pub const RESCALE: u32 = WM_APP + 8;
pub const OCR_READY: u32 = WM_APP + 9;
pub const CLASS: *const u16 = w!("PicoShot.Window.1");

pub fn refresh(h: HWND) {
    unsafe {
        InvalidateRect(h, null(), 0);
        UpdateWindow(h);
    }
}
pub fn icon() -> HICON {
    unsafe { LoadIconW(GetModuleHandleW(null()), 1usize as _) }
}

// Only the completed frame's DC is exposed to synchronous paint messages.
// Mutable application state stays in the outer message loop, including during modal calls.
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static TASKBAR: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    if msg >= 0xc000 && msg == *TASKBAR.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")))
    {
        PostMessageW(h, RESTORE, 0, 0);
        return 0;
    }
    match msg {
        WM_DRAWITEM if w != 0 && l != 0 => {
            crate::settings::draw_button(
                h,
                &*(l as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT),
            );
            1
        }
        WM_DPICHANGED if GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION != 0 && l != 0 => {
            let r = area(*(l as *const RECT));
            SetWindowPos(
                h,
                null_mut(),
                r.0,
                r.1,
                r.w(),
                r.h(),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            PostMessageW(h, RESCALE, 0, 0);
            0
        }
        WM_DPICHANGED => {
            PostMessageW(h, RESCALE, 0, 0);
            0
        }
        TRAY => {
            PostMessageW(h, CLICK, w, l);
            0
        }
        WM_DISPLAYCHANGE => {
            PostMessageW(h, MONITORS, 0, 0);
            0
        }
        WM_CLOSE => {
            PostMessageW(h, CLOSE, 0, 0);
            0
        }
        WM_COMMAND => {
            PostMessageW(h, COMMAND, w, l);
            0
        }
        WM_ERASEBKGND if GetWindowLongPtrW(h, GWLP_USERDATA) != 0 => 1,
        WM_PAINT if GetWindowLongPtrW(h, GWLP_USERDATA) != 0 => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let r = area(ps.rcPaint);
            BitBlt(
                dc,
                r.0,
                r.1,
                r.w(),
                r.h(),
                GetWindowLongPtrW(h, GWLP_USERDATA) as HDC,
                r.0,
                r.1,
                SRCCOPY,
            );
            EndPaint(h, &ps);
            0
        }
        WM_SETCURSOR
            if GetWindowLongPtrW(h, GWLP_USERDATA) != 0
                && GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION == 0
                && (l & 65535) == HTCLIENT as isize =>
        {
            1
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
pub fn register_class() -> bool {
    unsafe {
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            hIcon: icon(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&wc) != 0
    }
}
pub fn window(title: &str, ex: u32, style: u32, a: Area) -> HWND {
    unsafe {
        CreateWindowExW(
            ex,
            CLASS,
            wide(title).as_ptr(),
            style,
            a.0,
            a.1,
            a.w(),
            a.h(),
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    }
}
pub fn dispatch(msg: &MSG) {
    unsafe {
        TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}
