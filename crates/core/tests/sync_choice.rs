//! What the user is shown is what runs (docs/archive/plan-positioning.md, section
//! 2; docs/archive/plan-v2.md, section 9).
//!
//! - A side picked in a conflict, or 「取回」, carries what the user saw:
//!   the cloud's version on the card and the saves here then. It is done
//!   only while both still hold; otherwise nothing is written and the sync
//!   says the comparison changed, so the app compares again and asks again.
//! - The cloud's side the app shows is the one a choice takes.
//! - A newer version a sync nobody chose leaves in the cloud is said as
//!   such, with the reason, never as "nothing to do".
//! - "Current" is the version whose content the saves here have, nothing
//!   else.
//! - Saves the user keeps are the newest from then on, and those of an older
//!   version just as well.
//!
//! One test, because the data directory is chosen through an environment
//! variable.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, LineKind, Outcome, Resolution, Seen, Skip, Status, StatusReport};
use ludonimbus_core::{games, pause, state};
use std::fs;
use std::path::{Path, PathBuf};

/// A device with one game installed in `install`.
struct Device {
    home: PathBuf,
    install: PathBuf,
    key: String,
}

impl Device {
    fn new(root: &Path, cloud: &Path, name: &str, key: &str) -> Device {
        let home = root.join(format!("home-{name}"));
        let install = root.join(format!("game-{name}"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("game.exe"), b"exe").unwrap();
        let dev = Device { home, install, key: key.to_string() };
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
        cfg.games.push(GameEntry {
            key: key.into(),
            name: "Tale".into(),
            exe: Some(dev.install.join("game.exe")),
            saves: vec!["{install}/save/**".into()],
            game: Some("tale".into()),
            auto_sync: true,
            ..Default::default()
        });
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        dev
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    fn ctx(&self) -> Ctx {
        self.activate();
        Ctx::load().unwrap()
    }

    fn write(&self, content: &str) {
        let file = self.install.join("save").join("slot1.sav");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    fn read(&self) -> String {
        fs::read_to_string(self.install.join("save").join("slot1.sav")).unwrap_or_default()
    }

    fn sync_as(&self, resolution: Resolution, trigger: Trigger) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(&self.key).unwrap(), resolution, trigger).unwrap()
    }

    fn sync(&self, trigger: Trigger) -> Outcome {
        self.sync_as(Resolution::Auto, trigger)
    }

    /// What the game page shows: the comparison a choice is made from.
    fn check(&self) -> StatusReport {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(&self.key).unwrap())
    }

    /// What the user saw on `report`'s card.
    fn seen(report: &StatusReport) -> Seen {
        Seen { cloud: report.head.as_ref().expect("the cloud's side").id.clone(), local: report.local_hash.clone().expect("the saves here") }
    }

    fn take_cloud(&self, seen: Seen) -> Outcome {
        self.sync_as(Resolution::UseCloud(Some(seen)), Trigger::SyncNow)
    }

    fn keep_local(&self, seen: Seen) -> Outcome {
        self.sync_as(Resolution::UseLocal(Some(seen)), Trigger::SyncNow)
    }

    fn versions(&self) -> usize {
        self.ctx().cloud().unwrap().list_snapshots(&self.key).unwrap().len()
    }

    /// The newest versions of the line, oldest first.
    fn newest(&self) -> Vec<String> {
        let list = self.ctx().cloud().unwrap().list_snapshots(&self.key).unwrap();
        list.into_iter().filter(|s| s.head).map(|s| s.id).collect()
    }

    /// The game is taken out of the library and added again: nothing is known
    /// here of what was synced last.
    fn add_again(&self) {
        let game = self.ctx().game(&self.key).unwrap();
        games::remove(&self.key).unwrap();
        config::update(|c| {
            c.games.push(game);
            Ok(())
        })
        .unwrap();
        assert_eq!(state::game(&self.key).last_synced_id, None);
    }
}

fn uploaded(o: Outcome) -> String {
    match o {
        Outcome::Uploaded { id } => id,
        other => panic!("expected an upload, got {other:?}"),
    }
}

fn pulled(o: Outcome) -> String {
    match o {
        Outcome::Pulled { id, .. } => id,
        other => panic!("expected a pull, got {other:?}"),
    }
}

