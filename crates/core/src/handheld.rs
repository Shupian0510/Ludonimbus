//! Handhelds, TVs and other controller-only screens (docs/archive/plan-phase5.md
//! §1–2; the 1.0 backlog, item 5, "big screen mode"): Windows handhelds in
//! the Xbox full screen experience, Steam Big Picture, Steam Deck Game Mode,
//! DroidDeck. One full-screen window at a time, no tray, a controller instead
//! of mouse and keyboard.

use crate::config::{AppConfig, HandheldMode};

/// A controller interface that is up right now: what "Auto" goes by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shell {
    /// Steam started us from its controller interface (Big Picture on
    /// Windows, Game Mode on the Deck): it sets `SteamGamepadUI=1` (and on a
    /// Deck `SteamDeck=1`) for the programs it launches.
    pub steam_gamepad_ui: bool,
    /// The Xbox full screen experience is on ([`xbox_fse`]).
    pub xbox_fse: bool,
    /// Running in DroidDeck, Steam Big Picture on an Android device
    /// ([`droiddeck`]), outside its desktop mode ([`desktop_session`]):
    /// a controller and the big screen, where its desktop has a mouse
    /// (touch) and no controller.
    pub droiddeck: bool,
}

impl Shell {
    pub fn detect() -> Self {
        Self::from_inputs(|name| std::env::var(name).ok(), xbox_fse)
    }

    /// `var` reads an environment variable; `fse` says whether the Xbox full
    /// screen experience is on.
    fn from_inputs(var: impl Fn(&str) -> Option<String>, fse: impl FnOnce() -> bool) -> Self {
        let on = |name: &str| var(name).is_some_and(|v| v.trim() == "1");
        Shell {
            steam_gamepad_ui: on("SteamGamepadUI") || on("SteamDeck"),
            xbox_fse: fse(),
            droiddeck: droiddeck_from(&var, android_kernel) && !desktop_session(&var),
        }
    }

    pub fn any(self) -> bool {
        self.steam_gamepad_ui || self.xbox_fse || self.droiddeck
    }
}

/// Running inside DroidDeck: its FEX setup (x86 programs on the Android
/// device's ARM chip) points `FEX_APP_CONFIG_LOCATION` at
/// `…/droiddeck-fex/config`; a native ARM build runs in DroidDeck's Linux
/// on an Android kernel, whose `/proc/version` says Android, or with
/// Android's variables passed through.
pub fn droiddeck() -> bool {
    droiddeck_from(&|name: &str| std::env::var(name).ok(), android_kernel)
}

fn droiddeck_from(var: &dyn Fn(&str) -> Option<String>, kernel: fn() -> bool) -> bool {
    if var("FEX_APP_CONFIG_LOCATION").is_some_and(|p| p.replace('\\', "/").trim_end_matches('/').ends_with("droiddeck-fex/config")) {
        return true;
    }
    cfg!(all(target_os = "linux", target_arch = "aarch64")) && (var("ANDROID_ROOT").is_some() || var("ANDROID_DATA").is_some() || kernel())
}

/// A Linux desktop session (KDE, GNOME, Xfce…: DroidDeck's desktop mode, a
/// Steam Deck's) rather than a game mode: its desktop says its name in
/// `XDG_CURRENT_DESKTOP` / `XDG_SESSION_DESKTOP` / `DESKTOP_SESSION`, where
/// gamescope's session says "gamescope" or nothing, and gives its programs
/// `GAMESCOPE_WAYLAND_DISPLAY`.
fn desktop_session(var: &dyn Fn(&str) -> Option<String>) -> bool {
    if var("GAMESCOPE_WAYLAND_DISPLAY").is_some_and(|v| !v.trim().is_empty()) {
        return false;
    }
    ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"]
        .iter()
        .filter_map(|name| var(name))
        .any(|v| !v.trim().is_empty() && !v.to_lowercase().contains("gamescope"))
}

/// The kernel is an Android one (Linux only).
fn android_kernel() -> bool {
    cfg!(target_os = "linux") && std::fs::read_to_string("/proc/version").is_ok_and(|v| v.to_lowercase().contains("android"))
}

