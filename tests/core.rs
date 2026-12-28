use super::*;
use windows_sys::Win32::System::Registry::*;

#[test]
fn drag_both_directions_and_clamp() {
    let a = Area::from(Pt(130, 160), Pt(30, 60));
    assert_eq!(a, Area(30, 60, 130, 160));
    assert!(a.has(Pt(30, 60)) && !a.has(Pt(130, 60)));
    assert_eq!(a.edges(Pt(28, 61), 4), L | T);
    assert_eq!(a.resized(R | B, Pt(5, 5)), Area(30, 60, 31, 61));
    assert_eq!(
        a.moved(Pt(50, 80), Pt(450, -5), Area(0, 0, 320, 240)),
        Area(220, 0, 320, 100)
    );
}
#[test]
fn toolbar_fits_above_below_or_inside() {
    let screen = Area(-1920, 0, 0, 1080);
    for a in [Area(-1920, 5, -1890, 40), Area(-600, 650, -1, 1080), screen] {
        let b = a.toolbar(screen, 558, 66, 15);
        assert_eq!(b.clip(screen), Some(b));
        if a != screen {
            assert!(a.clip(b).is_none())
        }
    }
}
#[test]
fn keys_round_trip() {
    assert_eq!(key_name(Key::default()), "Ctrl + Alt + A");
    for k in [
        Key {
            mods: 0,
            vk: VK_F3 as _,
        },
        Key::OFF,
        Key::default(),
        Key { mods: 6, vk: 0x77 },
    ] {
        assert_eq!(Key::decode(k.code()), Some(k))
    }
    for key in [65, 0x10011, 0x3007b, 0xffff0001] {
        assert_eq!(Key::decode(key), None)
    }
}

// Override HKCU only inside this test process. Never change the real Run key.
pub(crate) static HIVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub(crate) struct TestHive(Vec<u16>, HKEY);
impl TestHive {
    pub(crate) unsafe fn new() -> Self {
        let name = wide(&format!(
            "Software\\PicoShotTest-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut key = null_mut();
        let mut result = 0;
        assert_eq!(
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                name.as_ptr(),
                0,
                null(),
                0,
                KEY_ALL_ACCESS,
                null(),
                &mut key,
                &mut result
            ),
            0
        );
        assert_eq!(result, REG_CREATED_NEW_KEY);
        let test = Self(name, key);
        assert_eq!(RegOverridePredefKey(HKEY_CURRENT_USER, key), 0);
        test
    }
}
impl Drop for TestHive {
    fn drop(&mut self) {
        unsafe {
            RegOverridePredefKey(HKEY_CURRENT_USER, null_mut());
            RegCloseKey(self.1);
            assert_eq!(RegDeleteTreeW(HKEY_CURRENT_USER, self.0.as_ptr()), 0);
        }
    }
}
#[test]
fn isolated_startup_and_hotkey_conflicts() {
    let _guard = HIVE_LOCK.lock().unwrap();
    unsafe {
        let _hive = TestHive::new();
        let run = crate::tray::RUN;
        let query = || {
            let mut value = [0u16; 260];
            let mut size = 520;
            let status = RegGetValueW(
                HKEY_CURRENT_USER,
                run,
                w!("PicoShot"),
                RRF_RT_REG_SZ,
                null_mut(),
                value.as_mut_ptr().cast(),
                &mut size,
            );
            if status == 0 {
                Some(String::from_utf16_lossy(&value[..size as usize / 2 - 1]))
            } else {
                None
            }
        };
        assert_eq!(query(), None);
        toggle_startup().unwrap();
        assert_eq!(
            query().unwrap(),
            format!("\"{}\"", std::env::current_exe().unwrap().display())
        );
        toggle_startup().unwrap();
        assert_eq!(query(), None);
        let create = || {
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
        let h = create();
        assert!(!h.is_null());
        let mut tray = Tray::new(h);
        let good = Key {
            mods: 7,
            vk: VK_F20 as u32,
        };
        let taken = Key {
            mods: 7,
            vk: VK_F21 as u32,
        };
        let other = create();
        assert_ne!(RegisterHotKey(other, 12, taken.mods, taken.vk), 0);
        assert_eq!(tray.pin.key, Key::OFF);
        assert!(!tray.pin.active);
        let pin_key = Key {
            mods: 7,
            vk: VK_F19 as _,
        };
        tray.pin.apply(pin_key).unwrap();
        assert!(!tray.shot.available(pin_key));
        assert!(tray.shot.apply(pin_key).is_err());
        let tray_shot = &mut tray.shot;
        tray_shot.apply(good).unwrap();
        assert!(tray_shot.available(good));
        assert!(!tray_shot.available(taken));
        let partial = Key { mods: 2, vk: 0 };
        assert!(tray_shot.apply(partial).is_err());
        assert!(tray_shot.available(Key {
            mods: 7,
            vk: VK_F22 as u32
        }));
        assert_ne!(RegisterHotKey(other, 14, 7, VK_F22 as u32), 0);
        UnregisterHotKey(other, 14);
        assert!(tray_shot.apply(taken).is_err());
        assert!(tray_shot.active);
        assert_eq!(tray_shot.key, good);
        assert_eq!(RegisterHotKey(other, 13, good.mods, good.vk), 0);
        drop(tray);
        let mut again = Tray::new(create());
        assert_eq!(again.shot.key, good);
        assert!(again.shot.active);
        assert_eq!(again.pin.key, pin_key);
        assert!(again.pin.active);
        again.shot.apply(Key::OFF).unwrap();
        again.pin.apply(Key::OFF).unwrap();
        assert!(!again.shot.active);
        drop(again);
        let cleared = Tray::new(create());
        assert_eq!(cleared.shot.key, Key::OFF);
        assert_eq!(cleared.pin.key, Key::OFF);
        UnregisterHotKey(other, 12);
        DestroyWindow(other);
    }
}