/// The comparison changed: nothing was written; `cloud` is the cloud's side now.
fn changed(o: Outcome) -> (Option<String>, bool) {
    match o {
        Outcome::Changed { cloud, local } => (cloud.map(|c| c.id), local),
        other => panic!("expected the choice to be turned back, got {other:?}"),
    }
}

fn skipped(o: Outcome) -> Skip {
    match o {
        Outcome::Skipped { why, .. } => why,
        other => panic!("expected a newer version left in the cloud, got {other:?}"),
    }
}

#[test]
fn what_is_shown_is_what_runs() {
    let tmp = tempfile::tempdir().unwrap();
    take_the_cloud_after_another_device_uploaded(tmp.path());
    choices_turned_back_when_anything_changed(tmp.path());
    syncs_say_what_they_left_in_the_cloud(tmp.path());
    current_is_what_the_saves_here_are(tmp.path());
    an_older_version_that_is_kept_is_the_newest(tmp.path());
}

/// The end-to-end case: device A opens the conflict, device B uploads a
/// newer version meanwhile, A takes the cloud's with the version it was
/// shown: turned back, nothing written. A looks again, sees B's version,
/// takes it: the saves here are B's.
fn take_the_cloud_after_another_device_uploaded(root: &Path) {
    let cloud = root.join("cloud-take");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "T-A", "tale");
    let b = Device::new(root, &cloud, "T-B", "tale");

    a.write("v1");
    uploaded(a.sync(Trigger::AutoExit));
    pulled(b.sync(Trigger::PreLaunch));

    // Both played.
    a.write("a2");
    b.write("b2");
    let b2 = uploaded(b.sync(Trigger::AutoExit));
    assert!(matches!(a.sync(Trigger::Passive), Outcome::Conflict { cloud, .. } if cloud.id == b2));

    // A opens the conflict card: the cloud's side shown is the one the
    // conflict noted.
    let card = a.check();
    assert_eq!(card.status, Status::Conflict);
    assert_eq!(card.head.as_ref().map(|h| h.id.as_str()), Some(b2.as_str()));
    a.activate();
    assert_eq!(state::game("tale").conflict.map(|c| c.cloud_id).as_deref(), Some(b2.as_str()));
    let shown = Device::seen(&card);

    // Meanwhile B plays on and uploads.
    b.write("b3");
    let b3 = uploaded(b.sync(Trigger::AutoExit));
    let before = a.versions();

    // A takes "the cloud's" from the card it opened: not B's newer version,
    // which A never saw. Nothing is written, here or in the cloud.
    let (now, local) = changed(a.take_cloud(shown.clone()));
    assert_eq!(now.as_deref(), Some(b3.as_str()), "the cloud's side as it is now");
    assert!(!local);
    assert_eq!(a.read(), "a2");
    assert_eq!(a.versions(), before);
    assert_eq!(a.check().status, Status::Conflict, "still for the user to settle");
    // Keeping the saves here from the old card is turned back the same way:
    // it would go over B's newer version unseen.
    let (now, _) = changed(a.keep_local(shown));
    assert_eq!(now.as_deref(), Some(b3.as_str()));
    assert_eq!(a.read(), "a2");
    assert_eq!(a.versions(), before);

    // A looks again: B's newer version. Taking it brings exactly that.
    let card = a.check();
    assert_eq!(card.status, Status::Conflict);
    assert_eq!(card.head.as_ref().map(|h| h.id.as_str()), Some(b3.as_str()));
    assert_eq!(pulled(a.take_cloud(Device::seen(&card))), b3);
    assert_eq!(a.read(), "b3");
    assert_eq!(a.check().status, Status::Synced);
    // What A had is kept in the cloud (beside the history).
    let ctx = a.ctx();
    let list = ctx.cloud().unwrap().list_snapshots("tale").unwrap();
    assert!(list.iter().any(|s| s.side), "A's saves were kept before they were replaced");
}