/// Steam started us from its controller interface (see [`Shell`]).
pub fn steam_gamepad_ui() -> bool {
    Shell::from_inputs(|name| std::env::var(name).ok(), || false).steam_gamepad_ui
}

/// A controller interface is up right now (see [`Shell`]).
pub fn controller_shell() -> bool {
    Shell::detect().any()
}

/// Whether the Xbox full screen experience is on (Windows 11 handhelds, and
/// PCs in preview): `IsGamingFullScreenExperienceActive` from the
/// `api-ms-win-gaming-experience-l1-1-0` API set (gamemode.dll), looked up
/// when first asked, so a Windows without it just says no.
#[cfg(windows)]
pub fn xbox_fse() -> bool {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    type IsActive = unsafe extern "system" fn() -> i32;
    static FUNC: OnceLock<Option<IsActive>> = OnceLock::new();
    let func = FUNC.get_or_init(|| {
        let dll: Vec<u16> = "api-ms-win-gaming-experience-l1-1-0.dll".encode_utf16().chain(Some(0)).collect();
        // SAFETY: NUL-terminated names. The module is never freed, so the
        // function pointer stays valid for the life of the process.
        unsafe {
            let module = LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if module.is_null() {
                return None;
            }
            let f = GetProcAddress(module, c"IsGamingFullScreenExperienceActive".as_ptr().cast())?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, IsActive>(f))
        }
    });
    // SAFETY: it takes nothing and returns a BOOL. Only the low byte is
    // read, which is also right for a C++ `bool`.
    func.is_some_and(|f| unsafe { f() } & 0xff != 0)
}

#[cfg(not(windows))]
pub fn xbox_fse() -> bool {
    false
}

/// Whether the launch wrapper should ask in a full-screen window (a child
/// `ludonimbus-app --prompt`) instead of system dialogs.
pub fn wants_prompt_window(cfg: &AppConfig) -> bool {
    prompt_window(cfg.handheld, Shell::detect())
}

fn prompt_window(mode: HandheldMode, shell: Shell) -> bool {
    match mode {
        HandheldMode::On => true,
        HandheldMode::Off => false,
        HandheldMode::Auto => shell.any(),
    }
}

/// Whether Ludonimbus, opened without `--handheld`, shows the big screen
/// full screen: "Always" always does; "Auto" while a controller interface
/// is up (opened from the Xbox full screen experience, by Steam Big Picture
/// or Game Mode, in DroidDeck); "Never" never does. The device being a known
/// handheld ([`device`]) doesn't decide: a handheld in a dock opens the
/// desktop view.
pub fn handheld_view(cfg: &AppConfig) -> bool {
    view_for(cfg, Shell::detect())
}

/// [`handheld_view`] with the controller interface given (the one a second
/// start saw, [`take_shell_hint`]).
pub fn view_for(cfg: &AppConfig, shell: Shell) -> bool {
    auto_view(cfg.handheld, shell)
}

fn auto_view(mode: HandheldMode, shell: Shell) -> bool {
    match mode {
        HandheldMode::On => true,
        HandheldMode::Off => false,
        HandheldMode::Auto => shell.any(),
    }
}

/// How long a second start's word about its controller interface counts.
const HINT_SECONDS: i64 = 20;

fn hint_file() -> std::path::PathBuf {
    crate::paths::data_dir().join("shell-hint.json")
}

/// A start while Ludonimbus already runs hands only its arguments to the
/// running one, not its environment (where Steam's Game Mode and DroidDeck
/// say they are there). So the starting process notes the controller
/// interface it sees, and the running one reads it ([`take_shell_hint`]).
pub fn note_shell_hint() {
    let shell = Shell::detect();
    if shell.any() {
        let _ = crate::util::atomic_write(&hint_file(), chrono::Utc::now().timestamp().to_string().as_bytes());
    }
}

/// The controller interface a start noted in the last few seconds
/// ([`note_shell_hint`]), taken (read once).
pub fn take_shell_hint() -> bool {
    take_hint_in(&hint_file())
}

