use super::*;
use windows_sys::Win32::System::{
    DataExchange::GetClipboardSequenceNumber, Memory::*, Threading::*,
};

fn event(c: &mut Capture, kind: u32, Pt(x, y): Pt) -> bool {
    c.handle(&MSG {
        hwnd: c.h,
        message: kind,
        lParam: (x as isize) | ((y as isize) << 16),
        ..Default::default()
    })
    .unwrap()
}
fn drag(c: &mut Capture, a: Pt, b: Pt) {
    assert!(!event(c, WM_LBUTTONDOWN, a));
    assert!(!event(c, WM_MOUSEMOVE, b));
    assert!(!event(c, WM_LBUTTONUP, b));
}
fn button(c: &mut Capture, i: i32) {
    let r = c.toolbar(c.selection.unwrap()).buttons[i as usize];
    let p = Pt((r.0 + r.2) / 2, (r.1 + r.3) / 2);
    assert!(!event(c, WM_LBUTTONDOWN, p));
    assert!(!event(c, WM_LBUTTONUP, p));
}
fn sample() -> Capture {
    let b = Bitmap::new(960, 640).unwrap();
    fill(b.dc, Area(0, 0, 960, 640), 0xffffff);
    fill(b.dc, Area(260, 260, 267, 300), 0);
    Capture::prepare(Area(0, 0, 960, 640), b, vec![Area(40, 40, 900, 600)]).unwrap()
}

