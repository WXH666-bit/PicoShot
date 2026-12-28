use super::*;

#[test]
#[ignore = "requires installed Windows OCR language"]
fn ocr_on_zoomed_pin() {
    register_class();
    let image = Bitmap::new(600, 130).unwrap();
    fill(image.dc, image.bounds(), 0xffffff);
    let f = font(34, 500);
    label(
        image.dc,
        Area(20, 25, 550, 120),
        "PicoShot 截图工具",
        0,
        f,
        DT_LEFT,
    );
    unsafe {
        DeleteObject(f);
    }
    let shot = Shot::new(image, Pt(15, 15));
    let mut pin = Pin::create(&shot).unwrap();
    pin.command(3).unwrap();
    let mut msg = MSG::default();
    let start = std::time::Instant::now();
    loop {
        if unsafe { PeekMessageW(&mut msg, pin.h, OCR_READY, OCR_READY, PM_REMOVE) } != 0 {
            break;
        }
        assert!(start.elapsed().as_secs() < 10);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    pin.handle(&msg).unwrap();
    let layer = pin.ocr.as_ref().unwrap();
    assert!(layer.ready(), "{}", layer.status());
    pin.resize(0.5, Pt(15, 15), workarea(Pt(15, 15), true))
        .unwrap();
    let before = pin.frame.as_ref().unwrap().gray();
    let source = shot.image.gray();
    for (message, x) in [
        (WM_LBUTTONDOWN, 15),
        (WM_MOUSEMOVE, 125),
        (WM_LBUTTONUP, 125),
    ] {
        let msg = MSG {
            hwnd: pin.h,
            message,
            lParam: x | (21 << 16),
            ..Default::default()
        };
        pin.handle(&msg).unwrap();
    }
    let after = pin.frame.as_ref().unwrap().gray();
    assert!(before.iter().zip(after).filter(|(a, b)| **a != *b).count() > 300);
    assert_eq!(shot.image.gray(), source);
    pin.command(3).unwrap();
    assert!(pin.ocr.is_none());
    pin.command(6).unwrap();
    assert_eq!(pin.view, shot.image.bounds());
}

#[test]
fn scaled_view_fits_negative_monitors() {
    for area in [
        Area(-1920, -50, 0, 1030),
        Area(0, 0, 3840, 2160),
        Area(-1080, 0, 0, 1920),
    ] {
        for image in [
            Area(0, 0, 523, 481),
            Area(0, 0, 7680, 2160),
            Area(0, 0, 1, 1),
        ] {
            let v = scaled(image, fit(image, area).min(1.));
            let placed = place(Pt(area.2 - 10, area.3 - 10), v, area);
            assert_eq!(placed.clip(area), Some(placed));
        }
    }
}

#[test]
fn independent_pins_zoom_opacity_and_original() {
    register_class();
    let bmp = Bitmap::new(500, 220).unwrap();
    fill(bmp.dc, bmp.bounds(), 0x124578);
    let shot = Shot::new(bmp, Pt(100, 100));
    let mut a = Pin::create(&shot).unwrap();
    let b = Pin::create(&shot).unwrap();
    assert_ne!(a.h, b.h);
    unsafe {
        assert_ne!(GetWindowLongW(a.h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
    }
    let mut msg = MSG {
        hwnd: a.h,
        message: WM_MOUSEWHEEL,
        wParam: (-120i16 as u16 as usize) << 16,
        lParam: (180 << 16) | 150,
        ..Default::default()
    };
    assert!(!a.handle(&msg).unwrap());
    assert!(a.view.w() < 500);
    assert_eq!(b.view.w(), 500);
    assert_eq!(
        unsafe { GetPixel(a.frame.as_ref().unwrap().dc, 25, 25) },
        0x124578
    );
    msg.wParam |= 8;
    a.handle(&msg).unwrap();
    assert_eq!(a.alpha, 235);
    assert_eq!(b.alpha, 255);
    msg.message = WM_LBUTTONDBLCLK;
    a.handle(&msg).unwrap();
    assert_eq!(a.view, a.image.bounds());
    assert!(a.frame.is_none());
    assert_eq!(Rc::strong_count(&shot.image), 3);
    msg.message = WM_KEYDOWN;
    msg.wParam = VK_ESCAPE as _;
    assert!(a.handle(&msg).unwrap());
    drop(a);
    assert_eq!(Rc::strong_count(&shot.image), 2)
}
