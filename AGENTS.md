# Repository Guidelines

## Project Structure

PicoShot is a native Windows x64 tray application written in Rust. `src/main.rs` owns the message loop. Keep selection and input handling in `capture.rs`, drawing in `canvas.rs`, and toolbar layout in `toolbar.rs`. Use `model.rs` for geometry and shortcut types, and `native.rs` for shared Win32 helpers.

`pin.rs` and `ocr.rs` handle pinned images and text selection. Tray commands, preferences, and file output live in `tray.rs`, `settings.rs`, and `storage.rs`. The build script generates the icon and embeds the DPI manifest. README screenshots live in `docs/`.

## Build and Development

Use stable Rust with the MSVC toolchain and Windows SDK. Run these commands from the repository root.

- `cargo run --locked` builds and starts the debug tray app. Quit any running instance first.
- `cargo build --release --locked` produces `target/release/PicoShot.exe`.
- `cargo fmt --check` checks formatting. Run `cargo fmt` to apply fixes.
- `cargo clippy --locked --all-targets -- -D warnings` treats lint warnings as errors.

## Coding Style

Follow rustfmt defaults with four-space indentation. Use `snake_case` for functions and modules, `UpperCamelCase` for types, and `SCREAMING_SNAKE_CASE` for constants. Keep UI strings in Simplified Chinese and README prose in English. Use the shared `scale` helper for UI dimensions and preserve source pixels when exporting.

## Testing

Run `cargo test --locked --bin PicoShot -- --test-threads=1`. Serial execution isolates tests that temporarily redirect the process registry hive.

Cargo test discovery is disabled. Add descriptive `#[test]` functions to the relevant file under `tests/`. Wire new unit test files into their owning module with `#[cfg(test)]` and `#[path]`. Use synthetic images and keep temporary output in `tests/tmp/`.

- With Simplified Chinese Windows OCR installed, run `cargo test --locked --bin PicoShot -- --ignored --test-threads=1`.
- For desktop changes, quit PicoShot and run `cargo test --release --locked --test smoke -- --ignored --nocapture`. This briefly displays the capture overlay.

## Commits and Pull Requests

The only commit so far is `Release PicoShot 0.1.0 for Windows x64`. Use short, imperative subjects such as `Fix toolbar placement on portrait displays`.

Describe the user-visible change, link related issues, and list checks run. For UI changes, include a sanitized screenshot and the resolution and display scaling tested.
