use crate::{canvas::*, model::*, native::*, toolbar::*};
#[test]
fn all_controls_inside_and_clickable() {
    for (w, h, dpi) in [
        (1366, 768, 96),
        (1920, 1080, 120),
        (2560, 1440, 144),
        (3840, 2160, 192),
        (3840, 2160, 288),
        (1080, 1920, 192),
        (699, 960, 144),
        (698, 960, 144),
        (875, 1000, 168),
        (800, 600, 240),
        (640, 480, 240),
    ] {
        for screen in [Area(0, 0, w, h), Area(-w, -150, 0, h - 150)] {
            for a in [
                screen,
                Area(screen.0, screen.1, screen.0 + 25, screen.1 + 34),
                Area(screen.2 - 86, screen.3 - 60, screen.2, screen.3),
            ] {
                for mode in [Mode::Normal, Mode::Brush, Mode::Text] {
                    let t = Toolbar::new(a, screen, dpi, mode);
                    assert_eq!(t.main.clip(screen), Some(t.main), "{w} {dpi}");
                    for (i, &r) in t.buttons.iter().enumerate() {
                        assert_eq!(r.clip(t.main), Some(r));
                        assert_eq!(t.hit(Pt(r.0 + 1, r.1 + 1)), Some(i));
                        for &other in &t.buttons[..i] {
                            assert!(r.clip(other).is_none())
                        }
                    }
                    if let Some(e) = t.extra {
                        assert_eq!(e.clip(screen), Some(e));
                        assert!(e.clip(t.main).is_none());
                        if mode == Mode::Brush {
                            for r in t.grains.into_iter().chain([t.slider]) {
                                assert_eq!(r.clip(e), Some(r))
                            }
                            assert_eq!(t.value(t.slider.0), 12);
                            assert_eq!(t.value(t.slider.2), 84);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn compact_toolbar_dimensions() {
    for (dpi, width, height, panel_width, panel_height) in [
        (96, 466, 46, 338, 40),
        (144, 699, 69, 507, 60),
        (192, 932, 92, 676, 80),
    ] {
        let screen = Area(0, 0, width, 1080);
        let a = Area(0, 0, width, 100);
        let bar = Toolbar::new(a, screen, dpi, Mode::Brush);
        assert_eq!((bar.main.w(), bar.main.h()), (width, height));
        let panel = bar.extra.unwrap();
        assert_eq!((panel.w(), panel.h()), (panel_width, panel_height));
        assert_eq!(bar.buttons[0].1, bar.buttons[11].1);
        let narrow = Toolbar::new(a, Area(0, 0, width - 1, 1080), dpi, Mode::Brush);
        assert!(narrow.buttons[6].1 > narrow.buttons[5].1);
    }
}

#[test]
fn toolbar_art() {
    for dpi in [96, 120, 144, 192] {
        let frame = Bitmap::new(scale(506, dpi), scale(124, dpi)).unwrap();
        fill(frame.dc, frame.bounds(), 0xd1bca7);
        let bar = Toolbar::new(
            Area(2, 0, scale(486, dpi), scale(6, dpi)),
            frame.bounds(),
            dpi,
            Mode::Brush,
        );
        assert_eq!(bar.dpi, dpi);
        bar.draw(
            frame.dc,
            &Chrome::new(dpi).unwrap(),
            State {
                active: 5,
                point: Pt(-1, -1),
                diameter: 44,
                grain: 1,
                status: None,
                undo: true,
            },
        )
        .unwrap();
        if std::env::var_os("PICOSHOT_KEEP_SAMPLE").is_some() {
            std::fs::create_dir_all("tests/tmp").unwrap();
            frame
                .png(&std::path::PathBuf::from(format!(
                    "tests/tmp/toolbar-{dpi}.png"
                )))
                .unwrap()
        }
    }
}

#[test]
fn brush_interpolates_without_filling_box() {
    let mut img = Bitmap::new(200, 200).unwrap();
    fill(img.dc, img.bounds(), 0xffffff);
    for i in (0..200).step_by(2) {
        fill(img.dc, Area(i, 0, i + 1, 200), 0)
    }
    let mut mark = Mark::new(Tool::Mosaic, Pt(10, 10));
    mark.b = Pt(180, 180);
    mark.diameter = 20;
    mark.cell = 8;
    img.annotate(&mut None, Area(5, 5, 196, 196), &[mark], 96)
        .unwrap();
    unsafe {
        for i in 10..=180 {
            assert_eq!(GetPixel(img.dc, i, i), 0x7f7f7f)
        }
        assert_eq!(GetPixel(img.dc, 22, 146), 0);
        assert_eq!(GetPixel(img.dc, 4, 10), 0);
    }
}
