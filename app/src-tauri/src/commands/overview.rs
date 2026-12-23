//! The library page: what each game's card shows (also for the games only
//! the cloud has), how platforms and playtime are named, and the
//! collection's shelves and totals.

use super::{blocking, CmdResult};
use crate::art;
use ludonimbus_core::cloud;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, CloudKind, GameEntry};
use ludonimbus_core::state::{self, ConflictInfo};
use ludonimbus_core::sync::{self, Ctx};
use ludonimbus_core::{
    adapters, artsync, collections, games, lastplayed, localart, logos, pause, played, playtime, presence, savelib, spec, steam, steamcloud, steamlibcache,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use ts_rs::TS;

#[derive(Serialize, Default, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArtView {
    cover: Option<String>,
    wide: Option<String>,
    hero: Option<String>,
    logo: Option<String>,
    icon: Option<String>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SteamView {
    account: String,
    appid: u32,
    enabled: bool,
    /// Created by Ludonimbus ("Add to Steam"), so it can be removed again.
    created: bool,
    /// The shortcut's name in Steam's file (`None`: not read). While Steam
    /// runs it can be older than what the Steam plugin set.
    name: Option<String>,
    /// The name it should have: the game's, with the version when other
    /// versions are in the library (`games::steam_name`).
    wanted: String,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    key: String,
    name: String,
    /// The name it is matched by when the user renamed it (`GameEntry::title`).
    title: Option<String>,
    adapter: Option<String>,
    adapter_name: Option<String>,
    platform: Option<String>,
    exe: Option<String>,
    exe_exists: bool,
    /// The game itself is on this PC; otherwise the library shows it grey,
    /// as saves only (see `games::playable`).
    playable: bool,
    install: Option<String>,
    args: String,
    saves: Vec<String>,
    /// The save locations as the game keeps them (`{ludusavi}` when it
    /// keeps Ludusavi's beside the user's own): what its settings edit.
    own_saves: Vec<String>,
    /// Ludusavi's database says where its saves are, alone or beside the
    /// user's own locations (`spec::SaveSpec::ludusavi_title`).
    by_ludusavi: bool,
    exclude: Vec<String>,
    wait_for: Vec<String>,
    custom_saves: bool,
    /// What an empty list of save locations means: the rule's, or for a
    /// game in Ludusavi's database the locations it gives on this PC.
    default_saves: Vec<String>,
    default_wait_for: Vec<String>,
    /// Effective: upload when the game process exits, not when the launcher closes.
    upload_on_game_exit: bool,
    has_game_process: bool,
    ludusavi_title: Option<String>,
    auto_sync: bool,
    steam: Option<SteamView>,
    health: steam::Health,
    art: ArtView,
    running: bool,
    last_sync_at: Option<chrono::DateTime<chrono::Utc>>,
    last_synced_device: Option<String>,
    conflict: Option<ConflictInfo>,
    last_error: Option<String>,
    pending: usize,
    /// The last check of the game, as `check_game` returned it (kept as JSON
    /// in the game's state, `sync::note_check`).
    #[ts(as = "Option<sync::StatusReport>")]
    last_check: Option<serde_json::Value>,
    /// The game's playtime over all its versions and devices (from local
    /// data; refreshed by every sync): the same for each of its versions.
    playtime: PlaytimeView,
    /// Emulator / recomp / PC game…, for the library's badges and groups.
    source: games::Source,
    /// Which game this is a version of: the key of the first of its
    /// versions in the save library (see `savelib::families`).
    family: String,
    /// The user's "same game" link (`solo:…` = kept apart).
    link: Option<String>,
    /// It shares the save line of another version through matched folders
    /// (`join`), which the user can take back.
    joined: bool,
    /// It reads and writes that line through the Xbox app's save containers
    /// (`bind::Codec::Wgs`): writing into them is experimental, and the app
    /// says so before it does.
    xbox_containers: bool,
    /// The last time saves of the cloud replaced the ones here, while that
    /// can still be undone (`sync::undo`).
    replaced: Option<ReplacedView>,
    /// Saves of a version from the cloud that have no folder on this device
    /// yet: the game page asks where they go (`placement`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    unplaced: Option<state::Unplaced>,
    /// For a game Steam installed: who keeps its saves.
    store: Option<StoreView>,
    /// The game platform that installed it on this device (`steam`, `xbox`,
    /// `epic`…), when it is known: the Games page's categories.
    installed_by: Option<String>,
    /// What its saves are: which versions can take them (「存档转换」).
    format: savelib::SaveFormat,
    /// The collection's shelves its card is on (`finished`, `archived`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<_>", optional)]
    shelves: Vec<String>,
    /// Newer saves of its own line come here by themselves (through Steam,
    /// or Steam Cloud): a newer version in the cloud needs nothing from the
    /// user ([`auto_pull`]).
    auto_pull: bool,
    /// Online auto-sync of its save line ([`sync::auto`]): on as its card
    /// said last, and why it can't be turned on here, if it can't.
    auto: AutoView,
    /// When this version was last played, from the best signal there is
    /// ([`lastplayed`]).
    last_played: Option<lastplayed::LastPlayed>,
    /// The version of its game being played now ([`lastplayed::current`]):
    /// the library's card shows it, the game's page opens on it.
    current: bool,
    /// The game on SteamGridDB the user took artwork from: what the artwork
    /// picker searches for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    art_game: Option<config::ArtGame>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StoreView {
    appid: u32,
    mode: steamcloud::State,
    /// Its launch options are meant to go through the wrapper.
    wrapper: bool,
    /// How Steam Cloud stands with it.
    cloud: steamcloud::Cloud,
    /// Why that can't be told just now. A game Ludonimbus syncs is only
    /// uploaded until it can.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    unsure: Option<steamcloud::Unsure>,
}

impl StoreView {
    /// `None` for a game Steam didn't install.
    fn of(g: &GameEntry, steam: &mut steamcloud::Look) -> Option<StoreView> {
        let link = g.store.as_ref()?;
        let (cloud, unsure) = steam.stands(g)?;
        Some(StoreView { appid: link.appid, mode: steamcloud::state(g), wrapper: link.wrapper, cloud, unsure })
    }
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ReplacedView {
    /// Whose saves they were replaced with.
    device: String,
    at: chrono::DateTime<chrono::Utc>,
}

/// The platform that installed a game: Steam for Steam's own games, the one
/// kept when it was added (or a scan learned), the Xbox app for a game it
/// keeps the saves of.
/// A Switch's own saves come through Ludonimbus for Switch: its icon (the
/// app's own, small) is their mark, as the Switch has no program here.
const CONSOLE_LOGO: &str = "/app-icon-small.svg";

/// The mark of a game whose program gives none ([`logos::for_game`]): the
/// platform that installed it (Epic's launcher, GOG Galaxy…, as their
/// programs on this PC show them), or Ludonimbus for Switch's for a
/// Switch's own saves.
fn fallback_logo(kind: games::SourceKind, platform: Option<&str>) -> Option<String> {
    if kind == games::SourceKind::Console {
        return Some(CONSOLE_LOGO.to_string());
    }
    let p = platform.filter(|p| ludonimbus_core::stores::is_platform(p))?;
    ludonimbus_core::stores::logo(p).and_then(|f| art::logo_url(&f))
}

fn installed_by(g: &GameEntry) -> Option<String> {
    if g.store.is_some() {
        return Some("steam".into());
    }
    g.installed_by.clone().or_else(|| (games::source(g).kind == games::SourceKind::Xbox).then(|| "xbox".into()))
}

fn game_view(
    cfg: &AppConfig,
    g: &GameEntry,
    playing: &played::Playing,
    families: &HashMap<String, String>,
    playtimes: &Playtimes,
    shelves: &BTreeMap<String, Vec<String>>,
    steam: &mut steamcloud::Look,
) -> GameView {
    let adapter = g.adapter.as_deref().and_then(adapters::find);
    let eff = spec::effective(g);
    let st = state::game(&g.key);
    let auto = AutoView { on: st.auto, blocked: sync::auto::blocked(cfg.cloud != CloudConfig::None, g, &st) };
    let root = steam::root(cfg);
    // The user's newest choice, Ludonimbus's or Steam's; else Steam's own
    // image of a game it installed; else the one picked (artsync::shown).
    let pick = |kind: &str| -> Option<String> {
        Some(match artsync::shown_in(root.as_deref(), g, kind)? {
            artsync::Shown::Steam { account, appid, file } => art::url(&account, appid, kind, &file),
            artsync::Shown::Local(file) => art::local_url(&g.key, kind, &file),
            artsync::Shown::Library { appid, file } => art::steamlib_url(appid, steamlibcache::Kind::of_art(kind)?, &file),
        })
    };
    let art = ArtView { cover: pick("cover"), wide: pick("wide"), hero: pick("hero"), logo: pick("logo"), icon: pick("icon") };
    let last_played = last_played_of(root.as_deref(), g, st.last_check.as_ref());
    GameView {
        key: g.key.clone(),
        name: g.name.clone(),
        title: g.title.clone(),
        adapter: g.adapter.clone(),
        adapter_name: adapter.map(|a| a.name.clone()),
        platform: adapter.and_then(|a| a.platform_label()),
        exe: g.exe.as_ref().map(|p| p.display().to_string()),
        exe_exists: g.exe.as_ref().is_some_and(|p| p.is_file()),
        playable: games::playable(g),
        install: spec::install_dir(g).map(|p| p.display().to_string()),
        args: g.args.clone(),
        saves: eff.saves.clone(),
        own_saves: g.saves.clone(),
        by_ludusavi: eff.ludusavi_title.is_some(),
        exclude: g.exclude.clone(),
        wait_for: g.wait_for.clone(),
        custom_saves: !g.saves.is_empty(),
        default_saves: match adapter {
            Some(a) => a.saves.clone(),
            None if g.ludusavi_title.is_some() => g.ludusavi_saves.clone(),
            None => Vec::new(),
        },
        default_wait_for: adapter.map(|a| a.wait_for.clone()).unwrap_or_default(),
        upload_on_game_exit: eff.upload_on_game_exit,
        has_game_process: !eff.wait_for.is_empty(),
        ludusavi_title: g.ludusavi_title.clone(),
        auto_sync: g.auto_sync,
        steam: g.steam.as_ref().map(|l| SteamView {
            account: l.account.clone(),
            appid: l.appid,
            enabled: l.enabled,
            created: l.created,
            name: steam::root(cfg).and_then(|r| steam::find_shortcut(&r, &l.account, l.appid).ok().flatten()).map(|s| s.name),
            wanted: games::steam_name(cfg, g),
        }),
        health: steam::health(cfg, g),
        art,
        running: playing.of(g),
        replaced: st
            .replaced
            .as_ref()
            .filter(|r| st.last_synced_id.as_deref() == Some(r.now.as_str()))
            .map(|r| ReplacedView { device: r.device.clone(), at: r.at }),
        unplaced: st.unplaced,
        last_sync_at: st.last_sync_at,
        last_synced_device: st.last_synced_device,
        conflict: st.conflict,
        last_error: st.last_error,
        pending: st.pending.len(),
        last_check: st.last_check,
        playtime: playtimes.of(&g.key),
        source: {
            let s = games::source(g);
            let logo = logos::for_game(g, adapter).and_then(|f| art::logo_url(&f)).or_else(|| fallback_logo(s.kind, installed_by(g).as_deref()));
            games::Source { logo, ..s }
        },
        family: families.get(&g.key).cloned().unwrap_or_else(|| g.key.clone()),
        shelves: ludonimbus_core::shelf::of(cfg, shelves, &g.key),
        link: g.game.clone(),
        joined: !g.bind.is_empty(),
        xbox_containers: ludonimbus_core::bind::has_wgs(&g.bind),
        store: StoreView::of(g, steam),
        installed_by: installed_by(g),
        format: savelib::format_of(g),
        auto_pull: auto_pull(g, steam),
        auto,
        last_played,
        // Set over the game's versions once they are all known (`mark_current`).
        current: false,
        art_game: g.art_game.clone(),
    }
}

/// When a version on this PC was last played: its play sessions, Steam's
/// own record for a game Steam installed or a Steam shortcut, else when its
/// saves here last changed (the last check's `localAt`).
fn last_played_of(root: Option<&std::path::Path>, g: &GameEntry, last_check: Option<&serde_json::Value>) -> Option<lastplayed::LastPlayed> {
    let others = playtime::other_logs(&g.key);
    let session = lastplayed::last_session(&g.key, &sync::platform(g), playtime::load_local(&g.key).as_ref(), others.iter().map(|(k, l)| (k.as_str(), l)));
    let steam = root.and_then(|root| match (&g.store, &g.steam) {
        (Some(s), _) => lastplayed::steam_app(root, &s.account, s.appid),
        (None, Some(l)) => lastplayed::steam_shortcut(root, &l.account, l.appid),
        (None, None) => None,
    });
    let saves = last_check.and_then(|c| c.get("localAt")).and_then(|v| v.as_str()).and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok());
    lastplayed::pick(session, steam, saves)
}

/// Mark each game's current version ([`lastplayed::current`]) over the
/// versions on this PC and those only the cloud has.
fn mark_current(games: &mut [GameView], cloud_only: &mut [CloudOnlyView]) {
    use lastplayed::{Candidate, Presence};
    let mut families: BTreeMap<String, Vec<(bool, usize, Candidate)>> = BTreeMap::new();
    for (i, g) in games.iter().enumerate() {
        let presence = if g.playable { Presence::Playable } else { Presence::Saves };
        families.entry(g.family.clone()).or_default().push((true, i, Candidate { presence, played: g.last_played.map(|l| l.at) }));
    }
    for (i, c) in cloud_only.iter().enumerate() {
        families.entry(c.family.clone()).or_default().push((false, i, Candidate { presence: Presence::Cloud, played: c.last_played.map(|l| l.at) }));
    }
    for versions in families.values() {
        let candidates: Vec<Candidate> = versions.iter().map(|v| v.2).collect();
        if let Some(&(local, i, _)) = lastplayed::current(&candidates).and_then(|n| versions.get(n)) {
            match local {
                true => games[i].current = true,
                false => cloud_only[i].current = true,
            }
        }
    }
}

/// Newer saves of the game's own line come here without the user: through
/// Steam ([`sync::pulls_by_itself`]), or through Steam Cloud for a game
/// kept backup only. Any other game waits for the user to take them.
pub(crate) fn auto_pull(g: &GameEntry, steam: &mut steamcloud::Look) -> bool {
    (g.auto_sync && g.backup_only()) || sync::pulls_by_itself(g, steam)
}

/// Online auto-sync of a game's save line, as its page shows it.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AutoView {
    /// On for its line (whichever device turned it on).
    on: bool,
    blocked: Option<sync::auto::AutoBlock>,
}

