//! What the checks and the program of 1.1.1 (old/src/main.rs) say to each
//! other, one line of JSON at a time. Both are built with this file: it knows
//! nothing of either core.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The file in Ludusavi's folder that says where the saves are.
pub const SAVES: &str = "saves";

/// The first line: whose program it is, and what is to be done.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub game: Game,
    /// Tells the clouds of two worlds apart.
    pub scope: String,
    pub act: Do,
}

/// The game as the device has it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    /// Its id there, and what it is called everywhere.
    pub key: String,
    pub name: String,
    /// What the device has it in ([`super::story::Kind`]), its program, and
    /// where that keeps its saves.
    pub kind: String,
    pub exe: Option<PathBuf>,
    pub adapter: Option<String>,
    pub roots: BTreeMap<String, String>,
    pub saves: Vec<String>,
    /// Steam's account there, and its number for the game.
    pub account: String,
    pub appid: u32,
}

/// The settings of a new device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub id: String,
    pub name: String,
    /// Old versions are let go soon.
    pub tidy: bool,
    pub steam: Option<PathBuf>,
}

/// Which saves the user takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Takes {
    Cloud,
    Own,
}

/// What a device does, as far as its programs have a part in it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Do {
    /// It is new: these are its settings, and the game is added.
    SetUp(Settings),
    Launch(Option<Takes>),
    Exit,
    Sync(Option<Takes>),
    SyncAll,
    /// Whether the program ended during the sync after playing.
    Background(bool),
    Look,
    /// To this page, as [`Says::Page`] had it.
    Answer(Takes, Value),
    Keep,
    Checkpoint,
    /// The version with this save: with files of these contents.
    Restore(String, Vec<String>),
    AddAgain,
    Import,
    ToSync,
    ToBackup,
    KeepApart(bool),
    ByItself(bool),
    Pause(bool),
    /// It shares its saves with the version of this kind from here on, or no
    /// longer.
    Share(String, bool),
}

/// What the program says. The next line it reads answers that ([`Hears`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Says {
    /// A request to the cloud. A pack goes there and comes from there by its
    /// place on the disk, any other file as text.
    Check,
    List(String),
    Read(String),
    Get(String, PathBuf),
    Write(String, String),
    Put(String, PathBuf),
    Remove(String),
    /// Steam does its part: before the game starts, when it is over; and its
    /// own cloud for the game is turned on or off.
    SteamBefore,
    SteamAfter,
    SteamCloud(bool),
    /// The user is asked: this version is shown as the cloud's, and they take
    /// that. The page did so in an earlier act.
    Asks(String, Option<Takes>, bool),
    /// What was done when they had answered (an `Outcome`).
    Did(Value),
    /// A page is made, and is there (a `StatusReport`).
    Looks,
    Page(Value),
    /// There is a version with this save.
    Restores(String),
    /// What a sync said at last.
    Came(Value),
    /// There was nothing to do it to.
    Idle,
    /// It didn't work.
    Failed(String),
}

/// What it hears.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Hears {
    Done,
    Files(Vec<File>),
    Text(Option<String>),
    /// The cloud can't be reached, or turns the request down.
    Away,
    Refused,
}

/// A file in the cloud, or a folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub tag: String,
    pub modified: Option<String>,
}