/// The saves here changed after the card was shown (the user played on):
/// turned back too, for either side. 「取回」 is checked the same way, and
/// one that finds the saves here already are that version just says so.
fn choices_turned_back_when_anything_changed(root: &Path) {
    let cloud = root.join("cloud-changed");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "C-A", "tale");
    let b = Device::new(root, &cloud, "C-B", "tale");

    a.write("v1");
    uploaded(a.sync(Trigger::AutoExit));
    pulled(b.sync(Trigger::PreLaunch));

    a.write("a2");
    b.write("b2");
    uploaded(b.sync(Trigger::AutoExit));
    let card = a.check();
    assert_eq!(card.status, Status::Conflict);
    let shown = Device::seen(&card);

    // A played on after looking.
    a.write("a3");
    let before = a.versions();
    let (_, local) = changed(a.keep_local(shown.clone()));
    assert!(local, "the saves here changed");
    let (_, local) = changed(a.take_cloud(shown));
    assert!(local);
    assert_eq!(a.read(), "a3");
    assert_eq!(a.versions(), before, "nothing uploaded either");

    // Looked at again, keeping the saves here goes through.
    let card = a.check();
    let kept = uploaded(a.keep_local(Device::seen(&card)));
    assert_eq!(a.read(), "a3");
    assert_eq!(a.check().status, Status::Synced);

    // 「取回」 on B, which is now behind: the newer version shown is taken.
    let card = b.check();
    assert_eq!(card.status, Status::CloudNewer, "A's version is built on B's");
    assert_eq!(card.head.as_ref().map(|h| h.id.as_str()), Some(kept.as_str()));
    assert_eq!(pulled(b.take_cloud(Device::seen(&card))), kept);
    assert_eq!(b.read(), "a3");
    // Taking it again from the same card: the saves here are that version
    // already. Nothing to do, said as such.
    assert!(matches!(b.take_cloud(Device::seen(&card)), Outcome::UpToDate));

    // A plain 「取回」 (the cloud is newer, nothing changed here), shown one
    // version and another uploaded since: turned back, not the newer one.
    a.write("a4");
    let a4 = uploaded(a.sync(Trigger::AutoExit));
    let card = b.check();
    assert_eq!(card.status, Status::CloudNewer);
    assert_eq!(card.head.as_ref().map(|h| h.id.as_str()), Some(a4.as_str()));
    a.write("a5");
    let a5 = uploaded(a.sync(Trigger::AutoExit));
    let (now, local) = changed(b.take_cloud(Device::seen(&card)));
    assert_eq!((now.as_deref(), local), (Some(a5.as_str()), false));
    assert_eq!(b.read(), "a3");
    assert_eq!(pulled(b.take_cloud(Device::seen(&b.check()))), a5);
    assert_eq!(b.read(), "a5");

    // A choice made without what was seen (the command line, older Steam
    // plugins) is done as before: the newest version that differs.
    a.write("a6");
    let a6 = uploaded(a.sync(Trigger::AutoExit));
    b.write("b6");
    assert_eq!(pulled(b.sync_as(Resolution::UseCloud(None), Trigger::SyncNow)), a6);
    assert_eq!(b.read(), "a6");
}

/// A sync nobody chose that leaves a newer version in the cloud says why;
/// 「取回」 with what was shown then writes it.
fn syncs_say_what_they_left_in_the_cloud(root: &Path) {
    let cloud = root.join("cloud-skip");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "S-A", "tale");
    let b = Device::new(root, &cloud, "S-B", "tale");

    a.write("v1");
    uploaded(a.sync(Trigger::AutoExit));
    pulled(b.sync(Trigger::PreLaunch));

    // B's game ran outside Steam: the background sync only uploads.
    a.write("v2");
    let v2 = uploaded(a.sync(Trigger::AutoExit));
    match b.sync(Trigger::Passive) {
        Outcome::Skipped { why, cloud } => {
            assert_eq!(why, Skip::NotByItself);
            assert_eq!(cloud.id, v2, "the version left in the cloud");
        }
        other => panic!("expected a newer version left in the cloud, got {other:?}"),
    }
    assert_eq!(b.read(), "v1");
    // So does "全部同步".
    let ctx = b.ctx();
    assert_eq!(skipped(sync::upload(&ctx, &ctx.game("tale").unwrap()).unwrap()), Skip::NotByItself);

    // 「取回」 with what was shown: written. (A game whose saves Steam Cloud
    // keeps says `Skip::SteamCloud` the same way: tests/steam_cloud.rs.)
    assert_eq!(pulled(b.take_cloud(Device::seen(&b.check()))), v2);
    assert_eq!(b.read(), "v2");

    // The saves here are all gone: written back only when the user takes them.
    a.write("v3");
    let v3 = uploaded(a.sync(Trigger::AutoExit));
    fs::remove_dir_all(b.install.join("save")).unwrap();
    assert_eq!(b.check().status, Status::SavesMissing);
    assert_eq!(skipped(b.sync(Trigger::AutoExit)), Skip::SavesMissing);
    assert_eq!(pulled(b.take_cloud(Device::seen(&b.check()))), v3);
    assert_eq!(b.read(), "v3");
}

