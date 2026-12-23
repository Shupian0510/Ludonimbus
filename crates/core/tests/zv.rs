//! The usual way two devices come to a game: the first one adds it and
//! uploads, the second one reads the cloud's list, adds its own version with
//! the app's own function and syncs. Which id does it get, and what then?
//! Builds on 1.1.1 and on dev alike.
#![allow(dead_code)]
use ludonimbus_core::config::{self, AppConfig, CloudConfig};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{games, savelib, state};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
enum V {
    Steam,
    Epic,
    Gog,
    Hand,
    Snes,
}

fn name_of(v: V) -> &'static str {
    match v {
        V::Steam => "Steam 版",
        V::Epic => "Epic 版",
        V::Gog => "GOG 版",
        V::Hand => "手动添加的 PC 版",
        V::Snes => "模拟器版（Snes9x，没有内置规则）",
    }
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

struct Dev {
    root: PathBuf,
    name: String,
    v: V,
    key: String,
}

impl Dev {
    fn home(&self) {
        std::env::set_var("LUDONIMBUS_HOME", self.root.join(format!("home-{}", self.name)));
    }
    fn dir(&self) -> PathBuf {
        self.root.join(format!("dev-{}", self.name))
    }
    fn saves(&self) -> PathBuf {
        match self.v {
            V::Snes => self.dir().join("Snes9x/Saves"),
            _ => self.dir().join("Roaming/ChronoTrigger"),
        }
    }
    /// A device with the game installed, before it is in the library.
    fn new(root: &Path, name: &str, v: V) -> Dev {
        let d = Dev { root: root.to_path_buf(), name: name.into(), v, key: String::new() };
        d.home();
        fs::create_dir_all(root.join("cloud")).unwrap();
        fs::create_dir_all(d.saves()).unwrap();
        config::update(|c| {
            *c = AppConfig { cloud: CloudConfig::LocalFolder { path: root.join("cloud") }, ..AppConfig::default() };
            c.device.name = name.into();
            Ok(())
        })
        .unwrap();
        d
    }
    /// Added as the user does it: the program picked, the saves pointed out.
    fn add(&mut self) {
        self.home();
        let exe = self.dir().join(match self.v {
            V::Steam => "Steam/steamapps/common/Chrono Trigger/Chrono Trigger.exe",
            V::Epic => "Epic Games/ChronoTrigger/Chrono Trigger.exe",
            V::Gog => "GOG Games/Chrono Trigger/Chrono Trigger.exe",
            V::Hand => "My Games/Chrono Trigger/Chrono Trigger.exe",
            V::Snes => "Snes9x/snes9x-x64.exe",
        });
        write(&exe, b"exe");
        let saves = match self.v {
            V::Snes => "{install}/Saves/**",
            _ => "{data}/ChronoTrigger/**",
        };
        let g = games::add_custom("Chrono Trigger", Some(exe), vec![saves.into()], None, None).unwrap();
        self.key = g.key.clone();
        let data = self.dir().join("Roaming").to_string_lossy().into_owned();
        games::update_game(&g.key, |g| {
            g.roots.insert("data".into(), data);
            Ok(())
        })
        .unwrap();
    }
    fn play(&self, text: &str) {
        std::thread::sleep(std::time::Duration::from_millis(15));
        match self.v {
            V::Snes => write(&self.saves().join("Chrono Trigger (USA).srm"), text.as_bytes()),
            _ => write(&self.saves().join("save00.bin"), text.as_bytes()),
        }
    }
    fn files(&self) -> String {
        fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, base, out)
                } else if !p.extension().is_some_and(|e| e == "exe") {
                    out.push(format!("{}＝{}", p.strip_prefix(base).unwrap().display(), fs::read_to_string(&p).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.dir(), &self.dir(), &mut out);
        out.sort();
        if out.is_empty() { "没有存档".into() } else { out.join("，") }
    }
    /// The library is opened: the list of the cloud's games is read.
    fn read_list(&self) {
        self.home();
        let ctx = Ctx::load().unwrap();
        savelib::refresh(&ctx.cfg, ctx.cloud().unwrap()).unwrap();
    }
    fn sync(&self, r: Resolution, t: Trigger) -> String {
        self.home();
        let ctx = Ctx::load().unwrap();
        let g = ctx.game(&self.key).unwrap();
        match sync::sync(&ctx, &g, r, t) {
            Ok(Outcome::Uploaded { .. }) => "上传".into(),
            Ok(Outcome::Pulled { device, .. }) => format!("没有问，直接取回「{device}」的"),
            Ok(Outcome::Conflict { .. }) => "问用户选哪份".into(),
            Ok(Outcome::UpToDate) => "已同步".into(),
            Ok(Outcome::NothingToSave) => "没有存档可传".into(),
            Ok(o) => format!("{o:?}").chars().take(60).collect(),
            Err(e) => format!("报错：{e:#}").chars().take(90).collect(),
        }
    }
    fn line(&self) -> String {
        self.home();
        state::game(&self.key).line.map(|l| l.dirs.join(",")).unwrap_or_default()
    }
}

#[test]
fn zv_added_later() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let pairs = [(V::Steam, V::Epic), (V::Epic, V::Steam), (V::Steam, V::Gog), (V::Steam, V::Hand), (V::Steam, V::Snes), (V::Snes, V::Steam)];
    let mut n = 0;
    for (a, b) in pairs {
        for played in [false, true] {
            n += 1;
            let root = tmp.path().join(format!("p{n}"));
            let mut a = Dev::new(&root, "A", a);
            a.add();
            a.play("A 的进度");
            let up = a.sync(Resolution::Auto, Trigger::SyncNow);
            let mut b = Dev::new(&root, "B", b);
            if played {
                b.play("B 的进度");
            }
            b.read_list();
            b.add();
            println!("\n=== A 有 {}，已经传上云端；B 后来添加 {}，{} ===", name_of(a.v), name_of(b.v), if played { "本机有存档" } else { "本机还没有存档" });
            println!("A 的编号 {}（{up}）；B 的编号 {}", a.key, b.key);
            println!("B 第一次启动：{}；B 的存档：{}", b.sync(Resolution::Auto, Trigger::PreLaunch), b.files());
            b.play("B 接着玩");
            let o = b.sync(Resolution::Auto, Trigger::AutoExit);
            println!("B 玩过退出：{o}；同一条线：{}", !a.line().is_empty() && a.line() == b.line());
            println!("A 再启动：{}；A 的存档：{}", a.sync(Resolution::Auto, Trigger::PreLaunch), a.files());
        }
    }
}
