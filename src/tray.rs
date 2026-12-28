use crate::{model::*, native::*};
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::{System::Registry::*, UI::Shell::*};

#[cfg(not(test))]
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
#[cfg(test)]
pub(crate) const RUN: *const u16 = w!("Software\\StartupTest");
pub(crate) const APP: *const u16 = w!("Software\\PicoShot");
const NAME: *const u16 = w!("PicoShot");
const HOTKEY: *const u16 = w!("Hotkey");
pub const SHOOT: usize = 1;
pub const PREFS: usize = 2;
pub const AUTO: usize = 3;
pub const EXIT: usize = 4;
pub const APPLY: usize = 5;
pub const RESET: usize = 6;
pub const CANCEL: usize = 7;
pub const OPEN_DIR: usize = 8;
pub const PICK_DIR: usize = 9;
pub const DEFAULT_DIR: usize = 10;
pub const AUTO_SAVE: usize = 11;

pub const PIN_LAST: usize = 12;
pub const PIN_PREFS: usize = 13;
const PIN_KEY: *const u16 = w!("PinHotkey");
fn read_key(name: *const u16, default: Key) -> Key {
    unsafe {
        let mut code = 0u32;
        let mut len = 4;
        let result = RegGetValueW(
            HKEY_CURRENT_USER,
            APP,
            name,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut code as *mut u32).cast(),
            &mut len,
        );
        if result == 0 {
            Key::decode(code).unwrap_or(default)
        } else {
            default
        }
    }
}
fn startup() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}
pub fn toggle_startup() -> Result<(), &'static str> {
    unsafe {
        let was_enabled = startup();
        let status = if was_enabled {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
        } else {
            let path = std::env::current_exe().map_err(|_| "无法读取程序路径。")?;
            let command: Vec<u16> = [34]
                .into_iter()
                .chain(path.as_os_str().encode_wide())
                .chain([34, 0])
                .collect();
            if command.len() > 260 {
                return Err("启动路径过长，请将程序移到较短的路径后重试。");
            }
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as _,
            )
        };
        if status == 0 && startup() != was_enabled {
            Ok(())
        } else {
            Err("无法更改当前用户的开机自启动设置。")
        }
    }
}

pub fn key_name(k: Key) -> String {
    unsafe {
        if k == Key::OFF {
            return "未设置".into();
        }
        let mut v = String::new();
        for (mask, name) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")] {
            if k.mods & mask != 0 {
                v.push_str(name);
                v.push_str(" + ");
            }
        }
        let sc = MapVirtualKeyW(k.vk, MAPVK_VK_TO_VSC_EX);
        let mut buf = [0u16; 64];
        let n = GetKeyNameTextW(
            (((sc & 255) << 16) | if sc > 255 { 1 << 24 } else { 0 }) as i32,
            buf.as_mut_ptr(),
            64,
        );
        if n > 0 {
            v.push_str(&String::from_utf16_lossy(&buf[..n as usize]))
        } else {
            v.push_str(&format!("VK {:02X}", k.vk))
        }
        v
    }
}
pub fn down(v: u16) -> bool {
    unsafe { GetKeyState(v as _) < 0 }
}
fn put(dst: &mut [u16], s: &str) {
    for (d, c) in dst.iter_mut().zip(s.encode_utf16()) {
        *d = c
    }
}

