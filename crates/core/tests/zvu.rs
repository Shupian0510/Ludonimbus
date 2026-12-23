//! `zv.rs` on disk: two versions whose saves have one format (Steam, GOG,
//! added by hand, an emulator without a rule), added with the app's own
//! functions. One version of Ludonimbus writes, another goes on.
//! `ZV_ROOT`: the folder. `ZV_DO`: `A:new:steam`, `A:add:steam`, `A:list`,
//! `A:play:steam:text`, `A:look`, `A:go`, `A:sync`, `A:exit`, `A:local`,
//! `A:cloud`, `A:line`, `cards`. Builds on 1.1.1 and on dev alike.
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
    Hand2,
    Snes,
}

fn name_of(v: V) -> &'static str {
    match v {
        V::Steam => "Steam 版",
        V::Epic => "Epic 版",
        V::Gog => "GOG 版",
        V::Hand => "手动添加的 PC 版",
        V::Hand2 => "手动添加的 PC 版（同一个存档文件夹，写法不同）",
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
            V::Hand | V::Hand2 => "My Games/Chrono Trigger/Chrono Trigger.exe",
            V::Snes => "Snes9x/snes9x-x64.exe",
        });
        write(&exe, b"exe");
        let saves = match self.v {
            V::Snes => "{install}/Saves/**",
            V::Hand2 => "{data}/ChronoTrigger/*",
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


fn v_of(name: &str) -> V {
    match name {
        "steam" => V::Steam,
        "epic" => V::Epic,
        "gog" => V::Gog,
        "hand" => V::Hand,
        "hand2" => V::Hand2,
        "snes" => V::Snes,
        other => panic!("{other}?"),
    }
}

#[test]
fn zvu() {
    let (Ok(root), Ok(what)) = (std::env::var("ZV_ROOT"), std::env::var("ZV_DO")) else { return };
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let root = PathBuf::from(root);
    for word in what.split_whitespace() {
        let p: Vec<&str> = word.split(':').collect();
        if p[0] == "cards" {
            let mut cards: Vec<String> = Vec::new();
            for e in fs::read_dir(root.join("cloud/library")).into_iter().flatten().flatten() {
                let v: serde_json::Value = serde_json::from_slice(&fs::read(e.path()).unwrap_or_default()).unwrap_or_default();
                let lines: Vec<String> = v["lines"].as_array().into_iter().flatten().map(|l| format!("{} {} {}", l["path"].as_str().unwrap_or(""), l["format"].as_str().unwrap_or(""), l["kind"].as_str().unwrap_or(""))).collect();
                cards.push(format!("{}{}：{}", v["id"].as_str().unwrap_or("?"), v["mergedInto"].as_str().map(|m| format!("（并入 {m}）")).unwrap_or_default(), lines.join("；")));
            }
            cards.sort();
            println!("    云端卡片：{}", cards.join(" | "));
            continue;
        }
        let kind_file = root.join(format!("kind-{}", p[0]));
        if p[1] == "new" {
            fs::create_dir_all(&root).unwrap();
            fs::write(&kind_file, p[2]).unwrap();
            Dev::new(&root, p[0], v_of(p[2]));
            continue;
        }
        let v = v_of(&fs::read_to_string(&kind_file).unwrap());
        let mut d = Dev { root: root.clone(), name: p[0].into(), v, key: String::new() };
        d.home();
        d.key = config::load().unwrap().games.first().map(|g| g.key.clone()).unwrap_or_default();
        match p[1] {
            "add" => {
                d.add();
                println!("  {} 添加 {}，编号 {}", p[0], name_of(v), d.key);
            }
            "list" => d.read_list(),
            "play" => {
                d.play(p[2]);
                println!("  {} 玩了：{}", p[0], p[2]);
            }
            "look" => {
                let ctx = Ctx::load().unwrap();
                println!("  {} 打开游戏页：{:?}", p[0], sync::check(&ctx, &ctx.game(&d.key).unwrap()).status);
            }
            "line" => println!("  {} 的线：{}", p[0], d.line()),
            _ => {
                let (r, t, name) = match p[1] {
                    "sync" => (Resolution::Auto, Trigger::SyncNow, "点同步"),
                    "go" => (Resolution::Auto, Trigger::PreLaunch, "启动游戏前"),
                    "exit" => (Resolution::Auto, Trigger::AutoExit, "退出游戏后"),
                    "local" => (Resolution::UseLocal(None), Trigger::SyncNow, "选「用这台的」"),
                    "cloud" => (Resolution::UseCloud(None), Trigger::SyncNow, "选「用云端的」"),
                    other => panic!("{other}?"),
                };
                println!("  {} {name}：{}　存档：{}", p[0], d.sync(r, t), d.files());
            }
        }
    }
}
