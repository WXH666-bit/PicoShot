use crate::{
    canvas::Bitmap,
    native::*,
    tray::{APP, AUTO_SAVE, DEFAULT_DIR, OPEN_DIR, PICK_DIR},
};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows::{
    core::{self, PCWSTR, PWSTR},
    Win32::{
        Foundation::HWND as Owner,
        System::Com::*,
        UI::Shell::{Common::COMDLG_FILTERSPEC, *},
    },
};
use windows_sys::Win32::{
    System::{Registry::*, SystemInformation::GetLocalTime},
    UI::Shell::ShellExecuteW,
};

const DIR: *const u16 = w!("SaveDirectory");
const AUTO: *const u16 = w!("AutoSave");
const PREF_ERROR: &str = "无法保存截图设置。";
const DIR_ERROR: &str = "无法打开截图目录，请在托盘中重新选择保存目录。";

fn path_wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub fn custom_dir() -> Option<PathBuf> {
    unsafe {
        let mut size = 0;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            APP,
            DIR,
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        ) != 0
            || !(4..=65536).contains(&size)
        {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2];
        if RegGetValueW(
            HKEY_CURRENT_USER,
            APP,
            DIR,
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        ) != 0
        {
            return None;
        }
        let path = PathBuf::from(OsString::from_wide(
            &buf[..buf.iter().position(|v| *v == 0)?],
        ));
        path.is_absolute().then_some(path)
    }
}

pub fn auto_save() -> bool {
    unsafe {
        let mut value = 0u32;
        let mut size = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            APP,
            AUTO,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        ) == 0
            && value == 1
    }
}

fn set_dir(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute() || !path.is_dir() {
        return Err(DIR_ERROR);
    }
    let value = path_wide(path);
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            APP,
            DIR,
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as _,
        )
    };
    if status != 0 {
        return Err(PREF_ERROR);
    }
    Ok(())
}

// Both Shell APIs return UTF-16 paths allocated by the COM task allocator.
unsafe fn take_path(s: PWSTR) -> PathBuf {
    let path = OsString::from_wide(s.as_wide());
    CoTaskMemFree(Some(s.0.cast()));
    path.into()
}
fn directory() -> Result<PathBuf, &'static str> {
    if let Some(dir) = custom_dir() {
        return Ok(dir);
    }
    unsafe {
        let pictures = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DONT_VERIFY, None)
            .map_err(|_| DIR_ERROR)?;
        Ok(take_path(pictures).join("PicoShot"))
    }
}
fn ensure_dir() -> Result<PathBuf, &'static str> {
    let dir = directory()?;
    fs::create_dir_all(&dir).map_err(|_| DIR_ERROR)?;
    Ok(dir)
}

pub fn command(h: HWND, id: usize) -> Result<(), &'static str> {
    unsafe {
        match id {
            OPEN_DIR => {
                let path = path_wide(&ensure_dir()?);
                if ShellExecuteW(h, w!("open"), path.as_ptr(), null(), null(), SW_SHOWNORMAL)
                    as isize
                    <= 32
                {
                    return Err(DIR_ERROR);
                }
            }
            PICK_DIR => {
                if let Some(path) = dialog(h, directory().ok().as_deref(), true)? {
                    set_dir(&path)?;
                }
            }
            DEFAULT_DIR => {
                let code = RegDeleteKeyValueW(HKEY_CURRENT_USER, APP, DIR);
                if code != 0 && code != ERROR_FILE_NOT_FOUND {
                    return Err(PREF_ERROR);
                }
            }
            AUTO_SAVE => {
                let enabled = u32::from(!auto_save());
                if RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    APP,
                    AUTO,
                    REG_DWORD,
                    (&enabled as *const u32).cast(),
                    4,
                ) != 0
                {
                    return Err(PREF_ERROR);
                }
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

fn stem() -> String {
    let mut now = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut now) };
    format!(
        "PicoShot_{:04}{:02}{:02}_{:02}{:02}{:02}_{:03}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    )
}

fn save_unique(img: &Bitmap, dir: &Path, name: &str) -> Result<PathBuf, &'static str> {
    let mut number = 0;
    loop {
        let filename = if number == 0 {
            format!("{name}.png")
        } else {
            format!("{name}_{number}.png")
        };
        let path = dir.join(filename);
        // Reserve the filename before handing the path to the PNG encoder.
        match fs::File::create_new(&path) {
            Ok(file) => drop(file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                number += 1;
                continue;
            }
            Err(_) => return Err(DIR_ERROR),
        }
        if let Err(e) = img.png(&path) {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        return Ok(path);
    }
}

pub fn after_copy(img: &Bitmap) -> Result<(), &'static str> {
    if auto_save() {
        ensure_dir()
            .and_then(|dir| save_unique(img, &dir, &stem()))
            .map_err(|_| "已复制到剪贴板，但自动保存失败。请按 Ctrl + S 另存，或检查保存目录。")?;
    }
    Ok(())
}

pub fn save_dialog(h: HWND) -> Result<Option<PathBuf>, &'static str> {
    // Leave Save As available even when the configured drive is offline.
    dialog(h, ensure_dir().ok().as_deref(), false)
}

fn dialog(h: HWND, initial: Option<&Path>, pick: bool) -> Result<Option<PathBuf>, &'static str> {
    let error = "无法打开文件对话框。";
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| error)?;
        let result = show_dialog(h, initial, pick);
        CoUninitialize();
        match result {
            Ok(path) => Ok(Some(path)),
            Err(e) if e.code() == core::HRESULT::from_win32(ERROR_CANCELLED) => Ok(None),
            Err(_) => Err(error),
        }
    }
}

unsafe fn create_dialog(initial: Option<&Path>, pick: bool) -> core::Result<IFileDialog> {
    let class = if pick { FileOpenDialog } else { FileSaveDialog };
    let dialog: IFileDialog = CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER)?;
    let options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
    if pick {
        dialog.SetOptions(options | FOS_PICKFOLDERS)?;
        dialog.SetTitle(core::w!("选择截图保存目录"))?;
    } else {
        dialog.SetOptions(options | FOS_OVERWRITEPROMPT | FOS_STRICTFILETYPES)?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: core::w!("PNG 图片"),
            pszSpec: core::w!("*.png"),
        }])?;
        dialog.SetDefaultExtension(core::w!("png"))?;
        dialog.SetFileName(PCWSTR(wide(&format!("{}.png", stem())).as_ptr()))?;
    }
    if let Some(dir) = initial.and_then(|p| p.ancestors().find(|a| a.is_dir())) {
        let folder: IShellItem =
            SHCreateItemFromParsingName(PCWSTR(path_wide(dir).as_ptr()), None)?;
        dialog.SetFolder(&folder)?;
    }
    Ok(dialog)
}
unsafe fn show_dialog(h: HWND, initial: Option<&Path>, pick: bool) -> core::Result<PathBuf> {
    let dialog = create_dialog(initial, pick)?;
    dialog.Show(Some(Owner(h)))?;
    Ok(take_path(
        dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?,
    ))
}

#[cfg(test)]
#[path = "../tests/storage.rs"]
mod tests;
