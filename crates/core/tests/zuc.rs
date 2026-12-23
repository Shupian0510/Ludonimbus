//! A real upgrade on disk: one version of Ludonimbus writes the devices'
//! data folders and the cloud folder, another goes on with them. Builds on
//! dev and later (`zu.rs` is the part that also builds on 1.1.1): adds
//! `A:see` (the 「同步」 row), `A:convert` (by hand, from the other device's
//! version) and `A:turn:on`.
//!
//! `ZU_ROOT`: the folder. `ZU_DO`: what happens, one word after another:
//! `A:make:pc`, `A:make:eden` (a device with Stardew Valley), `A:play:Farm_1:text`,
//! `A:look`, `A:sync`, `A:go` (before playing), `A:exit` (after playing),
//! `A:local`, `A:cloud` (the answer to "which one"), `A:add:<id>:eden`, `cloud`.
#![allow(dead_code)]
use anyhow::Result;
use ludonimbus_core::cloud::local::LocalFolder;
use ludonimbus_core::cloud::Cloud;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::state;
use ludonimbus_core::switch::{self, SaveKind};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{transfer, versions};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const STARDEW: u64 = 0x0100_E650_02BB_8000;
const EDEN_USER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn eden(dir: &Path) -> PathBuf {
    let exe = dir.join("eden.exe");
    write(&exe, b"exe");
    let user = dir.join("user");
    let mut profiles = vec![0u8; 0x650];
    profiles[0x10..0x20].copy_from_slice(&EDEN_USER);
    profiles[0x20..0x30].copy_from_slice(&EDEN_USER);
    write(&user.join("nand/system/save/8000000000000010/su/avators/profiles.dat"), &profiles);
    write(&user.join("config/qt-config.ini"), b"[System]\ncurrent_user=0\n");
    exe
}

struct Dev {
    root: PathBuf,
    name: String,
    dir: PathBuf,
}

