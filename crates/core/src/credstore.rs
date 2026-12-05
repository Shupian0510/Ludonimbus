//! Where passwords, keys and sign-ins are kept: the Windows Credential
//! Manager, the macOS keychain; on Linux the Secret Service (KWallet, GNOME
//! Keyring) or a file only this user can read (`credentials.json`, mode
//! 0600; docs/archive/plan-platforms.md §1.1).
//!
//! On Linux the file is for sessions without a Secret Service, and for all
//! sessions of a system with Steam's Game Mode (`game_mode_system`): Game
//! Mode has no Secret Service. On a Steam Deck KWallet runs only on the
//! desktop, so a password saved there was out of reach of the background
//! service and the launch wrapper in Game Mode: "The saved WebDAV password
//! is missing", again after every reconnect. What such a system still has
//! in the Secret Service (saved on the desktop by Ludonimbus 1.1.0 or older)
//! is copied into the file the first time it is read where the Secret
//! Service answers.
//!
//! A test never reads or changes the user's sign-ins: its go to that file in
//! its own data folder ([`crate::paths::is_test_program`]).

use anyhow::{anyhow, Result};

fn entry(service: &str, user: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(service, user)?)
}

/// The secret in the system's store, if any.
fn keyring_get(service: &str, user: &str) -> Result<Option<String>> {
    entry(service, user).and_then(|e| match e.get_password() {
        Ok(s) => Ok(Some(s)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(anyhow!(crate::tr!("无法读取保存的密码：{e}", "Couldn't read the saved password: {e}"))),
    })
}

fn keyring_set(service: &str, user: &str, secret: &str) -> Result<()> {
    entry(service, user).and_then(|e| e.set_password(secret).map_err(|e| anyhow!(crate::tr!("无法保存密码：{e}", "Couldn't save the password: {e}"))))
}

fn keyring_delete(service: &str, user: &str) -> Result<()> {
    entry(service, user).and_then(|e| match e.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(anyhow!(crate::tr!("无法删除保存的密码：{e}", "Couldn't delete the saved password: {e}"))),
    })
}

#[cfg(any(target_os = "linux", debug_assertions, test))]
mod file {
    use crate::{lockfile::FileLock, paths, util};
    use anyhow::Result;
    use std::collections::BTreeMap;
    use std::time::Duration;

    fn path() -> std::path::PathBuf {
        paths::data_dir().join("credentials.json")
    }