/// A game the cloud has but this PC doesn't: shown grey in the library.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CloudOnlyView {
    key: String,
    name: String,
    adapter: Option<String>,
    adapter_name: Option<String>,
    platform: Option<String>,
    ludusavi_title: Option<String>,
    saves: Vec<String>,
    source: games::Source,
    /// The game platform its saves were made on (`steam`, `epic`, `gog`,
    /// `xbox`), when its save lines say: as [`GameView`]'s.
    installed_by: Option<String>,
    /// What its saves are (as [`GameView`]'s): a version on this PC of the
    /// same kind has them already, nothing to convert.
    format: savelib::SaveFormat,
    /// Artwork downloaded from the cloud (see `artsync`).
    art: ArtView,
    /// The game's playtime, from this PC's copy of the other devices'.
    playtime: PlaytimeView,
    family: String,
    link: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<_>", optional)]
    shelves: Vec<String>,
    /// When this version was last played on another device, from the
    /// sessions this PC has a copy of ([`lastplayed`]).
    last_played: Option<lastplayed::LastPlayed>,
    /// The version of its game being played now (see [`GameView`]): only
    /// when no version of the game is on this PC.
    current: bool,
    /// The other devices that have it, in their library or installed there
    /// ([`presence`]).
    devices: Vec<presence::DeviceHas>,
}