impl Dev {
    fn at(root: &Path, name: &str) -> Dev {
        let d = Dev { root: root.to_path_buf(), name: name.to_string(), dir: root.join(format!("dev-{name}")) };
        std::env::set_var("LUDONIMBUS_HOME", root.join(format!("home-{name}")));
        d
    }
    fn make(&self, key: &str, what: &str) {
        fs::create_dir_all(self.root.join(format!("home-{}", self.name))).unwrap();
        fs::create_dir_all(&self.dir).unwrap();
        let entry = match what {
            "pc" => GameEntry {
                name: "Stardew Valley".into(),
                saves: vec!["{data}/StardewValley/**".into()],
                roots: BTreeMap::from([("data".to_string(), self.dir.join("Roaming").to_string_lossy().into_owned())]),
                ..Default::default()
            },
            _ => GameEntry {
                name: "Stardew Valley".into(),
                adapter: Some("eden".into()),
                exe: Some(eden(&self.dir.join("emu"))),
                saves: vec![format!("{{nxsave-{STARDEW:016x}}}/**"), format!("{{nxdevice-{STARDEW:016x}}}/**")],
                ..Default::default()
            },
        };
        let mut cfg = AppConfig::default();
        cfg.device.name = self.name.clone();
        cfg.cloud = CloudConfig::None;
        cfg.games.push(GameEntry { key: key.to_string(), auto_sync: true, ..entry });
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        fs::create_dir_all(self.saves()).unwrap();
    }
    fn game(&self) -> GameEntry {
        config::load().unwrap().games[0].clone()
    }
    fn is_pc(&self) -> bool {
        self.game().adapter.is_none()
    }
    fn saves(&self) -> PathBuf {
        match self.is_pc() {
            true => self.dir.join("Roaming/StardewValley/Saves"),
            false => switch::yuzu_save(&self.dir.join("emu").join("user"), SaveKind::Account, STARDEW).unwrap(),
        }
    }
    fn play(&self, farm: &str, text: &str) {
        let dir = self.saves().join(farm);
        let data = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><SaveGame><player><name>{farm}</name></player><day>{text}</day></SaveGame>").into_bytes();
        let data = match self.is_pc() {
            true => data,
            false => {
                let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
                z.write_all(&data).unwrap();
                z.finish().unwrap()
            }
        };
        write(&dir.join(farm), &data);
        write(&dir.join("SaveGameInfo"), format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><Farmer><name>{farm}</name><gameVersion>1.6.9</gameVersion></Farmer>").as_bytes());
    }
    /// Every farm here: what day it is, and whether the game here can read it.
    fn farms(&self) -> String {
        let mut out = Vec::new();
        let Ok(list) = fs::read_dir(self.saves()) else { return "没有存档".into() };
        let mut dirs: Vec<PathBuf> = list.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let farm = d.file_name().unwrap().to_string_lossy().into_owned();
            let Ok(b) = fs::read(d.join(&farm)) else { continue };
            let plain = b.starts_with(b"<?xml");
            let text = match plain {
                true => String::from_utf8(b).unwrap(),
                false => {
                    let mut out = Vec::new();
                    flate2::read::ZlibDecoder::new(&b[..]).read_to_end(&mut out).unwrap();
                    String::from_utf8(out).unwrap()
                }
            };
            let day = text.split("<day>").nth(1).unwrap().split("</day>").next().unwrap().to_string();
            out.push(format!("{farm}={day}{}", if plain == self.is_pc() { "" } else { "【另一种格式，游戏读不了】" }));
            for e in fs::read_dir(&d).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n != farm && n != "SaveGameInfo" {
                    let xml = fs::read(e.path()).is_ok_and(|b| b.starts_with(b"<?xml"));
                    out.push(format!("【混进来的文件：{farm}/{n}{}】", if xml == self.is_pc() { "" } else { "，另一种格式" }));
                }
            }
        }
        // Anything that landed beside the farms.
        let base = match self.is_pc() {
            true => self.dir.join("Roaming/StardewValley"),
            false => return if out.is_empty() { "没有存档".into() } else { out.join("，") },
        };
        for e in fs::read_dir(&base).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n != "Saves" {
                out.push(format!("（放错位置：StardewValley/{n}）"));
            }
        }
        if out.is_empty() { "没有存档".into() } else { out.join("，") }
    }
    fn ctx(&self) -> Ctx {
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(ludonimbus_core::cloud::flaky::Flaky(Box::new(LocalFolder::new(self.root.join(if std::env::var_os("ZU_OFF").is_some() { "unplugged/drive/cloud" } else { "cloud" }))))), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }
    fn sync(&self, r: Resolution, t: Trigger) -> Result<Outcome> {
        let ctx = self.ctx();
        let g = self.game();
        sync::sync(&ctx, &g, r, t)
    }
}

fn short(o: &Result<Outcome>) -> String {
    match o {
        Ok(Outcome::Uploaded { .. }) => "上传".into(),
        Ok(Outcome::Pulled { device, .. }) => format!("取回「{device}」的并写入"),
        Ok(Outcome::Conflict { .. }) => "问用户选哪份".into(),
        Ok(Outcome::UpToDate) => "已同步".into(),
        Ok(Outcome::NothingToSave) => "没有存档可传".into(),
        Ok(o) => format!("{o:?}").chars().take(80).collect(),
        Err(e) => format!("报错：{e:#}").chars().take(150).collect(),
    }
}

