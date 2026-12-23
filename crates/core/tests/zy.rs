//! 临时重现，不进仓库。两台设备上同一款游戏的两种装法，程序、存档规则、文件夹都由口令给。1.1.1、dev、试改都能编译。
//! ZY_ROOT 文件夹；ZY_DO 口令，用 | 隔开：
//! A:new；A:add:<程序>;<存档规则>;<存档在哪>;<文件名>；A:fromcloud:<程序>；A:list；A:play:内容；A:look A:go A:sync A:exit A:local A:cloud；A:files；A:edit:<新规则>;<新位置>；A:mv:<旧>;<新>；A:line；A:rec；cards；vers
#![allow(dead_code)]
use ludonimbus_core::config::{self, AppConfig, CloudConfig};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{games, savelib, state};
use std::fs;
use std::path::{Path, PathBuf};
fn write(path: &Path, bytes: &[u8]) { fs::create_dir_all(path.parent().unwrap()).unwrap(); fs::write(path, bytes).unwrap(); }
fn four(id: &str) -> String { id[id.len().saturating_sub(4)..].to_string() }
struct Dev { root: PathBuf, name: String }
impl Dev {
    fn home(&self) { std::env::set_var("LUDONIMBUS_HOME", self.root.join(format!("home-{}", self.name))); }
    fn dir(&self) -> PathBuf { self.root.join(format!("dev-{}", self.name)) }
    fn note(&self, what: &str) -> PathBuf { self.root.join(format!("{what}-{}", self.name)) }
    fn saves(&self) -> PathBuf { self.dir().join(fs::read_to_string(self.note("where")).unwrap()) }
    fn file(&self) -> String { fs::read_to_string(self.note("file")).unwrap() }
    fn ctx2(&self) -> Ctx { self.home(); Ctx::load().unwrap() }
    fn key(&self) -> String { self.home(); config::load().unwrap().games.first().map(|g| g.key.clone()).unwrap_or_default() }
    fn set_data(&self, key: &str) { let data = self.dir().join("Roaming").to_string_lossy().into_owned(); games::update_game(key, |g| { g.roots.insert("data".into(), data); Ok(()) }).unwrap(); }
    fn files(&self) -> String {
        fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) { for e in fs::read_dir(dir).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, base, out) } else if !p.extension().is_some_and(|e| e == "exe") { out.push(format!("{}={}", p.strip_prefix(base).unwrap().display(), fs::read_to_string(&p).unwrap_or("?".into()))); } } }
        let mut out = Vec::new(); walk(&self.dir(), &self.dir(), &mut out); out.sort(); if out.is_empty() { "没有存档".into() } else { out.join("，") }
    }
    fn sync(&self, r: Resolution, t: Trigger) -> String {
        self.home(); let ctx = Ctx::load().unwrap(); let g = ctx.game(&self.key()).unwrap();
        match sync::sync(&ctx, &g, r, t) {
            Ok(Outcome::Uploaded { id }) => format!("上传 {}", four(&id)),
            Ok(Outcome::Pulled { device, id, .. }) => format!("不问就取回「{device}」的 {}", four(&id)),
            Ok(Outcome::Conflict { cloud, .. }) => format!("问：这台的，还是「{}」的 {}", cloud.device_name, four(&cloud.id)),
            Ok(Outcome::UpToDate) => "已同步".into(), Ok(Outcome::NothingToSave) => "没有存档可传".into(),
            Ok(o) => format!("{o:?}").chars().take(110).collect(), Err(e) => format!("报错：{e:#}").chars().take(140).collect(),
        }
    }
}
#[test]
fn zy() {
    let (Ok(root), Ok(what)) = (std::env::var("ZY_ROOT"), std::env::var("ZY_DO")) else { return };
    std::env::set_var("LUDONIMBUS_LANG", "zh"); let root = PathBuf::from(root); fs::create_dir_all(root.join("cloud")).unwrap();
    let game = std::env::var("ZY_NAME").unwrap_or("Chrono Trigger".into());
    for word in what.split('|').map(str::trim).filter(|w| !w.is_empty()) {
        let p: Vec<&str> = word.splitn(3, ':').collect();
        if p[0] == "offline" { fs::rename(root.join("cloud"), root.join("cloud.away")).unwrap(); println!("  （断网）"); continue; }
        if p[0] == "online" { let _ = fs::remove_dir(root.join("cloud")); fs::rename(root.join("cloud.away"), root.join("cloud")).unwrap(); println!("  （联网）"); continue; }
        if p[0] == "fail" { let (m, k) = p[1].split_once(',').unwrap_or(("off", "0")); ludonimbus_core::cloud::flaky::arm(m, k.parse().unwrap()); continue; }
        if p[0] == "reqs" { for l in ludonimbus_core::cloud::flaky::LOG.lock().unwrap().iter() { println!("    请求 {l}"); } continue; }
        if p[0] == "cards" {
            for e in fs::read_dir(root.join("cloud/library")).into_iter().flatten().flatten() {
                let v: serde_json::Value = serde_json::from_slice(&fs::read(e.path()).unwrap_or_default()).unwrap_or_default();
                for l in v["lines"].as_array().into_iter().flatten() { println!("    卡片 {}{}：{} {} {} def={} program={} places={} binds={}", v["id"].as_str().unwrap_or("?"), v["mergedInto"].as_str().map(|m| format!("（并入 {m}）")).unwrap_or_default(), l["path"].as_str().unwrap_or(""), l["format"].as_str().unwrap_or(""), l["kind"].as_str().unwrap_or("-"), l["def"].as_str().unwrap_or("-").chars().take(8).collect::<String>(), l["program"], l["places"], l["binds"].as_array().map(|b| b.len()).unwrap_or(0)); }
            }
            continue;
        }
        if p[0] == "table" {
            for e in fs::read_dir(root.join("cloud/library")).into_iter().flatten().flatten() {
                let v: serde_json::Value = serde_json::from_slice(&fs::read(e.path()).unwrap_or_default()).unwrap_or_default();
                let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
                for x in v["versions"].as_array().into_iter().flatten() { println!("    表 {}：{} {} 在 {}{}，{} {}{}", s(&v["id"]), s(&x["who"]["kind"]), s(&x["who"]["program"]), if s(&x["line"]).is_empty() { "（还没有自己的）".into() } else { s(&x["line"]) }, x["at"].as_str().map(|a| format!("，暂时在 {a}")).unwrap_or_default(), if s(&x["basis"]) == "default" { "默认" } else { "查到的" }, "", x["waits"].as_array().map(|w| format!("，等 {}", w.iter().map(s).collect::<Vec<_>>().join("、"))).unwrap_or_default()); }
                for x in v["sync"].as_array().into_iter().flatten() { println!("    用户的选择 {}：{} {} → {}", s(&v["id"]), s(&x["kind"]), s(&x["def"]).chars().take(6).collect::<String>(), x["line"].as_str().unwrap_or("自己的")); }
            }
            for e in fs::read_dir(root.join("cloud/games")).into_iter().flatten().flatten() {
                if let Ok(b) = fs::read(e.path().join("game.json")) { let v: serde_json::Value = serde_json::from_slice(&b).unwrap_or_default(); println!("    资料 {}：{} {} {}", e.file_name().to_string_lossy(), v["key"], v["adapter"], v["saves"]); }
            }
            continue;
        }
        if p[0] == "vers" {
            fn walk(d: &Path, out: &mut Vec<(String, String)>) { for e in fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "json") { if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&fs::read(&p).unwrap()) { if v["contentHash"].is_string() && v["id"].is_string() { out.push((v["createdAt"].as_str().unwrap_or("").into(), format!("{} {} {}{} parent={} format={} owner={} files={}  {}", four(v["id"].as_str().unwrap()), v["deviceName"].as_str().unwrap_or("?"), v["trigger"].as_str().unwrap_or(""), if v["side"].as_bool() == Some(true) { " 旁边" } else { "" }, v["parent"].as_str().map(four).unwrap_or("-".into()), v["format"], v["owner"], v["files"].as_array().map(|f| f.iter().map(|x| x["path"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join(",")).unwrap_or_default(), p.parent().unwrap().strip_prefix(d.ancestors().find(|a| a.ends_with("cloud")).unwrap_or(d)).unwrap_or(&p).display()))) } } } } }
            let mut out = Vec::new(); walk(&root.join("cloud"), &mut out); out.sort(); for (_, l) in out { println!("    {l}"); }
            continue;
        }
        let d = Dev { root: root.clone(), name: p[0].into() }; d.home(); let arg = p.get(2).copied().unwrap_or("");
        let part = |i: usize| arg.split(';').nth(i).unwrap_or("").to_string();
        let out = match p[1] {
            "new" => { config::update(|c| { *c = AppConfig { cloud: CloudConfig::LocalFolder { path: root.join("cloud") }, ..AppConfig::default() }; c.device.name = p[0].into(); Ok(()) }).unwrap(); continue; }
            "add" => {
                let exe = d.dir().join(part(0)); write(&exe, b"exe"); fs::write(d.note("where"), part(2)).unwrap(); fs::write(d.note("file"), part(3)).unwrap(); fs::create_dir_all(d.saves()).unwrap();
                let g = games::add_custom(&game, Some(exe), part(1).split(',').map(str::to_string).collect(), None, None).unwrap(); d.set_data(&g.key); format!("编号 {}", g.key)
            }
            "fromcloud" => { let ctx = Ctx::load().unwrap(); let l = savelib::cached(&ctx.cfg); let cg = l.games.first().expect("nothing in the list").clone(); let exe = d.dir().join(part(0)); write(&exe, b"exe"); let g = games::add_from_cloud(&cg, None, None, Some(exe)).unwrap(); d.set_data(&g.key); format!("编号 {}，规则 {:?}", g.key, g.saves) }
            "place" => { fs::write(d.note("where"), part(0)).unwrap(); fs::write(d.note("file"), part(1)).unwrap(); fs::create_dir_all(d.saves()).unwrap(); "".into() }
            "list" => { let ctx = Ctx::load().unwrap(); savelib::refresh(&ctx.cfg, ctx.cloud().unwrap()).unwrap(); let l = savelib::cached(&ctx.cfg); format!("{} 款", l.games.len()) }
            "play" => { std::thread::sleep(std::time::Duration::from_millis(15)); write(&d.saves().join(d.file()), arg.as_bytes()); arg.to_string() }
            "look" => { let ctx = Ctx::load().unwrap(); let r = sync::check(&ctx, &ctx.game(&d.key()).unwrap()); format!("{:?} {}", r.status, r.message.unwrap_or_default()).chars().take(150).collect() }
            "edit" => { let k = d.key(); let s = part(0); games::update_game(&k, |g| { g.saves = vec![s.clone()]; Ok(()) }).unwrap(); fs::write(d.note("where"), part(1)).unwrap(); fs::create_dir_all(d.saves()).unwrap(); "改了存档位置".into() }
            "exe" => { let k = d.key(); let exe = d.dir().join(arg); write(&exe, b"exe"); games::update_game(&k, |g| { g.exe = Some(exe.clone()); Ok(()) }).unwrap(); "换了程序".into() }
            "line" => state::game(&d.key()).line.map(|l| l.dirs.join(",")).unwrap_or_default(),
            "rec" => { let g = config::load().unwrap().games[0].clone(); format!("record={:?} line={:?} bind={}", g.record, g.line, g.bind.len()) }
            "see" => { let ctx = d.ctx2(); ludonimbus_core::versions::learn(&ctx.cfg, ctx.cloud().unwrap()).unwrap(); match ludonimbus_core::versions::row(&ctx, &ctx.game(&d.key()).unwrap()) { Ok(r) if r.versions.is_empty() => format!("没有别的版本{}", same(&r.devices)), Ok(r) => r.versions.iter().map(|v| format!("{}@{}（开关 {}，分开的原因 {:?}，挡住 {:?}{}）", v.platform, v.devices.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join("+"), if v.on { "开" } else { "关" }, v.why, v.block, if v.waits.is_empty() { String::new() } else { format!("，在等 {}", v.waits.join("、")) })).collect::<Vec<_>>().join("；") + &same(&r.devices), Err(e) => format!("报错 {e:#}") } }
            // What the launcher asks before a start about newer progress of another version, and whether it offers to share it.
            "ask" => { let ctx = d.ctx2(); let g = ctx.game(&d.key()).unwrap(); match ludonimbus_core::elsewhere::newer(&ctx, &g) { Ok(None) => "启动时不问别的版本".into(), Ok(Some(n)) => { let share = match ludonimbus_core::join::suggestion(&ctx, &g) { Ok(Some(s)) if s.fit == ludonimbus_core::join::Fit::Ready && ludonimbus_core::elsewhere::offers(&n.source, &s) => "可以选以后一起同步", Ok(_) => "没有一起同步的选项", Err(_) => "一起同步的选项算不出来" }; format!("启动时问：「{}」（{}）有更新的进度 {}，{share}", n.source.name, n.source.devices.join("、"), four(&n.snapshot.id)) } Err(e) => format!("报错 {e:#}") } }
            "apart" => { let ctx = d.ctx2(); let g = ctx.game(&d.key()).unwrap(); match ludonimbus_core::versions::separate(&ctx, &g) { Ok(o) => format!("{o:?}").chars().take(160).collect(), Err(e) => format!("报错 {e:#}").chars().take(160).collect() } }
            "turn" => { let ctx = d.ctx2(); let g = ctx.game(&d.key()).unwrap(); let row = match ludonimbus_core::versions::row(&ctx, &g) { Ok(r) => r, Err(e) => { println!("  {n} turn：页面打不开 {e:#}", n = p[0]); continue } }; match row.versions.first() { Some(v) => match ludonimbus_core::versions::turn(&ctx, &g, &v.id, arg == "on") { Ok(o) => format!("{o:?}").chars().take(160).collect(), Err(e) => format!("报错 {e:#}").chars().take(160).collect() }, None => "没有开关".into() } }
            // Turn it on or off unless it is so already: what a user does who sees the switch where it was.
            "turnon" | "turnoff" => { let on = p[1] == "turnon"; let ctx = d.ctx2(); let g = ctx.game(&d.key()).unwrap(); let _ = ludonimbus_core::versions::learn(&ctx.cfg, ctx.cloud().unwrap()); let row = ludonimbus_core::versions::row(&ctx, &g).unwrap(); match row.versions.first() { Some(v) if v.on != on => match ludonimbus_core::versions::turn(&ctx, &g, &v.id, on) { Ok(o) => format!("{o:?}").chars().take(160).collect(), Err(e) => format!("报错 {e:#}").chars().take(160).collect() }, _ => "已经是这样".into() } }
            "later" => { state::update_game(&d.key(), |g| { if let Some(l) = g.line.as_mut() { l.checked_at = l.checked_at.map(|t| t - chrono::Duration::hours(30)); } }).unwrap(); "过了 30 小时".into() }
            // The app added it from the Steam library: 1.1.1 then writes `pc:steam` on its saves.
            "kept" => { let k = d.key(); games::update_game(&k, |g| { g.store = Some(serde_json::from_value(serde_json::json!({"account":"1","appid":1000,"mode":"backup","wrapper":true})).unwrap()); Ok(()) }).unwrap(); let c = config::load().unwrap(); sync::platform(&c.games[0]) }
            "steam" => { let k = d.key(); games::update_game(&k, |g| { g.store = Some(serde_json::from_value(serde_json::json!({"account":"1","appid":1000,"mode":"managed","wrapper":true})).unwrap()); Ok(()) }).unwrap(); let c = config::load().unwrap(); sync::platform(&c.games[0]) }
            "files" => String::new(),
            "pause" => { ludonimbus_core::pause::pause().unwrap(); "暂停了同步".into() }
            "resume" => { ludonimbus_core::pause::resume().unwrap(); "恢复了同步".into() }
            "lose" => { fs::remove_dir_all(d.saves()).unwrap(); "存档不见了（盘没插）".into() }
            "all" => { let ctx = d.ctx2(); let g = ctx.game(&d.key()).unwrap(); match sync::upload(&ctx, &g) { Ok(o) => format!("{o:?}").chars().take(120).collect(), Err(e) => format!("报错 {e:#}").chars().take(120).collect() } }
            "news" => { let ctx = d.ctx2(); ludonimbus_core::versions::learn(&ctx.cfg, ctx.cloud().unwrap()).unwrap(); let g = state::game(&d.key()); format!("要跟过去 {}", g.to_follow.is_some()) }
            w => { let (r, t) = match w { "sync" => (Resolution::Auto, Trigger::SyncNow), "go" => (Resolution::Auto, Trigger::PreLaunch), "exit" => (Resolution::Auto, Trigger::AutoExit), "back" => (Resolution::Auto, Trigger::Passive), "local" => (Resolution::UseLocal(None), Trigger::SyncNow), "cloud" => (Resolution::UseCloud(None), Trigger::SyncNow), o => panic!("{o}?") }; d.sync(r, t) }
        };
        let name = match p[1] { "add" => "添加", "list" => "看列表", "play" => "玩了", "look" => "打开游戏页", "sync" => "立即同步", "go" => "启动前", "exit" => "退出后", "back" => "后台", "later" => "", "local" => "选这台的", "cloud" => "选云端的", "ask" => "", "all" => "全部同步", "news" => "后台看卡片", "pause" | "resume" | "lose" => "", o => o };
        println!("  {} {name}：{out}{}", p[0], if matches!(p[1], "sync" | "go" | "exit" | "back" | "local" | "cloud" | "files" | "all") { format!("　[{}]", d.files()) } else { String::new() });
    }
}

/// The other devices the page says have the same version.
fn same(devices: &[ludonimbus_core::versions::SyncDevice]) -> String {
    match devices.is_empty() {
        true => String::new(),
        false => format!("；同一个版本的：{}", devices.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join("、")),
    }
}