/// The games the cloud has but this PC doesn't: the ones in the library, or
/// (`deleted`) the ones deleted from it (「最近删除」, `cloudtrash`).
pub(crate) fn cloud_only_views(
    cfg: &AppConfig,
    cached: &savelib::Cached,
    families: &HashMap<String, String>,
    playtimes: &Playtimes,
    deleted: bool,
) -> Vec<CloudOnlyView> {
    let shelves = &cached.tags;
    // A cloud game whose save line a game here follows already (a Switch's
    // own line that Ryujinx joined, say) is on this device, not only in the
    // cloud: offered to add again, it would come without an emulator.
    let st = state::load();
    let followed: std::collections::HashSet<&str> = cfg.games.iter().filter_map(|g| st.games.get(&g.key)?.line.as_ref().map(|l| l.game.as_str())).collect();
    cached
        .games
        .iter()
        .filter(|c| cfg.game(&c.key).is_none() && !followed.contains(c.key.as_str()))
        .filter(|c| ludonimbus_core::shelf::deleted_at(&ludonimbus_core::shelf::of(cfg, shelves, &c.key)).is_some() == deleted)
        .map(|c| {
            let g = savelib::entry_of(c);
            let adapter = c.adapter.as_deref().and_then(adapters::find);
            let pick = |kind: &str| localart::file(&c.key, kind).map(|f| art::local_url(&c.key, kind, &f));
            let others = playtime::other_logs(&c.key);
            let session = lastplayed::last_session(&c.key, &sync::platform(&g), None, others.iter().map(|(k, l)| (k.as_str(), l)));
            // The platform its saves were made on, as its save lines say: named
            // like a game of that platform here (Steam's with Steam's logo).
            let store = savelib::store_of(cfg, cached, &c.key);
            let mut look = g.clone();
            if store.as_deref() == Some("steam") {
                look.store = Some(Default::default());
            }
            let s = games::source(&g);
            let logo = logos::for_game(&look, adapter).and_then(|f| art::logo_url(&f)).or_else(|| fallback_logo(s.kind, store.as_deref()));
            // A Switch's card: the devices that play it in an emulator have it too, under a key of their own.
            let on_card = (c.adapter.is_none() && games::switch_console(&c.saves)).then_some(c.key.as_str());
            let mut source = games::Source { logo, ..s };
            if let Some(s) = &store {
                source.label = Some(ludonimbus_core::stores::name(s).to_string());
            }
            CloudOnlyView {
                key: c.key.clone(),
                name: c.name.clone(),
                adapter: c.adapter.clone(),
                adapter_name: adapter.map(|a| a.name.clone()),
                platform: adapter.and_then(|a| a.platform_label()),
                ludusavi_title: c.ludusavi_title.clone(),
                saves: c.saves.clone(),
                source,
                installed_by: store,
                format: savelib::cloud_format(cfg, cached, c),
                art: ArtView { cover: pick("cover"), wide: pick("wide"), hero: pick("hero"), logo: pick("logo"), icon: pick("icon") },
                playtime: playtimes.of(&c.key),
                family: families.get(&c.key).cloned().unwrap_or_else(|| c.key.clone()),
                link: c.game.clone(),
                shelves: ludonimbus_core::shelf::of(cfg, shelves, &c.key),
                last_played: lastplayed::pick(session, None, None),
                current: false,
                devices: presence::others_with(&cached.presence, &cfg.device.id, &c.key, on_card),
            }
        })
        .collect()
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CloudView {
    /// Which cloud this is ([`cloud::fingerprint`]): another one by the time
    /// 「全部同步」 comes to a game ends it.
    id: String,
    kind: CloudKind,
    label: Option<String>,
    error: Option<String>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    device_id: String,
    device_name: String,
    /// What kind of device this is ([`ludonimbus_core::handheld::device_kind`]).
    device_kind: String,
    cloud: CloudView,
    steam_found: bool,
    steam_running: bool,
    games: Vec<GameView>,
    /// Games the cloud has but this PC doesn't, from the copy of the cloud's
    /// list kept on this PC (refreshed by `refresh_cloud_library`).
    cloud_only: Vec<CloudOnlyView>,
    /// Games deleted from the library (「最近删除」), to put back or delete
    /// for good; their `shelves` say when (`del:`).
    deleted: Vec<CloudOnlyView>,
    /// The collections (「收藏夹」), and which are in Steam.
    collections: collections::CollectionsView,
    cloud_fetched_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Syncing is paused on this device (from the Steam Deck's panel or the
    /// local API, see `ludonimbus_core::pause`).
    paused: Option<pause::Pause>,
}

fn cloud_view(cfg: &AppConfig) -> CloudView {
    let label = match &cfg.cloud {
        CloudConfig::None => None,
        CloudConfig::LocalFolder { path } => Some(path.display().to_string()),
        CloudConfig::GoogleDrive { account, .. } => account.clone().or(Some("Google Drive".into())),
        CloudConfig::WebDav { url, folder, .. } => Some(format!("{}/{}", url.trim_end_matches('/'), folder)),
        CloudConfig::S3 { bucket, prefix, .. } => Some(format!("{bucket}/{prefix}")),
        CloudConfig::BaiduPan { account, .. } => account.clone().or(Some(ludonimbus_core::tr!("百度网盘", "Baidu Netdisk"))),
        CloudConfig::Quark { folder } => Some(ludonimbus_core::tr!("夸克网盘 · {folder}", "Quark · {folder}")),
        CloudConfig::BaiduOpenList { folder } => Some(ludonimbus_core::tr!("百度网盘 · {folder}", "Baidu Netdisk · {folder}")),
    };
    let error = match cloud::open(cfg) {
        Ok(_) => None,
        Err(e) => Some(format!("{e:#}")),
    };
    CloudView { id: cloud::fingerprint(&cfg.cloud), kind: cfg.cloud.kind(), label, error }
}

#[tauri::command]
pub async fn get_overview() -> CmdResult<Overview> {
    // Games added elsewhere (the tray, the Steam plugins) get artwork too.
    crate::autoart::kick_now_and_then();
    blocking(|| {
        let cfg = config::load()?;
        let playing = played::Playing::look();
        let cached = savelib::cached(&cfg);
        let families = savelib::index(&cfg, &cached.games);
        let playtimes = Playtimes::new(&cfg, &families);
        let mut look = steamcloud::Look::at(steam::root(&cfg));
        // An entry for Ludonimbus itself (added before scans left it out) stays hidden.
        let mut games: Vec<GameView> = cfg
            .games
            .iter()
            .filter(|g| !games::is_ludonimbus(g))
            .map(|g| game_view(&cfg, g, &playing, &families, &playtimes, &cached.tags, &mut look))
            .collect();
        let mut cloud_only = cloud_only_views(&cfg, &cached, &families, &playtimes, false);
        let deleted = cloud_only_views(&cfg, &cached, &families, &playtimes, true);
        mark_current(&mut games, &mut cloud_only);
        Ok(Overview {
            device_id: cfg.device.id.clone(),
            device_name: cfg.device.name.clone(),
            device_kind: ludonimbus_core::handheld::device_kind().to_string(),
            cloud: cloud_view(&cfg),
            steam_found: steam::root(&cfg).is_some(),
            steam_running: playing.runs(steam::PROCESS),
            games,
            cloud_only,
            deleted,
            collections: collections::view(&cfg, &cached),
            cloud_fetched_at: cached.fetched_at,
            paused: pause::get(),
        })
    })
    .await
}

/// Pause syncing on this device, or go on (the backlog then goes up, see
/// the watcher).
#[tauri::command]
pub async fn set_sync_paused(paused: bool) -> CmdResult<Option<pause::Pause>> {
    blocking(move || {
        if paused {
            pause::pause()?;
        } else {
            pause::resume()?;
        }
        Ok(pause::get())
    })
    .await
}

/// How a version's platform ([`sync::platform`]) is shown: a name, and the
/// logo of the program when a game of this device runs on the same thing
/// (logos come from the programs installed here, never from Ludonimbus).
#[derive(Serialize, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlatformMark {
    pub(crate) label: String,
    logo: Option<String>,
}

fn platform_mark(cfg: &config::AppConfig, platform: &str) -> PlatformMark {
    let (kind, rule) = platform.split_once(':').unwrap_or((platform, ""));
    let label = match (kind, rule) {
        ("emu" | "recomp", r) => adapters::find(r).map(|a| a.name.clone()).unwrap_or_else(|| r.to_string()),
        ("console", "switch") => "Switch".to_string(),
        ("pc", "xbox") => "Xbox".to_string(),
        ("pc", "steam") => "Steam".to_string(),
        // Another platform's own version (a game installed on another
        // device, from its list of games: `presence`).
        ("pc", store) if ludonimbus_core::stores::is_platform(store) => ludonimbus_core::stores::name(store).to_string(),
        ("pc", _) => "PC".to_string(),
        _ => platform.to_string(),
    };
    let logo = cfg
        .games
        .iter()
        .filter(|g| sync::platform(g) == platform)
        .find_map(|g| logos::for_game(g, g.adapter.as_deref().and_then(adapters::find)))
        // No game of it here: its program's, when that was seen here.
        .or_else(|| if matches!(kind, "emu" | "recomp") { logos::of_rule(rule) } else { None })
        .and_then(|f| art::logo_url(&f))
        .or_else(|| match (kind, rule) {
            ("console", _) => fallback_logo(games::SourceKind::Console, None),
            ("pc", store) => fallback_logo(games::SourceKind::Pc, Some(store)),
            _ => None,
        });
    PlatformMark { label, logo }
}

/// A game's playtime as the app shows it: over all its versions and
/// devices, and where it comes from.
#[derive(Serialize, Clone, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlaytimeSummary")]
pub struct PlaytimeView {
    #[serde(flatten)]
    summary: playtime::Summary,
}

pub(crate) fn playtime_view(summary: playtime::Summary) -> PlaytimeView {
    PlaytimeView { summary }
}

/// Each game's playtime, worked out once per game (the library's family of
/// keys): every version of a game shows the same total.
pub(crate) struct Playtimes {
    by_family: HashMap<String, PlaytimeView>,
    families: HashMap<String, String>,
}

impl Playtimes {
    pub(crate) fn new(cfg: &AppConfig, families: &HashMap<String, String>) -> Playtimes {
        let games = playtime::Games::new(families.clone());
        let mut by_family = HashMap::new();
        for (key, family) in families {
            if !by_family.contains_key(family) {
                by_family.insert(family.clone(), playtime_view(games.summary(cfg, key)));
            }
        }
        Playtimes { by_family, families: families.clone() }
    }

    pub(crate) fn of(&self, key: &str) -> PlaytimeView {
        let family = self.families.get(key).map(String::as_str).unwrap_or(key);
        self.by_family.get(family).cloned().unwrap_or_else(|| playtime_view(playtime::Summary::default()))
    }
}

pub(crate) fn platform_marks<'a>(cfg: &config::AppConfig, platforms: impl IntoIterator<Item = &'a str>) -> BTreeMap<String, PlatformMark> {
    let mut out = BTreeMap::new();
    for p in platforms {
        if !p.is_empty() && !out.contains_key(p) {
            out.insert(p.to_string(), platform_mark(cfg, p));
        }
    }
    out
}

