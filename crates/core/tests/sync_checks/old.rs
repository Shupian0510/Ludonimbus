//! A device that still has Ludonimbus 1.1.1. What its programs do is done by
//! that version itself, in a program of its own (old/src/main.rs) that is
//! started anew for every act. Here it is told what to do and gets what it
//! asks for: the cloud, with the same moments as on any other device, and what
//! Steam and the user do.
//!
//! Nothing can happen at a moment of its files: that version has none.

use super::moments::{Link, Moments};
use super::story::{Act, Side};
use super::talk::{Do, File, Game, Hears, Order, Says, Settings, Takes};
use super::world::{files_of, hash, steam_switch, text_of, Asked, Device, Here, Said, Stop, ACCOUNT, APPID, GAME};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::Unavailable;
use ludonimbus_core::snapshot::SnapshotSummary;
use ludonimbus_core::sync::{Outcome, Skip, StatusReport};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Lines, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

/// The program, built when it isn't there yet or was changed. The first time
/// that takes minutes, and GitHub has to have the core of 1.1.1.
pub fn program() -> &'static Path {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sync_checks/old/Cargo.toml");
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("1.1.1");
        let cargo = std::env::var_os("CARGO").unwrap_or("cargo".into());
        let built = Command::new(cargo).args(["build", "--locked", "--quiet", "--manifest-path"]).arg(manifest).arg("--target-dir").arg(&target).status();
        assert!(built.is_ok_and(|status| status.success()), "1.1.1 can't be built (docs/testing.md)");
        target.join("debug").join(format!("ludonimbus-1-1-1{}", std::env::consts::EXE_SUFFIX))
    })
}

/// The program at work.
struct Program {
    child: Child,
    hears: ChildStdin,
    says: Lines<BufReader<ChildStdout>>,
}

impl Program {
    /// With this data folder. What it complains about is written to `notes`.
    fn start(home: &Path, notes: &Path) -> Result<Program> {
        let program = program();
        let mut child = Command::new(program)
            .env("LUDONIMBUS_HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(notes)?)
            .spawn()
            .with_context(|| format!("starting {}", program.display()))?;
        let (hears, says) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        Ok(Program { child, hears, says: BufReader::new(says).lines() })
    }

    fn tell(&mut self, what: &impl Serialize) -> Result<()> {
        writeln!(self.hears, "{}", serde_json::to_string(what)?)?;
        Ok(self.hears.flush()?)
    }
}

impl Drop for Program {
    /// It ends in the middle of what it does when the plan is that.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn takes(side: Side) -> Takes {
    match side {
        Side::Cloud => Takes::Cloud,
        Side::Own => Takes::Own,
    }
}

/// What a request came to.
fn heard(answer: Result<Hears>) -> Hears {
    match answer {
        Ok(answer) => answer,
        Err(e) if e.is::<Unavailable>() => Hears::Away,
        Err(_) => Hears::Refused,
    }
}

/// [`Outcome`] as it is read back: it is the same in 1.1.1.
#[derive(Deserialize)]
#[serde(remote = "Outcome", tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Came {
    UpToDate,
    Uploaded {
        id: String,
    },
    Queued {
        id: String,
        reason: String,
    },
    Pulled {
        id: String,
        device: String,
        created_at: DateTime<Utc>,
    },
    Conflict {
        local_files: usize,
        local_size: u64,
        local_hash: String,
        local_at: Option<DateTime<Utc>>,
        cloud: SnapshotSummary,
    },
    Skipped {
        #[serde(with = "Why")]
        why: Skip,
        cloud: SnapshotSummary,
    },
    Changed {
        cloud: Option<SnapshotSummary>,
        local: bool,
    },
    NothingToSave,
    NoCloud,
    Offline {
        message: String,
    },
}

#[derive(Deserialize)]
#[serde(remote = "Skip", tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Why {
    SteamCloud,
    XboxContainers,
    TooNew { version: String },
    NotByItself,
    SavesMissing,
}

/// One act of it, as far as it got.
struct Talk<'a> {
    link: Link,
    said: &'a RefCell<Said>,
    /// The saves here when the page was made that is answered or shown.
    here: Here,
}

impl Device {
    /// The settings of a new device, and the game in its library.
    pub fn set_up_old(&self, settings: Settings) {
        let said = RefCell::default();
        self.tell(Do::SetUp(settings), Here::Nothing, &self.moments(None), &said).unwrap();
        let said: Said = said.into_inner();
        assert!(said.error.is_none() && said.panicked.is_none(), "{said:?}");
    }

