//! Decky Loader, the plugin loader of Steam Deck Game Mode, and Ludonimbus's
//! Decky plugin (`plugin-decky/`), which the Linux app carries in its
//! resources ([`RESOURCE`]): whether they are installed, and installing the
//! plugin (Settings › Big screen & Switch).
//!
//! Decky's plugin folder belongs to root. Where Decky Loader runs, Decky
//! itself writes the plugin there, asked through its local server
//! ([`crate::deckyapi`]): one click, no terminal or password. Without Decky
//! Loader (or when its server refuses), a terminal does it, where the user
//! types their sudo password, running Decky's own installer first when it is
//! missing. DroidDeck sets Decky up itself (its More › Decky) in a home that
//! belongs to the user Ludonimbus runs as, with no sudo or systemd, so there
//! the plugin goes straight into the plugin folder ([`direct`],
//! [`install_direct`]). Where none of these works (the Flatpak's sandbox)
//! the ZIP file goes to Downloads instead, for Decky's "Install plugin from
//! ZIP file" (Developer settings) or DroidDeck's From ZIP, which picks from
//! Android's storage ([`save_zip`]).

use anyhow::{anyhow, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The plugin's file in the app's resources (`tauri.linux.conf.json`).
pub const RESOURCE: &str = "decky/Ludonimbus-decky.zip";

/// The ZIP file's name, in releases and in Downloads.
pub const ZIP_NAME: &str = "Ludonimbus-decky.zip";

/// The plugin's folder: in the ZIP file and in `~/homebrew/plugins`.
const PLUGIN_DIR: &str = "Ludonimbus";

/// The plugin's name, as its `plugin.json` says and Decky Loader knows it.
pub const PLUGIN_NAME: &str = "Ludonimbus";

/// Decky Loader's installer, as its wiki gives it for a terminal
/// (wiki.deckbrew.xyz, "Install").
pub const INSTALLER: &str = "https://github.com/SteamDeckHomebrew/decky-installer/releases/latest/download/install_release.sh";

/// Decky's folder: `~/homebrew`.
pub fn homebrew() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("homebrew"))
}

/// Decky Loader is installed under `homebrew`. DroidDeck keeps the plugin
/// folder when its loader is removed, so there only the loader counts.
pub fn loader_in(homebrew: &Path) -> bool {
    loader_at(homebrew, crate::handheld::droiddeck())
}

fn loader_at(homebrew: &Path, droiddeck: bool) -> bool {
    homebrew.join("services").join("PluginLoader").is_file() || (!droiddeck && homebrew.join("plugins").is_dir())
}

/// The version of Ludonimbus's plugin in Decky, if it is there ("" when its
/// version can't be read).
pub fn installed_in(homebrew: &Path) -> Option<String> {
    let dir = homebrew.join("plugins").join(PLUGIN_DIR);
    dir.is_dir().then(|| std::fs::read(dir.join("package.json")).ok().and_then(|b| version_of(&b)).unwrap_or_default())
}

fn version_of(package_json: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(package_json).ok()?.get("version")?.as_str().map(str::to_string)
}

/// The version of the plugin in a ZIP file; `None` when it isn't one (the
/// empty stand-in of compile checks).
pub fn zip_version(zip: &Path) -> Option<String> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip).ok()?).ok()?;
    let mut entry = archive.by_name(&format!("{PLUGIN_DIR}/package.json")).ok()?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).ok()?;
    version_of(&bytes)
}

/// The plugin in Decky, of version `installed`, needs nothing from this app,
/// which carries `bundled`: it is that version or a later one. DeckyHub, a
/// third-party catalog of Decky plugins, updates them from their GitHub
/// releases, so the plugin can be ahead of the app; installing the app's
/// would then put an older one back.
pub fn up_to_date(installed: &str, bundled: &str) -> bool {
    !crate::selfinstall::newer(bundled, installed)
}

/// Unpack the plugin into `dir` (emptied first); its folder in there.
pub fn unpack(zip: &Path, dir: &Path) -> Result<PathBuf> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir)?;
    zip::ZipArchive::new(std::fs::File::open(zip).with_context(|| zip.display().to_string())?)?.extract(dir)?;
    let out = dir.join(PLUGIN_DIR);
    if !out.join("plugin.json").is_file() {
        return Err(anyhow!("{}: not a Decky plugin", zip.display()));
    }
    Ok(out)
}

