use crate::{canvas::Ink, model::*, native::*};
use windows::Win32::{
    Foundation::RECT as Rect,
    Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Gdi::HDC as Dc,
    },
};
use windows_numerics::Vector2;
pub const ITEMS: [&str; 12] = [
    "移动选区",
    "矩形",
    "箭头",
    "画笔",
    "文字",
    "马赛克",
    "识别文字",
    "贴图置顶",
    "撤销",
    "保存 PNG",
    "取消",
    "复制图片",
];
const INK: u32 = 0x483123;
const WHITE: u32 = 0xffffff;
const BLUE: u32 = 0xd55c08;

pub struct Chrome {
    ink: Ink,
    format: IDWriteTextFormat,
    pub dpi: u32,
}
impl Chrome {
    pub fn new(dpi: u32) -> windows::core::Result<Self> {
        unsafe {
            let ink = Ink::new()?;
            let font: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = font.CreateTextFormat(
                windows::core::w!("Microsoft YaHei UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13. * dpi as f32 / 96.,
                windows::core::w!("zh-CN"),
            )?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let params = font.CreateCustomRenderingParams(
                2.2,
                0.7,
                0.,
                DWRITE_PIXEL_GEOMETRY_FLAT,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
            )?;
            ink.target.SetTextRenderingParams(&params);
            ink.target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Self { ink, format, dpi })
        }
    }
}
pub struct Toolbar {
    pub main: Area,
    pub buttons: [Area; 12],
    pub extra: Option<Area>,
    pub slider: Area,
    pub grains: [Area; 3],
    pub screen: Area,
    pub dpi: u32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Brush,
    Text,
}
pub struct State<'a> {
    pub active: usize,
    pub point: Pt,
    pub diameter: i32,
    pub grain: usize,
    pub status: Option<&'a str>,
    pub undo: bool,
}
impl Toolbar {
    pub fn new(a: Area, screen: Area, dpi: u32, mode: Mode) -> Self {
        // Use the same rounded pixel sizes for measuring and positioning.
        let full_width = |dpi| scale(36, dpi) * 12 + scale(10, dpi) + scale(8, dpi) * 3;
        let rows = if screen.w() >= full_width(dpi) { 1 } else { 2 };
        let dpi = dpi
            .min((screen.w() * 96 / 280).max(48) as u32)
            .min((screen.h() * 96 / (36 * rows + 60)).max(48) as u32);
        let s = |v| scale(v, dpi);
        let cols = if screen.w() >= full_width(dpi) { 12 } else { 6 };
        let step = s(36);
        let pad = s(10) / 2;
        let sep = |i| {
            if cols == 12 {
                s(8) * (i / 6 + (i >= 8) as i32 + (i >= 10) as i32)
            } else {
                0
            }
        };
        let width = step * cols + s(10) + sep(11);
        let height = step * (12 / cols) + s(10);
        let more = if mode == Mode::Normal {
            0
        } else {
            s(if mode == Mode::Brush { 46 } else { 36 })
        };
        let block = a.toolbar(screen, width, height + more, s(10));
        let above = block.3 <= a.1;
        let y = block.1 + if above { more } else { 0 };
        let main = Area(block.0, y, block.2, y + height);
        let buttons = std::array::from_fn(|i| {
            let i = i as i32;
            let x = main.0 + pad + i % cols * step + sep(i);
            let y = main.1 + pad + i / cols * step;
            Area(x, y, x + step, y + step)
        });
        let width = s(if mode == Mode::Brush { 338 } else { 250 }).min(screen.w());
        let anchor = buttons[if mode == Mode::Brush { 5 } else { 6 }];
        let left = ((anchor.0 + anchor.2 - width) / 2).clamp(screen.0, screen.2 - width);
        let y = if above { block.1 } else { main.3 + s(6) };
        let e = Area(left, y, left + width, y + more - s(6));
        let extra = (more > 0).then_some(e);
        let grains = std::array::from_fn(|i| {
            let x = e.2 - s(7 + (3 - i as i32) * 28);
            Area(x, y + s(6), x + s(28), e.3 - s(6))
        });
        let slider = Area(left + s(46), y + s(4), e.2 - s(201), e.3 - s(4));
        Self {
            main,
            buttons,
            extra,
            slider,
            grains,
            screen,
            dpi,
        }
    }
    pub fn hit(&self, p: Pt) -> Option<usize> {
        self.buttons.iter().position(|b| b.has(p))
    }
    pub fn has(&self, p: Pt) -> bool {
        self.main.has(p) || self.extra.is_some_and(|e| e.has(p))
    }
    pub fn value(&self, x: i32) -> i32 {
        let w = self.slider.w().max(1);
        12 + 2 * (((x - self.slider.0).clamp(0, w) * 36 + w / 2) / w)
    }
    pub fn draw(&self, dc: HDC, chrome: &Chrome, state: State) -> Result<(), &'static str> {
        let s = |n| scale(n, self.dpi);
        let hover = self.hit(state.point);
        let ink = &chrome.ink;
        let tooltip = hover.map(|i| {
            let r = self.buttons[i];
            let title = if i == 11 && state.status.is_some() {
                "复制文字"
            } else {
                ITEMS[i]
            };
            let x = ((r.0 + r.2) / 2 - s(43)).clamp(self.screen.0, self.screen.2 - s(86));
            let start = self.extra.map_or(self.main.1, |e| self.main.1.min(e.1));
            let end = self.extra.map_or(self.main.3, |e| self.main.3.max(e.3));
            let y = if start - self.screen.1 >= s(32) {
                start - s(31)
            } else {
                (end + s(4)).min(self.screen.3 - s(27))
            };
            (Area(x, y, x + s(86), y + s(27)), title)
        });
        let mut origin = self.main;
        for r in self.extra.into_iter().chain(tooltip.map(|(r, _)| r)) {
            origin = Area(
                origin.0.min(r.0),
                origin.1.min(r.1),
                origin.2.max(r.2),
                origin.3.max(r.3),
            );
        }
        let t = &ink.target;
        let b = &ink.brush;
        let px = self.dpi as f32 / 96.;
        unsafe {
            t.BindDC(
                Dc(dc),
                &Rect {
                    left: origin.0,
                    top: origin.1,
                    right: origin.2,
                    bottom: origin.3,
                },
            )
            .map_err(|_| "无法绘制工具栏。")?;
            t.BeginDraw();
            let color = |c: u32, alpha: f32| {
                b.SetColor(&D2D1_COLOR_F {
                    r: (c & 255) as f32 / 255.,
                    g: ((c >> 8) & 255) as f32 / 255.,
                    b: (c >> 16) as f32 / 255.,
                    a: alpha,
                })
            };
            let rounded = |r: Area, radius: f32, bg, border| {
                let shape = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: (r.0 - origin.0) as f32 + 0.5,
                        top: (r.1 - origin.1) as f32 + 0.5,
                        right: (r.2 - origin.0) as f32 - 0.5,
                        bottom: (r.3 - origin.1) as f32 - 0.5,
                    },
                    radiusX: radius * px,
                    radiusY: radius * px,
                };
                color(bg, 1.);
                t.FillRoundedRectangle(&shape, b);
                color(border, 1.);
                t.DrawRoundedRectangle(&shape, b, 1., None);
            };
            rounded(self.main, 8., WHITE, 0xdacbbc);
            for (i, r) in self.buttons.iter().enumerate() {
                let active = i == state.active;
                let hot = hover == Some(i);
                if i > 0 && r.0 - self.buttons[i - 1].2 > s(4) {
                    let x = (r.0 - origin.0 - s(4)) as f32;
                    color(0xe4dcd4, 1.);
                    t.DrawLine(
                        Vector2 {
                            X: x,
                            Y: (self.main.1 - origin.1) as f32 + 13. * px,
                        },
                        Vector2 {
                            X: x,
                            Y: (self.main.1 - origin.1) as f32 + 33. * px,
                        },
                        b,
                        px,
                        None,
                    )
                }
                if i == 11 || active || hot {
                    let (bg, edge) = if i == 11 {
                        let c = if hot { 0xcf5800 } else { 0xf16a13 };
                        (c, c)
                    } else if active {
                        (0xffefe4, 0xffd2b3)
                    } else {
                        (0xf8f2ee, 0xf8f2ee)
                    };
                    let d = s(2);
                    rounded(Area(r.0 + d, r.1 + d, r.2 - d, r.3 - d), 6., bg, edge)
                }
                let fg = match i {
                    11 => WHITE,
                    8 if !state.undo => 0xc2b9ad,
                    _ if active => BLUE,
                    _ => INK,
                };
                color(fg, 1.);
                let cx = ((r.0 + r.2) / 2 - origin.0) as f32;
                let cy = ((r.1 + r.3) / 2 - origin.1) as f32;
                // The glyph paths use a 24-unit grid inside a 20-DIP icon.
                let px = px * 20. / 24.;
                let p = |x: i32, y: i32| Vector2 {
                    X: cx + x as f32 * px,
                    Y: cy + y as f32 * px,
                };
                let path = |points: &[(i32, i32)]| {
                    let rad = if i == 11 { 1.35 * px } else { px };
                    let mut prev = None;
                    for &(x, y) in points {
                        let here = p(x, y);
                        if let Some(before) = prev {
                            t.DrawLine(before, here, b, rad * 2., None)
                        }
                        t.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: here,
                                radiusX: rad,
                                radiusY: rad,
                            },
                            b,
                        );
                        prev = Some(here)
                    }
                };
                match i {
                    0 => {
                        path(&[(-8, -9), (8, -2), (1, 1), (-2, 8), (-8, -9)]);
                        path(&[(1, 1), (8, 8)])
                    }
                    1 => t.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: cx - 9. * px,
                                top: cy - 7. * px,
                                right: cx + 9. * px,
                                bottom: cy + 7. * px,
                            },
                            radiusX: 2. * px,
                            radiusY: 2. * px,
                        },
                        b,
                        2. * px,
                        None,
                    ),
                    2 => {
                        path(&[(-8, 8), (8, -8)]);
                        path(&[(-3, -8), (8, -8), (8, 3)])
                    }
                    3 => {
                        path(&[(-9, 9), (-8, 3), (4, -9), (9, -4), (-3, 8), (-9, 9)]);
                        path(&[(1, -6), (6, -1)])
                    }
                    4 => {
                        path(&[(-8, -4), (-8, -8), (8, -8), (8, -4)]);
                        path(&[(0, -8), (0, 8)]);
                        path(&[(-4, 8), (4, 8)])
                    }
                    5 => {
                        for x in -1..=1 {
                            for y in -1..=1 {
                                color(fg, if (x + y) % 2 == 0 { 1. } else { 0.42 });
                                let v = p(x * 7, y * 7);
                                t.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: v.X - 3. * px,
                                            top: v.Y - 3. * px,
                                            right: v.X + 3. * px,
                                            bottom: v.Y + 3. * px,
                                        },
                                        radiusX: px,
                                        radiusY: px,
                                    },
                                    b,
                                )
                            }
                        }
                    }
                    6 => {
                        for x in [-1, 1] {
                            for y in [-1, 1] {
                                path(&[(x * 5, y * 9), (x * 9, y * 9), (x * 9, y * 5)])
                            }
                        }
                        path(&[(-4, 4), (0, -5), (4, 4)]);
                        path(&[(-3, 1), (3, 1)])
                    }
                    7 => {
                        path(&[(1, -10), (10, -1)]);
                        path(&[(2, -9), (-4, -2), (-8, -2), (2, 8), (2, 4), (9, -2)]);
                        path(&[(-3, 3), (-9, 9)])
                    }
                    8 => {
                        path(&[(-3, -8), (-9, -2), (-3, 4)]);
                        path(&[(-9, -2), (2, -2), (6, -1), (8, 2), (9, 7)])
                    }
                    9 => {
                        path(&[(0, -9), (0, 3)]);
                        path(&[(-5, -2), (0, 3), (5, -2)]);
                        path(&[(-9, 3), (-9, 8), (9, 8), (9, 3)])
                    }
                    10 => {
                        path(&[(-7, -7), (7, 7)]);
                        path(&[(-7, 7), (7, -7)])
                    }
                    _ => path(&[(-8, 0), (-3, 5), (8, -6)]),
                }
            }
            let text = |r: Area, v: &str, c| {
                color(c, 1.);
                let a = r.shift(-origin.0, -origin.1);
                let rect = D2D_RECT_F {
                    left: a.0 as f32,
                    top: a.1 as f32,
                    right: a.2 as f32,
                    bottom: a.3 as f32,
                };
                t.DrawText(
                    &v.encode_utf16().collect::<Vec<_>>(),
                    &chrome.format,
                    &rect,
                    b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            };
            if let Some(e) = self.extra {
                rounded(e, 8., WHITE, 0xdacbbc);
                if let Some(v) = state.status {
                    text(e, v, BLUE)
                } else {
                    let l = self.slider;
                    let y = (e.1 + e.3) / 2;
                    text(Area(e.0, e.1, l.0, e.3), "笔刷", INK);
                    text(
                        Area(l.2 + s(4), e.1, l.2 + s(61), e.3),
                        &format!("{} px", state.diameter),
                        INK,
                    );
                    let separator = (l.2 + s(63) - origin.0) as f32;
                    let row = (y - origin.1) as f32;
                    color(0xe4dcd4, 1.);
                    t.DrawLine(
                        Vector2 {
                            X: separator,
                            Y: row - 10. * px,
                        },
                        Vector2 {
                            X: separator,
                            Y: row + 10. * px,
                        },
                        b,
                        px,
                        None,
                    );
                    text(Area(l.2 + s(65), e.1, self.grains[0].0, e.3), "颗粒", INK);
                    let x = l.0 + (state.diameter - 12) * l.w() / 72;
                    color(0xebe1da, 1.);
                    let start = Vector2 {
                        X: (l.0 - origin.0) as f32,
                        Y: row,
                    };
                    let thumb = Vector2 {
                        X: (x - origin.0) as f32,
                        Y: row,
                    };
                    t.DrawLine(
                        start,
                        Vector2 {
                            X: (l.2 - origin.0) as f32,
                            Y: row,
                        },
                        b,
                        4. * px,
                        None,
                    );
                    color(BLUE, 1.);
                    t.DrawLine(start, thumb, b, 4. * px, None);
                    for (r, c) in [(7., BLUE), (4.5, WHITE)] {
                        color(c, 1.);
                        t.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: thumb,
                                radiusX: r * px,
                                radiusY: r * px,
                            },
                            b,
                        )
                    }
                    for (i, &r) in self.grains.iter().enumerate() {
                        if i == state.grain {
                            rounded(r, 6., 0xffefe4, 0xffd2b3)
                        }
                        text(
                            r,
                            ["细", "中", "粗"][i],
                            if i == state.grain { BLUE } else { INK },
                        )
                    }
                }
            }
            if let Some((tag, title)) = tooltip {
                rounded(tag, 5., INK, INK);
                text(tag, title, WHITE)
            }
            t.EndDraw(None, None).map_err(|_| "无法绘制工具栏。")?;
        }
        Ok(())
    }
}