#[test]
fn hidden_overlay_and_export() {
    unsafe {
        register_class();
        let before = GetClipboardSequenceNumber();
        let mut c = sample();
        assert_eq!(c.hit(Pt(110, 110)), Area(40, 40, 900, 600));
        drag(&mut c, Pt(110, 110), Pt(110, 110));
        assert_eq!(c.selection, Some(Area(40, 40, 900, 600)));
        drag(&mut c, Pt(40, 40), Pt(90, 90));
        drag(&mut c, Pt(440, 240), Pt(450, 250));
        let region = Area(100, 100, 910, 610);
        assert_eq!(c.selection, Some(region));
        button(&mut c, 1);
        drag(&mut c, Pt(160, 150), Pt(300, 220));
        button(&mut c, 2);
        drag(&mut c, Pt(310, 245), Pt(520, 245));
        button(&mut c, 3);
        drag(&mut c, Pt(360, 280), Pt(410, 330));
        button(&mut c, 5);
        drag(&mut c, Pt(260, 260), Pt(300, 300));
        button(&mut c, 4);
        event(&mut c, WM_LBUTTONDOWN, Pt(425, 355));
        assert!(!c.text.is_null());
        SetWindowTextW(c.text, w!("标注 PicoShot"));
        c.end_text(true);
        assert_eq!(c.marks.len(), 5);
        c.render().unwrap();
        let bar = c.toolbar(region).main;
        assert_eq!(bar.clip(c.bounds), Some(bar));
        assert!(bar.3 <= region.1);
        assert_eq!(GetPixel(c.frame.dc, 20, 20), 0x7f7f7f);
        assert_eq!(GetPixel(c.frame.dc, 350, 160), 0xffffff);
        if std::env::var_os("PICOSHOT_KEEP_SAMPLE").is_some() {
            std::fs::create_dir_all("tests/tmp").unwrap();
            c.frame
                .png(&std::path::PathBuf::from(format!(
                    "tests/tmp/frame-{}.png",
                    std::process::id()
                )))
                .unwrap();
        }
        c.compose(region).unwrap();
        let out = c.frame.crop(region).unwrap();
        let pixel = |x, y| GetPixel(out.dc, x, y);
        assert_eq!(pixel(0, 0), 0xffffff);
        assert_eq!(pixel(809, 509), 0xffffff);
        assert_eq!(pixel(60, 80) & 255, 255);
        assert_ne!(pixel(60, 80), 0xffffff);
        assert_ne!(pixel(280, 145), 0xffffff);
        assert_ne!(pixel(280, 200), 0xffffff);
        // The grid starts at the selection, not the pointer-down coordinate.
        assert_eq!(pixel(161, 162), pixel(160, 162));
        assert_ne!(pixel(161, 162), 0);
        assert!((255..310).any(|y| (325..410).any(|x| pixel(x, y) != 0xffffff)));
        let dib = out.dib().unwrap();
        let bits = GlobalLock(dib).cast::<BITMAPINFOHEADER>();
        assert_eq!(
            ((*bits).biWidth, (*bits).biHeight, (*bits).biBitCount),
            (810, 510, 32)
        );
        let rows = bits.add(1).cast::<u32>();
        for (x, y) in [(0, 0), (60, 80), (161, 162), (280, 145), (809, 509)] {
            let bgr = *rows.add(((509 - y) * 810 + x) as usize);
            let rgb = (bgr & 255) << 16 | (bgr & 0xff00) | ((bgr >> 16) & 255);
            assert_eq!(rgb, pixel(x, y));
        }
        if std::env::var_os("PICOSHOT_KEEP_SAMPLE").is_some() {
            std::fs::create_dir_all("tests/tmp").unwrap();
            let data = std::slice::from_raw_parts(
                bits.cast::<u8>(),
                size_of::<BITMAPINFOHEADER>() + 810 * 510 * 4,
            );
            std::fs::write(
                format!("tests/tmp/clipboard-{}.dib", std::process::id()),
                data,
            )
            .unwrap();
        }
        GlobalUnlock(dib);
        GlobalFree(dib);
        std::fs::create_dir_all("tests/tmp").unwrap();
        let file = std::path::PathBuf::from(format!("tests/tmp/截图-{}.png", std::process::id()));
        assert!(!file.exists());
        out.png(&file).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&bytes[16..24], &[0, 0, 3, 42, 0, 0, 1, 254]);
        if std::env::var_os("PICOSHOT_KEEP_SAMPLE").is_none() {
            std::fs::remove_file(&file).unwrap()
        }
        button(&mut c, 8);
        assert_eq!(c.marks.len(), 4);
        assert!(c
            .handle(&MSG {
                hwnd: c.h,
                message: WM_KEYDOWN,
                wParam: VK_ESCAPE as _,
                ..Default::default()
            })
            .unwrap());
        drop(c);
        let mut c = sample();
        let region = Area(100, 100, 910, 610);
        c.selection = Some(region);
        button(&mut c, 5);
        let toolbar = c.toolbar(region);
        let slider = toolbar.slider;
        let grain = toolbar.grains[2];
        drag(
            &mut c,
            Pt(slider.0, slider.1 + 3),
            Pt(slider.2, slider.1 + 3),
        );
        assert_eq!(c.diameter, 84);
        let point = Pt(grain.0 + 5, grain.1 + 5);
        drag(&mut c, point, point);
        assert_eq!(c.grain, 2);
        drag(&mut c, Pt(263, 274), Pt(263, 274));
        assert_eq!(c.marks.len(), 1);
        assert_eq!(c.marks[0].diameter, 84);
        let pin = c.toolbar(region).buttons[7];
        assert!(event(&mut c, WM_LBUTTONDOWN, Pt(pin.0 + 4, pin.1 + 4)));
        assert!(c.pin);
        let shot = c.output.take().unwrap();
        assert_eq!(shot.origin, Pt(100, 100));
        assert_eq!(shot.image.bounds(), Area(0, 0, 810, 510));
        assert_ne!(GetPixel(shot.image.dc, 163, 174), 0);
        assert_eq!(GetPixel(shot.image.dc, 0, 0), 0xffffff);
        drop(c);
        assert_eq!(GetClipboardSequenceNumber(), before);
        let gdi = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
        for _ in 0..20 {
            let mut c = sample();
            drag(&mut c, Pt(820, 450), Pt(120, 150));
            assert_eq!(c.selection, Some(Area(120, 150, 820, 450)));
        }
        let after = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
        assert!(after <= gdi + 1, "GDI resources {gdi} -> {after}");
    }
}