/// Put the versions `keys` of one game on the collection's shelf `tag`
/// (★ Favorites, one of the user's collections, a place in their order), or
/// take them off it.
#[tauri::command]
pub async fn set_shelf(keys: Vec<String>, tag: String, on: bool) -> CmdResult<()> {
    blocking(move || collections::shelve(&Ctx::load()?, &keys, &tag, on)).await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CollectionStats {
    /// Achievements unlocked, and how many the games have, over the games
    /// of this PC whose achievements are known.
    achievements_unlocked: usize,
    achievements_total: usize,
}

/// What the collection page adds up that the library's views don't carry.
/// From this PC's files; no request.
#[tauri::command]
pub async fn collection_stats() -> CmdResult<CollectionStats> {
    blocking(|| {
        let cfg = config::load()?;
        let (mut unlocked, mut total) = (0, 0);
        for g in &cfg.games {
            let db = ludonimbus_core::achievements::load_db(&g.key);
            let Some(schema) = db.schema.as_ref().filter(|s| !s.achievements.is_empty()) else { continue };
            total += schema.achievements.len();
            unlocked += schema.achievements.iter().filter(|a| db.unlocks.contains_key(&a.id)).count();
        }
        Ok(CollectionStats { achievements_unlocked: unlocked, achievements_total: total })
    })
    .await
}
