# PicoShot

A small, native screenshot tool for Windows x64. Capture a window, brush over sensitive details, copy text from an image, or pin a reference above your other windows.

**[Download PicoShot.exe](https://github.com/WXH666-bit/PicoShot/releases/latest/download/PicoShot.exe)** · [Releases and checksums](https://github.com/WXH666-bit/PicoShot/releases) · [Build from source](#build-from-source)

![PicoShot capture toolbar with the mosaic brush selected, a 44 px brush, and three pixel sizes](docs/toolbar.png)

## Take your first screenshot

1. Run `PicoShot.exe`. It starts in the Windows notification area. The interface is in Simplified Chinese.
2. Press **Ctrl + Alt + A** or left-click the tray icon. Click a highlighted window or drag to select a region.
3. Double-click the selection, press **Enter**, or click the blue check mark to copy the image. Press **Ctrl + S** to save a PNG instead.

Right-click the tray icon to change shortcuts, select a folder, or enable automatic saving and launch at sign-in. Both options start disabled. The default folder is `Pictures\PicoShot`.

## Capture tools

The toolbar follows the display scale and moves above the selection when there is too little space below. The exported image keeps the selected pixel dimensions.

| Tool | How to use it |
| --- | --- |
| Pointer | Drag the selection to move it or drag an edge to resize it. |
| Rectangle, arrow, pen, text | Mark up the capture. Press Enter to finish a text label. |
| Mosaic | Paint over the image. Use the wheel or bracket keys to change brush diameter. The three buttons choose the pixel size. |
| Framed A | Recognize text locally. Drag to select words, then press Ctrl + C. Ctrl + A selects everything. |
| Pushpin | Keep the capture above other windows without replacing the clipboard. |
| Undo | Remove the last annotation or brush stroke with Ctrl + Z. |
| Cancel | Press Esc or right-click to discard the capture. |

Text recognition uses the Windows OCR language packs installed on your PC. Check similar characters and numbers before pasting. For sensitive material, review the final image before sharing it.

## Pinned images

Drag a pin to move it. Scroll to zoom, hold **Ctrl** while scrolling to change opacity, and double-click to restore the original size. Press **Esc** to close the active pin.

Right-click a pin to copy it, save a PNG, or switch between text selection and dragging. You can keep several pins open. Zoom, opacity, and selection highlights only affect the on-screen view.

The tray menu can bring back the most recent capture. PicoShot keeps that image in memory until you replace it or quit. This action has **no default shortcut**.

## Shortcuts

The capture and pin shortcuts are independent. In either shortcut dialog, press the new combination or click the modifier buttons and choose a key from the dropdown. The bottom-right button saves your changes. Backspace or Delete clears the binding.

<img src="docs/shortcut-settings.png" alt="Capture shortcut dialog with Ctrl, Alt, and A selected" width="426">

## Build from source

Use Windows x64 with stable Rust, the MSVC toolchain, and the Windows SDK.

```powershell
cargo build --release --locked
```

The executable is written to `target\release\PicoShot.exe`. PicoShot uses Win32 for the tray and hotkeys, Direct2D and DirectWrite for drawing, and GDI+ for PNG encoding.

### Tests

```powershell
cargo test --locked --bin PicoShot -- --test-threads=1
cargo clippy --locked --all-targets -- -D warnings
```

The optional OCR tests use a Simplified Chinese Windows OCR installation. Run them with `cargo test --locked --bin PicoShot -- --ignored --test-threads=1`.

The [release workflow](.github/workflows/release.yml) builds tagged versions on a Windows runner, checks the executable version, and publishes the executable and its SHA-256 checksum.