    fn read() -> BTreeMap<String, String> {
        std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Mode 0600 from the start: the file is never readable by others, not
    /// even for a moment.
    fn write(m: &BTreeMap<String, String>) -> Result<()> {
        util::write_private(&path(), &serde_json::to_vec(m)?)
    }

    pub fn get(id: &str) -> Option<String> {
        read().get(id).cloned()
    }

    pub fn set(id: &str, secret: Option<&str>) -> Result<()> {
        // The app, the background service and the launch wrapper may each
        // save a sign-in at the same time; without the lock one of the two
        // would be lost.
        let _lock = FileLock::acquire(&paths::data_dir().join("credentials.lock"), Duration::from_secs(10))?;
        let mut m = read();
        let changed = match secret {
            Some(s) => m.insert(id.to_string(), s.to_string()).as_deref() != Some(s),
            None => m.remove(id).is_some(),
        };
        if changed {
            write(&m)?;
        }
        Ok(())
    }
}

/// Where a test's secrets go instead of the system's store.
#[cfg(any(debug_assertions, test))]
fn in_test(service: &str, user: &str) -> Option<String> {
    crate::paths::is_test_program().then(|| format!("{service}/{user}"))
}

/// The two places a secret can be in on Linux, apart so that the rules
/// below can be tried anywhere.
#[cfg(any(target_os = "linux", test))]
trait Places {
    /// The Secret Service's copy; an error where there is no Secret Service.
    fn service_get(&self) -> Result<Option<String>>;
    fn service_set(&self, secret: &str) -> Result<()>;
    fn service_delete(&self) -> Result<()>;
    fn file_get(&self) -> Option<String>;
    /// `None` takes the file's copy away.
    fn file_set(&self, secret: Option<&str>) -> Result<()>;
}

/// The file's copy comes first: it is the newest one, since saving in the
/// Secret Service takes it away ([`set_in`]). On a system with Game Mode, a
/// secret found only in the Secret Service is copied into the file, where
/// Game Mode finds it too.
#[cfg(any(target_os = "linux", test))]
fn get_from(places: &impl Places, game_mode: bool) -> Option<String> {
    if let Some(s) = places.file_get() {
        return Some(s);
    }
    // No Secret Service (Game Mode, a desktop without one): nothing there.
    let s = places.service_get().ok().flatten()?;
    if game_mode {
        if let Err(e) = places.file_set(Some(&s)) {
            crate::logger::log("credstore", format!("couldn't copy a secret from the Secret Service into the file: {e:#}"));
        }
    }
    Some(s)
}

/// On a system with Game Mode into the file, which every session can read,
/// and out of the Secret Service, so that no old copy stays there. Elsewhere
/// into the Secret Service, and into the file only where there is none.
#[cfg(any(target_os = "linux", test))]
fn set_in(places: &impl Places, game_mode: bool, secret: &str) -> Result<()> {
    if game_mode {
        places.file_set(Some(secret))?;
        let _ = places.service_delete();
        return Ok(());
    }
    match places.service_set(secret) {
        // Saved in the Secret Service: no copy in the file.
        Ok(()) => places.file_set(None),
        Err(_) => places.file_set(Some(secret)),
    }
}

#[cfg(any(target_os = "linux", test))]
fn delete_from(places: &impl Places) -> Result<()> {
    let _ = places.service_delete();
    places.file_set(None)
}

/// One secret in this system's Secret Service and in the file.
#[cfg(target_os = "linux")]
struct System<'a> {
    service: &'a str,
    user: &'a str,
}

#[cfg(target_os = "linux")]
impl System<'_> {
    fn id(&self) -> String {
        format!("{}/{}", self.service, self.user)
    }
}

#[cfg(target_os = "linux")]
impl Places for System<'_> {
    fn service_get(&self) -> Result<Option<String>> {
        keyring_get(self.service, self.user)
    }
    fn service_set(&self, secret: &str) -> Result<()> {
        keyring_set(self.service, self.user, secret)
    }
    fn service_delete(&self) -> Result<()> {
        keyring_delete(self.service, self.user)
    }
    fn file_get(&self) -> Option<String> {
        file::get(&self.id())
    }
    fn file_set(&self, secret: Option<&str>) -> Result<()> {
        file::set(&self.id(), secret)
    }
}

