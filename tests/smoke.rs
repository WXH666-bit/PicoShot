//! Opt-in test of the built desktop application. Only address the child we launch.
//! No global keyboard/mouse input, saved desktop images, or clipboard writes.
use std::{
    os::windows::io::AsRawHandle,
    process::{Child, Command},
    ptr::null_mut,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{
            DataExchange::GetClipboardSequenceNumber, ProcessStatus::*, Threading::GetProcessTimes,
        },
        UI::WindowsAndMessaging::*,
    },
};
struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn wait_for(mut pred: impl FnMut() -> bool) {
    let start = Instant::now();
    while !pred() {
        assert!(
            start.elapsed().as_secs() < 5,
            "timed out waiting for application"
        );
        sleep(Duration::from_millis(1));
    }
}
unsafe fn find(pid: u32, title: *const u16) -> HWND {
    let mut id = 0;
    let h = FindWindowW(w!("PicoShot.Window.1"), title);
    if !h.is_null() && GetWindowThreadProcessId(h, &mut id) != 0 && id == pid {
        h
    } else {
        null_mut()
    }
}
unsafe fn mem(process: HANDLE) -> f64 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as _,
        ..Default::default()
    };
    assert_ne!(
        K32GetProcessMemoryInfo(
            process,
            (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2).cast(),
            counters.cb
        ),
        0
    );
    let mib = 1048576.;
    let private = counters.PrivateWorkingSetSize as f64 / mib;
    eprintln!(
        "private WS {:.2} MiB, WS {:.2} MiB, private commit {:.2} MiB",
        private,
        counters.WorkingSetSize as f64 / mib,
        counters.PrivateUsage as f64 / mib
    );
    private
}
unsafe fn cpu(process: HANDLE) -> u64 {
    let mut a = FILETIME::default();
    let mut b = a;
    let mut c = a;
    let mut d = a;
    assert_ne!(GetProcessTimes(process, &mut a, &mut b, &mut c, &mut d), 0);
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) + t.dwLowDateTime as u64;
    ticks(c) + ticks(d)
}
#[test]
#[ignore = "opens the tray application and briefly shows its capture overlay"]
fn tray_capture_and_idle() {
    unsafe {
        assert!(
            FindWindowW(w!("PicoShot.Window.1"), w!("PicoShot")).is_null(),
            "Quit PicoShot before the smoke test"
        );
        let exe = env!("CARGO_BIN_EXE_PicoShot");
        let mut guard = ChildGuard(Command::new(exe).spawn().unwrap());
        let pid = guard.0.id();
        let handle = guard.0.as_raw_handle();
        let tray = || find(pid, w!("PicoShot"));
        let overlay = || find(pid, w!("PicoShot · 截图"));
        wait_for(|| !tray().is_null());
        let h = tray();
        sleep(Duration::from_millis(800));
        assert!(Command::new(exe).status().unwrap().success());
        assert_eq!(h, tray());
        eprintln!("startup");
        mem(handle);
        if std::env::var_os("PICOSHOT_SETTINGS_ONLY").is_none() {
            let mut times = Vec::new();
            for i in 0..20 {
                let seq = GetClipboardSequenceNumber();
                let start = Instant::now();
                // Simulate the notification-area callback, then wait for the first frame.
                assert_ne!(PostMessageW(h, WM_APP + 1, 1, WM_LBUTTONUP as _), 0);
                wait_for(|| {
                    let win = overlay();
                    !win.is_null() && IsWindowVisible(win) != 0
                });
                let win = overlay();
                assert_ne!(
                    SendMessageTimeoutW(win, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 2000, null_mut()),
                    0
                );
                times.push(start.elapsed().as_secs_f64() * 1000.);
                if i == 0 {
                    eprintln!("active");
                    mem(handle);
                }
                assert_ne!(PostMessageW(win, WM_KEYDOWN, 27, 0), 0);
                wait_for(|| overlay().is_null());
                assert_eq!(GetClipboardSequenceNumber(), seq);
                if [0, 9, 19].contains(&i) {
                    eprintln!("cancel {}", i + 1);
                    mem(handle);
                }
            }
            eprintln!("first {:.1} ms, all: {times:.1?}", times[0]);
            times.sort_by(f64::total_cmp);
            eprintln!(
                "median {:.1} ms, P95 {:.1} ms",
                (times[9] + times[10]) / 2.,
                times[18]
            );
        }
        // Also cover opening and cancelling the real hotkey settings panel.
        let settings = || find(pid, w!("PicoShot · 快捷键设置"));
        let clicked = windows_sys::Win32::UI::Shell::NIN_BALLOONUSERCLICK;
        assert_ne!(PostMessageW(h, WM_APP + 1, 1, clicked as _), 0);
        wait_for(|| !settings().is_null() && IsWindowVisible(settings()) != 0);
        let dialog = settings();
        let send = |id| {
            let button = GetDlgItem(dialog, id);
            assert!(!button.is_null());
            assert_ne!(
                SendMessageTimeoutW(button, BM_CLICK, 0, 0, SMTO_ABORTIFHUNG, 2000, null_mut()),
                0
            );
        };
        let enabled = || {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(GetDlgItem(dialog, 5))
                != 0
        };
        // Draft only. Clear, toggle Ctrl, pick a letter, restore defaults and cancel.
        send(20);
        send(22);
        wait_for(|| !enabled());
        PostMessageW(dialog, WM_KEYDOWN, b'K' as usize, 0);
        wait_for(enabled);
        send(6);
        wait_for(enabled);
        assert_ne!(PostMessageW(settings(), WM_KEYDOWN, 27, 0), 0);
        wait_for(|| settings().is_null());
        let t = cpu(handle);
        sleep(Duration::from_secs(30));
        eprintln!(
            "after 30s idle, {:.3} CPU ms",
            (cpu(handle) - t) as f64 / 10000.
        );
        let final_mem = mem(handle);
        if std::env::var_os("PICOSHOT_PIN_SMOKE").is_some() {
            // A single-monitor run. Drive only our child, never send global input.
            use windows_sys::Win32::UI::HiDpi::{
                GetDpiForWindow, SetThreadDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            };
            let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            assert_eq!(GetSystemMetrics(SM_CMONITORS), 1);
            let seq = GetClipboardSequenceNumber();
            assert_ne!(PostMessageW(h, WM_APP + 1, 1, WM_LBUTTONUP as _), 0);
            wait_for(|| !overlay().is_null() && IsWindowVisible(overlay()) != 0);
            let win = overlay();
            let dpi = GetDpiForWindow(win) as i32;
            let s = |n: i32| (n * dpi + 48) / 96;
            let mut desktop = RECT::default();
            GetClientRect(win, &mut desktop);
            eprintln!("Capture {}x{} DPI {dpi}", desktop.right, desktop.bottom);
            assert!(desktop.right >= s(770) && desktop.bottom >= s(440));
            let send = |m, x: i32, y: i32| {
                assert_ne!(
                    PostMessageW(win, m, 0, x as isize | ((y as isize) << 16)),
                    0
                );
            };
            let (x, y) = (s(760), s(300));
            send(WM_LBUTTONDOWN, s(100), s(120));
            send(WM_MOUSEMOVE, x, y);
            send(WM_LBUTTONUP, x, y);
            let step = s(36);
            let pad = s(10) / 2;
            let bar_left = x - step * 12 - s(10) - s(8) * 3;
            let tap = |i: i32| {
                let px = bar_left + pad + step * i + step / 2 + if i >= 6 { s(8) } else { 0 };
                let py = y + s(10) + pad + step / 2;
                send(WM_LBUTTONDOWN, px, py);
                send(WM_LBUTTONUP, px, py);
            };
            tap(5);
            send(WM_LBUTTONDOWN, s(130), s(180));
            send(WM_MOUSEMOVE, s(175), s(195));
            send(WM_LBUTTONUP, s(240), s(160));
            tap(7);
            let pin = || find(pid, w!("PicoShot · 贴图"));
            wait_for(|| !pin().is_null() && IsWindowVisible(pin()) != 0 && overlay().is_null());
            let p = pin();
            let mut r = RECT::default();
            GetClientRect(p, &mut r);
            assert_eq!((r.right, r.bottom), (x - s(100), y - s(120)));
            assert_ne!(GetWindowLongW(p, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            PostMessageW(p, WM_KEYDOWN, 27, 0);
            wait_for(|| pin().is_null());
            assert_eq!(GetClipboardSequenceNumber(), seq);
            SetThreadDpiAwarenessContext(old);
            eprintln!("Tray -> brush -> topmost pin -> Esc passed");
        }
        assert_ne!(PostMessageW(h, WM_CLOSE, 0, 0), 0);
        wait_for(|| guard.0.try_wait().unwrap().is_some());
        assert!(guard.0.wait().unwrap().success());
        assert!(
            final_mem > 0. && final_mem <= 5.,
            "idle private WS {final_mem} MiB"
        );
    }
}