    /// Does `act` where that is up to a program of Ludonimbus.
    pub fn old_does(&self, act: &Act, moments: &Arc<Moments>, said: &RefCell<Said>) -> Option<Result<()>> {
        let mut here = Here::Nothing;
        let order = match act {
            Act::Launch(side) => Do::Launch(side.map(takes)),
            Act::Exit => Do::Exit,
            Act::Sync(side) => Do::Sync(side.map(takes)),
            Act::SyncAll => Do::SyncAll,
            Act::Background => Do::Background(self.cut_short.swap(false, Ordering::SeqCst)),
            Act::Look => Do::Look,
            Act::Answer(side) => {
                let Some((mine, page)) = self.page.lock().unwrap().take() else { return idle(said) };
                here = mine;
                Do::Answer(takes(*side), serde_json::to_value(&page).unwrap())
            }
            Act::Keep => Do::Keep,
            Act::Checkpoint => Do::Checkpoint,
            Act::Restore(save) => {
                let mut files: Vec<String> = files_of(save).iter().map(|file| hash(&text_of(save, file))).collect();
                files.sort();
                Do::Restore(save.clone(), files)
            }
            Act::AddAgain => {
                self.page.lock().unwrap().take();
                Do::AddAgain
            }
            Act::Import => Do::Import,
            Act::ToSync => Do::ToSync,
            Act::ToBackup => Do::ToBackup,
            Act::KeepApart(on) => Do::KeepApart(*on),
            Act::ByItself(on) => Do::ByItself(*on),
            Act::Pause(on) => Do::Pause(*on),
            Act::Turn(kind, on) => Do::Share(kind.to_string(), *on),
            // It has nothing of the kind.
            Act::Learn | Act::Pick(_) | Act::StopWaiting => return idle(said),
            Act::Play(_) | Act::Delete | Act::CardOut | Act::CardIn | Act::Offline | Act::Online | Act::Update => return None,
        };
        let done = self.tell(order, here, moments, said);
        let stopped = match act {
            Act::ByItself(false) => Some(Stop::Syncing(self.in_cloud())),
            Act::ToBackup if !said.borrow().idle => Some(Stop::Waiting),
            _ => None,
        };
        if stopped.is_some() {
            let mut said = said.borrow_mut();
            (said.by_hand, said.stopped) = (Some(self.read()), stopped);
        }
        Some(done)
    }

    /// Has the program do it, from the first word to the last.
    pub fn tell(&self, act: Do, here: Here, moments: &Arc<Moments>, said: &RefCell<Said>) -> Result<()> {
        let link = Link { cloud: self.cloud.clone(), scope: self.scope.clone(), moments: moments.clone() };
        let game = Game {
            key: self.who.key.clone(),
            name: GAME.into(),
            kind: self.who.kind.to_string(),
            exe: self.game.exe.clone(),
            adapter: self.game.adapter.clone(),
            roots: self.game.roots.clone(),
            saves: self.place.lock().unwrap().patterns.clone(),
            account: ACCOUNT.into(),
            appid: APPID,
        };
        let notes = self.dir.join("what 1.1.1 complains about.txt");
        let mut program = Program::start(&self.home, &notes)?;
        program.tell(&Order { game, scope: self.scope.clone(), act })?;
        let mut talk = Talk { link, said, here };
        while let Some(line) = program.says.next() {
            let answer = self.answer(serde_json::from_str(&line?)?, &mut talk)?;
            program.tell(&answer)?;
        }
        let status = program.child.wait()?;
        if !status.success() {
            said.borrow_mut().panicked = Some(format!("1.1.1: {}", std::fs::read_to_string(&notes)?.trim()));
        }
        Ok(())
    }

    fn answer(&self, says: Says, talk: &mut Talk) -> Result<Hears> {
        let Talk { link, said, here } = talk;
        let done = |done: Result<()>| heard(done.map(|()| Hears::Done));
        let answer = match says {
            Says::Check => done(link.check()),
            Says::List(dir) => heard(link.list(&dir).map(|files| Hears::Files(files.into_iter().map(file).collect()))),
            Says::Read(path) => heard(link.read(&path).map(|bytes| Hears::Text(bytes.map(|bytes| String::from_utf8(bytes).expect("text"))))),
            Says::Get(path, to) => done(link.download(&path, &to)),
            Says::Write(path, text) => done(link.write(&path, text.as_bytes())),
            Says::Put(path, from) => done(link.upload(&path, &from)),
            Says::Remove(path) => done(link.remove(&path)),
            says => {
                let mut said = said.borrow_mut();
                match says {
                    Says::SteamBefore => said.steam = self.steam_at_launch(),
                    Says::SteamAfter => self.steam_at_exit(),
                    Says::SteamCloud(on) => steam_switch(&self.dir.join("Steam"), on),
                    Says::Asks(shown, took, before) => {
                        let mine = if before { here.clone() } else { self.read() };
                        let took = took.map(|takes| if takes == Takes::Cloud { Side::Cloud } else { Side::Own });
                        said.asked.push(Asked { mine, shown, took, done: None, before });
                    }
                    Says::Did(outcome) => {
                        if let Some(asked) = said.asked.last_mut() {
                            asked.done = Some(Came::deserialize(outcome)?);
                        }
                    }
                    Says::Looks => *here = self.read(),
                    Says::Page(page) => {
                        let page: StatusReport = serde_json::from_value(page)?;
                        *self.page.lock().unwrap() = Some((here.clone(), page.clone()));
                        said.page = Some(page);
                    }
                    Says::Restores(save) => said.restored = Some(save),
                    Says::Came(outcome) => said.outcome = Some(Came::deserialize(outcome)?),
                    Says::Idle => said.idle = true,
                    Says::Failed(e) => said.error = Some(e),
                    asks => unreachable!("{asks:?} is asked of the cloud"),
                }
                Hears::Done
            }
        };
        Ok(answer)
    }
}

fn idle(said: &RefCell<Said>) -> Option<Result<()>> {
    said.borrow_mut().idle = true;
    Some(Ok(()))
}

fn file(entry: Entry) -> File {
    let Entry { name, is_dir, size, tag, modified } = entry;
    File { name, is_dir, size, tag, modified: modified.map(|at| at.to_rfc3339()) }
}
