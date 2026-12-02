//! Decky Loader, the plugin loader of Steam Deck Game Mode, and Ludonimbus's
//! Decky plugin (`plugin-decky/`), which the Linux app carries in its
//! resources ([`RESOURCE`]): whether they are installed, and installing the
//! plugin (Settings › Big screen & Switch).
//!
//! Decky's plugin folder belongs to root, so the plugin goes there from a
//! terminal, where the user types their sudo password; without Decky Loader
//! the same terminal runs Decky's own installer first. Where no terminal can
//! be opened (the Flatpak's sandbox, DroidDeck) the ZIP file goes to
//! Downloads instead, for Decky's "Install plugin from ZIP file" (Developer
//! settings) or DroidDeck's import of plugin ZIP files.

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

/// Decky Loader's installer, as its wiki gives it for a terminal
/// (wiki.deckbrew.xyz, "Install").
pub const INSTALLER: &str = "https://github.com/SteamDeckHomebrew/decky-installer/releases/latest/download/install_release.sh";

/// Decky's folder: `~/homebrew`.
pub fn homebrew() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("homebrew"))
}

/// Decky Loader is installed under `homebrew`.
pub fn loader_in(homebrew: &Path) -> bool {
    homebrew.join("services").join("PluginLoader").is_file() || homebrew.join("plugins").is_dir()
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
/// can't start programs of the system) and DroidDeck (no desktop).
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

/// Copy the plugin's ZIP file to Downloads (replacing an older one); where
/// it went.
pub fn save_zip(zip: &Path) -> Result<PathBuf> {
    let dir = dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads"))).context("no Downloads folder")?;
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(ZIP_NAME);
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
        assert!(!loader_in(&hb));
        assert_eq!(installed_in(&hb), None);
        let src = unpack(&zip, &tmp.path().join("unpacked")).unwrap();
        assert!(src.join("dist").join("index.js").is_file());
        std::fs::create_dir_all(hb.join("plugins")).unwrap();
        assert!(loader_in(&hb));
        std::fs::create_dir_all(hb.join("plugins").join(PLUGIN_DIR)).unwrap();
        assert_eq!(installed_in(&hb).as_deref(), Some(""), "there, version unknown");
        std::fs::copy(src.join("package.json"), hb.join("plugins").join(PLUGIN_DIR).join("package.json")).unwrap();
        assert_eq!(installed_in(&hb).as_deref(), Some("1.0.0"));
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
