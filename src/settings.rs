use crate::{
    canvas::{Bitmap, Ink},
    model::{Area, Key, Pt},
    native::*,
    tray::*,
};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};

const CLEAR: usize = 20;
const MAIN: usize = 21;
const MODS: [(usize, u32, &str); 4] = [
    (22, 2, "Ctrl"),
    (23, 1, "Alt"),
    (24, 4, "Shift"),
    (25, 8, "Win"),
];
const WIDTH: i32 = 426;
const HEIGHT: i32 = 204;
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const PIN_HELP: &str = "默认不绑定，可按组合键或单独使用 F1 到 F11。";
const HELP: &str = "直接按组合键，或点选上方按键。";
const TAKEN: &str = "此组合已被占用或不可用，请更换或重试。";
const WHITE: u32 = 0xffffff;
const INK: u32 = 0x342317;
const BLUE: u32 = 0xd6580b;
const GREY: u32 = 0x715f50;
const BORDER: u32 = 0xe4dcd4;

// Native buttons handle mouse capture, tab focus and accessibility. Their
// faces come from the same opaque, DPI-sized frame as the rest of the panel.
pub unsafe fn draw_button(h: HWND, item: &DRAWITEMSTRUCT) {
    let dc = GetWindowLongPtrW(h, GWLP_USERDATA) as HDC;
    if dc.is_null() {
        return;
    }
    let mut origin = POINT::default();
    MapWindowPoints(item.hwndItem, h, &mut origin, 1);
    let size = area(item.rcItem);
    let pressed = i32::from(item.itemState & ODS_SELECTED != 0);
    BitBlt(
        item.hDC,
        0,
        0,
        size.w(),
        size.h(),
        dc,
        origin.x,
        origin.y - pressed,
        SRCCOPY,
    );
    if item.itemState & ODS_FOCUS != 0 {
        DrawFocusRect(item.hDC, &rect(Area(4, 4, size.w() - 4, size.h() - 4)));
    }
}
fn button_rect(id: usize, dpi: u32) -> Area {
    let (x, y, w, h) = match id {
        22..=25 => (22 + 64 * (id as i32 - 22), 60, 56, 42),
        MAIN => (301, 60, 103, 42),
        CLEAR => (264, 15, 54, 30),
        RESET => (322, 15, 82, 30),
        CANCEL => (220, 154, 86, 34),
        APPLY => (316, 154, 88, 34),
        _ => unreachable!(),
    };
    let s = |v| scale(v, dpi);
    Area(s(x), s(y), s(x + w), s(y + h))
}
const BUTTONS: [(usize, &str); 9] = [
    (22, "Ctrl"),
    (23, "Alt"),
    (24, "Shift"),
    (25, "Win"),
    (MAIN, "主键"),
    (CLEAR, "清除"),
    (RESET, "恢复默认"),
    (CANCEL, "取消"),
    (APPLY, "保存"),
];

fn primary(vk: u32) -> String {
    if vk == 0 {
        "选择".into()
    } else {
        key_name(Key { mods: 0, vk })
    }
}
fn modifiers() -> u32 {
    down(VK_MENU) as u32
        | ((down(VK_CONTROL) as u32) << 1)
        | ((down(VK_SHIFT) as u32) << 2)
        | (((down(VK_LWIN) || down(VK_RWIN)) as u32) << 3)
}
fn picker(h: HWND, dpi: u32, current: u32) -> Option<u32> {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        let keys = (65u32..=90)
            .chain(48..=57)
            .chain(112..=122)
            .chain([32, 44, 45, 36, 35, 33, 34]);
        for (i, vk) in keys.enumerate() {
            let mut flags = MF_STRING;
            if [13, 26, 36, 47].contains(&i) {
                flags |= MF_MENUBARBREAK
            }
            if vk == current {
                flags |= MF_CHECKED
            }
            AppendMenuW(menu, flags, vk as _, wide(&primary(vk)).as_ptr());
        }
        let r = button_rect(MAIN, dpi);
        let mut p = POINT {
            x: r.2,
            y: r.3 + scale(4, dpi),
        };
        ClientToScreen(h, &mut p);
        let result = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTALIGN,
            p.x,
            p.y,
            0,
            h,
            null(),
        );
        DestroyMenu(menu);
        (result > 0).then_some(result as u32)
    }
}

