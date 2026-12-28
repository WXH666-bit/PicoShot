use super::*;
use crate::tests::{TestHive, HIVE_LOCK};

#[test]
fn directory_and_auto_save() {
    let _guard = HIVE_LOCK.lock().unwrap();
    let _hive = unsafe { TestHive::new() };
    assert!(custom_dir().is_none());
    assert!(!auto_save());
    let base = std::env::current_dir().unwrap().join("tests").join("tmp");
    fs::create_dir_all(&base).unwrap();
    let folder = base.join(format!("截图 测试-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    set_dir(&folder).unwrap();
    assert_eq!(directory().unwrap(), folder);
    let image = Bitmap::new(20, 10).unwrap();
    after_copy(&image).unwrap();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    command(null_mut(), AUTO_SAVE).unwrap();
    assert!(auto_save());
    after_copy(&image).unwrap();
    let files: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    let file = &files[0];
    let original = fs::read(file).unwrap();
    assert_eq!(&original[..8], b"\x89PNG\r\n\x1a\n");
    let stem = file.file_stem().unwrap().to_str().unwrap();
    assert!(stem.starts_with("PicoShot_"));
    let next = save_unique(&image, &folder, stem).unwrap();
    assert_eq!(next, folder.join(format!("{stem}_1.png")));
    assert_eq!(fs::read(file).unwrap(), original);
    assert!(set_dir(file).is_err());
    assert_eq!(custom_dir(), Some(folder.clone()));
    fs::remove_file(next).unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(&folder).unwrap();
    fs::File::create_new(&folder).unwrap();
    assert!(after_copy(&image).is_err());
    assert_eq!(fs::metadata(&folder).unwrap().len(), 0);
    fs::remove_file(&folder).unwrap();
    command(null_mut(), DEFAULT_DIR).unwrap();
    assert!(custom_dir().is_none());
    assert!(auto_save());
    command(null_mut(), AUTO_SAVE).unwrap();
    assert!(!auto_save());
}

#[test]
fn native_dialog_configuration() {
    let _guard = HIVE_LOCK.lock().unwrap();
    // Resolve the real known folder read-only, without creating it.
    if custom_dir().is_none() {
        let default = directory().unwrap();
        assert!(default.is_absolute() && default.ends_with("PicoShot"));
        eprintln!("Default directory: {}", default.display());
    }
    let base = std::env::current_dir().unwrap().join("tests").join("tmp");
    fs::create_dir_all(&base).unwrap();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        for pick in [true, false] {
            let dlg =
                create_dialog(Some(&base), pick).unwrap_or_else(|e| panic!("pick={pick}: {e}"));
            let opts = dlg.GetOptions().unwrap();
            let folder = take_path(
                dlg.GetFolder()
                    .unwrap()
                    .GetDisplayName(SIGDN_FILESYSPATH)
                    .unwrap(),
            );
            assert_eq!(folder, base);
            assert_eq!(opts.contains(FOS_PICKFOLDERS), pick);
            assert!(opts.contains(FOS_FORCEFILESYSTEM));
            if !pick {
                assert!(opts.contains(FOS_OVERWRITEPROMPT));
                let name = take_path(dlg.GetFileName().unwrap());
                assert_eq!(name.extension().unwrap(), "png");
            }
        }
        CoUninitialize();
    }
}
