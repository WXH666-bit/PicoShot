use super::*;

#[test]
fn key_layout_at_desktop_scales() {
    for (w, h, system) in [
        (800, 560, 240),
        (640, 430, 192),
        (1080, 1820, 288),
        (3840, 2080, 288),
    ] {
        let d = fitted_dpi(Area(0, 0, w, h), system);
        let mut r = rect(Area(0, 0, scale(WIDTH, d), scale(HEIGHT, d)));
        unsafe {
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, WS_EX_APPWINDOW, system);
        }
        assert!(area(r).w() <= w && area(r).h() <= h);
    }
    for dpi in [96, 120, 144, 168, 192, 240, 288] {
        let screen = Area(0, 0, scale(WIDTH, dpi), scale(HEIGHT, dpi));
        for (i, (id, _)) in BUTTONS.iter().enumerate() {
            let r = button_rect(*id, dpi);
            assert_eq!(r.clip(screen), Some(r));
            for (other, _) in &BUTTONS[..i] {
                assert!(r.clip(button_rect(*other, dpi)).is_none());
            }
        }
        let mut view = View {
            pin: false,
            key: Key::default(),
            held: 0,
            error: false,
            message: HELP.into(),
        };
        let frame = Settings::frame(dpi).unwrap();
        view.paint(&frame, dpi).unwrap();
        assert_eq!(unsafe { GetPixel(frame.dc, 2, 2) }, WHITE);
        view.pin = true;
        view.key = Key::OFF;
        view.message = PIN_HELP.into();
        view.paint(&frame, dpi).unwrap();
        if std::env::var_os("PICOSHOT_KEEP_SAMPLE").is_some() {
            std::fs::create_dir_all("tests/tmp").unwrap();
            let save = |title: &str| {
                frame
                    .png(&std::path::PathBuf::from(format!(
                        "tests/tmp/{title}-{dpi}-{}.png",
                        std::process::id()
                    )))
                    .unwrap()
            };
            save("pin-settings");
            if dpi == 144 {
                view.error = true;
                view.message = TAKEN.into();
                view.paint(&frame, dpi).unwrap();
                save("conflict");
            }
        }
    }
}