fn take_hint_in(file: &std::path::Path) -> bool {
    let at = std::fs::read_to_string(file).ok().and_then(|s| s.trim().parse::<i64>().ok());
    let _ = std::fs::remove_file(file);
    at.is_some_and(|t| (chrono::Utc::now().timestamp() - t).abs() <= HINT_SECONDS)
}

/// How much to zoom the handheld view on a `width` × `height` pixel screen
/// at Windows' `scale`. It is laid out for 1280 × 720 CSS pixels, where its
/// text meets Xbox's handheld guidance (at least 12 pixels high at 720p, 18
/// at 1080p); zooming keeps it that way whatever scaling the device uses.
pub fn view_zoom(width: u32, height: u32, scale: f64) -> f64 {
    if width == 0 || height == 0 || scale <= 0.0 {
        return 1.0;
    }
    let fit = (f64::from(width) / 1280.0).min(f64::from(height) / 720.0) / scale;
    let zoom = fit.clamp(0.75, 2.0);
    if (zoom - 1.0).abs() < 0.1 {
        1.0
    } else {
        (zoom * 20.0).round() / 20.0
    }
}

/// Handhelds by the names their firmware reports (manufacturer, product,
/// family, version, board): `(all of these, name to show)`; the first match
/// wins. Short model codes go with the maker's name.
const KNOWN: &[(&[&str], &str)] = &[
    (&["rog xbox ally x"], "ROG Xbox Ally X"),
    (&["asus", "rc73x"], "ROG Xbox Ally X"),
    (&["rog xbox ally"], "ROG Xbox Ally"),
    (&["asus", "rc73"], "ROG Xbox Ally"),
    (&["rog ally x"], "ROG Ally X"),
    (&["asus", "rc72l"], "ROG Ally X"),
    (&["rog ally"], "ROG Ally"),
    (&["asus", "rc71l"], "ROG Ally"),
    (&["lenovo", "83l3"], "Legion Go S"),
    (&["lenovo", "83n6"], "Legion Go S"),
    (&["lenovo", "83q2"], "Legion Go S"),
    (&["lenovo", "83q3"], "Legion Go S"),
    (&["legion go s"], "Legion Go S"),
    (&["lenovo", "83n0"], "Legion Go 2"),
    (&["lenovo", "83n1"], "Legion Go 2"),
    (&["legion go 2"], "Legion Go 2"),
    (&["lenovo", "83e1"], "Legion Go"),
    (&["legion go"], "Legion Go"),
    (&["micro-star", "claw"], "MSI Claw"),
    (&["msi claw"], "MSI Claw"),
    (&["valve", "jupiter"], "Steam Deck"),
    (&["valve", "galileo"], "Steam Deck OLED"),
    (&["ayaneo"], "AYANEO"),
    (&["ayadevice"], "AYANEO"),
    (&["one-netbook"], "OneXPlayer"),
    (&["onexplayer"], "OneXPlayer"),
    (&["one xplayer"], "OneXPlayer"),
    (&["aokzoe"], "AOKZOE"),
    (&["zotac gaming zone"], "ZOTAC ZONE"),
    (&["gpd", "g1618"], "GPD WIN 4"),
    (&["gpd", "g1617"], "GPD WIN Mini"),
    (&["gpd", "g1619"], "GPD WIN Max 2"),
    (&["nitro blaze"], "Acer Nitro Blaze"),
    (&["ayn", "loki"], "AYN Loki"),
    (&["anbernic", "win600"], "ANBERNIC Win600"),
];

/// What kind of device this is, for its record in the cloud (the other
/// devices show it by an icon): "deck", "handheld", "laptop" or "desktop".
/// A Switch registers itself as "switch". Read once: a known handheld by
/// its firmware ([`device`]), a laptop by its battery or its chassis.
pub fn device_kind() -> &'static str {
    static K: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    K.get_or_init(|| kind_of(device().as_deref(), has_battery(), chassis_type()))
}

