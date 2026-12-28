use super::*;
use crate::canvas::{fill, label};

#[test]
fn mixed_text_selection_at_multiple_scales() {
    let mut layer = TextLayer {
        source: Area(0, 0, 300, 100),
        words: [("截", 0, 0), ("图", 25, 0), ("Pico", 0, 1), ("Shot", 60, 1)]
            .into_iter()
            .map(|(s, x, line)| Word {
                rect: Area(x, line as i32 * 40, x + 20, line as i32 * 40 + 20),
                text: s.into(),
                line,
            })
            .collect(),
        pending: None,
        selection: None,
        status: "",
    };
    for dpi in [96, 120, 144, 168, 192, 240, 288] {
        let view = Area(50, 30, 50 + scale(300, dpi), 30 + scale(100, dpi));
        layer.select(view, Pt(50 + scale(68, dpi), 30 + scale(45, dpi)), true);
        layer.select(view, Pt(50 + scale(29, dpi), 30 + scale(10, dpi)), false);
        assert_eq!(layer.selected_text(), "图\r\nPico Shot");
        layer.all();
        assert_eq!(layer.selected_text(), "截图\r\nPico Shot");
        let mut image = Bitmap::new(view.2, view.3).unwrap();
        fill(image.dc, image.bounds(), 0xffffff);
        layer.draw(&mut image, view);
        unsafe {
            assert_ne!(GetPixel(image.dc, 53, 34), 0xffffff);
            assert_eq!(GetPixel(image.dc, 40, 25), 0xffffff)
        }
    }
}

#[test]
#[ignore = "requires installed Windows OCR language"]
fn windows_ocr_on_synthetic_bitmap() {
    let image = Bitmap::new(620, 140).unwrap();
    fill(image.dc, image.bounds(), 0xffffff);
    let f = font(42, 500);
    label(
        image.dc,
        Area(20, 30, 600, 120),
        "截图测试  Sample  12345",
        0,
        f,
        DT_LEFT,
    );
    unsafe {
        DeleteObject(f);
    }
    let h = unsafe {
        CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    let mut layer = TextLayer::start(h, &image);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while layer.pending.is_some() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
        layer.poll();
    }
    unsafe {
        DestroyWindow(h);
    }
    assert!(layer.ready(), "{}", layer.status());
    layer.all();
    let text = layer.selected_text();
    eprintln!("Windows OCR: {text}");
    // OCR can misread 5 as S. Verify that selecting the number transfers
    // the actual tokenizer output, without substituting guessed digits.
    let last = layer.words.last().unwrap();
    let end = last.rect;
    let number = last.text.clone();
    eprintln!("OCR number: {number}, exact: {}", number == "12345");
    assert!(number.starts_with("1234") && number.chars().count() == 5);
    layer.select(image.bounds(), Pt(end.0 + 1, end.1 + 1), true);
    assert_eq!(layer.selected_text(), number);
    assert!(text.contains("截图测试"));
    assert!(text.contains("Sample"));
}
