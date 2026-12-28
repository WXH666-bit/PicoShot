use crate::{
    canvas::{fill, label, Bitmap},
    model::*,
    native::*,
    ocr::TextLayer,
    storage,
    tray::down,
};
use std::rc::Rc;

#[derive(Clone)]
pub struct Shot {
    pub image: Rc<Bitmap>,
    pub origin: Pt,
}
impl Shot {
    pub fn new(image: Bitmap, origin: Pt) -> Self {
        Self {
            image: Rc::new(image),
            origin,
        }
    }
}
enum Drag {
    Move(Pt),
    Select,
}
pub struct Pin {
    pub h: HWND,
    image: Rc<Bitmap>,
    frame: Option<Bitmap>,
    ocr: Option<TextLayer>,
    drag: Option<Drag>,
    view: Area,
    alpha: u8,
    zoom: f64,
}
fn fit(image: Area, screen: Area) -> f64 {
    (screen.w() as f64 / image.w() as f64).min(screen.h() as f64 / image.h() as f64)
}
fn scaled(image: Area, scale: f64) -> Area {
    Area(
        0,
        0,
        ((image.w() as f64 * scale).round() as i32).max(1),
        ((image.h() as f64 * scale).round() as i32).max(1),
    )
}
fn place(origin: Pt, size: Area, screen: Area) -> Area {
    let x = origin
        .0
        .clamp(screen.0, (screen.2 - size.w()).max(screen.0));
    let y = origin
        .1
        .clamp(screen.1, (screen.3 - size.h()).max(screen.1));
    size.shift(x, y)
}
impl Pin {
    pub fn open(shot: &Shot) -> Result<Self, &'static str> {
        let pin = Self::create(shot)?;
        unsafe {
            ShowWindow(pin.h, SW_SHOW);
            SetForegroundWindow(pin.h);
            SetFocus(pin.h);
        }
        Ok(pin)
    }
    fn create(shot: &Shot) -> Result<Self, &'static str> {
        let screen = workarea(shot.origin, true);
        let image = shot.image.bounds();
        let zoom = fit(image, screen).min(1.);
        let view = scaled(image, zoom);
        let r = place(shot.origin, view, screen);
        let h = window(
            "PicoShot · 贴图",
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            WS_POPUP,
            r,
        );
        if h.is_null() {
            return Err("无法创建贴图。");
        }
        let mut pin = Self {
            h,
            image: shot.image.clone(),
            frame: None,
            ocr: None,
            drag: None,
            view,
            alpha: 255,
            zoom,
        };
        unsafe {
            SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
            pin.render()?;
        }
        Ok(pin)
    }
    fn bounds(&self) -> Area {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.h, &mut r) };
        area(r)
    }
    fn render(&mut self) -> Result<(), &'static str> {
        let source = self.image.bounds();
        let v = self.view;
        unsafe {
            if v == source && self.ocr.is_none() {
                SetWindowLongPtrW(self.h, GWLP_USERDATA, self.image.dc as isize);
                self.frame = None;
            } else {
                if self.frame.as_ref().is_none_or(|f| f.bounds() != v) {
                    let new = Bitmap::new(v.w(), v.h())?;
                    SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
                    self.frame = Some(new)
                }
                let frame = self.frame.as_mut().unwrap();
                SetStretchBltMode(frame.dc, HALFTONE);
                SetBrushOrgEx(frame.dc, 0, 0, null_mut());
                if StretchBlt(
                    frame.dc,
                    0,
                    0,
                    v.w(),
                    v.h(),
                    self.image.dc,
                    0,
                    0,
                    source.w(),
                    source.h(),
                    SRCCOPY,
                ) == 0
                {
                    return Err("无法绘制贴图。");
                }
                if let Some(layer) = &self.ocr {
                    layer.draw(frame, v);
                    let dpi = GetDpiForWindow(self.h);
                    if layer.ready() {
                        let brush = CreateSolidBrush(0xf16a13);
                        FrameRect(frame.dc, &rect(v), brush);
                        DeleteObject(brush);
                    } else {
                        let f = font(scale(13, dpi), 500);
                        let r = Area(0, 0, v.w(), scale(30, dpi).min(v.h()));
                        fill(frame.dc, r, 0x45301c);
                        label(
                            frame.dc,
                            r,
                            layer.status(),
                            0xffffff,
                            f,
                            DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS,
                        );
                        DeleteObject(f);
                    }
                }
                SetWindowLongPtrW(self.h, GWLP_USERDATA, frame.dc as isize);
            }
            refresh(self.h)
        }
        Ok(())
    }
    fn resize(&mut self, zoom: f64, anchor: Pt, screen: Area) -> Result<(), &'static str> {
        let old = self.bounds();
        let size = scaled(self.image.bounds(), zoom);
        let origin = Pt(
            anchor.0
                - ((anchor.0 - old.0) as f64 * size.w() as f64 / old.w().max(1) as f64).round()
                    as i32,
            anchor.1
                - ((anchor.1 - old.1) as f64 * size.h() as f64 / old.h().max(1) as f64).round()
                    as i32,
        );
        let r = place(origin, size, screen);
        self.zoom = zoom;
        self.view = size;
        unsafe {
            SetWindowPos(
                self.h,
                null_mut(),
                r.0,
                r.1,
                r.w(),
                r.h(),
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOREDRAW,
            );
        }
        self.render()
    }
    fn menu(&self, p: Pt) -> i32 {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return 0;
            }
            AppendMenuW(menu, MF_STRING, 1, w!("复制图片"));
            AppendMenuW(menu, MF_STRING, 2, w!("保存 PNG…\tCtrl+S"));
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(
                menu,
                MF_STRING,
                3,
                if self.ocr.is_some() {
                    w!("退出选字")
                } else {
                    w!("识别文字")
                },
            );
            if self.ocr.as_ref().is_some_and(TextLayer::ready) {
                AppendMenuW(menu, MF_STRING, 4, w!("复制文字\tCtrl+C"));
                AppendMenuW(menu, MF_STRING, 5, w!("全选文字\tCtrl+A"));
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, 6, w!("恢复原始大小"));
            AppendMenuW(menu, MF_STRING, 7, w!("关闭贴图\tEsc"));
            SetForegroundWindow(self.h);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                p.0,
                p.1,
                0,
                self.h,
                null(),
            );
            DestroyMenu(menu);
            choice
        }
    }
    fn command(&mut self, cmd: i32) -> Result<bool, &'static str> {
        match cmd {
            1 => self.image.clipboard(self.h)?,
            2 => {
                if let Some(path) = storage::save_dialog(self.h)? {
                    self.image.png(&path)?
                }
            }
            3 => {
                if self.ocr.take().is_none() {
                    self.ocr = Some(TextLayer::start(self.h, &self.image))
                }
                self.render()?
            }
            4 => {
                if let Some(layer) = &mut self.ocr {
                    layer.copy(self.h)?;
                    self.render()?
                }
            }
            5 => {
                if let Some(layer) = &mut self.ocr {
                    layer.all();
                    self.render()?
                }
            }
            6 => {
                let r = self.bounds();
                let mid = Pt((r.0 + r.2) / 2, (r.1 + r.3) / 2);
                self.resize(1., mid, workarea(mid, true))?
            }
            7 => return Ok(true),
            _ => {}
        }
        Ok(false)
    }
    pub fn handle(&mut self, msg: &MSG) -> Result<bool, &'static str> {
        let p = Pt(msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32);
        unsafe {
            match msg.message {
                CLOSE => return Ok(true),
                OCR_READY => {
                    if let Some(layer) = &mut self.ocr {
                        layer.poll();
                        self.render()?
                    }
                }
                RESCALE | MONITORS => {
                    let r = self.bounds();
                    let anchor = Pt((r.0 + r.2) / 2, (r.1 + r.3) / 2);
                    let screen = workarea(anchor, true);
                    if self.drag.is_none() {
                        self.resize(
                            self.zoom.min(fit(self.image.bounds(), screen)),
                            anchor,
                            screen,
                        )?
                    } else {
                        self.render()?
                    }
                }
                WM_KEYDOWN => {
                    if msg.wParam == VK_ESCAPE as usize {
                        return Ok(true);
                    }
                    if down(VK_CONTROL) {
                        return self.command(match msg.wParam as u8 {
                            b'C' if self.ocr.is_some() => 4,
                            b'C' => 1,
                            b'A' => 5,
                            b'S' => 2,
                            _ => 0,
                        });
                    }
                }
                WM_RBUTTONUP => {
                    let cmd = self.menu(cursor());
                    return self.command(cmd);
                }
                WM_LBUTTONDBLCLK => return self.command(6),
                WM_LBUTTONDOWN => {
                    self.drag = Some(
                        if let Some(layer) = self.ocr.as_mut().filter(|l| l.ready()) {
                            layer.select(self.view, p, true);
                            self.render()?;
                            Drag::Select
                        } else {
                            Drag::Move(p)
                        },
                    );
                    SetCapture(self.h);
                }
                WM_MOUSEMOVE | WM_LBUTTONUP => {
                    let select = self.ocr.as_ref().is_some_and(TextLayer::ready);
                    SetCursor(LoadCursorW(
                        null_mut(),
                        if select { IDC_IBEAM } else { IDC_SIZEALL },
                    ));
                    match self.drag {
                        Some(Drag::Move(start)) => {
                            let pt = cursor();
                            SetWindowPos(
                                self.h,
                                null_mut(),
                                pt.0 - start.0,
                                pt.1 - start.1,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                        Some(Drag::Select) => {
                            if let Some(layer) = &mut self.ocr {
                                layer.select(self.view, p, false);
                                self.render()?
                            }
                        }
                        None => {}
                    }
                    if msg.message == WM_LBUTTONUP {
                        if let Some(drag) = self.drag.take() {
                            ReleaseCapture();
                            if matches!(drag, Drag::Move(_)) {
                                let p = cursor();
                                let screen = workarea(p, true);
                                if self.bounds().clip(screen) != Some(self.bounds()) {
                                    self.resize(
                                        self.zoom.min(fit(self.image.bounds(), screen)),
                                        p,
                                        screen,
                                    )?
                                }
                            }
                        }
                    }
                }
                WM_MOUSEWHEEL => {
                    let up = (msg.wParam >> 16) as i16 > 0;
                    if msg.wParam & 8 != 0 {
                        self.alpha = if up {
                            self.alpha.saturating_add(20)
                        } else {
                            self.alpha.saturating_sub(20).max(35)
                        };
                        SetLayeredWindowAttributes(self.h, 0, self.alpha, LWA_ALPHA);
                    } else {
                        let screen = workarea(p, true);
                        let max = fit(self.image.bounds(), screen).clamp(0.01, 8.);
                        let z = (self.zoom * if up { 1.125 } else { 1. / 1.125 })
                            .clamp(0.05f64.min(max), max);
                        self.resize(z, p, screen)?
                    }
                }
                _ => dispatch(msg),
            }
        }
        Ok(false)
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        unsafe {
            if GetCapture() == self.h {
                ReleaseCapture();
            }
            SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
            DestroyWindow(self.h);
        }
    }
}
#[cfg(test)]
#[path = "../tests/pin.rs"]
mod tests;
