//! Ludonimbus core: everything except UI.
//!
//! - [`config`]   user configuration (device, cloud provider, games)
//! - [`adapters`] built-in save rules for emulators / recomps
//! - [`emulators`] which game an emulator shortcut starts, per-game saves
//! - [`emugames`] games with saves in emulators' own data folders
//! - [`switch`]   Switch title ids, Ryujinx's per-PC save numbers
//! - [`recomplauncher`] games installed with RecompLauncher
//! - [`spec`]     effective save spec + root path resolution per device
//! - [`snapshot`] scanning, hashing, zip snapshots, restoring
//! - [`cloud`]    cloud providers (local folder, Google Drive, WebDAV, S3)
//! - [`sync`]     Steam-Cloud-like sync decisions and conflict handling
//! - [`ledger`]   the sync records: a database of what this device knows of
//!   each game's saves (nothing uses it yet)
//! - [`playtime`] play sessions per device, totals over all versions and devices
//! - [`playclock`] play time that platforms and emulators count themselves
//! - [`lastplayed`] when each version of a game was last played, which is current
//! - [`screenshots`] Steam screenshots of linked shortcuts in the cloud
//! - [`steam`]    Steam install, accounts, non-Steam shortcuts, artwork
//! - [`steamcloud`] games installed through Steam: backup only, taking over
//!   from Steam Cloud and handing back
//! - [`steamlibcache`] the images Steam keeps of an account's games
//! - [`artsync`] artwork in the cloud: the user's choices follow them
//! - [`autoart`] artwork picked automatically for games that have none
//! - [`stores`]   game platforms (EA app, Ubisoft Connect, Rockstar, Amazon,
//!   Battle.net, Heroic) and the games they installed
//! - [`millennium`] Millennium install and the Ludonimbus Steam plugin
//! - [`openlist`] the OpenList server used to reach Quark
//! - [`games`]    high-level library operations shared by CLI / runner / app
//! - [`gamebackup`] game files in the cloud, speed test of the cloud
//! - [`i18n`]     interface language for texts made in Rust (`tr!`)
//! - [`xbox`]     Xbox app games: launch helper, real game processes
//! - [`localapi`] the local HTTP API for the Steam plugins, served by the
//!   desktop app and by the headless agent
//! - [`pause`]    syncing paused on this device

pub mod achievements;
pub mod adapters;
pub mod appinfo;
pub mod artsync;
pub mod autoart;
pub mod autocloud;
pub mod bind;
pub mod browse;
pub mod catchup;
pub mod checkpoints;
pub mod cloud;
pub mod cloudimport;
pub mod cloudtrash;
pub mod collections;
pub mod config;
pub mod consoles;
pub mod convert;
pub mod converted;
pub mod credstore;
pub mod crosssaves;
pub mod decky;
pub mod deckyapi;
pub mod discover;
pub mod droiddeck;
pub mod elsewhere;
pub mod emugames;
pub mod emulators;
pub mod emulibrary;
pub mod epicaccount;
pub mod gamebackup;
pub mod gamefolder;
pub mod games;
pub mod gvas;
pub mod handheld;
pub mod headless;
pub mod hostopen;
pub mod i18n;
pub mod installs;
pub mod join;
pub mod keephere;
pub mod lastplayed;
pub mod ledger;
pub mod localapi;
pub mod localart;
pub mod lockfile;
pub mod logger;
pub mod logos;
pub mod ludusavi;
pub mod millennium;
pub mod moment;
pub mod news;
pub mod notices;
pub mod nxlan;
#[cfg(target_os = "linux")]
pub mod old_update;
pub mod openlist;
pub mod otherversion;
pub mod paths;
pub mod pause;
pub mod placement;
pub mod playclock;
pub mod played;
pub mod players;
pub mod playfix;
pub mod playtime;
pub mod presence;
pub mod process;
pub mod prompt;
pub mod ranprograms;
pub mod recomplauncher;
pub mod relocate;
pub mod report;
pub mod rulepack;
pub mod savefind;
pub mod savelib;
pub mod saveplaces;
pub mod screenshots;
pub mod selfinstall;
pub mod service;
pub mod share;
pub mod shelf;
pub mod shellicons;
pub mod slots;
pub mod snapshot;
pub mod spec;
pub mod state;
pub mod steam;
pub mod steamart;
pub mod steamcloud;
pub mod steamcollections;
pub mod steamgriddb;
pub mod steamlibcache;
pub mod steamrules;
pub mod storefiles;
pub mod stores;
pub mod switch;
pub mod sync;
pub mod takeover;
pub mod transfer;
pub mod util;
pub mod vdf;
pub mod versions;
pub mod vv;
pub mod web;
pub mod wgs;
pub mod wrapped;
pub mod xbox;
pub mod xboxlive;
pub mod xboxsaves;

pub use anyhow::{Error, Result};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