/// SMBIOS chassis types: hand held, and the portable ones (portable,
/// laptop, notebook, sub notebook, tablet, convertible, detachable).
const CHASSIS_HANDHELD: u32 = 11;
const CHASSIS_PORTABLE: &[u32] = &[8, 9, 10, 14, 30, 31, 32];

fn kind_of(handheld: Option<&str>, battery: bool, chassis: Option<u32>) -> &'static str {
    match handheld {
        Some(name) if name.starts_with("Steam Deck") => "deck",
        Some(_) => "handheld",
        None if chassis == Some(CHASSIS_HANDHELD) => "handheld",
        None if battery || chassis.is_some_and(|c| CHASSIS_PORTABLE.contains(&c)) => "laptop",
        None => "desktop",
    }
}

/// The machine runs on a battery of its own (not a controller's or a
/// mouse's).
fn has_battery() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        // SAFETY: fills the struct it is given and touches nothing else.
        let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        // 128: no system battery; 255: unknown.
        unsafe { GetSystemPowerStatus(&mut s) != 0 && s.BatteryFlag != 128 && s.BatteryFlag != 255 }
    }
    #[cfg(not(windows))]
    {
        let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else {
            return false;
        };
        dir.flatten().any(|e| {
            let read = |f: &str| std::fs::read_to_string(e.path().join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
            read("type") == "Battery" && read("scope") != "Device"
        })
    }
}

/// The SMBIOS chassis type, where the system gives it cheaply (Linux).
fn chassis_type() -> Option<u32> {
    #[cfg(not(windows))]
    {
        std::fs::read_to_string("/sys/class/dmi/id/chassis_type").ok()?.trim().parse().ok()
    }
    #[cfg(windows)]
    {
        None
    }
}

/// The handheld this is, when its firmware names a known one, or DroidDeck
/// (an Android handheld, whose firmware Linux doesn't see). Only a hint for
/// defaults (the device's name, the first-run guide's handheld step,
/// Settings): it never switches the view by itself, since a handheld can sit
/// in a dock.
pub fn device() -> Option<String> {
    match_device(&firmware_names()).map(str::to_string).or_else(|| droiddeck().then(|| "DroidDeck".to_string()))
}

fn match_device(names: &[String]) -> Option<&'static str> {
    let text = names.join(" ").to_lowercase();
    KNOWN.iter().find(|(keys, _)| keys.iter().all(|k| text.contains(k))).map(|(_, name)| *name)
}

/// The machine's names from its firmware (SMBIOS): Windows keeps a copy in
/// the registry, Linux in sysfs. Both are cheap to read.
fn firmware_names() -> Vec<String> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        let Ok(k) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS") else {
            return Vec::new();
        };
        ["SystemManufacturer", "SystemProductName", "SystemFamily", "SystemVersion", "BaseBoardManufacturer", "BaseBoardProduct"]
            .iter()
            .filter_map(|n| k.get_value::<String, _>(n).ok())
            .collect()
    }
    #[cfg(not(windows))]
    {
        ["sys_vendor", "product_name", "product_family", "product_version", "board_vendor", "board_name"]
            .iter()
            .filter_map(|n| std::fs::read_to_string(format!("/sys/class/dmi/id/{n}")).ok())
            .map(|s| s.trim().to_string())
            .collect()
    }
}

/// What a Steam shortcut to Ludonimbus's handheld screen launches with.
pub const HANDHELD_ARG: &str = "--handheld";

/// The Steam shortcut that opens Ludonimbus's handheld screen, if any (so
/// it can be opened from the Steam library where there is no tray).
pub fn steam_shortcut(root: &std::path::Path, account: &str) -> Option<crate::steam::Shortcut> {
    let (_, list) = crate::steam::read_shortcuts(root, account).ok()?;
    // Any of Ludonimbus's own programs: `ludonimbus-app.exe` on Windows, the
    // AppImage (`Ludonimbus….AppImage`) or `ludonimbus-app` on Linux.
    list.into_iter().find(|s| crate::discover::is_own_program(std::path::Path::new(&s.exe)) && s.launch_options.contains(HANDHELD_ARG))
}

