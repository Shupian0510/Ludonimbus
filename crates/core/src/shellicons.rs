//! Windows keeps the icons of programs and their shortcuts in a cache of
//! its own, and an update that replaces the program in place doesn't clear
//! it: the taskbar, the Start menu and the desktop shortcut went on showing
//! the icon from before 1.0's new logo. Once per version the desktop app
//! tells the shell that its program and shortcuts changed and that icons
//! are to be read again ([`refresh_once`]), as an installer would.

/// Tell the shell, once per version (a note in the data folder says which
/// version did last). The desktop app calls it at start, in the background.
/// Nothing on other systems.
pub fn refresh_once() {
    #[cfg(windows)]
    {
        let note = crate::paths::data_dir().join("icons-refreshed");
        if std::fs::read_to_string(&note).is_ok_and(|v| v.trim() == crate::APP_VERSION) {
            return;
        }
        let told = win::refresh();
        crate::logger::log("app", format!("told Windows that Ludonimbus's icon may have changed ({told} files)"));
        let _ = std::fs::write(&note, crate::APP_VERSION);
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Desktop, SHChangeNotify, SHGetKnownFolderPath, SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_FLUSH, SHCNF_IDLIST, SHCNF_PATHW,
    };

    /// The shortcuts the installer makes are called after the product.
    const SHORTCUT: &str = "Ludonimbus.lnk";

    /// Tell the shell that the program and its shortcuts changed, then to
    /// read every icon again. Returns how many of those files there were.
    pub fn refresh() -> usize {
        let mut told = 0;
        for item in items().iter().filter(|p| p.exists()) {
            let wide: Vec<u16> = item.as_os_str().encode_wide().chain(Some(0)).collect();
            // SAFETY: a NUL-terminated path that outlives the call.
            unsafe { SHChangeNotify(SHCNE_UPDATEITEM as i32, SHCNF_PATHW, wide.as_ptr().cast(), std::ptr::null()) };
            told += 1;
        }
        // SAFETY: this event takes no items.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST | SHCNF_FLUSH, std::ptr::null(), std::ptr::null()) };
        told
    }

    /// The program, and its shortcuts where the installer puts them: the
    /// Start menu's and the desktop's (the user's own and everyone's), and
    /// one the user pinned to the taskbar.
    fn items() -> Vec<PathBuf> {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(appdata) = env("APPDATA") {
            dirs.push(appdata.join(r"Microsoft\Windows\Start Menu\Programs"));
            dirs.push(appdata.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
        }
        if let Some(all) = env("ProgramData") {
            dirs.push(all.join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        dirs.extend(desktop());
        if let Some(public) = env("PUBLIC") {
            dirs.push(public.join("Desktop"));
        }
        std::env::current_exe().into_iter().chain(dirs.into_iter().map(|d| d.join(SHORTCUT))).collect()
    }

    /// The user's desktop folder, wherever it was moved (OneDrive).
    fn desktop() -> Option<PathBuf> {
        let mut raw: windows_sys::core::PWSTR = std::ptr::null_mut();
        // SAFETY: the shell allocates the string for the out pointer; it is
        // freed below.
        let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, 0, std::ptr::null_mut(), &mut raw) };
        let path = if hr >= 0 && !raw.is_null() {
            let mut len = 0;
            // SAFETY: a NUL-terminated wide string from the shell.
            unsafe {
                while *raw.add(len) != 0 {
                    len += 1;
                }
                Some(PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, len))))
            }
        } else {
            None
        };
        // SAFETY: freed once, whether the call succeeded or not (null is fine).
        unsafe { CoTaskMemFree(raw as *const _) };
        path
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn finds_the_desktop_and_the_program() {
            let items = super::items();
            assert!(items.first().is_some_and(|p| p.extension().is_some_and(|e| e == "exe")), "{items:?}");
            assert!(super::desktop().is_some_and(|d| d.is_absolute()));
        }
    }
}