pub struct Binding {
    h: HWND,
    pub key: Key,
    pub active: bool,
    id: i32,
    pub pin: bool,
}
impl Binding {
    fn new(h: HWND, pin: bool) -> Self {
        let key = if pin {
            read_key(PIN_KEY, Key::OFF)
        } else {
            read_key(HOTKEY, Key::default())
        };
        let id = if pin { 4 } else { 1 };
        let active = key != Key::OFF
            && unsafe { RegisterHotKey(h, id, key.mods | MOD_NOREPEAT, key.vk) != 0 };
        Self {
            h,
            key,
            active,
            id,
            pin,
        }
    }
    pub fn conflict(&self) -> bool {
        self.key != Key::OFF && !self.active
    }
    pub fn available(&self, k: Key) -> bool {
        if k == Key::OFF || (self.active && k == self.key) {
            return true;
        }
        // Probe on a separate ID so a failed edit never releases the current binding.
        unsafe {
            if RegisterHotKey(self.h, 3, k.mods | MOD_NOREPEAT, k.vk) == 0 {
                return false;
            }
            UnregisterHotKey(self.h, 3);
            true
        }
    }
    pub fn apply(&mut self, k: Key) -> Result<(), &'static str> {
        if Key::decode(k.code()) != Some(k) {
            return Err("请补全快捷键组合。");
        }
        unsafe {
            if k == self.key && !self.conflict() {
                return Ok(());
            }
            let id = (if self.pin { 9 } else { 3 }) - self.id;
            if k != Key::OFF && RegisterHotKey(self.h, id, k.mods | MOD_NOREPEAT, k.vk) == 0 {
                return Err("快捷键已被占用或不可用，请换一个组合。");
            }
            if RegSetKeyValueW(
                HKEY_CURRENT_USER,
                APP,
                if self.pin { PIN_KEY } else { HOTKEY },
                REG_DWORD,
                (&k.code() as *const u32).cast(),
                4,
            ) != 0
            {
                if k != Key::OFF {
                    UnregisterHotKey(self.h, id);
                }
                return Err("无法保存快捷键设置。");
            }
            if self.active {
                UnregisterHotKey(self.h, self.id);
            }
            self.key = k;
            self.active = k != Key::OFF;
            self.id = id;

            Ok(())
        }
    }
    pub fn hot(&self, id: usize) -> bool {
        self.active && id == self.id as usize
    }
}
pub struct Tray {
    pub h: HWND,
    pub shot: Binding,
    pub pin: Binding,
}
impl Tray {
    pub fn new(h: HWND) -> Self {
        Self {
            h,
            shot: Binding::new(h, false),
            pin: Binding::new(h, true),
        }
    }
    pub fn binding(&self, pin: bool) -> &Binding {
        if pin {
            &self.pin
        } else {
            &self.shot
        }
    }
    pub fn notify(&self, op: u32, alert: bool) -> bool {
        unsafe {
            let mut data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as _,
                hWnd: self.h,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: TRAY,
                hIcon: icon(),
                ..Default::default()
            };
            let problem = if self.shot.conflict() {
                &self.shot
            } else {
                &self.pin
            };
            let caption = if problem.conflict() {
                "快捷键不可用，右键修改".into()
            } else if self.shot.active {
                key_name(self.shot.key)
            } else {
                "左键截图".into()
            };
            put(&mut data.szTip, &format!("PicoShot · {}", caption));
            if alert && problem.conflict() {
                data.uFlags |= NIF_INFO;
                data.dwInfoFlags = NIIF_WARNING;
                put(&mut data.szInfoTitle, "PicoShot · 快捷键不可用");
                put(
                    &mut data.szInfo,
                    &format!(
                        "{}快捷键 {} 不可用。右击托盘图标可修改。",
                        if problem.pin { "贴图" } else { "截图" },
                        key_name(problem.key)
                    ),
                );
            }
            Shell_NotifyIconW(op, &data) != 0
        }
    }
    pub fn menu(&self, has_image: bool) -> usize {
        unsafe {
            let menu = CreatePopupMenu();
            let caption = if self.shot.active {
                format!("截图\t{}", key_name(self.shot.key))
            } else {
                "截图".into()
            };
            AppendMenuW(menu, MF_STRING, SHOOT, wide(&caption).as_ptr());
            let pin = if self.pin.active {
                format!("贴出最近一次截图\t{}", key_name(self.pin.key))
            } else {
                "贴出最近一次截图".into()
            };
            AppendMenuW(
                menu,
                if has_image { MF_STRING } else { MF_GRAYED },
                PIN_LAST,
                wide(&pin).as_ptr(),
            );
            AppendMenuW(
                menu,
                MF_STRING,
                PREFS,
                if self.shot.conflict() {
                    w!("截图快捷键…\t不可用")
                } else {
                    w!("截图快捷键…")
                },
            );
            AppendMenuW(
                menu,
                MF_STRING,
                PIN_PREFS,
                if self.pin.conflict() {
                    w!("贴图快捷键…\t不可用")
                } else {
                    w!("贴图快捷键…")
                },
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, OPEN_DIR, w!("打开截图文件夹"));
            AppendMenuW(menu, MF_STRING, PICK_DIR, w!("选择保存目录…"));
            if crate::storage::custom_dir().is_some() {
                AppendMenuW(menu, MF_STRING, DEFAULT_DIR, w!("恢复默认目录"));
            }
            AppendMenuW(
                menu,
                if crate::storage::auto_save() {
                    MF_CHECKED
                } else {
                    MF_STRING
                },
                AUTO_SAVE,
                w!("自动保存截图"),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(
                menu,
                if startup() { MF_CHECKED } else { MF_STRING },
                AUTO,
                w!("开机自启动"),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, EXIT, w!("退出"));
            let p = cursor();
            SetForegroundWindow(self.h);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                p.0,
                p.1,
                0,
                self.h,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.h, WM_NULL, 0, 0);
            choice as usize
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            self.notify(NIM_DELETE, false);
            for b in [&self.shot, &self.pin] {
                if b.active {
                    UnregisterHotKey(self.h, b.id);
                }
            }
            DestroyWindow(self.h);
        }
    }
}
