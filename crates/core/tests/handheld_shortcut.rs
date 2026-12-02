//! The handheld screen's Steam shortcut is found again whatever Ludonimbus
//! program it points at (the Windows app, the Linux AppImage), so adding it
//! a second time replaces it instead of adding another one.

use ludonimbus_core::{handheld, steam};
use std::fs;

#[test]
fn the_handheld_shortcut_is_found_for_the_appimage_too() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let root = tmp.path().join("Steam");
    fs::create_dir_all(root.join("userdata").join("42").join("config")).unwrap();

    for app in ["ludonimbus-app.exe", "Ludonimbus_1.0.0_amd64.AppImage"] {
        let exe = tmp.path().join("apps").join(app);
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"x").unwrap();

        let first = handheld::add_to_steam(&root, "42", &exe, &[]).unwrap();
        let found = handheld::steam_shortcut(&root, "42").expect("the shortcut just added");
        assert_eq!(found.appid, first, "{app}");

        // Adding again points the same one at it: still one Ludonimbus shortcut.
        assert_eq!(handheld::add_to_steam(&root, "42", &exe, &[]).unwrap(), first, "its images are kept by this id");
        let (_, list) = steam::read_shortcuts(&root, "42").unwrap();
        assert_eq!(list.iter().filter(|s| s.launch_options.contains("--handheld")).count(), 1, "{app}");
    }

    // Made by an older build inside an AppImage: it pointed into the temporary
    // mount. Put right to the AppImage file, the Flatpak keeping its `flatpak run`.
    let mount = std::path::PathBuf::from("/tmp/.mount_LudoAb12/usr/bin/ludonimbus-app");
    handheld::add_to_steam(&root, "42", &mount, &[]).unwrap();
    let image = tmp.path().join("apps").join("Ludonimbus-1.0.0-x86_64.AppImage");
    fs::write(&image, b"x").unwrap();
    std::env::set_var("APPIMAGE", &image);
    let before = handheld::steam_shortcut(&root, "42").unwrap().appid;
    assert!(handheld::fix_own_shortcut(&root, "42").unwrap());
    let fixed = handheld::steam_shortcut(&root, "42").unwrap();
    assert_eq!((fixed.appid, fixed.exe.as_str()), (before, image.to_string_lossy().as_ref()), "the same shortcut, with its images");
    assert!(!handheld::fix_own_shortcut(&root, "42").unwrap(), "already right");
}
