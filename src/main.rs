#![windows_subsystem = "windows"]
mod canvas;
mod capture;
mod model;
mod native;
mod ocr;
mod pin;
mod settings;
mod storage;
mod toolbar;
mod tray;
use crate::{capture::Capture, model::*, native::*, settings::Settings, tray::*};
#[cfg(test)]
#[path = "../tests/core.rs"]
mod tests;
#[cfg(test)]
#[path = "../tests/toolbar.rs"]
mod toolbar_tests;
use windows_sys::Win32::{
    System::Threading::CreateMutexW,
    UI::Shell::{NIM_ADD, NIM_MODIFY, NIN_BALLOONUSERCLICK},
};

fn main() {
    unsafe {
        let mutex = CreateMutexW(null(), 0, w!("Local\\PicoShot.52aa85a2"));
        if mutex.is_null() {
            warning(null_mut(), "无法初始化 PicoShot。");
            return;
        }
        if GetLastError() != ERROR_ALREADY_EXISTS {
            if let Err(e) = run() {
                warning(null_mut(), e)
            }
        }
        CloseHandle(mutex);
    }
}
fn run() -> Result<(), &'static str> {
    unsafe {
        if !register_class() {
            return Err("无法初始化窗口。");
        }
        let h = window("PicoShot", WS_EX_TOOLWINDOW, WS_POPUP, Area::default());
        if h.is_null() {
            return Err("无法创建托盘窗口。");
        }
        let mut tray = Tray::new(h);
        if !tray.notify(NIM_ADD, true) {
            return Err("无法添加托盘图标。");
        }
        let mut settings: Option<Settings> = None;
        let mut capture: Option<Capture> = None;
        let mut pins: Vec<pin::Pin> = Vec::new();
        let mut latest: Option<pin::Shot> = None;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let mut choice = 0;
            if msg.hwnd == h {
                match msg.message {
                    RESTORE => {
                        tray.notify(NIM_ADD, false);
                    }
                    CLICK if capture.is_none() => match msg.lParam as u32 {
                        WM_LBUTTONUP => choice = SHOOT,
                        WM_RBUTTONUP => choice = tray.menu(latest.is_some()),
                        NIN_BALLOONUSERCLICK => {
                            choice = if !tray.shot.conflict() && tray.pin.conflict() {
                                PIN_PREFS
                            } else {
                                PREFS
                            }
                        }
                        _ => {}
                    },
                    WM_HOTKEY if settings.is_none() && capture.is_none() => {
                        if tray.shot.hot(msg.wParam) {
                            choice = SHOOT
                        } else if tray.pin.hot(msg.wParam) {
                            choice = PIN_LAST
                        }
                    }
                    CLOSE => break,
                    _ => dispatch(&msg),
                }
            } else if let Some(i) = pins.iter().position(|pin| pin.h == msg.hwnd) {
                match pins[i].handle(&msg) {
                    Ok(true) => {
                        pins.remove(i);
                    }
                    Ok(false) => {}
                    Err(e) => warning(msg.hwnd, e),
                }
            } else if let Some(cap) = capture.as_mut() {
                match cap.handle(&msg) {
                    Ok(false) => {}
                    Ok(true) => {
                        if let Some(shot) = cap.output.take() {
                            latest = Some(shot);
                            if cap.pin {
                                choice = PIN_LAST
                            }
                        }
                        capture = None;
                    }
                    Err(e) => {
                        capture = None;
                        warning(h, e)
                    }
                }
            } else if let Some(s) = settings.as_mut() {
                if msg.hwnd == s.h || IsChild(s.h, msg.hwnd) != 0 {
                    choice = s.handle(&msg, tray.binding(s.pin()));
                } else {
                    dispatch(&msg)
                }
            } else {
                dispatch(&msg)
            }
            match choice {
                SHOOT if capture.is_none() => {
                    settings = None;
                    match Capture::open() {
                        Ok(c) => capture = Some(c),
                        Err(e) => warning(h, e),
                    }
                }
                PIN_LAST => {
                    if let Some(shot) = &latest {
                        match pin::Pin::open(shot) {
                            Ok(pin) => pins.push(pin),
                            Err(e) => warning(h, e),
                        }
                    } else {
                        warning(h, "本次运行还没有截图，请先截图。")
                    }
                }
                PREFS | PIN_PREFS => {
                    if let Some(s) = settings
                        .as_ref()
                        .filter(|s| s.pin() == (choice == PIN_PREFS))
                    {
                        SetForegroundWindow(s.h);
                    } else {
                        match Settings::open(tray.binding(choice == PIN_PREFS)) {
                            Ok(s) => settings = Some(s),
                            Err(e) => warning(h, e),
                        }
                    }
                }
                AUTO => {
                    if let Err(e) = toggle_startup() {
                        warning(h, e)
                    }
                }
                OPEN_DIR | PICK_DIR | DEFAULT_DIR | AUTO_SAVE => {
                    if let Err(e) = storage::command(h, choice) {
                        warning(h, e);
                    }
                }
                EXIT => break,
                CANCEL => settings = None,
                APPLY => {
                    if let Some(s) = settings.as_mut() {
                        let binding = if s.pin() {
                            &mut tray.pin
                        } else {
                            &mut tray.shot
                        };
                        match binding.apply(s.key()) {
                            Ok(()) => {
                                settings = None;
                                tray.notify(NIM_MODIFY, false);
                            }
                            Err(e) => s.error(e),
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}
