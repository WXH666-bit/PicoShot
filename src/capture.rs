use crate::{canvas::*, model::*, native::*};

use crate::{
    ocr::TextLayer,
    pin::Shot,
    toolbar::{Chrome, Mode, State, Toolbar},
    tray::down,
};
use windows_sys::Win32::Graphics::Dwm::*;
const BLUE: u32 = 0xf48424;
const INK: u32 = 0x45301c;
const WHITE: u32 = 0xffffff;
const TOOLS: [Tool; 6] = [
    Tool::Select,
    Tool::Box,
    Tool::Arrow,
    Tool::Pen,
    Tool::Text,
    Tool::Mosaic,
];
unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> i32 {
    if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
        return 1;
    }
    let mut hidden = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as _, (&mut hidden as *mut u32).cast(), 4);
    if hidden != 0 || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 {
        return 1;
    }
    let mut r = RECT::default();
    if DwmGetWindowAttribute(
        h,
        DWMWA_EXTENDED_FRAME_BOUNDS as _,
        (&mut r as *mut RECT).cast(),
        size_of::<RECT>() as _,
    ) < 0
    {
        GetWindowRect(h, &mut r);
    }
    let a = area(r);
    if a.w() > 3 && a.h() > 3 {
        (*(data as *mut Vec<Area>)).push(a)
    }
    1
}
#[derive(Clone, Copy)]
enum Drag {
    None,
    New(Pt, Area),
    Move(Pt, Area),
    Resize(u8, Area),
    Draw,
    Slider,
    Words,
}
pub struct Capture {
    pub h: HWND,
    origin: Pt,
    bounds: Area,
    windows: Vec<Area>,
    dpi: u32,
    image: Bitmap,
    frame: Bitmap,
    ink: Option<Ink>,
    chrome: Option<Chrome>,
    pub output: Option<Shot>,
    pub pin: bool,
    ocr: Option<TextLayer>,
    diameter: i32,
    grain: usize,
    selection: Option<Area>,
    hover: Area,
    drag: Drag,
    point: Pt,
    tool: Tool,
    marks: Vec<Mark>,
    text: HWND,
    anchor: Pt,
    edit_font: HFONT,
    ui_font: HFONT,
}
impl Capture {
    pub fn open() -> Result<Self, &'static str> {
        unsafe {
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let ht = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            let bounds = Area(0, 0, w, ht);
            let screen = bounds.shift(x, y);
            let image = Bitmap::freeze(screen)?;
            let mut windows = Vec::<Area>::new();
            EnumWindows(Some(collect), (&mut windows as *mut Vec<Area>) as isize);
            let windows = windows
                .into_iter()
                .filter_map(|r| r.clip(screen).map(|a| a.shift(-x, -y)))
                .collect();
            let app = Self::prepare(screen, image, windows)?;
            ShowWindow(app.h, SW_SHOW);
            SetForegroundWindow(app.h);
            SetFocus(app.h);
            SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
            refresh(app.h);
            Ok(app)
        }
    }
    fn prepare(screen: Area, image: Bitmap, windows: Vec<Area>) -> Result<Self, &'static str> {
        unsafe {
            let Area(x, y, _, _) = screen;
            let (w, ht) = (screen.w(), screen.h());
            let bounds = Area(0, 0, w, ht);
            let frame = Bitmap::new(w, ht)?;
            let h = window(
                "PicoShot · 截图",
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                WS_POPUP | WS_CLIPCHILDREN,
                screen,
            );
            if h.is_null() {
                return Err("无法打开截图窗口。");
            }
            // A transient capture should appear immediately without a DWM transition.
            let disabled = 1i32;
            DwmSetWindowAttribute(
                h,
                DWMWA_TRANSITIONS_FORCEDISABLED as _,
                (&disabled as *const i32).cast(),
                size_of::<i32>() as _,
            );
            let dpi = GetDpiForWindow(h);
            let pt = cursor();
            let point = Pt(pt.0 - x, pt.1 - y);
            let mut app = Self {
                h,
                origin: Pt(x, y),
                bounds,
                windows,
                dpi,
                image,
                frame,
                ink: None,
                chrome: None,
                output: None,
                pin: false,
                ocr: None,
                diameter: 44,
                grain: 1,
                selection: None,
                hover: bounds,
                drag: Drag::None,
                point,
                tool: Tool::Select,
                marks: vec![],
                text: null_mut(),
                anchor: Pt(0, 0),
                edit_font: font(scale(20, dpi), 600),
                ui_font: font(scale(13, dpi), 500),
            };
            app.hover = app.hit(point);
            SetWindowLongPtrW(h, GWLP_USERDATA, app.frame.dc as isize);
            app.render()?;
            Ok(app)
        }
    }
    fn s(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
    fn monitor(&self, p: Pt) -> Area {
        workarea(Pt(p.0 + self.origin.0, p.1 + self.origin.1), false)
            .shift(-self.origin.0, -self.origin.1)
            .clip(self.bounds)
            .unwrap_or(self.bounds)
    }
    fn hit(&self, p: Pt) -> Area {
        self.windows
            .iter()
            .copied()
            .find(|a| a.has(p))
            .unwrap_or_else(|| self.monitor(p))
    }
    fn toolbar(&self, a: Area) -> Toolbar {
        let mode = if self.ocr.is_some() {
            Mode::Text
        } else if self.tool == Tool::Mosaic {
            Mode::Brush
        } else {
            Mode::Normal
        };
        Toolbar::new(a, self.monitor(Pt(a.2 - 1, a.3 - 1)), self.dpi, mode)
    }
    fn draw_bar(&mut self, a: Area) -> Result<(), &'static str> {
        let bar = self.toolbar(a);
        let active = if self.ocr.is_some() {
            6
        } else {
            TOOLS.iter().position(|t| *t == self.tool).unwrap()
        };
        if self.chrome.as_ref().is_none_or(|c| c.dpi != bar.dpi) {
            self.chrome = Some(Chrome::new(bar.dpi).map_err(|_| "无法创建工具栏。")?)
        }
        bar.draw(
            self.frame.dc,
            self.chrome.as_ref().unwrap(),
            State {
                active,
                point: self.point,
                diameter: self.diameter,
                grain: self.grain,
                status: self.ocr.as_ref().map(TextLayer::status),
                undo: !self.marks.is_empty(),
            },
        )
    }
    fn update_dpi(&mut self, a: Area) {
        let p = if self.selection.is_some() {
            Pt(a.2 - 1, a.3 - 1)
        } else {
            self.point
        };
        let dpi = dpi_at(Pt(p.0 + self.origin.0, p.1 + self.origin.1));
        if dpi != self.dpi {
            self.dpi = dpi;
            unsafe {
                DeleteObject(self.ui_font);
                self.ui_font = font(self.s(13), 500);
                let next = font(self.s(20), 600);
                if !self.text.is_null() {
                    SendMessageW(self.text, WM_SETFONT, next as _, 1);
                }
                DeleteObject(self.edit_font);
                self.edit_font = next;
            }
        }
    }
    fn brush_ring(&self, a: Area) {
        let Pt(x, y) = self.point;
        if !a.has(self.point)
            || (!matches!(self.drag, Drag::Draw) && self.toolbar(a).has(self.point))
        {
            return;
        }
        unsafe {
            let dc = self.frame.dc;
            let state = SaveDC(dc);
            SelectObject(dc, GetStockObject(HOLLOW_BRUSH));
            for (offset, color) in [(1, INK), (0, WHITE), (-1, INK)] {
                let r = self.diameter / 2 + offset;
                let pen = CreatePen(PS_SOLID, 1, color);
                let old = SelectObject(dc, pen);
                Ellipse(dc, x - r, y - r, x + r + 1, y + r + 1);
                SelectObject(dc, old);
                DeleteObject(pen);
            }
            RestoreDC(dc, state);
        }
    }
    fn draw_outline(&self, a: Area) {
        unsafe {
            let dc = self.frame.dc;
            let brush = CreateSolidBrush(BLUE);
            FrameRect(dc, &rect(a), brush);
            DeleteObject(brush);
            let mid = |v, w| (v + w) / 2;
            if self.selection.is_some() {
                for x in [a.0, mid(a.0, a.2), a.2] {
                    for y in [a.1, mid(a.1, a.3), a.3] {
                        if (x == a.0 || x == a.2 || y == a.1 || y == a.3)
                            && matches!(self.drag, Drag::None)
                        {
                            let r = self.s(3);
                            panel(dc, Area(x - r, y - r, x + r + 1, y + r + 1), WHITE, BLUE, 2);
                        }
                    }
                }
            }
            let monitor = self.monitor(Pt(a.0, a.1));
            let x =
                a.0.clamp(monitor.0, (monitor.2 - self.s(111)).max(monitor.0));
            let y = if a.1 - monitor.1 >= self.s(34) {
                a.1 - self.s(33)
            } else {
                a.1 + self.s(7)
            };
            let mut tag = Area(x, y, x + self.s(110), y + self.s(25));
            if self.selection.is_some() {
                let bar = self.toolbar(a);
                if tag.clip(bar.main).is_some() || bar.extra.is_some_and(|r| tag.clip(r).is_some())
                {
                    tag = tag.shift(0, a.1 + self.s(7) - tag.1);
                }
                if tag.has(self.point) && a.has(self.point) {
                    return;
                }
            }
            panel(dc, tag, INK, INK, self.s(7));
            label(
                dc,
                tag,
                &format!("{} × {}", a.w(), a.h()),
                WHITE,
                self.ui_font,
                DT_CENTER | DT_VCENTER,
            );
        }
    }
    fn compose(&mut self, r: Area) -> Result<(), &'static str> {
        if !self.frame.blit(&self.image, r) {
            return Err("选区绘制失败。");
        }
        self.frame.annotate(&mut self.ink, r, &self.marks, self.dpi)
    }
    fn render(&mut self) -> Result<(), &'static str> {
        let a = self.selection.unwrap_or(self.hover);
        self.update_dpi(a);
        self.frame.preview(&self.image, a);
        if a.w() > 0 && a.h() > 0 {
            self.frame
                .annotate(&mut self.ink, a, &self.marks, self.dpi)?;
            if let Some(ocr) = &self.ocr {
                ocr.draw(&mut self.frame, a)
            }
            self.draw_outline(a);
            if self.selection.is_some() {
                if self.tool == Tool::Mosaic && matches!(self.drag, Drag::None | Drag::Draw) {
                    self.brush_ring(a)
                }
                if matches!(self.drag, Drag::None | Drag::Slider | Drag::Words) {
                    self.draw_bar(a)?
                }
            }
        }
        refresh(self.h);
        Ok(())
    }
    fn start_text(&mut self, p: Pt, a: Area) {
        unsafe {
            let width = self.s(280).min(a.w());
            let height = self.s(34).min(a.h());
            self.anchor = Pt(
                p.0.min(a.2 - self.s(32)).max(a.0),
                p.1.min(a.3 - height).max(a.1),
            );
            let x = self.anchor.0;
            let y = self.anchor.1;
            self.text = CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32,
                x,
                y,
                width.min(a.2 - x),
                height,
                self.h,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(self.text, WM_SETFONT, self.edit_font as _, 1);
            SetFocus(self.text);
        }
    }
    fn end_text(&mut self, commit: bool) {
        unsafe {
            if self.text.is_null() {
                return;
            }
            if commit {
                let mut buf = vec![0u16; GetWindowTextLengthW(self.text) as usize + 1];
                let len = GetWindowTextW(self.text, buf.as_mut_ptr(), buf.len() as _) as usize;
                if len > 0 {
                    let mut m = Mark::new(Tool::Text, self.anchor);
                    m.dpi = self.dpi;
                    m.text = String::from_utf16_lossy(&buf[..len]);
                    self.marks.push(m);
                }
            }
            DestroyWindow(self.text);
            self.text = null_mut();
            SetFocus(self.h);
        }
    }
    fn snapshot(&mut self, r: Area) -> Result<Bitmap, &'static str> {
        self.compose(r)?;
        self.frame.crop(r)
    }
    fn complete(&mut self, r: Area, img: Bitmap, pin: bool) {
        self.output = Some(Shot::new(img, Pt(r.0 + self.origin.0, r.1 + self.origin.1)));
        self.pin = pin;
    }
    fn copy(&mut self) -> Result<bool, &'static str> {
        if let Some(layer) = &mut self.ocr {
            return match layer.copy(self.h) {
                Ok(done) => Ok(done),
                Err(e) => {
                    warning(self.h, e);
                    Ok(false)
                }
            };
        }
        self.export(false)
    }
    fn export(&mut self, save: bool) -> Result<bool, &'static str> {
        self.end_text(true);
        let Some(r) = self.selection else {
            return Ok(false);
        };
        if r.w() < 1 || r.h() < 1 {
            return Ok(false);
        }
        let path = if save {
            match crate::storage::save_dialog(self.h) {
                Ok(Some(p)) => Some(p),
                other => {
                    self.render()?;
                    if let Err(e) = other {
                        warning(self.h, e);
                    }
                    return Ok(false);
                }
            }
        } else {
            None
        };
        let img = self.snapshot(r)?;
        let result = match path {
            Some(path) => img.png(&path),
            None => img
                .clipboard(self.h)
                .and_then(|_| crate::storage::after_copy(&img)),
        };
        if let Err(e) = result {
            self.render()?;
            warning(self.h, e);
            return Ok(false);
        }
        self.complete(r, img, false);
        Ok(true)
    }
    fn button_down(&mut self, p: Pt, dbl: bool) -> Result<bool, &'static str> {
        unsafe {
            self.end_text(true);
            if let Some(a) = self.selection {
                self.point = p;
                let bar = self.toolbar(a);
                if let Some(i) = bar.hit(p) {
                    match i {
                        0..=5 => {
                            self.ocr = None;
                            self.tool = if self.tool == TOOLS[i] {
                                Tool::Select
                            } else {
                                TOOLS[i]
                            };
                        }
                        6 => {
                            self.tool = Tool::Select;
                            if self.ocr.take().is_none() {
                                let image = self.snapshot(a)?;
                                self.ocr = Some(TextLayer::start(self.h, &image))
                            }
                        }
                        7 => {
                            let img = self.snapshot(a)?;
                            self.complete(a, img, true);
                            return Ok(true);
                        }
                        8 => {
                            self.ocr = None;
                            self.marks.pop();
                        }
                        9 => return self.export(true),
                        10 => return Ok(true),
                        _ => return self.copy(),
                    }
                    self.render()?;
                    return Ok(false);
                }
                if bar.has(p) {
                    if self.tool == Tool::Mosaic {
                        if let Some(i) = bar.grains.iter().position(|r| r.has(p)) {
                            self.grain = i
                        }
                        if bar.slider.has(p) {
                            self.diameter = bar.value(p.0);
                            self.drag = Drag::Slider;
                            SetCapture(self.h);
                        }
                        self.render()?;
                    }
                    return Ok(false);
                }
                if let Some(ocr) = &mut self.ocr {
                    if a.has(p) && ocr.ready() {
                        ocr.select(a, p, true);
                        self.drag = Drag::Words;
                        SetCapture(self.h);
                        self.render()?
                    }
                    return Ok(false);
                }
                if dbl && a.has(p) && self.tool == Tool::Select {
                    return self.export(false);
                }
                let e = a.edges(p, self.s(5));
                if e != 0 && (self.tool == Tool::Select || !a.has(p)) {
                    self.drag = Drag::Resize(e, a)
                } else if a.has(p) {
                    match self.tool {
                        Tool::Select => self.drag = Drag::Move(p, a),
                        Tool::Text => {
                            self.start_text(p, a);
                            self.render()?;
                            return Ok(false);
                        }
                        _ => {
                            let mut mark = Mark::new(self.tool, p);
                            mark.dpi = self.dpi;
                            mark.diameter = self.diameter;
                            mark.cell = [5, 9, 15][self.grain];
                            self.marks.push(mark);
                            self.drag = Drag::Draw
                        }
                    }
                } else {
                    if !self.marks.is_empty() {
                        return Ok(false);
                    }
                    self.tool = Tool::Select;
                    self.drag = Drag::New(p, self.hit(p));
                }
            } else {
                self.drag = Drag::New(p, self.hit(p))
            }
            SetCapture(self.h);
            if self.tool == Tool::Mosaic {
                self.render()?
            }
            Ok(false)
        }
    }
    fn motion(&mut self, p: Pt, up: bool) -> Result<(), &'static str> {
        unsafe {
            let last = self.point;
            self.point = p;
            let p = self.bounds.bound(p);
            match self.drag {
                Drag::None => {
                    if up {
                        return Ok(());
                    }
                    let mut repaint = false;
                    let shape = if let Some(a) = self.selection {
                        let bar = self.toolbar(a);
                        repaint = bar.hit(p) != bar.hit(last) || self.tool == Tool::Mosaic;
                        if bar.has(p) {
                            IDC_HAND
                        } else if self.ocr.is_some() && a.has(p) {
                            IDC_IBEAM
                        } else {
                            match a.edges(p, self.s(5)) {
                                5 | 10 => IDC_SIZENWSE,
                                6 | 9 => IDC_SIZENESW,
                                L | R => IDC_SIZEWE,
                                T | B => IDC_SIZENS,
                                _ if a.has(p) && self.tool == Tool::Select => IDC_SIZEALL,
                                _ if a.has(p) && self.tool == Tool::Text => IDC_IBEAM,
                                _ => IDC_CROSS,
                            }
                        }
                    } else {
                        let a = self.hit(p);
                        if self.hover != a {
                            self.hover = a;
                            repaint = true
                        }
                        IDC_CROSS
                    };
                    SetCursor(LoadCursorW(null_mut(), shape));
                    if !repaint {
                        return Ok(());
                    }
                }
                Drag::Slider => {
                    if let Some(a) = self.selection {
                        self.diameter = self.toolbar(a).value(p.0)
                    }
                }
                Drag::Words => {
                    if let (Some(a), Some(layer)) = (self.selection, &mut self.ocr) {
                        layer.select(a, p, false)
                    }
                }
                Drag::New(from, hover) => {
                    let a = Area::from(from, p);
                    self.selection = Some(
                        if up && (a.w() == 0 || a.h() == 0 || a.w().max(a.h()) < 3) {
                            hover
                        } else {
                            a
                        },
                    );
                }
                Drag::Resize(e, a) => self.selection = Some(a.resized(e, p)),
                Drag::Move(from, a) => {
                    let next = a.moved(from, p, self.bounds);
                    if let Some(prev) = self.selection {
                        for m in &mut self.marks {
                            m.shift(next.0 - prev.0, next.1 - prev.1);
                        }
                    }
                    self.selection = Some(next)
                }
                Drag::Draw => {
                    if let (Some(m), Some(r)) = (self.marks.last_mut(), self.selection) {
                        let end = r.bound(p);
                        if matches!(m.tool, Tool::Pen | Tool::Mosaic) && end != m.b {
                            m.path.push(m.b)
                        }
                        m.b = end;
                        if up && m.tool != Tool::Mosaic && m.a == m.b && m.path.is_empty() {
                            self.marks.pop();
                        }
                    }
                }
            }
            if up {
                ReleaseCapture();
                self.drag = Drag::None
            }
            self.render()
        }
    }
    pub fn handle(&mut self, msg: &MSG) -> Result<bool, &'static str> {
        let p = Pt(msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32);
        if msg.message == WM_KEYDOWN {
            let key = msg.wParam as u16;
            if !self.text.is_null() {
                if matches!(key, VK_ESCAPE | VK_RETURN) {
                    self.end_text(key == VK_RETURN);
                    self.render()?
                } else if key == b'S' as u16 && down(VK_CONTROL) {
                    return self.export(true);
                } else {
                    dispatch(msg)
                }
            } else if key == VK_ESCAPE {
                return Ok(true);
            } else if matches!(self.drag, Drag::None) {
                if key == VK_RETURN {
                    return self.copy();
                }
                if self.tool == Tool::Mosaic && matches!(key, VK_OEM_4 | VK_OEM_6) {
                    self.diameter =
                        (self.diameter + if key == VK_OEM_4 { -4 } else { 4 }).clamp(12, 84);
                    self.render()?
                }
                if down(VK_CONTROL) {
                    match key as u8 {
                        b'S' => return self.export(true),
                        b'C' => return self.copy(),
                        b'A' => {
                            if let Some(layer) = &mut self.ocr {
                                layer.all();
                                self.render()?
                            }
                        }
                        b'Z' => {
                            self.ocr = None;
                            self.marks.pop();
                            self.render()?
                        }
                        _ => {}
                    }
                }
            }
            return Ok(false);
        }
        if msg.hwnd != self.h {
            dispatch(msg);
            return Ok(false);
        }
        match msg.message {
            OCR_READY => {
                if let Some(layer) = &mut self.ocr {
                    layer.poll();
                    self.render()?
                }
            }
            RESCALE => self.render()?,
            WM_MOUSEWHEEL if self.tool == Tool::Mosaic && matches!(self.drag, Drag::None) => {
                self.diameter = (self.diameter
                    + if (msg.wParam >> 16) as i16 > 0 { 4 } else { -4 })
                .clamp(12, 84);
                self.render()?
            }
            CLOSE | MONITORS | WM_RBUTTONUP => return Ok(true),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                return self.button_down(p, msg.message == WM_LBUTTONDBLCLK)
            }
            WM_MOUSEMOVE | WM_LBUTTONUP => self.motion(p, msg.message == WM_LBUTTONUP)?,
            _ => dispatch(msg),
        }
        Ok(false)
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            if GetCapture() == self.h {
                ReleaseCapture();
            }
            SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
            DestroyWindow(self.h);
            DeleteObject(self.edit_font);
            DeleteObject(self.ui_font);
        }
    }
}

#[cfg(test)]
#[path = "../tests/overlay.rs"]
mod tests;