/// "Current" is the version whose content the saves here have: not the one
/// this device synced last once the saves changed, and none without saves.
fn current_is_what_the_saves_here_are(root: &Path) {
    let cloud = root.join("cloud-current");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "N-A", "tale");
    a.write("v1");
    let v1 = uploaded(a.sync(Trigger::AutoExit));
    let ctx = a.ctx();
    let list = ctx.cloud().unwrap().list_snapshots("tale").unwrap();
    let last = state::game("tale").last_synced_id;
    assert_eq!(last.as_deref(), Some(v1.as_str()));

    let report = a.check();
    assert_eq!(sync::current_of(&list, report.local_hash.as_deref(), last.as_deref()).map(|s| s.id.as_str()), Some(v1.as_str()));
    // Played since: progress not uploaded yet, and no version is "current".
    a.write("v2");
    let report = a.check();
    assert_eq!(report.status, Status::LocalChanged);
    assert!(report.local_at.is_some());
    assert!(sync::current_of(&list, report.local_hash.as_deref(), last.as_deref()).is_none());
    // No saves here: none either. Not scanned: none.
    fs::remove_dir_all(a.install.join("save")).unwrap();
    let report = a.check();
    assert!(sync::current_of(&list, report.local_hash.as_deref(), last.as_deref()).is_none());
    assert!(sync::current_of(&list, None, last.as_deref()).is_none());

    // Making a version current reaches whoever follows the line.
    assert_eq!(sync::line_kind(&ctx.cfg, &ctx.game("tale").unwrap()), LineKind::Shared);
}

/// A has the saves of an older version (they were put back) and doesn't know
/// what it synced last, while two versions are newest. The user keeps the ones
/// here, first against B's version, then against A's own. They are the newest
/// from then on and nothing is asked again, as after a restore of that version.
/// The same goes for saves the user puts here from elsewhere.
fn an_older_version_that_is_kept_is_the_newest(root: &Path) {
    let cloud = root.join("cloud-older");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "O-A", "tale");
    let b = Device::new(root, &cloud, "O-B", "tale");
    a.write("v1");
    let v1 = uploaded(a.sync(Trigger::AutoExit));
    pulled(b.sync(Trigger::PreLaunch));
    // Both played, B while its syncing was paused.
    b.activate();
    pause::pause().unwrap();
    b.write("b2");
    assert!(matches!(b.sync(Trigger::AutoExit), Outcome::Queued { .. }));
    a.write("a2");
    let a2 = uploaded(a.sync(Trigger::AutoExit));
    b.activate();
    pause::resume().unwrap();
    assert!(matches!(b.sync(Trigger::AutoExit), Outcome::Conflict { cloud, .. } if cloud.id == a2));

    a.add_again();
    a.write("v1");
    let mut kept = v1;
    for left in [2, 1] {
        assert!(matches!(a.sync(Trigger::PreLaunch), Outcome::Conflict { .. }));
        let card = a.check();
        assert_eq!((card.status, a.newest().len()), (Status::Conflict, 2));
        let shown = Device::seen(&card);
        let id = uploaded(a.keep_local(shown.clone()));
        let newest = a.newest();
        assert!(newest.contains(&id) && !newest.contains(&shown.cloud), "{left} to answer: {newest:?}");
        kept = id;
    }
    assert_eq!((a.check().status, a.newest()), (Status::Synced, vec![kept.clone()]));
    assert!(matches!(a.sync(Trigger::PreLaunch), Outcome::UpToDate));
    // B's saves are the ones that were given up for them.
    assert_eq!(pulled(b.sync(Trigger::PreLaunch)), kept);
    assert_eq!(b.read(), "v1");

    b.write("b3");
    uploaded(b.sync(Trigger::AutoExit));
    a.add_again();
    let ctx = a.ctx();
    let put_back = sync::apply_external(&ctx, &ctx.game("tale").unwrap(), "from a file", None, || {
        a.write("v1");
        Ok(())
    });
    let put_back = uploaded(put_back.unwrap());
    assert_eq!((a.check().status, a.newest()), (Status::Synced, vec![put_back.clone()]));
    assert_eq!(pulled(b.sync(Trigger::PreLaunch)), put_back);
    assert_eq!(b.read(), "v1");
}