/// Add a Steam shortcut that opens Ludonimbus's handheld screen, or point
/// the one that is there at `app` (after Ludonimbus moved): it keeps its
/// images and what else Steam keeps by its appid. Steam must be closed.
pub fn add_to_steam(root: &std::path::Path, account: &str, app: &std::path::Path, args: &[String]) -> anyhow::Result<u32> {
    let sc = own_shortcut(app, args);
    if let Some(old) = steam_shortcut(root, account) {
        crate::steam::set_shortcut_target(root, account, old.appid, &sc.exe, &sc.start_dir, &sc.launch_options)?;
        return Ok(old.appid);
    }
    crate::steam::add_shortcut(root, account, &sc)
}

/// The shortcut to Ludonimbus's handheld screen, started by `app` with
/// `args` first (`flatpak run <id>`'s).
pub fn own_shortcut(app: &std::path::Path, args: &[String]) -> crate::steam::NewShortcut {
    let exe = app.to_string_lossy().into_owned();
    let mut options: Vec<String> = args.to_vec();
    options.push(HANDHELD_ARG.into());
    crate::steam::NewShortcut {
        name: "Ludonimbus".into(),
        exe: exe.clone(),
        start_dir: app.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
        launch_options: options.join(" "),
        icon: exe,
    }
}

/// Ludonimbus's own Steam shortcut has to start the Ludonimbus that runs now
/// (`exe`) instead of what it does: one made by an older build inside an
/// AppImage points into its temporary mount (`/tmp/.mount_…`), gone once it
/// exits; one made before the AppImage installed itself
/// ([`crate::selfinstall`]) starts the file that was downloaded, which may
/// be an old version; any file that is gone, as after Ludonimbus was deleted
/// and installed again elsewhere. Where the AppImage is unpacked (DroidDeck)
/// anything but the opener: the program in one import's folder, which doesn't
/// open on its own and is gone after the next import.
pub fn own_shortcut_stale(shortcut_exe: &str, exe: &std::path::Path) -> bool {
    let old = crate::util::unquote(shortcut_exe);
    if exe.file_name().is_some_and(|n| n == crate::paths::OPENER_NAME) {
        return !crate::util::same_path(&old, &exe.to_string_lossy());
    }
    if old.contains("/.mount_") || gone(&old, exe) {
        return true;
    }
    old.to_lowercase().ends_with(".appimage") && crate::selfinstall::target().is_some_and(|t| t == exe) && !crate::util::same_path(&old, &exe.to_string_lossy())
}

/// A file that isn't there any more, other than `exe`. The Flatpak sees
/// little of the computer's files, so it can't tell.
fn gone(old: &str, exe: &std::path::Path) -> bool {
    let file = std::path::Path::new(old);
    !crate::paths::in_flatpak() && file.is_absolute() && !file.exists() && !crate::util::same_path(old, &exe.to_string_lossy())
}

/// What Ludonimbus's own Steam shortcut, which starts `shortcut_exe`, has to
/// start instead: the Ludonimbus that runs now
/// ([`crate::paths::self_command`]). `None` when it is right
/// ([`own_shortcut_stale`]).
pub fn own_shortcut_target(shortcut_exe: &str) -> Option<crate::steam::NewShortcut> {
    let (exe, args) = crate::paths::self_command().ok()?;
    let wrong = !exe.to_string_lossy().contains("/.mount_") && own_shortcut_stale(shortcut_exe, &exe);
    wrong.then(|| own_shortcut(&exe, &args))
}