/// `'…'` for sh.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The script the terminal runs: Decky Loader first when `loader` is false,
/// then the plugin from `src` (unpacked), then Decky restarts. It waits for
/// Enter at the end, so the user sees how it went.
pub fn script(src: &Path, loader: bool) -> String {
    let say = |text: String| format!("echo {}\n", quote(&text));
    let mut s = String::from("#!/bin/sh\n# Written by Ludonimbus (Settings › Big screen & Switch): installs its Decky plugin.\n");
    if !loader {
        s += &say(crate::tr!("先用 Decky Loader 的官方安装器安装它（选 Release）。", "First Decky Loader, with its official installer (choose Release)."));
        s += &format!("curl -L {INSTALLER} | sh\n");
    }
    s += &say(crate::tr!("安装 Ludonimbus 的 Decky 插件：需要你的密码（sudo）。", "Installing Ludonimbus's Decky plugin: this needs your password (sudo)."));
    s += &format!(
        "if sudo sh -c 'mkdir -p \"$1\" && rm -rf \"$1/{PLUGIN_DIR}\" && cp -r \"$2\" \"$1/{PLUGIN_DIR}\" && systemctl restart plugin_loader' sh \"$HOME/homebrew/plugins\" {}; then\n  {}else\n  {}fi\n",
        quote(&src.to_string_lossy()),
        say(crate::tr!("装好了：在游戏模式的快捷菜单（…）→ Decky 里找到 Ludonimbus。", "Done: find Ludonimbus in Game Mode's quick access menu (…) → Decky.")),
        say(crate::tr!(
            "没有装上。还没设过密码的话，先运行 passwd 设一个；也可以在 Ludonimbus 里点「保存 ZIP」，从 Decky 的开发者设置安装。",
            "It wasn't installed. If you haven't set a password yet, run passwd first; or use Save ZIP in Ludonimbus and install it from Decky's developer settings."
        )),
    );
    s += &format!("printf '%s' {}\nread -r _\n", quote(&crate::tr!("按回车关闭 ", "Press Enter to close ")));
    s
}

/// Terminal programs, the first one found in `PATH` opens: the program and
/// the arguments before the command it runs. Konsole first: SteamOS's
/// desktop mode.
const TERMINALS: &[(&str, &[&str])] = &[
    ("konsole", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("kgx", &["--"]),
    ("ptyxis", &["-x"]),
    ("xfce4-terminal", &["-x"]),
    ("x-terminal-emulator", &["-e"]),
    ("alacritty", &["-e"]),
    ("kitty", &[]),
    ("foot", &[]),
    ("wezterm", &["start", "--"]),
    ("xterm", &["-e"]),
];

/// A terminal that can be opened: Linux, outside the Flatpak (its sandbox
/// can't start programs of the system) and DroidDeck (it has a terminal, but
/// no sudo or systemd for [`script`]; [`direct`] does it there).
pub fn terminal() -> Option<(PathBuf, &'static [&'static str])> {
    if !cfg!(target_os = "linux") || crate::paths::in_flatpak() || crate::handheld::droiddeck() {
        return None;
    }
    let path = std::env::var_os("PATH")?;
    TERMINALS.iter().find_map(|(name, args)| std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file()).map(|p| (p, *args)))
}

/// Install the plugin from `zip`: unpacked into a temporary folder, then a
/// terminal runs [`script`].
pub fn install(zip: &Path, loader: bool) -> Result<()> {
    let (term, args) = terminal().ok_or_else(|| anyhow!(crate::tr!("没有找到能打开的终端程序", "No terminal program to open")))?;
    let dir = std::env::temp_dir().join("ludonimbus-decky");
    let src = unpack(zip, &dir.join("plugin"))?;
    let file = dir.join("install.sh");
    std::fs::write(&file, script(&src, loader))?;
    let mut cmd: Command = crate::paths::host_command(&term);
    cmd.args(args).arg("sh").arg(&file).spawn().with_context(|| term.display().to_string())?;
    Ok(())
}

/// The plugin can go straight into Decky's plugin folder, without a
/// terminal: in DroidDeck, whose Decky (set up from its More › Decky) lives
/// in this user's home, with no sudo or systemd. A Steam Deck's plugin folder
/// belongs to root: there the terminal does it ([`install`]).
pub fn direct(homebrew: &Path) -> bool {
    crate::handheld::droiddeck() && direct_at(homebrew)
}

/// Decky Loader is in `homebrew`, and this user may write there and in its
/// plugin folder.
fn direct_at(homebrew: &Path) -> bool {
    let plugins = homebrew.join("plugins");
    loader_at(homebrew, true) && writable(homebrew) && (!plugins.exists() || writable(&plugins))
}

/// A file can be made in `dir` (the probe is removed again).
pub(crate) fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".ludonimbus-probe-{}", std::process::id()));
    let made = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    if made {
        let _ = std::fs::remove_file(&probe);
    }
    made
}