struct View {
    pin: bool,
    key: Key,
    message: String,
    error: bool,
    held: u32,
}
impl View {
    fn valid(&self) -> bool {
        Key::decode(self.key.code()) == Some(self.key)
    }
    fn action(&self) -> &'static str {
        if self.error && self.valid() {
            "重试"
        } else {
            "保存"
        }
    }
    fn update(&mut self, k: Key, tray: &Binding) {
        self.key = k;
        self.held = 0;
        self.error = true;
        self.message = if k == Key::OFF {
            self.error = false;
            "保存后仍可从托盘菜单使用此功能。".into()
        } else if k.vk == 0 {
            "请选择右侧的主键。".into()
        } else if k.mods == 0 && !(112..=122).contains(&k.vk) {
            "请加上修饰键，或单独使用 F1 到 F11。".into()
        } else if k.vk == VK_F12 as u32 {
            "F12 为系统保留键，请换一个主键。".into()
        } else if !self.valid() {
            "该按键不可用，请换一个主键。".into()
        } else if !tray.available(k) {
            TAKEN.into()
        } else {
            self.error = false;
            if k == tray.key {
                if self.pin {
                    PIN_HELP.into()
                } else {
                    HELP.into()
                }
            } else {
                format!("{}  可用", key_name(k))
            }
        };
    }
    fn paint(&self, frame: &Bitmap, dpi: u32) -> windows::core::Result<()> {
        use windows::Win32::{
            Foundation::RECT as Rect,
            Graphics::{
                Direct2D::{Common::*, *},
                DirectWrite::*,
                Gdi::HDC as Dc,
            },
        };
        use windows_numerics::Vector2;
        unsafe {
            let ink = Ink::new()?;
            let t = &ink.target;
            let b = &ink.brush;
            let s = |n| scale(n, dpi);
            let px = |n: f32| n * dpi as f32 / 96.;
            let font: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let style = |face, weight, sz, align| -> windows::core::Result<IDWriteTextFormat> {
                let f = font.CreateTextFormat(
                    face,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    px(sz),
                    windows::core::w!("zh-CN"),
                )?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                f.SetTextAlignment(align)?;
                Ok(f)
            };
            let yahei = windows::core::w!("Microsoft YaHei UI");
            let normal = style(
                yahei,
                DWRITE_FONT_WEIGHT_NORMAL,
                14.,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let hint = style(
                yahei,
                DWRITE_FONT_WEIGHT_NORMAL,
                14.,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let title = style(
                yahei,
                DWRITE_FONT_WEIGHT_BOLD,
                17.,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let keys = style(
                windows::core::w!("Segoe UI"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                16.,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let color = |c: u32| D2D1_COLOR_F {
                r: (c & 255) as f32 / 255.,
                g: ((c >> 8) & 255) as f32 / 255.,
                b: (c >> 16) as f32 / 255.,
                a: 1.,
            };
            let bounds = |a: Area| D2D_RECT_F {
                left: a.0 as f32,
                top: a.1 as f32,
                right: a.2 as f32,
                bottom: a.3 as f32,
            };
            let label = |r: Area, text: &str, c, f: &IDWriteTextFormat| {
                b.SetColor(&color(c));
                t.DrawText(
                    &text.encode_utf16().collect::<Vec<_>>(),
                    f,
                    &bounds(r),
                    b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            };
            let panel = |r: Area, bg, edge| {
                let mut rect = bounds(r);
                rect.left += 0.5;
                rect.top += 0.5;
                rect.right -= 0.5;
                rect.bottom -= 0.5;
                let shape = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: px(6.),
                    radiusY: px(6.),
                };
                b.SetColor(&color(bg));
                t.FillRoundedRectangle(&shape, b);
                b.SetColor(&color(edge));
                t.DrawRoundedRectangle(&shape, b, 1., None);
            };
            t.BindDC(
                Dc(frame.dc),
                &Rect {
                    left: 0,
                    top: 0,
                    right: s(WIDTH),
                    bottom: s(HEIGHT),
                },
            )?;
            let smoothing = font.CreateCustomRenderingParams(
                2.2,
                0.7,
                0.,
                DWRITE_PIXEL_GEOMETRY_FLAT,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
            )?;
            t.BeginDraw();
            t.Clear(Some(&color(WHITE)));
            t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            t.SetTextRenderingParams(&smoothing);
            label(
                Area(s(22), s(12), s(240), s(48)),
                if self.pin {
                    "贴图快捷键"
                } else {
                    "截图快捷键"
                },
                INK,
                &title,
            );
            for (id, mask, name) in MODS {
                let r = button_rect(id, dpi);
                let active = (if self.held == 0 {
                    self.key.mods
                } else {
                    self.held
                }) & mask
                    != 0;
                let (bg, edge, fg) = if active {
                    (0xffefdf, 0xf89e50, 0xba4905)
                } else {
                    (0xfaf8f6, BORDER, GREY)
                };
                panel(r, bg, edge);
                label(r, name, fg, &keys);
            }
            label(Area(s(270), s(60), s(301), s(102)), "+", GREY, &keys);
            let r = button_rect(MAIN, dpi);
            panel(r, WHITE, if self.error { 0x5553c1 } else { BORDER });
            let name = if self.held == 0 {
                primary(self.key.vk)
            } else {
                "…".into()
            };
            label(
                Area(r.0 + s(3), r.1, r.2 - s(19), r.3),
                &name,
                INK,
                if self.key.vk == 0 || name.len() > 7 {
                    &normal
                } else {
                    &keys
                },
            );
            let (x, y) = ((r.2 - s(16)) as f32, (r.1 + r.3) as f32 / 2.);
            b.SetColor(&color(GREY));
            for sign in [-1., 1.] {
                t.DrawLine(
                    Vector2 {
                        X: x + sign * px(4.),
                        Y: y - px(2.),
                    },
                    Vector2 {
                        X: x,
                        Y: y + px(2.),
                    },
                    b,
                    px(1.5),
                    None,
                )
            }
            let msg = if self.held != 0 {
                "继续按下主键…"
            } else {
                &self.message
            };
            label(
                Area(s(22), s(108), s(406), s(138)),
                msg,
                if self.error && self.held == 0 {
                    0x2924b5
                } else {
                    GREY
                },
                &hint,
            );
            b.SetColor(&color(0xf3eeea));
            t.FillRectangle(&bounds(Area(s(22), s(143), s(404), s(143) + 1)), b);
            label(button_rect(CLEAR, dpi), "清除", GREY, &normal);
            label(button_rect(RESET, dpi), "恢复默认", BLUE, &normal);
            b.SetColor(&color(BORDER));
            t.FillRectangle(&bounds(Area(s(320), s(23), s(320) + 1, s(37))), b);
            let cancel = button_rect(CANCEL, dpi);
            panel(cancel, WHITE, BORDER);
            label(cancel, "取消", INK, &normal);
            let save = button_rect(APPLY, dpi);
            let accent = if self.valid() { BLUE } else { 0xd7c9bb };
            panel(save, accent, accent);
            label(save, self.action(), WHITE, &normal);
            t.EndDraw(None, None)
        }
    }
}

fn fitted_dpi(screen: Area, system: u32) -> u32 {
    let mut border = RECT::default();
    unsafe {
        AdjustWindowRectExForDpi(&mut border, STYLE, 0, WS_EX_APPWINDOW, system);
    }
    let border = area(border);
    let fit = |available: i32, logical: i32| ((available - 4) * 96 / logical).max(48) as u32;
    system
        .min(fit(screen.w() - border.w(), WIDTH))
        .min(fit(screen.h() - border.h(), HEIGHT))
}
pub struct Settings {
    pub h: HWND,
    view: View,
    dpi: u32,
    frame: Bitmap,
}
impl Settings {
    pub fn pin(&self) -> bool {
        self.view.pin
    }
    pub fn key(&self) -> Key {
        self.view.key
    }
    fn frame(dpi: u32) -> Result<Bitmap, &'static str> {
        Bitmap::new(scale(WIDTH, dpi), scale(HEIGHT, dpi))
    }
    pub fn open(tray: &Binding) -> Result<Self, &'static str> {
        unsafe {
            let monitor = workarea(cursor(), true);
            let h = window("PicoShot · 快捷键设置", WS_EX_APPWINDOW, STYLE, monitor);
            if h.is_null() {
                return Err("无法打开快捷键设置。");
            }
            // Avoid capturing the semi-transparent opening animation when testing a hotkey.
            use windows_sys::Win32::Graphics::Dwm::{
                DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED,
            };
            DwmSetWindowAttribute(
                h,
                DWMWA_TRANSITIONS_FORCEDISABLED as _,
                (&1i32 as *const i32).cast(),
                size_of::<i32>() as _,
            );
            let dpi = fitted_dpi(monitor, GetDpiForWindow(h));
            let frame = Self::frame(dpi).inspect_err(|_| {
                DestroyWindow(h);
            })?;
            let dialog = Self {
                h,
                dpi,
                frame,
                view: View {
                    pin: tray.pin,
                    key: tray.key,
                    held: 0,
                    error: tray.conflict(),
                    message: if tray.conflict() {
                        TAKEN.into()
                    } else if tray.pin {
                        PIN_HELP.into()
                    } else {
                        HELP.into()
                    },
                },
            };
            for (id, text) in BUTTONS {
                let c = CreateWindowExW(
                    0,
                    w!("BUTTON"),
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
                    0,
                    0,
                    0,
                    0,
                    h,
                    id as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                );
                if c.is_null() {
                    return Err("无法创建快捷键按钮。");
                }
            }
            dialog.layout(monitor);
            ShowWindow(h, SW_SHOW);
            SetForegroundWindow(h);
            SetFocus(h);
            Ok(dialog)
        }
    }
    fn layout(&self, monitor: Area) {
        unsafe {
            let dpi = self.dpi;
            let mut r = rect(Area(0, 0, scale(WIDTH, dpi), scale(HEIGHT, dpi)));
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, WS_EX_APPWINDOW, GetDpiForWindow(self.h));
            let a = area(r);
            let center = Pt((monitor.0 + monitor.2) / 2, (monitor.1 + monitor.3) / 2);
            let desktop = workarea(center, true);
            SetWindowLongPtrW(self.h, GWLP_USERDATA, self.frame.dc as isize);
            SetWindowPos(
                self.h,
                null_mut(),
                (center.0 - a.w() / 2).clamp(desktop.0, (desktop.2 - a.w()).max(desktop.0)),
                (center.1 - a.h() / 2).clamp(desktop.1, (desktop.3 - a.h()).max(desktop.1)),
                a.w(),
                a.h(),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            for (id, _) in BUTTONS {
                let r = button_rect(id, dpi);
                MoveWindow(GetDlgItem(self.h, id as _), r.0, r.1, r.w(), r.h(), 0);
            }
            self.render();
        }
    }
    fn render(&self) {
        unsafe {
            if self.view.paint(&self.frame, self.dpi).is_err() {
                PostMessageW(self.h, CLOSE, 0, 0);
                warning(self.h, "无法绘制快捷键面板。");
                return;
            }
            let main = GetDlgItem(self.h, MAIN as _);
            SetWindowTextW(main, wide(&primary(self.view.key.vk)).as_ptr());
            let save = GetDlgItem(self.h, APPLY as _);
            SetWindowTextW(save, wide(self.view.action()).as_ptr());
            EnableWindow(save, self.view.valid() as _);
            RedrawWindow(
                self.h,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
            );
        }
    }
    pub fn error(&mut self, msg: &str) {
        self.view.error = true;
        self.view.message = msg.into();
        self.render()
    }
    fn change(&mut self, key: Key, tray: &Binding) {
        self.view.update(key, tray);
        self.render();
    }
    fn click(&mut self, id: usize, tray: &Binding) -> usize {
        let mut k = self.key();
        match id {
            APPLY if self.view.valid() => return APPLY,
            CANCEL => return CANCEL,
            RESET => k = if self.pin() { Key::OFF } else { Key::default() },
            CLEAR => k = Key::OFF,
            MAIN => {
                if let Some(vk) = picker(self.h, self.dpi, k.vk) {
                    k.vk = vk
                } else {
                    return 0;
                }
            }
            _ => {
                if let Some((_, mask, _)) = MODS.iter().find(|(i, _, _)| *i == id) {
                    k.mods ^= mask
                } else {
                    return 0;
                }
            }
        }
        self.change(k, tray);
        0
    }
    pub fn handle(&mut self, msg: &MSG, tray: &Binding) -> usize {
        unsafe {
            match msg.message {
                CLOSE => return CANCEL,
                RESCALE | MONITORS => {
                    let mut r = RECT::default();
                    GetWindowRect(self.h, &mut r);
                    let a = area(r);
                    let target = workarea(Pt((a.0 + a.2) / 2, (a.1 + a.3) / 2), true);
                    let dpi = fitted_dpi(target, GetDpiForWindow(self.h));
                    if dpi != self.dpi {
                        let Ok(frame) = Self::frame(dpi) else {
                            return CANCEL;
                        };
                        self.dpi = dpi;
                        SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
                        self.frame = frame;
                    }
                    self.layout(a);
                }
                COMMAND if msg.wParam >> 16 == BN_CLICKED as usize => {
                    return self.click(msg.wParam & 65535, tray)
                }
                WM_KEYUP | WM_SYSKEYUP if self.view.held != 0 => {
                    self.view.held = modifiers();
                    self.render();
                }
                WM_SYSKEYDOWN | WM_KEYDOWN => {
                    if msg.lParam & (1 << 30) != 0 {
                        return 0;
                    }
                    let mods = modifiers();
                    let vk = msg.wParam as u16;
                    match vk {
                        VK_ESCAPE => return CANCEL,
                        VK_F4 if mods == 1 => return CANCEL,
                        VK_TAB if mods & !4 == 0 => {
                            let next = GetNextDlgTabItem(
                                self.h,
                                if msg.hwnd == self.h {
                                    null_mut()
                                } else {
                                    msg.hwnd
                                },
                                (mods != 0) as _,
                            );
                            SetFocus(next);
                        }
                        VK_RETURN if mods == 0 => return self.click(APPLY, tray),
                        VK_SPACE if mods == 0 && msg.hwnd != self.h => {
                            return self.click(GetDlgCtrlID(msg.hwnd) as usize, tray)
                        }
                        VK_DELETE | VK_BACK if mods == 0 => self.change(Key::OFF, tray),
                        VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN => {
                            self.view.held = mods;
                            self.render()
                        }
                        VK_PROCESSKEY | VK_PACKET => {}
                        _ => {
                            let mods = if mods != 0 || (VK_F1..=VK_F11).contains(&vk) {
                                mods
                            } else {
                                self.key().mods
                            };
                            self.change(
                                Key {
                                    mods,
                                    vk: vk as u32,
                                },
                                tray,
                            );
                        }
                    }
                }
                _ => dispatch(msg),
            }
            0
        }
    }
}
impl Drop for Settings {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
            DestroyWindow(self.h);
        }
    }
}

#[cfg(test)]
#[path = "../tests/settings.rs"]
mod tests;
