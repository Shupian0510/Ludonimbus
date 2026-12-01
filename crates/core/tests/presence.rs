//! Which games each device has (`presence.rs`): a device writes its list
//! when it changed, at most every ten minutes; the others read the lists
//! with the cloud's game list and see who has a game.

use chrono::{Duration, Utc};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::Store;
use ludonimbus_core::cloud::Cloud;
use ludonimbus_core::config::{AppConfig, CloudConfig};
use ludonimbus_core::presence::{self, Have, Presence};
use ludonimbus_core::savelib;
use std::sync::Arc;

/// One store the devices share.
#[derive(Clone, Default)]
struct Shared(Arc<Memory>);

impl Store for Shared {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".into()
    }
    fn check(&self) -> anyhow::Result<()> {
        Ok(())
    }
    fn list(&self, dir: &str) -> anyhow::Result<Vec<ludonimbus_core::cloud::store::Entry>> {
        self.0.list(dir)
    }
    fn read(&self, path: &str) -> anyhow::Result<Option<Vec<u8>>> {
        self.0.read(path)
    }
    fn download(&self, path: &str, dest: &std::path::Path) -> anyhow::Result<()> {
        self.0.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> anyhow::Result<()> {
        self.0.write(path, data)
    }
    fn upload(&self, path: &str, src: &std::path::Path) -> anyhow::Result<()> {
        self.0.upload(path, src)
    }
    fn remove(&self, path: &str) -> anyhow::Result<()> {
        self.0.remove(path)
    }
}

fn list(device: &str, name: &str, games: &[(&str, bool)]) -> Presence {
    Presence {
        device: device.into(),
        name: name.into(),
        kind: Some("deck".into()),
        at: Some(Utc::now()),
        games: games.iter().map(|(k, added)| Have { key: k.to_string(), record: String::new(), platform: "pc".into(), added: *added }).collect(),
    }
}

#[test]
fn a_device_writes_its_list_when_it_changed_and_the_others_read_it() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", dir.path().join("home"));
    let mut cfg = AppConfig::default();
    cfg.device.id = "desk".into();
    cfg.device.name = "Desk".into();
    cfg.cloud = CloudConfig::LocalFolder { path: dir.path().join("cloud") };
    let store = Shared::default();
    let now = Utc::now();

    let mine = list("desk", "Desk", &[("hollow", true)]);
    assert!(presence::publish(&cfg, &store, &mine, now).unwrap(), "never written");
    assert!(!presence::publish(&cfg, &store, &mine, now + Duration::minutes(1)).unwrap(), "nothing changed");
    let more = list("desk", "Desk", &[("hollow", true), ("hades", false)]);
    assert!(!presence::publish(&cfg, &store, &more, now + Duration::minutes(2)).unwrap(), "changed, but just written");
    assert!(presence::publish(&cfg, &store, &more, now + Duration::minutes(11)).unwrap());

    // Another device's list sits beside it; one that can't be read is left out.
    store.write(&presence::path("deck"), &serde_json::to_vec(&list("deck", "Deck", &[("hades", true)])).unwrap()).unwrap();
    store.write(&presence::path("broken"), b"not json").unwrap();
    let all = presence::read_all(&store).unwrap();
    assert_eq!(all.len(), 2);

    // Read with the cloud's game list, kept on this device.
    let cloud = Cloud::new(Box::new(store.clone()), "desk", "Desk");
    let cached = savelib::refresh(&cfg, &cloud).unwrap();
    assert_eq!(cached.presence.len(), 2);
    assert_eq!(savelib::cached(&cfg).presence.len(), 2, "the copy on this device has them too");
    let hades = presence::others_with(&cached.presence, "desk", "hades", None);
    assert_eq!(hades.len(), 1, "this device isn't one of the others");
    assert_eq!((hades[0].device.as_str(), hades[0].kind.as_str(), hades[0].added), ("Deck", "deck", true));

    // A device removed in Settings takes its list with it.
    cloud.delete_device("deck").unwrap();
    assert_eq!(presence::read_all(&store).unwrap().len(), 1);
}