/// Install the plugin from `zip` straight into `homebrew`'s plugin folder
/// (see [`direct`]), replacing the one there. It is unpacked next to the
/// folder first and renamed into place, so a broken ZIP or a full disk
/// leaves the old plugin as it was. Decky loads it when it next starts (in
/// DroidDeck: with the next Steam session).
pub fn install_direct(zip: &Path, homebrew: &Path) -> Result<()> {
    let plugins = homebrew.join("plugins");
    std::fs::create_dir_all(&plugins).with_context(|| plugins.display().to_string())?;
    let staging = homebrew.join(".ludonimbus-decky");
    let result = swap_in(zip, &staging, &plugins.join(PLUGIN_DIR), &homebrew.join(".ludonimbus-decky-old"));
    let _ = std::fs::remove_dir_all(&staging);
    result
}

/// Unpack `zip` into `staging` and rename its plugin to `target`; the plugin
/// that was there waits in `old` until the new one is in place.
fn swap_in(zip: &Path, staging: &Path, target: &Path, old: &Path) -> Result<()> {
    let src = unpack(zip, staging)?;
    let _ = std::fs::remove_dir_all(old);
    let had = target.exists();
    if had {
        std::fs::rename(target, old).with_context(|| target.display().to_string())?;
    }
    if let Err(e) = std::fs::rename(&src, target) {
        if had {
            let _ = std::fs::rename(old, target);
        }
        return Err(e).with_context(|| target.display().to_string());
    }
    let _ = std::fs::remove_dir_all(old);
    Ok(())
}

/// Copy the plugin's ZIP file to Downloads (replacing an older one); where
/// it went. In DroidDeck that is Android's Download folder
/// (`~/Storage/Download`, there while DroidDeck may use the device's
/// storage): its From ZIP picks from Android's storage, and `~/Downloads`
/// leads there only once DroidDeck's desktop has run.
pub fn save_zip(zip: &Path) -> Result<PathBuf> {
    let home = dirs::home_dir();
    let android = home.as_ref().filter(|_| crate::handheld::droiddeck()).map(|h| h.join("Storage").join("Download"));
    let downloads = dirs::download_dir().or_else(|| home.map(|h| h.join("Downloads"))).context("no Downloads folder")?;
    save_zip_in(zip, android.as_deref(), &downloads)
}