/// Whether this system has Steam's Game Mode, a session without the
/// desktop's Secret Service where the background service and the launch
/// wrapper run: SteamOS, Bazzite, ChimeraOS and other systems with a
/// gamescope session, DroidDeck. What counts is the system, not the session
/// this program runs in: the desktop app on the desktop has to save where
/// Game Mode reads. Inside the Flatpak sandbox only the host's os-release
/// tells.
#[cfg(target_os = "linux")]
fn game_mode_system() -> bool {
    static IS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS.get_or_init(|| {
        let release = if crate::paths::in_flatpak() { "/run/host/os-release" } else { "/etc/os-release" };
        let release = std::fs::read_to_string(release).or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default();
        let sessions: Vec<String> = std::fs::read_dir("/usr/share/wayland-sessions")
            .map(|dir| dir.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        game_mode_from(&release, &sessions, std::path::Path::new("/usr/bin/steamos-session-select").exists()) || crate::handheld::droiddeck()
    })
}

/// [`game_mode_system`] from what it looks at: the os-release file, the
/// sessions the login screen offers (`/usr/share/wayland-sessions`), and
/// whether there is `steamos-session-select`, which Steam's "Switch to
/// Desktop" runs.
#[cfg(any(target_os = "linux", test))]
fn game_mode_from(os_release: &str, sessions: &[String], session_select: bool) -> bool {
    const SYSTEMS: [&str; 4] = ["steamos", "bazzite", "chimeraos", "holoiso"];
    let named = os_release
        .lines()
        .filter_map(|line| line.strip_prefix("ID=").or_else(|| line.strip_prefix("ID_LIKE=")))
        .flat_map(|ids| ids.trim().trim_matches(['"', '\'']).split_whitespace())
        .any(|id| SYSTEMS.contains(&id.to_ascii_lowercase().as_str()));
    session_select || named || sessions.iter().any(|s| s.to_ascii_lowercase().contains("gamescope"))
}

/// The saved secret, if any.
pub fn get(service: &str, user: &str) -> Result<Option<String>> {
    #[cfg(any(debug_assertions, test))]
    if let Some(id) = in_test(service, user) {
        return Ok(file::get(&id));
    }
    #[cfg(target_os = "linux")]
    {
        return Ok(get_from(&System { service, user }, game_mode_system()));
    }
    #[allow(unreachable_code)]
    keyring_get(service, user)
}

/// Save a secret (replacing the old one).
pub fn set(service: &str, user: &str, secret: &str) -> Result<()> {
    #[cfg(any(debug_assertions, test))]
    if let Some(id) = in_test(service, user) {
        return file::set(&id, Some(secret));
    }
    #[cfg(target_os = "linux")]
    {
        return set_in(&System { service, user }, game_mode_system(), secret);
    }
    #[allow(unreachable_code)]
    keyring_set(service, user, secret)
}

/// Forget a secret.
pub fn delete(service: &str, user: &str) -> Result<()> {
    #[cfg(any(debug_assertions, test))]
    if let Some(id) = in_test(service, user) {
        return file::set(&id, None);
    }
    #[cfg(target_os = "linux")]
    {
        return delete_from(&System { service, user });
    }
    #[allow(unreachable_code)]
    keyring_delete(service, user)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use std::cell::{Cell, RefCell};

    /// One secret's places in memory. With `up` false there is no Secret
    /// Service, as in Game Mode.
    #[derive(Default)]
    struct Fake {
        up: Cell<bool>,
        service: RefCell<Option<String>>,
        file: RefCell<Option<String>>,
    }

    impl Fake {
        fn with_secret_service() -> Self {
            let f = Fake::default();
            f.up.set(true);
            f
        }
        fn reach(&self) -> Result<()> {
            if !self.up.get() {
                bail!("The name org.freedesktop.secrets was not provided by any .service files");
            }
            Ok(())
        }
        fn in_service(&self) -> Option<String> {
            self.service.borrow().clone()
        }
        fn in_file(&self) -> Option<String> {
            self.file.borrow().clone()
        }
    }

    impl Places for Fake {
        fn service_get(&self) -> Result<Option<String>> {
            self.reach()?;
            Ok(self.in_service())
        }
        fn service_set(&self, secret: &str) -> Result<()> {
            self.reach()?;
            *self.service.borrow_mut() = Some(secret.to_string());
            Ok(())
        }
        fn service_delete(&self) -> Result<()> {
            self.reach()?;
            *self.service.borrow_mut() = None;
            Ok(())
        }
        fn file_get(&self) -> Option<String> {
            self.in_file()
        }
        fn file_set(&self, secret: Option<&str>) -> Result<()> {
            *self.file.borrow_mut() = secret.map(str::to_string);
            Ok(())
        }
    }

    #[test]
    fn a_password_saved_on_the_desktop_is_there_in_game_mode() {
        // Steam Deck: connected in Desktop Mode, where KWallet runs…
        let deck = Fake::with_secret_service();
        set_in(&deck, true, "pw").unwrap();
        assert_eq!(deck.in_file().as_deref(), Some("pw"));
        // …synced in Game Mode, where it doesn't.
        deck.up.set(false);
        assert_eq!(get_from(&deck, true).as_deref(), Some("pw"));
    }

    #[test]
    fn what_kwallet_kept_from_older_versions_moves_into_the_file() {
        // Ludonimbus 1.1.0 saved it in KWallet in Desktop Mode.
        let deck = Fake::with_secret_service();
        *deck.service.borrow_mut() = Some("old".into());
        // Read on the desktop once…
        assert_eq!(get_from(&deck, true).as_deref(), Some("old"));
        assert_eq!(deck.in_file().as_deref(), Some("old"));
        // …it's there in Game Mode as well.
        deck.up.set(false);
        assert_eq!(get_from(&deck, true).as_deref(), Some("old"));
    }

    #[test]
    fn a_new_password_leaves_no_old_one_in_kwallet() {
        let deck = Fake::with_secret_service();
        *deck.service.borrow_mut() = Some("old".into());
        set_in(&deck, true, "new").unwrap();
        assert_eq!(deck.in_service(), None);
        assert_eq!(get_from(&deck, true).as_deref(), Some("new"));
        // Saved in Game Mode: the file has the new one, whatever KWallet keeps.
        let deck = Fake::with_secret_service();
        *deck.service.borrow_mut() = Some("old".into());
        deck.up.set(false);
        set_in(&deck, true, "new").unwrap();
        deck.up.set(true);
        assert_eq!(get_from(&deck, true).as_deref(), Some("new"));
    }

    #[test]
    fn a_desktop_keeps_its_secrets_in_the_secret_service() {
        let pc = Fake::with_secret_service();
        set_in(&pc, false, "pw").unwrap();
        assert_eq!((pc.in_service().as_deref(), pc.in_file()), (Some("pw"), None));
        assert_eq!(get_from(&pc, false).as_deref(), Some("pw"));
        assert_eq!(pc.in_file(), None, "no copy in the file");
        // Saved while the Secret Service was away: the file's copy is the
        // newer one, not the Secret Service's.
        pc.up.set(false);
        set_in(&pc, false, "new").unwrap();
        pc.up.set(true);
        assert_eq!(get_from(&pc, false).as_deref(), Some("new"));
        // Saved again with it: one copy, in the Secret Service.
        set_in(&pc, false, "newer").unwrap();
        assert_eq!((pc.in_service().as_deref(), pc.in_file()), (Some("newer"), None));
    }

    #[test]
    fn forgetting_takes_both_copies_away() {
        let deck = Fake::with_secret_service();
        *deck.service.borrow_mut() = Some("old".into());
        *deck.file.borrow_mut() = Some("new".into());
        delete_from(&deck).unwrap();
        assert_eq!((deck.in_service(), deck.in_file()), (None, None));
        assert_eq!(get_from(&deck, true), None);
        // Without a Secret Service, the file's copy goes all the same.
        deck.up.set(false);
        *deck.file.borrow_mut() = Some("pw".into());
        delete_from(&deck).unwrap();
        assert_eq!(get_from(&deck, true), None);
    }

    #[test]
    fn systems_with_game_mode() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let steamos = "NAME=\"SteamOS\"\nID=steamos\nID_LIKE=arch\nVARIANT_ID=steamdeck\n";
        assert!(game_mode_from(steamos, &names(&["gamescope-wayland.desktop", "plasma.desktop"]), true));
        // Only the host's os-release (the Flatpak sandbox sees no more).
        assert!(game_mode_from(steamos, &[], false));
        assert!(game_mode_from("ID=\"bazzite\"\nID_LIKE=\"fedora\"\n", &[], false));
        // A gamescope session, or Steam's "Switch to Desktop".
        assert!(game_mode_from("ID=fedora\n", &names(&["gamescope-session-steam.desktop", "plasma.desktop"]), false));
        assert!(game_mode_from("ID=arch\n", &[], true));
        // Desktops.
        assert!(!game_mode_from("ID=ubuntu\nID_LIKE=debian\n", &names(&["ubuntu.desktop", "ubuntu-wayland.desktop"]), false));
        assert!(!game_mode_from("ID=fedora\nVARIANT_ID=kde\n", &names(&["plasma.desktop"]), false));
        assert!(!game_mode_from("", &[], false));
    }
}