#[test]
fn zu() {
    let (Ok(root), Ok(what)) = (std::env::var("ZU_ROOT"), std::env::var("ZU_DO")) else { return };
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let root = PathBuf::from(root);
    fs::create_dir_all(root.join("cloud")).unwrap();
    for word in what.split_whitespace() {
        let p: Vec<&str> = word.split(':').collect();
        if p[0] == "cloud" {
            let mut cards: Vec<String> = Vec::new();
            for e in fs::read_dir(root.join("cloud/library")).into_iter().flatten().flatten() {
                let v: serde_json::Value = serde_json::from_slice(&fs::read(e.path()).unwrap_or_default()).unwrap_or_default();
                let lines: Vec<String> = v["lines"].as_array().into_iter().flatten().map(|l| format!("{} {}", l["path"].as_str().unwrap_or(""), l["format"].as_str().unwrap_or(""))).collect();
                cards.push(format!("{}{}：{}", v["id"].as_str().unwrap_or("?"), v["mergedInto"].as_str().map(|m| format!("（并入 {m}）")).unwrap_or_default(), lines.join("；")));
            }
            cards.sort();
            let mut defs: Vec<String> = fs::read_dir(root.join("cloud/games")).into_iter().flatten().flatten().filter(|e| e.path().join("game.json").is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            defs.sort();
            println!("    云端卡片：{}　列出的游戏：{}", cards.join(" | "), defs.join("、"));
            continue;
        }
        let d = Dev::at(&root, p[0]);
        let key = "stardew-valley";
        match p[1] {
            "make" => d.make(p.get(3).copied().unwrap_or(key), p[2]),
            "play" => {
                std::thread::sleep(std::time::Duration::from_millis(20));
                d.play(p[2], p[3]);
                println!("  {} 玩了 {}：{}", p[0], p[2], p[3]);
            }
            "look" => {
                let ctx = d.ctx();
                println!("  {} 打开游戏页：{:?}", p[0], sync::check(&ctx, &d.game()).status);
            }
            "sync" | "go" | "exit" | "local" | "cloud" => {
                let (r, t, name) = match p[1] {
                    "sync" => (Resolution::Auto, Trigger::SyncNow, "点同步"),
                    "go" => (Resolution::Auto, Trigger::PreLaunch, "启动游戏前"),
                    "exit" => (Resolution::Auto, Trigger::AutoExit, "退出游戏后"),
                    "local" => (Resolution::UseLocal(None), Trigger::SyncNow, "选「用这台的」"),
                    _ => (Resolution::UseCloud(None), Trigger::SyncNow, "选「用云端的」"),
                };
                let o = d.sync(r, t);
                println!("  {} {name}：{}　存档：{}", p[0], short(&o), d.farms());
            }
            "part" => {
                let ctx = d.ctx();
                let o = versions::separate(&ctx, &d.game());
                println!("  {} 点「现在就分开」：{}　存档：{}", p[0], short(&o), d.farms());
            }
            "line" => println!("  {} 的线：{:?}", p[0], state::game(&d.game().key).line.map(|l| l.dirs)),
            // What the page's 「同步」 row says of the other versions.
            "see" => {
                let ctx = d.ctx();
                versions::learn(&ctx.cfg, ctx.cloud().unwrap()).unwrap();
                match versions::row(&ctx, &d.game()) {
                    Ok(r) if r.versions.is_empty() => println!("  {} 的「同步」一行里没有别的版本", p[0]),
                    Ok(r) => println!("  {} 的「同步」一行：{}", p[0], r.versions.iter().map(|v| format!("{}@{}（开关 {}，分开的原因 {:?}，挡住 {:?}{}）", v.platform, v.devices.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join("+"), if v.on { "开" } else { "关" }, v.why, v.block, if v.waits.is_empty() { String::new() } else { format!("，在等 {}", v.waits.join("、")) })).collect::<Vec<_>>().join("；")),
                    Err(e) => println!("  {} 的「同步」一行报错：{e:#}", p[0]),
                }
            }
            // By hand, from the other device's version.
            "convert" => {
                let other = Dev::at(&root, if p[0] == "A" { "B" } else { "A" });
                let dirs = state::game(&other.game().key).line.map(|l| l.dirs).unwrap_or_default();
                let d = Dev::at(&root, p[0]);
                let ctx = d.ctx();
                let card = ctx.cloud().unwrap().card(key).unwrap().unwrap();
                let from = card.lines.iter().find(|l| Some(&l.path) == dirs.first()).map(|l| ludonimbus_core::cloud::client::line_key(&card.id, &l.id)).unwrap();
                let o = transfer::newest(&ctx, &from).and_then(|m| m.ok_or_else(|| anyhow::anyhow!("没有来源"))).and_then(|m| transfer::apply(&ctx, &from, &m.id, &d.game().key, None));
                println!("  {} 手动转换（来源 {from}）：{}　存档：{}", p[0], short(&o), d.farms());
            }
            "turn" => {
                let ctx = d.ctx();
                let row = versions::row(&ctx, &d.game()).unwrap();
                match row.versions.first() {
                    Some(v) => println!("  {} 把开关{}：{}", p[0], if p[2] == "on" { "打开" } else { "关掉" }, short(&versions::turn(&ctx, &d.game(), &v.id, p[2] == "on"))),
                    None => println!("  {} 没有开关可以{}", p[0], if p[2] == "on" { "打开" } else { "关掉" }),
                }
            }
            other => panic!("{other}?"),
        }
    }
}