fn save_zip_in(zip: &Path, android: Option<&Path>, downloads: &Path) -> Result<PathBuf> {
    if let Some(dir) = android.filter(|d| d.is_dir()) {
        let out = dir.join(ZIP_NAME);
        if std::fs::copy(zip, &out).is_ok() {
            return Ok(out);
        }
    }
    std::fs::create_dir_all(downloads)?;
    let out = downloads.join(ZIP_NAME);
    std::fs::copy(zip, &out).with_context(|| out.display().to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn plugin_zip(path: &Path, version: &str) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file(format!("{PLUGIN_DIR}/plugin.json"), opts).unwrap();
        w.write_all(br#"{"name":"Ludonimbus"}"#).unwrap();
        w.start_file(format!("{PLUGIN_DIR}/package.json"), opts).unwrap();
        w.write_all(format!(r#"{{"name":"ludonimbus-decky","version":"{version}"}}"#).as_bytes()).unwrap();
        w.start_file(format!("{PLUGIN_DIR}/dist/index.js"), opts).unwrap();
        w.write_all(b"export default 1;").unwrap();
        w.finish().unwrap();
    }

    #[test]
    fn reads_the_bundled_and_the_installed_plugin() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join(ZIP_NAME);
        plugin_zip(&zip, "1.0.0");
        assert_eq!(zip_version(&zip).as_deref(), Some("1.0.0"));
        std::fs::write(tmp.path().join("empty.zip"), b"").unwrap();
        assert_eq!(zip_version(&tmp.path().join("empty.zip")), None, "the stand-in of compile checks");

        let hb = tmp.path().join("homebrew");
        assert!(!loader_at(&hb, false));
        assert_eq!(installed_in(&hb), None);
        let src = unpack(&zip, &tmp.path().join("unpacked")).unwrap();
        assert!(src.join("dist").join("index.js").is_file());
        std::fs::create_dir_all(hb.join("plugins")).unwrap();
        assert!(loader_at(&hb, false));
        assert!(!loader_at(&hb, true), "DroidDeck keeps the plugin folder when its loader is removed");
        std::fs::create_dir_all(hb.join("services")).unwrap();
        std::fs::write(hb.join("services").join("PluginLoader"), b"\x7fELF").unwrap();
        assert!(loader_at(&hb, true));
        std::fs::create_dir_all(hb.join("plugins").join(PLUGIN_DIR)).unwrap();
        assert_eq!(installed_in(&hb).as_deref(), Some(""), "there, version unknown");
        std::fs::copy(src.join("package.json"), hb.join("plugins").join(PLUGIN_DIR).join("package.json")).unwrap();
        assert_eq!(installed_in(&hb).as_deref(), Some("1.0.0"));
    }

    #[test]
    fn a_plugin_ahead_of_the_app_is_up_to_date() {
        assert!(up_to_date("1.2.0", "1.2.0"));
        assert!(up_to_date("1.3.0", "1.2.0"), "DeckyHub updated it before the app was");
        assert!(!up_to_date("1.1.1", "1.2.0"));
        assert!(!up_to_date("1.2.0-rc.3", "1.2.0"), "a release candidate's");
        assert!(!up_to_date("", "1.2.0"), "there, version unknown");
    }

    /// DeckyHub tells an installed plugin by this field of the package.json
    /// in the ZIP, which build-decky.sh packs as it is.
    #[test]
    fn the_plugin_names_the_repository_its_releases_come_from() {
        let package: serde_json::Value = serde_json::from_str(include_str!("../../../plugin-decky/package.json")).unwrap();
        assert_eq!(package["repository"], "https://github.com/Shupian0510/Ludonimbus");
    }

    #[test]
    fn installs_straight_into_a_decky_this_user_may_write() {
        let tmp = tempfile::tempdir().unwrap();
        let hb = tmp.path().join("homebrew");
        assert!(!direct_at(&hb), "no Decky Loader");
        std::fs::create_dir_all(hb.join("services")).unwrap();
        std::fs::write(hb.join("services").join("PluginLoader"), b"\x7fELF").unwrap();
        assert!(direct_at(&hb), "DroidDeck's Decky before its first plugin");
        assert!(std::fs::read_dir(&hb).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".ludonimbus-probe")), "the probe is gone");

        let old = tmp.path().join("old.zip");
        plugin_zip(&old, "1.0.0");
        install_direct(&old, &hb).unwrap();
        assert_eq!(installed_in(&hb).as_deref(), Some("1.0.0"));
        assert!(direct_at(&hb), "and with its plugin folder");

        let new = tmp.path().join(ZIP_NAME);
        plugin_zip(&new, "1.1.0");
        install_direct(&new, &hb).unwrap();
        assert_eq!(installed_in(&hb).as_deref(), Some("1.1.0"));
        assert!(hb.join("plugins").join(PLUGIN_DIR).join("dist").join("index.js").is_file());
        let left: Vec<String> = std::fs::read_dir(&hb).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(left.iter().all(|n| !n.starts_with(".ludonimbus")), "no staging or old copy left: {left:?}");

        let broken = tmp.path().join("broken.zip");
        std::fs::write(&broken, b"").unwrap();
        assert!(install_direct(&broken, &hb).is_err());
        assert_eq!(installed_in(&hb).as_deref(), Some("1.1.0"), "a broken ZIP leaves the plugin there");
    }

    #[test]
    fn the_zip_goes_to_androids_download_when_droiddeck_has_one() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("bundled.zip");
        plugin_zip(&zip, "1.1.0");
        let android = tmp.path().join("Storage").join("Download");
        let downloads = tmp.path().join("Downloads");
        assert_eq!(save_zip_in(&zip, Some(&android), &downloads).unwrap(), downloads.join(ZIP_NAME), "no Android storage: ~/Downloads");
        std::fs::create_dir_all(&android).unwrap();
        assert_eq!(save_zip_in(&zip, Some(&android), &downloads).unwrap(), android.join(ZIP_NAME));
        assert_eq!(zip_version(&android.join(ZIP_NAME)).as_deref(), Some("1.1.0"));
        assert_eq!(save_zip_in(&zip, None, &downloads).unwrap(), downloads.join(ZIP_NAME), "not DroidDeck");
    }

    #[test]
    fn the_script_installs_decky_only_when_missing_and_quotes_the_folder() {
        let src = Path::new("/tmp/it's here/Ludonimbus");
        let with = script(src, true);
        assert!(!with.contains(INSTALLER));
        assert!(with.contains(r"'/tmp/it'\''s here/Ludonimbus'"), "{with}");
        assert!(with.contains("systemctl restart plugin_loader"));
        assert!(with.ends_with("read -r _\n"));
        assert!(script(src, false).contains(&format!("curl -L {INSTALLER} | sh")));
    }
}
