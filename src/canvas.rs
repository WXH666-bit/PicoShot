use crate::{model::*, native::*};
use std::{os::windows::ffi::OsStrExt, path::Path};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows_numerics::Vector2;
use windows_sys::Win32::{
    Graphics::GdiPlus as gp,
    System::{DataExchange::*, Memory::*},
};

pub struct Bitmap {
    pub dc: HDC,
    handle: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}
fn header(w: i32, h: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as _,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
    }
}
impl Bitmap {
    pub fn new(w: i32, h: i32) -> Result<Self, &'static str> {
        unsafe {
            if w < 1 || h < 1 {
                return Err("截图尺寸无效。");
            }
            let dc = CreateCompatibleDC(null_mut());
            let info = BITMAPINFO {
                bmiHeader: header(w, h),
                ..Default::default()
            };
            let mut bits = null_mut();
            let handle = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if dc.is_null() || handle.is_null() {
                DeleteDC(dc);
                DeleteObject(handle);
                return Err("无法创建截图位图。");
            }
            let old = SelectObject(dc, handle);
            Ok(Self {
                dc,
                old,
                handle,
                bits: bits.cast(),
                w,
                h,
            })
        }
    }
    pub fn freeze(screen: Area) -> Result<Self, &'static str> {
        unsafe {
            let image = Self::new(screen.w(), screen.h())?;
            let desktop = GetDC(null_mut());
            let ok = BitBlt(
                image.dc,
                0,
                0,
                image.w,
                image.h,
                desktop,
                screen.0,
                screen.1,
                SRCCOPY | CAPTUREBLT,
            );
            ReleaseDC(null_mut(), desktop);
            if ok == 0 {
                return Err("无法读取当前桌面。");
            }
            Ok(image)
        }
    }
    pub fn blit(&self, src: &Self, r: Area) -> bool {
        unsafe { BitBlt(self.dc, r.0, r.1, r.w(), r.h(), src.dc, r.0, r.1, SRCCOPY) != 0 }
    }
    pub fn crop(&self, r: Area) -> Result<Self, &'static str> {
        unsafe {
            if r.clip(Area(0, 0, self.w, self.h)) != Some(r) {
                return Err("选区无效。");
            }
            let out = Self::new(r.w(), r.h())?;
            if BitBlt(out.dc, 0, 0, r.w(), r.h(), self.dc, r.0, r.1, SRCCOPY) == 0 {
                return Err("无法复制选区。");
            }
            GdiFlush();
            Ok(out)
        }
    }
    // Blend only the pixels outside the selection. Keep one working frame
    // and the frozen source instead of caching another desktop-sized bitmap.
    pub fn preview(&mut self, image: &Self, selected: Area) {
        assert_eq!((self.w, self.h), (image.w, image.h));
        let bounds = Area(0, 0, self.w, self.h);
        let selected = selected.clip(bounds).unwrap_or_default();
        let width = self.w as usize;
        let count = width * self.h as usize;
        unsafe {
            GdiFlush();
            let src = std::slice::from_raw_parts(image.bits, count);
            let dst = std::slice::from_raw_parts_mut(self.bits, count);
            let dim = |to: &mut [u32], from: &[u32]| {
                for (d, s) in to.iter_mut().zip(from) {
                    *d = (*s & 0xfefefe) >> 1;
                }
            };
            let top = selected.1 as usize * width;
            let bottom = selected.3 as usize * width;
            dim(&mut dst[..top], &src[..top]);
            dim(&mut dst[bottom..], &src[bottom..]);
            let left = selected.0 as usize;
            let right = selected.2 as usize;
            for (d, s) in dst[top..bottom]
                .chunks_exact_mut(width)
                .zip(src[top..bottom].chunks_exact(width))
            {
                dim(&mut d[..left], &s[..left]);
                d[left..right].copy_from_slice(&s[left..right]);
                dim(&mut d[right..], &s[right..]);
            }
        }
    }
    pub fn bounds(&self) -> Area {
        Area(0, 0, self.w, self.h)
    }
    pub fn gray(&self) -> Vec<u8> {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, self.w as usize * self.h as usize)
                .iter()
                .map(|&p| {
                    ((77 * ((p >> 16) & 255) + 150 * ((p >> 8) & 255) + 29 * (p & 255)) >> 8) as u8
                })
                .collect()
        }
    }
    pub fn highlight(&mut self, boxes: impl Iterator<Item = Area>) {
        unsafe {
            GdiFlush();
            for r in boxes.filter_map(|r| r.clip(self.bounds())) {
                for y in r.1..r.3 {
                    let row = self.bits.add((y * self.w + r.0) as usize);
                    for p in std::slice::from_raw_parts_mut(row, r.w() as usize) {
                        *p = ((*p & 0xfefefe) >> 1) + 0x20597f;
                    }
                }
            }
        }
    }
    // Merge round brush impressions into scanlines. Each touched tile samples
    // its original color once, even when the path doubles back on itself.
    fn mosaic(&mut self, area: Area, m: &Mark) {
        let Some(r) = area.clip(self.bounds()) else {
            return;
        };
        let radius = (m.diameter / 2).max(1);
        let cell = m.cell.max(1);
        let mut rows = vec![Vec::new(); r.h() as usize];
        let mut a = m.a;
        for &b in m.path.iter().chain([&m.b]) {
            let steps = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) / (radius / 4).max(1) + 1).max(1);
            for i in 0..=steps {
                let x = a.0 + (b.0 - a.0) * i / steps;
                let y = a.1 + (b.1 - a.1) * i / steps;
                for j in (y - radius).max(r.1)..=(y + radius).min(r.3 - 1) {
                    let dx = (radius * radius - (j - y) * (j - y)).isqrt();
                    let span = ((x - dx).max(r.0), (x + dx + 1).min(r.2));
                    if span.0 >= span.1 {
                        continue;
                    }
                    let row: &mut Vec<(i32, i32)> = &mut rows[(j - r.1) as usize];
                    if let Some(last) = row.last_mut() {
                        if last.0 <= span.1 && last.1 >= span.0 {
                            last.0 = last.0.min(span.0);
                            last.1 = last.1.max(span.1);
                            continue;
                        }
                    }
                    row.push(span)
                }
            }
            a = b;
        }
        unsafe {
            GdiFlush();
        }
        let px =
            unsafe { std::slice::from_raw_parts_mut(self.bits, self.w as usize * self.h as usize) };
        let mut cache = vec![None; ((r.w() + cell - 1) / cell) as usize];
        for (row, spans) in rows.into_iter().enumerate() {
            let y = r.1 + row as i32;
            if row % cell as usize == 0 {
                cache.fill(None)
            }
            for (mut x, end) in spans {
                while x < end {
                    let col = (x - r.0) / cell;
                    let x0 = r.0 + col * cell;
                    let x1 = (x0 + cell).min(r.2);
                    let color = *cache[col as usize].get_or_insert_with(|| {
                        let y0 = y - (y - r.1) % cell;
                        let y1 = (y0 + cell).min(r.3);
                        let mut sum = [0u32; 3];
                        for j in y0..y1 {
                            for &p in &px[(j * self.w + x0) as usize..(j * self.w + x1) as usize] {
                                sum[0] += p & 255;
                                sum[1] += (p >> 8) & 255;
                                sum[2] += (p >> 16) & 255;
                            }
                        }
                        let n = ((x1 - x0) * (y1 - y0)) as u32;
                        (sum[0] / n) | ((sum[1] / n) << 8) | ((sum[2] / n) << 16)
                    });
                    let stop = x1.min(end);
                    px[(y * self.w + x) as usize..(y * self.w + stop) as usize].fill(color);
                    x = stop;
                }
            }
        }
    }
    pub(crate) fn dib(&self) -> Result<HGLOBAL, &'static str> {
        unsafe {
            let bytes = self.w as usize * self.h as usize * 4;
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes + size_of::<BITMAPINFOHEADER>());
            let dst = GlobalLock(h).cast::<BITMAPINFOHEADER>();
            if dst.is_null() {
                GlobalFree(h);
                return Err("剪贴板内存分配失败。");
            }
            // Clipboard history expects bottom-up scanlines. The render target
            // and PNG encoder still use the original top-down layout.
            let mut info = header(self.w, self.h);
            info.biHeight = self.h;
            dst.write(info);
            GdiFlush();
            let width = self.w as usize;
            let height = self.h as usize;
            let pixels = dst.add(1).cast::<u32>();
            for row in 0..height {
                std::ptr::copy_nonoverlapping(
                    self.bits.add((height - 1 - row) * width),
                    pixels.add(row * width),
                    width,
                );
            }
            GlobalUnlock(h);
            Ok(h)
        }
    }
    pub fn clipboard(&self, owner: HWND) -> Result<(), &'static str> {
        unsafe {
            const CF_DIB: u32 = 8;
            let h = self.dib()?;
            put_clipboard(owner, CF_DIB, h)
        }
    }
    pub fn png(&self, path: &Path) -> Result<(), &'static str> {
        unsafe {
            const PNG: windows_sys::core::GUID =
                windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
            const RGB32: i32 = 0x22009;
            let mut token = 0;
            let startup = gp::GdiplusStartupInput {
                GdiplusVersion: 1,
                SuppressExternalCodecs: 1,
                ..Default::default()
            };
            if gp::GdiplusStartup(&mut token, &startup, null_mut()) != gp::Ok {
                return Err("无法初始化 PNG 编码器。");
            }
            let mut bitmap = null_mut();
            GdiFlush();
            let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
            let mut ok = false;
            if gp::GdipCreateBitmapFromScan0(
                self.w,
                self.h,
                self.w * 4,
                RGB32,
                self.bits.cast(),
                &mut bitmap,
            ) == gp::Ok
            {
                ok = gp::GdipSaveImageToFile(bitmap.cast(), name.as_ptr(), &PNG, null()) == gp::Ok;
                gp::GdipDisposeImage(bitmap.cast());
            }
            gp::GdiplusShutdown(token);
            if ok {
                Ok(())
            } else {
                Err("PNG 保存失败，请检查保存位置。")
            }
        }
    }
}
pub fn copy_text(owner: HWND, text: &str) -> Result<(), &'static str> {
    let data = wide(text);
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        let p = GlobalLock(h).cast::<u16>();
        if p.is_null() {
            GlobalFree(h);
            return Err("无法分配剪贴板内存。");
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        GlobalUnlock(h);
        put_clipboard(owner, 13, h)
    }
}
unsafe fn put_clipboard(owner: HWND, format: u32, h: HGLOBAL) -> Result<(), &'static str> {
    if OpenClipboard(owner) == 0 {
        GlobalFree(h);
        return Err("剪贴板正忙，请重试。");
    }
    let ok = EmptyClipboard() != 0 && !SetClipboardData(format, h).is_null();
    CloseClipboard();
    if !ok {
        GlobalFree(h);
        return Err("无法写入剪贴板。");
    }
    Ok(())
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.handle);
            DeleteDC(self.dc);
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Box,
    Arrow,
    Pen,
    Text,
    Mosaic,
}
pub struct Mark {
    pub tool: Tool,
    pub a: Pt,
    pub b: Pt,
    pub path: Vec<Pt>,
    pub text: String,
    pub diameter: i32,
    pub cell: i32,
    pub dpi: u32,
}
impl Mark {
    pub fn new(tool: Tool, a: Pt) -> Self {
        Self {
            tool,
            a,
            b: a,
            path: vec![],
            text: String::new(),
            diameter: 44,
            cell: 9,
            dpi: 0,
        }
    }
    pub fn shift(&mut self, x: i32, y: i32) {
        let shift = |p: &mut Pt| {
            p.0 += x;
            p.1 += y;
        };
        shift(&mut self.a);
        shift(&mut self.b);
        self.path.iter_mut().for_each(shift);
    }
}
pub fn fill(dc: HDC, a: Area, c: u32) {
    unsafe {
        let b = CreateSolidBrush(c);
        FillRect(dc, &rect(a), b);
        DeleteObject(b);
    }
}
pub fn panel(dc: HDC, a: Area, bg: u32, border: u32, r: i32) {
    unsafe {
        let p = CreatePen(PS_SOLID, 1, border);
        let b = CreateSolidBrush(bg);
        let op = SelectObject(dc, p);
        let ob = SelectObject(dc, b);
        RoundRect(dc, a.0, a.1, a.2, a.3, r, r);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        DeleteObject(p);
        DeleteObject(b);
    }
}
pub fn label(dc: HDC, a: Area, s: &str, color: u32, f: HFONT, align: u32) {
    unsafe {
        let old = SelectObject(dc, f);
        SetTextColor(dc, color);
        SetBkMode(dc, TRANSPARENT as i32);
        DrawTextW(
            dc,
            wide(s).as_ptr(),
            -1,
            &mut rect(a),
            DT_SINGLELINE | DT_NOPREFIX | align,
        );
        SelectObject(dc, old);
    }
}
pub struct Ink {
    pub(crate) target: ID2D1DCRenderTarget,
    pub(crate) brush: ID2D1SolidColorBrush,
}
impl Ink {
    pub(crate) fn new() -> windows::core::Result<Self> {
        unsafe {
            let f: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = f.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.,
                dpiY: 96.,
                ..Default::default()
            })?;
            let brush = target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.,
                    g: 0.22,
                    b: 0.22,
                    a: 1.,
                },
                None,
            )?;
            Ok(Self { target, brush })
        }
    }
    fn draw(&self, dc: HDC, r: Area, m: &Mark, width: f32) -> windows::core::Result<()> {
        unsafe {
            use windows::Win32::{Foundation::RECT as Rect, Graphics::Gdi::HDC as Dc};
            let t = &self.target;
            t.BindDC(
                Dc(dc),
                &Rect {
                    left: r.0,
                    top: r.1,
                    right: r.2,
                    bottom: r.3,
                },
            )?;
            t.BeginDraw();
            let point = |p: Pt| Vector2 {
                X: (p.0 - r.0) as f32,
                Y: (p.1 - r.1) as f32,
            };
            let line = |a, b| t.DrawLine(a, b, &self.brush, width, None);
            let a = point(m.a);
            let b = point(m.b);
            match m.tool {
                Tool::Box => t.DrawRectangle(
                    &D2D_RECT_F {
                        left: a.X.min(b.X),
                        top: a.Y.min(b.Y),
                        right: a.X.max(b.X),
                        bottom: a.Y.max(b.Y),
                    },
                    &self.brush,
                    width,
                    None,
                ),
                Tool::Arrow => {
                    line(a, b);
                    let angle = (b.Y - a.Y).atan2(b.X - a.X);
                    let len = (width * 5.0).min((b.Y - a.Y).hypot(b.X - a.X) * 0.45);
                    for q in [angle - 0.5, angle + 0.5] {
                        line(
                            b,
                            Vector2 {
                                X: b.X - len * q.cos(),
                                Y: b.Y - len * q.sin(),
                            },
                        )
                    }
                }
                Tool::Pen => {
                    let mut prev = a;
                    for p in &m.path {
                        let v = point(*p);
                        line(prev, v);
                        prev = v;
                    }
                    line(prev, b);
                }
                _ => {}
            }
            t.EndDraw(None, None)
        }
    }
}
impl Bitmap {
    pub fn annotate(
        &mut self,
        ink: &mut Option<Ink>,
        area: Area,
        marks: &[Mark],
        dpi: u32,
    ) -> Result<(), &'static str> {
        for m in marks {
            let s = |v| scale(v, if m.dpi == 0 { dpi } else { m.dpi });
            match m.tool {
                Tool::Mosaic => self.mosaic(area, m),
                Tool::Text => unsafe {
                    let f = font(s(20), 600);
                    let state = SaveDC(self.dc);
                    IntersectClipRect(self.dc, area.0, area.1, area.2, area.3);
                    label(
                        self.dc,
                        Area(m.a.0, m.a.1, area.2, area.3),
                        &m.text,
                        0x3838ff,
                        f,
                        DT_LEFT,
                    );
                    RestoreDC(self.dc, state);
                    DeleteObject(f);
                },
                _ => {
                    if ink.is_none() {
                        *ink = Some(Ink::new().map_err(|_| "无法初始化 Direct2D。")?)
                    }
                    ink.as_ref()
                        .unwrap()
                        .draw(self.dc, area, m, s(3) as f32)
                        .map_err(|_| "无法绘制标注。")?;
                }
            }
        }
        Ok(())
    }
}