/// Point Ludonimbus's own Steam shortcut at the Ludonimbus that runs now when
/// it starts another file ([`own_shortcut_target`]). Only while Steam is
/// closed (it writes the file itself when it runs). Whether it was put right.
pub fn fix_own_shortcut(root: &std::path::Path, account: &str) -> anyhow::Result<bool> {
    let Some(old) = steam_shortcut(root, account) else { return Ok(false) };
    let Some(to) = own_shortcut_target(&old.exe) else { return Ok(false) };
    crate::steam::set_shortcut_target(root, account, old.appid, &to.exe, &to.start_dir, &to.launch_options)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_shortcut_uses_the_opener_where_appimages_are_unpacked() {
        let opener = std::path::Path::new("/root/.config/Ludonimbus/bin/ludonimbus-open");
        assert!(own_shortcut_stale("\"/opt/appimages/user/ludonimbus-1-0-0-dev-241-amd64/app/usr/bin//ludonimbus-app\"", opener));
        assert!(own_shortcut_stale("\"/root/Downloads/Ludonimbus.AppImage\"", opener));
        assert!(!own_shortcut_stale("\"/root/.config/Ludonimbus/bin/ludonimbus-open\"", opener));
    }

    #[test]
    fn the_own_shortcut_follows_the_installed_appimage() {
        let Some(target) = crate::selfinstall::target() else { return };
        assert!(own_shortcut_stale("\"/tmp/.mount_LudoAb12/usr/bin/ludonimbus-app\"", &target), "a temporary mount");
        assert!(own_shortcut_stale("\"/home/deck/Downloads/Ludonimbus-1.0.0-x86_64.AppImage\"", &target), "the download");
        assert!(!own_shortcut_stale(&format!("\"{}\"", target.display()), &target));
        // An AppImage kept elsewhere on purpose (not installed): left as it
        // is, until the file it starts is deleted.
        let tmp = tempfile::tempdir().unwrap();
        let (kept, other) = (tmp.path().join("Ludonimbus.AppImage"), tmp.path().join("Ludonimbus-1.0.0-x86_64.AppImage"));
        std::fs::write(&other, b"x").unwrap();
        assert!(!own_shortcut_stale(&format!("\"{}\"", other.display()), &kept));
        std::fs::remove_file(&other).unwrap();
        assert!(own_shortcut_stale(&format!("\"{}\"", other.display()), &kept));
        assert!(!own_shortcut_stale(&format!("\"{}\"", kept.display()), &kept), "the one that runs now, whether it can be seen or not");
        let windows = std::path::Path::new(r"C:\Program Files\Ludonimbus\ludonimbus-app.exe");
        assert!(!own_shortcut_stale(r#""C:\Program Files\Ludonimbus\ludonimbus-app.exe""#, windows));
    }

    #[test]
    fn device_kinds() {
        assert_eq!(kind_of(Some("Steam Deck OLED"), true, Some(1)), "deck");
        assert_eq!(kind_of(Some("ROG Ally"), true, None), "handheld");
        // A handheld the list doesn't know, by its chassis.
        assert_eq!(kind_of(None, true, Some(11)), "handheld");
        assert_eq!(kind_of(None, true, None), "laptop");
        assert_eq!(kind_of(None, false, Some(10)), "laptop");
        assert_eq!(kind_of(None, false, Some(3)), "desktop");
        assert_eq!(kind_of(None, false, None), "desktop");
        assert!(["deck", "handheld", "laptop", "desktop"].contains(&device_kind()));
    }

    #[test]
    fn known_names() {
        // What the firmware fields read on these machines (manufacturer,
        // product, family, version, board).
        let find = |fields: &[&str]| match_device(&fields.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(find(&["ASUSTeK COMPUTER INC.", "ROG Ally RC71L_RC71L", "ROG Ally", "1.0", "RC71L"]), Some("ROG Ally"));
        assert_eq!(find(&["ASUSTeK COMPUTER INC.", "ROG Ally X RC72LA_RC72LA", "ROG Ally X", "1.0", "RC72LA"]), Some("ROG Ally X"));
        assert_eq!(find(&["ASUSTeK COMPUTER INC.", "ROG Xbox Ally X RC73XA_RC73XA", "ROG Xbox Ally X", "", "RC73XA"]), Some("ROG Xbox Ally X"));
        assert_eq!(find(&["ASUSTeK COMPUTER INC.", "ROG Xbox Ally RC73YA_RC73YA", "ROG Xbox Ally", "", "RC73YA"]), Some("ROG Xbox Ally"));
        assert_eq!(find(&["ASUSTeK COMPUTER INC.", "", "", "", "RC73YA"]), Some("ROG Xbox Ally"));
        assert_eq!(find(&["LENOVO", "83E1", "Legion Go 8APU1", "Legion Go 8APU1", "LNVNB161216"]), Some("Legion Go"));
        assert_eq!(find(&["LENOVO", "83L3", "Legion Go S 8APU1", "Legion Go S 8APU1", "LNVNB161216"]), Some("Legion Go S"));
        assert_eq!(find(&["LENOVO", "83N0", "Legion Go 8AHP2", "Legion Go 8AHP2", "LNVNB161216"]), Some("Legion Go 2"));
        assert_eq!(find(&["Micro-Star International Co., Ltd.", "Claw A1M", "Claw", "REV:1.0", "MS-1T41"]), Some("MSI Claw"));
        assert_eq!(find(&["Valve", "Jupiter", "Aerith", "1", "Jupiter"]), Some("Steam Deck"));
        assert_eq!(find(&["Valve", "Galileo", "Sephiroth", "1", "Galileo"]), Some("Steam Deck OLED"));
        assert_eq!(find(&["AYANEO", "AYANEO 2S", "", "", "AB05-R7"]), Some("AYANEO"));
        assert_eq!(find(&["ONE-NETBOOK", "ONEXPLAYER X1 i", "", "", "ONEXPLAYER"]), Some("OneXPlayer"));
        assert_eq!(find(&["GPD", "G1618-04", "", "", "Default string"]), Some("GPD WIN 4"));
        // Desktops, laptops, and model codes without the maker.
        assert_eq!(find(&["Micro-Star International Co., Ltd.", "MS-7E01", "Default string", "1.0", "MAG B650"]), None);
        assert_eq!(
            find(&["ASUS", "System Product Name", "To be filled by O.E.M.", "System Version", "ASUSTeK COMPUTER INC.", "ROG STRIX B860-I GAMING WIFI"]),
            None
        );
        assert_eq!(find(&["Gigabyte Technology Co., Ltd.", "Jupiter Lake", "", "", "RC71LX"]), None);
        assert_eq!(find(&["LENOVO", "82JW", "Legion 5 15ACH6H", "Legion 5 15ACH6H", "LNVNB161216"]), None);
        assert_eq!(find(&[]), None);
    }

    fn env(vars: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
    }

    #[test]
    fn controller_interfaces() {
        let shell = |vars: &'static [(&'static str, &'static str)], fse: bool| Shell::from_inputs(env(vars), || fse);
        assert_eq!(shell(&[], false), Shell::default());
        assert!(!shell(&[], false).any());
        assert!(shell(&[("SteamGamepadUI", "1")], false).steam_gamepad_ui);
        assert!(shell(&[("SteamDeck", "1")], false).steam_gamepad_ui);
        assert!(!shell(&[("SteamGamepadUI", "0"), ("SteamDeck", "")], false).any());
        let fse = shell(&[], true);
        assert!(fse.xbox_fse && !fse.steam_gamepad_ui && fse.any());
    }

    #[test]
    fn auto_on_off() {
        let desk = Shell::default();
        let fse = Shell { xbox_fse: true, ..Shell::default() };
        let big_picture = Shell { steam_gamepad_ui: true, ..Shell::default() };
        // The launch questions.
        assert!(!prompt_window(HandheldMode::Auto, desk));
        assert!(prompt_window(HandheldMode::Auto, fse));
        assert!(prompt_window(HandheldMode::Auto, big_picture));
        assert!(prompt_window(HandheldMode::On, desk));
        assert!(!prompt_window(HandheldMode::Off, fse));
        // The view Ludonimbus opens in: "Always" always, "Auto" while a
        // controller interface is up, "Never" never.
        assert!(!auto_view(HandheldMode::Auto, desk));
        assert!(auto_view(HandheldMode::On, desk));
        assert!(auto_view(HandheldMode::Auto, fse));
        assert!(auto_view(HandheldMode::On, big_picture));
        assert!(!auto_view(HandheldMode::Off, fse));
        let droid = Shell { droiddeck: true, ..Shell::default() };
        assert!(auto_view(HandheldMode::Auto, droid) && prompt_window(HandheldMode::Auto, droid));
    }

    #[test]
    fn droiddeck_by_its_fex_setup() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string());
        assert!(droiddeck_from(&env(&[("FEX_APP_CONFIG_LOCATION", "/data/data/app.droiddeck/files/droiddeck-fex/config")]), || false));
        assert!(droiddeck_from(&env(&[("FEX_APP_CONFIG_LOCATION", "/data/droiddeck-fex/config/")]), || false));
        assert!(!droiddeck_from(&env(&[("FEX_APP_CONFIG_LOCATION", "/home/me/.fex-emu/config")]), || false));
        assert!(!droiddeck_from(&env(&[]), || false), "a plain desktop");
        // A native ARM build: only on aarch64 Linux.
        assert_eq!(droiddeck_from(&env(&[("ANDROID_ROOT", "/system")]), || false), cfg!(all(target_os = "linux", target_arch = "aarch64")));
    }

    #[test]
    fn droiddeck_desktop_mode_is_the_desktop() {
        const FEX: (&str, &str) = ("FEX_APP_CONFIG_LOCATION", "/data/droiddeck-fex/config");
        let shell = |vars: &'static [(&'static str, &'static str)]| Shell::from_inputs(env(vars), || false);
        // Its game mode, or an app opened from DroidDeck: the big screen.
        assert!(shell(&[FEX]).droiddeck);
        assert!(shell(&[FEX, ("XDG_CURRENT_DESKTOP", "gamescope")]).droiddeck);
        assert!(shell(&[FEX, ("XDG_CURRENT_DESKTOP", "KDE"), ("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0")]).droiddeck);
        // Its desktop mode: no controller there, the desktop view.
        assert!(!shell(&[FEX, ("XDG_CURRENT_DESKTOP", "KDE")]).any());
        assert!(!shell(&[FEX, ("DESKTOP_SESSION", "xfce")]).any());
        // Steam Big Picture opened on that desktop starts it with the big screen still.
        assert!(shell(&[FEX, ("XDG_CURRENT_DESKTOP", "KDE"), ("SteamGamepadUI", "1")]).any());
    }

    #[test]
    fn a_second_start_hands_over_its_controller_interface() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("shell-hint.json");
        std::fs::write(&file, chrono::Utc::now().timestamp().to_string()).unwrap();
        assert!(take_hint_in(&file));
        assert!(!take_hint_in(&file), "read once");
        std::fs::write(&file, (chrono::Utc::now().timestamp() - 600).to_string()).unwrap();
        assert!(!take_hint_in(&file), "too old");
    }

    #[test]
    fn fse_lookup_never_fails() {
        // Whatever this machine is, asking twice gives an answer (false where
        // the API set doesn't exist, e.g. Linux or an older Windows).
        assert_eq!(xbox_fse(), xbox_fse());
        #[cfg(not(windows))]
        assert!(!xbox_fse());
    }

    #[test]
    fn zoom_for_the_screen() {
        // The usual scaling of 7–8" handhelds needs nothing.
        assert_eq!(view_zoom(1920, 1080, 1.5), 1.0); // ROG Ally, MSI Claw
        assert_eq!(view_zoom(1920, 1200, 1.5), 1.0); // Legion Go S
        assert_eq!(view_zoom(2560, 1600, 2.0), 1.0); // Legion Go
                                                     // Other scaling: the text stays as large on the screen.
        assert_eq!(view_zoom(1920, 1080, 1.0), 1.5);
        assert_eq!(view_zoom(1920, 1080, 1.25), 1.2);
        assert_eq!(view_zoom(1280, 800, 1.5), 0.75); // Steam Deck at 150 %
        assert_eq!(view_zoom(3840, 2160, 1.0), 2.0); // a TV
        assert_eq!(view_zoom(0, 0, 1.0), 1.0);
        assert_eq!(view_zoom(1920, 1080, 0.0), 1.0);
    }
}
