//! One game's save line, opened for a sync ([`Session`]), and the steps a
//! sync is made of: upload the saves here ([`Session::push`]), keep them
//! beside the history before they are replaced ([`Session::protect`]),
//! replace them with a version from the cloud ([`Session::pull`]), write
//! back the files that are missing among them ([`Session::bring_back`]), or
//! note a conflict for the user ([`Session::conflict`]). Which step is taken
//! is up to the caller: a sync (`run`), or what the user does with versions
//! and save lines.

use super::carry::{carrying_from, known_base, lowercase, what_is_not_here, with_carried};
use super::gate::{Gate, GaveUp, Phase, Watched};
use super::incomplete::{incomplete_error, keep_local_copy, note_missing};
use super::own::{self, Settled};
use super::publish::{flush, flush_ready, publish_aside, ready_to_write, May};
use super::queue::{make_aside, queue_aside, sent_from_here, stage_local, with_queue, Played, Shot};
use super::watched::{local_in, steams};
use super::{base_manifest, holding, local_of, log, must_wait, note_replaced, note_synced, remember_base, Ctx, Outcome};
use crate::cloud::decide::{self, Action, Base, Local, Own, WhoChanged};
use crate::cloud::known::Known;
use crate::cloud::line::LineView;
use crate::cloud::lineage::There;
use crate::cloud::saves;
use crate::cloud::v2::{self, IndexEntry, Manifest, Origin};
use crate::cloud::{packs, Cloud, OpenLine};
use crate::config::GameEntry;
use crate::moment;
use crate::paths;
use crate::snapshot::{self, FileEntry, LocalState, SnapshotMeta, SnapshotSummary, Trigger};
use crate::state::{self, ConflictInfo, GameState};
use crate::vv::{self, Vv};
use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// What the user is asked in a conflict ([`Action::Conflict`]).
pub(super) struct Question {
    /// The cloud's version shown against the saves here ([`super::offered`],
    /// as `check` shows it).
    pub(super) about: Option<String>,
    pub(super) candidates: Vec<String>,
    pub(super) local_is_candidate: bool,
    /// [`decide::older_app`].
    pub(super) older_app: Option<String>,
    /// [`decide::who_changed`].
    pub(super) who_changed: WhoChanged,
}

/// One game's save line, opened for a sync.
pub(super) struct Session<'a> {
    ctx: &'a Ctx,
    cloud: &'a Cloud,
    /// After a restore of the line's newest version noted folders here
    /// ([`crate::placement`]), the game with them: what this session
    /// uploads next keeps the line's paths.
    game: Cow<'a, GameEntry>,
    pub(super) line: OpenLine,
    /// Whoever waits for this sync, and whether they still do.
    pub(super) gate: Gate,
    /// What came of [`Session::prepare`], for the next [`Session::push`].
    prepared: Option<Result<()>>,
    /// Saves were given up here that another device may have and the line
    /// doesn't ([`Session::put_away`]).
    gave_up: Option<GivenUp>,
}

/// Saves that were given up here.
struct GivenUp {
    /// What holds them still waits in the queue.
    waits: bool,
}

impl<'a> Session<'a> {
    /// Not while syncing is paused ([`crate::pause`]): everything that opens
    /// a session reads or writes the cloud for the game.
    pub(super) fn open(ctx: &'a Ctx, cloud: &'a Cloud, game: &'a GameEntry) -> Result<Session<'a>> {
        crate::pause::check()?;
        Session::over(ctx, cloud, game, cloud.open(&game.key)?)
    }

    /// [`Session::open`] with the game's line as the caller just read it.
    pub(super) fn over(ctx: &'a Ctx, cloud: &'a Cloud, game: &'a GameEntry, line: OpenLine) -> Result<Session<'a>> {
        crate::pause::check()?;
        Ok(Session { ctx, cloud, game: Cow::Borrowed(game), line, gate: Gate::default(), prepared: None, gave_up: None })
    }

    fn key(&self) -> &str {
        &self.game.key
    }

    /// The saves here as the line compares them ([`super::carry::local_here`]).
    pub(super) fn local(&self) -> Result<LocalState> {
        self.compared(snapshot::local_state(&self.game)?)
    }

    /// The same, for `saves` that were read already.
    pub(super) fn compared(&self, saves: LocalState) -> Result<LocalState> {
        with_carried(Some(self.cloud), &self.game, Some((&self.line.place, &self.line.view)), true, saves)
    }

    /// The saves here, about to take the place of the newest version `shown`
    /// (the user chose them over it): the files this device doesn't hold
    /// (another platform's, those a restore left out here, those of the
    /// version it was at that are missing here) go along from that one, where it
    /// has them newer than the one this device was at ([`what_is_not_here`]).
    /// The user chose the saves that are here; what isn't here stays as the line
    /// has it now. Files of `shown` that this device never had are not among
    /// them: the saves chosen are without them.
    pub(super) fn over_shown(&self, mut local: LocalState, shown: &str) -> Result<LocalState> {
        if crate::join::by_rule(&self.game).is_none() && local.left_out.is_empty() && local.unseen.is_empty() {
            return Ok(local);
        }
        let Some(head) = self.line.view.get(shown) else { return Ok(local) };
        // What a converted save has no place for is that version's, too.
        if crate::converted::onto(self.cloud, &self.game, &self.line.place, &self.line.view, &head.id)? {
            let LocalState { files, entries, hash, total_size, roots, .. } = snapshot::local_state(&self.game)?;
            local = LocalState { files, entries, hash, total_size, roots, ..local };
        }
        let view = &self.line.view;
        let read = |id: &str| saves::manifest(self.cloud.files(), &self.line.place, view, id);
        let mut manifest = read(&head.id)?;
        let (left_out, unseen) = (local.left_out.clone(), local.unseen.clone());
        let st = state::game(self.key());
        let at = match known_base(self.key(), &st) {
            None => st.last_synced_id.as_ref().filter(|id| view.get(id).is_some()).map(|id| read(id)).transpose()?,
            kept => kept,
        };
        // 0.6 had one version after the other, and no new one may point into its files.
        if let Some(at) = at.filter(|at| at.v >= v2::LAYOUT && manifest.v >= v2::LAYOUT) {
            let back = std::iter::successors(view.get(&at.id), |s| view.get(s.parent.as_deref()?)).take(view.snapshots.len());
            let both = back.into_iter().find(|s| !s.is_side() && view.has(&head.id, &Base::of(s, view))).map(|s| read(&s.id)).transpose()?;
            manifest = what_is_not_here(&self.game, &at, manifest, both.as_ref(), &[&left_out[..], &unseen[..]].concat());
        }
        if !unseen.is_empty() {
            // Nor what another device put since into a folder that isn't
            // there: this device doesn't say that it was deleted.
            local.unread = snapshot::not_there(&self.game, &local);
        }
        // In place of what went along before.
        carrying_from(Some(self.cloud), &self.game, Some((&self.line.place, &self.line.view)), &manifest, &left_out, &unseen, true, local)
    }

    fn summary(&self, id: &str) -> Option<SnapshotSummary> {
        let i = self.line.view.snapshots.iter().position(|s| s.id == id)?;
        Some(SnapshotSummary::of(&self.line.view.snapshots[i], self.line.view.heads.contains(&i)))
    }

    /// Get the cloud ready for a version ([`ready_to_write`]) ahead of the
    /// next [`Session::push`], which does it itself otherwise, once the saves
    /// are packed. For a caller that has something to check right before the
    /// upload: `push` then only packs the saves and sends them.
    ///
    /// One lost request is no reason to let the version wait: what fails is
    /// tried once more, when `may` still allows it (what that fails with ends
    /// this). If it fails again, `push` leaves its version in the queue.
    pub(super) fn prepare(&mut self, may: &dyn Fn() -> Result<()>) -> Result<()> {
        let mut ready = ready_to_write(self.cloud, &mut self.line, Some(&*self.game));
        if let Err(e) = &ready {
            log(format!("{}: getting the cloud ready failed, trying again: {e:#}", self.key()));
            may()?;
            ready = ready_to_write(self.cloud, &mut self.line, Some(&*self.game));
        }
        self.prepared = Some(ready);
        Ok(())
    }

    /// Queue a snapshot of the saves here ([`stage_local`]).
    fn stage(&self, local: &LocalState, shot: Shot) -> Result<Manifest> {
        stage_local(self.ctx, &self.game, &self.line.place, &self.line.view, local, &self.based(local, shot))
    }

    /// `shot`, built on what the saves here can take from.
    fn based(&self, local: &LocalState, mut shot: Shot) -> Shot {
        if shot.base.is_none() && !shot.side {
            shot.base = base_manifest(self.key(), &state::game(self.key()), local.total_size);
        }
        // Nothing is taken from a version that misses a pack, nor from one
        // of this line that left it (let go because it missed one, or
        // deleted): what it took from others may be gone too. A version of
        // the line the game came from (choosing another line) is fine.
        let gone = |b: &Manifest| match self.line.view.get(&b.id) {
            Some(e) => e.is_incomplete(),
            None => b.line == self.line.place.line,
        };
        if shot.base.as_ref().is_some_and(gone) {
            shot.base = None;
        }
        shot
    }

    /// Queue a snapshot of the saves here and upload it. Uploading waits
    /// for later when the cloud can't be reached, and before playing when
    /// the cloud would have to be upgraded first: that can take a while,
    /// and nothing is lost by doing it after the game.
    pub(super) fn push(&mut self, local: &LocalState, shot: Shot, launching: bool) -> Result<Outcome> {
        let id = self.stage(local, shot)?.id;
        if launching && self.cloud.is_legacy().unwrap_or(false) {
            let reason = crate::tr!("云端要先升级到新的格式，这一局结束后再上传", "The cloud has to be upgraded first; this is uploaded after the game");
            log(format!("{}: queued {id} (the cloud is upgraded after playing)", self.key()));
            return Ok(Outcome::Queued { id, reason });
        }
        // Nobody waits any more: it waits in the queue, as one made offline.
        if self.gate.given_up() {
            log(format!("{}: queued {id} (not waited for)", self.key()));
            return Ok(Outcome::Queued { id, reason: GaveUp.to_string() });
        }
        self.gate.set_phase(Phase::Uploading);
        let (game, files) = (Some(&*self.game), Some(local.pack_files()));
        let sent = match self.prepared.take() {
            Some(ready) => ready.and_then(|_| flush_ready(self.cloud, &mut self.line, game, files)),
            None => flush(self.cloud, &mut self.line, game, files),
        };
        match sent {
            Ok(_) => Ok(Outcome::Uploaded { id }),
            Err(e) if must_wait(&e) => {
                log(format!("{}: queued {id} ({e:#})", self.key()));
                Ok(Outcome::Queued { id, reason: format!("{e:#}") })
            }
            Err(e) => Err(e),
        }
    }

    /// Upload a snapshot of the saves here, for work that needs it in the
    /// cloud and that the user may call off: `may` is asked before anything
    /// is sent, and again right before the snapshot goes up. What waited
    /// has gone first ([`super::versions`]). The snapshot is made aside, not in the queue, and nothing
    /// notes it until it is in the cloud: when `may` or anything else ends
    /// this, or the program, it was never made, and nothing of it is sent
    /// later. Except for one that has to be finished, as its manifest may be
    /// in the cloud, or that is worth finishing, as some of its packs are and
    /// `may` still says yes: that one waits in the queue.
    pub(super) fn push_while(&mut self, local: &LocalState, shot: Shot, may: May) -> Result<Outcome> {
        may()?;
        ready_to_write(self.cloud, &mut self.line, Some(&*self.game))?;
        let work = saves::Workspace::new(&paths::staging_dir())?;
        let dir = work.path();
        let shot = self.based(local, shot);
        let mut manifest = make_aside(self.ctx, &self.game, &self.line.place, &self.line.view, local, &shot, dir)?;
        let key = self.key().to_string();
        // Its count is this device's before anything of it goes up: never
        // given to other saves, whatever happens next. Noting that may wait
        // for another program, so `may` is asked after it, and nothing that
        // waits comes between that and the upload. The count is given back
        // only while this call knows that its manifest never went up (by
        // what it saw itself, not by a file another program could move).
        let count = manifest.vv.get(&manifest.device_id);
        let (had, shown) = (std::cell::Cell::new(None), std::cell::Cell::new(false));
        let go = || {
            state::update_game(&key, |g| {
                had.set(Some((g.counter, g.published)));
                g.use_count(count);
            })?;
            may()
        };
        match publish_aside(self.cloud, &mut self.line, &mut manifest, dir, local.pack_files(), &go, &shown) {
            Ok(()) => {
                sent_from_here(&key, &manifest, &local.left_out)?;
                Ok(Outcome::Uploaded { id: manifest.id })
            }
            Err(e) => {
                let shown = shown.get() || saves::was_shown(dir, &manifest.id);
                if shown || (saves::partly_sent(dir, &manifest) && may().is_ok()) {
                    match queue_aside(&key, dir, &manifest, &local.left_out) {
                        Ok(()) => log(format!("{key}: {} waits to be finished ({e:#})", manifest.id)),
                        Err(q) => log(format!("{key}: {} couldn't be put in the queue: {q:#}", manifest.id)),
                    }
                } else if let Some(had) = had.get() {
                    let _ = state::update_game(&key, |g| {
                        if g.counter == count {
                            (g.counter, g.published) = had;
                        }
                    });
                }
                Err(e)
            }
        }
    }

    /// Save the saves here beside the history, unless the cloud already has
    /// the same content. Always a complete copy, and one stays on this
    /// device too. Returns the version that holds them (none when there are
    /// no saves here). A version marked as missing a pack holds nothing:
    /// with the same content in one of those, the saves here still go up.
    pub(super) fn protect(&mut self, local: &LocalState, trigger: Trigger) -> Result<Option<String>> {
        if local.is_empty() {
            return Ok(None);
        }
        if let Some(same) = self.line.view.snapshots.iter().find(|s| s.content_hash == local.hash && !s.is_incomplete()) {
            return Ok(Some(same.id.clone()));
        }
        let shot = Shot { parent: state::game(self.key()).base().map(|b| b.id), trigger: Some(trigger), side: true, ..Shot::default() };
        let manifest = stage_local(self.ctx, &self.game, &self.line.place, &self.line.view, local, &shot)?;
        keep_local_copy(self.key(), &manifest)?;
        // Nobody waits any more: it waits in the queue.
        if self.gate.given_up() {
            return Ok(Some(manifest.id));
        }
        self.gate.set_phase(Phase::Uploading);
        match flush(self.cloud, &mut self.line, Some(&*self.game), Some(local.pack_files())) {
            Ok(_) => {
                log(format!("{}: protected local saves as {} ({})", self.key(), manifest.id, manifest.trigger));
                Ok(Some(manifest.id))
            }
            // It waits in the queue.
            Err(e) if must_wait(&e) => Ok(Some(manifest.id)),
            Err(e) => Err(e),
        }
    }

    /// Before others take the place of the saves here: keep them beside the
    /// history ([`Session::protect`]). Returns the version that holds them, and
    /// what they had in them, as far as it is known ([`decide::in_these`]): what
    /// takes their place has it in it, or the user gives it up for that.
    ///
    /// Where another device may have them and the line doesn't
    /// ([`decide::are_unheard_of`]), they are counted
    /// ([`GameState::count_given_up`]), for that device to see in whatever is
    /// made here from now on.
    pub(super) fn put_away(&mut self, local: &LocalState) -> Result<(Option<String>, Known)> {
        let st = state::game(self.key());
        let was = local_in(self.ctx.device().0, &self.game, local, &st, &self.line.view);
        let mut had = decide::in_these(&was, &self.line.view);
        let back = self.protect(local, Trigger::PreRestore)?;
        if decide::are_unheard_of(&was, steams(&self.game, &st), &self.line.view) {
            let (own, last) = (self.ctx.device().0, self.last_count());
            let (n, waits) = state::update_game(self.key(), |g| (g.count_given_up(last), back.as_ref().is_some_and(|id| g.pending.contains(id))))?;
            had.add(own, n, n);
            self.gave_up = Some(GivenUp { waits });
        }
        Ok((back, had))
    }

    /// The highest count of this device in the line.
    fn last_count(&self) -> u64 {
        vv::max_count(self.line.view.snapshots.iter().map(|s| &s.vv), self.ctx.device().0)
    }

    /// Replace the saves here with version `id`. Once the waiting is given
    /// up ([`Gate`]) the saves stay as they are, however far the download
    /// got. `why`: what makes that right, where these are progress of this device's
    /// own ([`own`]).
    pub(super) fn pull(&mut self, local: &LocalState, id: &str, why: Settled) -> Result<Outcome> {
        let target = self.line.view.get(id).cloned().ok_or_else(|| anyhow!(crate::tr!("云端找不到这个版本", "This version wasn't found in the cloud")))?;
        if !target.unsupported().is_empty() {
            bail!(crate::tr!(
                "这个版本是更新版本的 Ludonimbus 存的，这台设备上的 Ludonimbus 需要先更新",
                "This version was saved by a newer Ludonimbus. Update Ludonimbus on this device first"
            ));
        }
        if target.is_incomplete() {
            bail!(incomplete_error());
        }
        let manifest = saves::manifest(self.cloud.files(), &self.line.place, &self.line.view, id)?;
        let meta = SnapshotMeta::of(&manifest, self.key(), None);
        let all = meta.files.clone();
        // Another version's saves can't be used as they are.
        let kind = crate::otherversion::kind_of_line(&self.ctx.cfg, &self.line.place);
        crate::otherversion::fits(&self.game, kind.as_deref(), &all.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), local)?;
        // A version that shares the line through bindings needs a folder
        // for every file; one that shares another platform's line through a
        // rule gets the files its bindings name, the rest are that
        // platform's.
        crate::join::no_place(&self.game, &all)?;
        let wanted = crate::join::held(&self.game, &all);
        // Where its files go on this device, before anything is fetched or
        // kept: when the user has to say, nothing happens until they did.
        // Folders worked out for the line's newest version are kept, since
        // the next versions have its paths; an older one's serve this
        // restore only.
        let keep_places = self.line.view.head_entries().any(|h| h.id == id);
        let placed = match crate::placement::place(&self.game, &wanted, keep_places) {
            Ok(placed) => placed,
            Err(e) => {
                if let Some(p) = crate::placement::place_needed(&e) {
                    let unplaced = state::Unplaced {
                        folder: p.folder.clone(),
                        there: snapshot::path_there(&meta.roots, &p.folder),
                        device: target.device_name.clone(),
                        files: p.files,
                    };
                    let _ = state::update_game(self.key(), |g| g.unplaced = Some(unplaced));
                }
                return Err(e);
            }
        };
        self.gate.check()?;
        let (back, replaced) = self.put_away(local)?;
        self.gate.check()?;
        let game = placed.clone().unwrap_or_else(|| self.game.clone().into_owned());
        let how = snapshot::Restore { scanned: meta.scanned.as_ref(), keep_places, only_missing: false };
        // The files of it that are not among the saves here: not written,
        // and part of what this device is at all the same.
        let left_out = self.fetch_and_write(&manifest, &wanted, &how, &game)?;
        if let Some(placed) = placed.filter(|_| keep_places) {
            self.game = Cow::Owned(placed);
        }
        if state::game(self.key()).unplaced.is_some() {
            let _ = state::update_game(self.key(), |g| g.unplaced = None);
        }
        let mut at = Base::of(&target, &self.line.view);
        at.knows.join(&replaced);
        state::update_game(self.key(), |g| {
            let came = g.came.settled(why);
            note_synced(g, &at, &target.device_name, self.ctx.device().0, &left_out, came);
            // These don't go on from what was played here last.
            g.past = There::default();
        })?;
        remember_base(self.key(), Some(&manifest));
        note_replaced(self.key(), back, id, &target.device_name);
        if !left_out.is_empty() {
            log(format!("{}: {} file(s) of {id} are not among the saves here; a version made here takes them over as they are", self.key(), left_out.len()));
        }
        log(format!("{}: pulled {id} from {}: {}", self.key(), target.device_name, why.why()));
        Ok(Outcome::Pulled { id: id.to_string(), device: target.device_name.clone(), created_at: target.created_at })
    }

    /// Download `wanted`, the files of the version `manifest` this device
    /// has a place for, and write them into the saves of `game`
    /// ([`snapshot::apply_dir`], whose result this is). Nothing is written
    /// once the waiting is given up ([`Gate`]). A version that turns out to
    /// miss a pack is marked.
    fn fetch_and_write(&mut self, manifest: &Manifest, wanted: &[FileEntry], how: &snapshot::Restore, game: &GameEntry) -> Result<Vec<String>> {
        let only: Option<Vec<String>> = (wanted.len() != manifest.files.len()).then(|| wanted.iter().map(|f| f.path.clone()).collect());
        let mut packs: BTreeMap<String, u64> = BTreeMap::new();
        for f in manifest.files.iter().filter(|f| only.as_ref().is_none_or(|o| o.contains(&f.path))) {
            *packs.entry(f.pack.clone().unwrap_or_else(|| manifest.id.clone())).or_default() += f.size;
        }
        self.gate.set_phase(Phase::Downloading { done: 0, total: packs.values().sum() });
        let store = Watched { inner: self.cloud.files(), gate: &self.gate, packs };
        let work = paths::staging_dir().join(format!("pull-{}", manifest.id));
        let _ = moment::remove_dir_all(&work);
        let files = work.join("files");
        let result = saves::fetch(&store, &self.line.place, &self.line.view, manifest, only.as_deref(), &files, &work.join("packs"))
            // Whoever waited may have stopped while it downloaded.
            .and_then(|_| if self.gate.start_applying() { Ok(()) } else { Err(GaveUp.into()) })
            .and_then(|_| snapshot::apply_dir(&files, wanted, how, game));
        let _ = moment::remove_dir_all(&work);
        if let Some(missing) = result.as_ref().err().and_then(packs::missing_pack) {
            let pack = missing.pack.clone();
            note_missing(self.cloud, &self.line.place, &mut self.line.cache, Some(&mut self.line.view), &manifest.id, &pack);
            self.line.remember();
        }
        result
    }

    /// Write the files back that are missing here
    /// ([`LocalState::unseen`]), as the version this device is at has them:
    /// those that can be ([`snapshot::can_come_back`]). Nothing that is here
    /// is replaced. Returns how many there were.
    pub(super) fn bring_back(&mut self, local: &LocalState) -> Result<usize> {
        let back = lowercase(&snapshot::can_come_back(&self.game, local));
        let st = state::game(self.key());
        let Some(id) = st.last_synced_id.as_deref().filter(|_| !back.is_empty()) else { return Ok(0) };
        let manifest = match known_base(self.key(), &st) {
            Some(m) => m,
            None => saves::manifest(self.cloud.files(), &self.line.place, &self.line.view, id)?,
        };
        let mut wanted = SnapshotMeta::of(&manifest, self.key(), None).files;
        wanted.retain(|f| back.contains(&f.path.to_lowercase()));
        self.gate.check()?;
        let game = self.game.clone().into_owned();
        let how = snapshot::Restore { only_missing: true, ..Default::default() };
        self.fetch_and_write(&manifest, &wanted, &how, &game)?;
        log(format!("{}: wrote back {} file(s) of {id} that were missing here", self.key(), wanted.len()));
        Ok(wanted.len())
    }

    /// [`Session::pull`] as a sync nobody chose for does it: a version that
    /// turns out to miss a pack is marked, and the decision is made again
    /// without it. That may be another version to pull (an older complete
    /// one this device doesn't have yet); anything else waits for the next
    /// sync, and the saves here stay as they are. So they do when they would have
    /// to be asked about after all ([`own::may_go`]). `seen`: the line as they were
    /// compared with it.
    pub(super) fn pull_or_hold(&mut self, local: &LocalState, id: &str, loc: &Local, seen: &LineView) -> Result<Outcome> {
        let mut id = id.to_string();
        let mut seen = Cow::Borrowed(seen);
        let mut tried: Vec<String> = Vec::new();
        loop {
            let Some(why) = own::may_go(loc, &id, &seen) else { return Ok(Outcome::UpToDate) };
            match self.pull(local, &id, why) {
                Err(e) if packs::missing_pack(&e).is_some() && tried.len() < 3 => {
                    log(format!("{}: {id} can't be fetched ({e:#}); the saves here stay", self.key()));
                    tried.push(id.clone());
                    seen = Cow::Owned(with_queue(&self.line.view, &self.line.place, self.key(), Some(&*self.game), self.ctx.device().0)?);
                    match holding(decide::decide(loc, &seen), loc, &seen) {
                        Action::Pull { id: next } if !tried.contains(&next) => id = next,
                        _ if local.is_empty() => return Ok(Outcome::NothingToSave),
                        _ => return Ok(Outcome::UpToDate),
                    }
                }
                other => return other,
            }
        }
    }

    /// The user keeps the saves here (`loc`), which nobody saw coming to be what
    /// a newest version of `seen` is: what was here in between counts as given up,
    /// as in [`Session::adopt`].
    pub(super) fn count_in_between(&self, loc: &Local, seen: &LineView) -> Result<()> {
        let Some(head) = decide::mine(loc, seen).filter(|_| matches!(loc.own, None | Some(Own::Unseen))) else { return Ok(()) };
        let last = self.last_count();
        state::update_game(self.key(), |g| {
            if g.base().is_some_and(|was| was.content_hash != head.content_hash && !seen.has(&head.id, &was)) {
                g.count_given_up(last);
            }
        })
    }

    /// The saves here (`local`) are version `head` of `seen` already: this
    /// device is at that one now. Nothing is transferred.
    ///
    /// They got here without Ludonimbus. Where they don't go on from what this
    /// device was at, somebody went back to them, or chose them, and there may
    /// have been others in between that no program saw. Those count as given up
    /// ([`GameState::count_given_up`]).
    /// `loc`: the saves here as they were compared.
    pub(super) fn adopt(&self, local: &LocalState, loc: &Local, head: &IndexEntry, seen: &LineView) -> Result<()> {
        self.adopt_while(local, loc, head, seen, &|_| true)
    }

    /// [`Session::adopt`], unless what this device noted of the game isn't as it
    /// has to be any more by then (`still`).
    pub(super) fn adopt_while(&self, local: &LocalState, loc: &Local, head: &IndexEntry, seen: &LineView, still: &dyn Fn(&GameState) -> bool) -> Result<()> {
        let (device, last) = (self.ctx.device().0, self.last_count());
        let adopted = state::update_game(self.key(), |g| {
            if !still(g) {
                return false;
            }
            if g.base().is_some_and(|was| was.content_hash != local.hash && !seen.has(&head.id, &was)) {
                g.count_given_up(last);
            }
            // With what goes along they are that version: the files of it that
            // are not among them are the same ones.
            let came = own::once_taken_for(g, loc, &seen.usable(), self.game.backup_only());
            note_synced(g, &Base::of(head, seen), &head.device_name, device, &local.left_out, came);
            true
        })?;
        if !adopted {
            return Ok(());
        }
        // Its manifest isn't on this device. The next upload of a large save
        // sends only what changed since with it, and a version made while the
        // cloud can't be reached takes the files from it that are not here.
        let wanted = local.total_size > packs::Policy::default().full_below || !local.left_out.is_empty() || !local.unseen.is_empty();
        let manifest = match wanted {
            true => saves::manifest(self.cloud.files(), &self.line.place, &self.line.view, &head.id).ok(),
            false => None,
        };
        remember_base(self.key(), manifest.as_ref());
        Ok(())
    }

    /// After [`Session::pull`] of a version that is not the one newest
    /// version: upload the saves as they are now on top of every head, so
    /// the line has one newest version again and it is this one. Before
    /// playing (`launching`) a cloud that needs upgrading first gets the
    /// version after the game, as with any upload then.
    pub(super) fn make_current(&mut self, from: &str, trigger: Trigger, launching: bool) -> Result<Option<Outcome>> {
        if self.line.view.head().is_some_and(|h| h.id == from) && !self.has_to_say_so(from, &self.line.view) {
            return Ok(None);
        }
        let local = self.local()?;
        let loc = local_of(&local, &state::game(self.key()));
        let push = decide::settle(&loc, &self.line.view);
        self.push_copy(from, &local, push, trigger, launching)
    }

    /// Whether `id` has to be made newest once more although it is that, for
    /// the others to hear that the user took it over saves the line doesn't
    /// have:
    ///
    /// - It is a copy, and the device those are from, which is at the one it was
    ///   made of, takes it for the same ([`decide::went_on_from`]). One that is
    ///   at `id` itself goes on from that in any case.
    /// - Those saves still wait here. By the time they go up that device may have
    ///   put them on top of `id`, and this one would take them back unasked.
    fn has_to_say_so(&self, id: &str, line: &LineView) -> bool {
        self.gave_up.as_ref().is_some_and(|given_up| given_up.waits || decide::is_a_copy(id, line))
    }

    /// After the user took version `id` over the saves that were here
    /// (`was`), and [`Session::pull`] brought it: when those stand for a
    /// newest version themselves ([`decide::mine`]), `id` becomes the newest
    /// over that one too, so that the other devices aren't asked the same
    /// again. Any other newest version stays one: the user didn't see it. That
    /// goes for the one this device was at as well when no saves were here: what
    /// the user saw is that there are none. So it does when the others have to
    /// hear of the saves given up ([`Session::has_to_say_so`]).
    ///
    /// `view`: the line as it was compared, with what waits here. A choice
    /// before this one may wait, too, and what the user gave up then isn't to
    /// come back when both are uploaded.
    pub(super) fn settle_on(&mut self, id: &str, was: &Local, view: &LineView, over: &[Vv], launching: bool) -> Result<Option<Outcome>> {
        let stands_for = |line: &LineView| decide::mine(was, line).map(|h| h.id.clone());
        // One that misses a pack isn't asked about, but counts again as soon
        // as somebody puts that back.
        let mine = stands_for(&view.usable()).or_else(|| stands_for(view)).filter(|mine| mine != id);
        let Some(mine) = mine.or_else(|| self.has_to_say_so(id, view).then(|| id.to_string())) else { return Ok(None) };
        let local = self.local()?;
        let loc = local_of(&local, &state::game(self.key()));
        let mut push = decide::over(&loc, view, &mine);
        if let Action::Push { bases, .. } = &mut push {
            bases.extend(over.iter().cloned());
        }
        self.push_copy(id, &local, push, Trigger::Restore, launching)
    }

    /// Upload the saves here, a copy of version `from`, as `push` says.
    fn push_copy(&mut self, from: &str, local: &LocalState, push: Action, trigger: Trigger, launching: bool) -> Result<Option<Outcome>> {
        let Action::Push { bases, knows, .. } = push else { return Ok(None) };
        let origin = Origin {
            game: self.line.place.game.clone(),
            line: self.line.place.line.clone(),
            snapshot: from.to_string(),
            how: "restore".to_string(),
            extra: v2::Extra::new(),
        };
        // As far as the version it is a copy of was played.
        let played = Played::Was(self.line.view.get(from).and_then(|e| e.playtime()));
        let shot = Shot { bases, knows, parent: Some(from.to_string()), trigger: Some(trigger), origin: Some(origin), played, ..Shot::default() };
        let outcome = self.push(local, shot, launching)?;
        if let Outcome::Uploaded { id } | Outcome::Queued { id, .. } = &outcome {
            let _ = state::update_game(self.key(), |g| {
                if let Some(r) = g.replaced.as_mut().filter(|r| r.now == from) {
                    r.now = id.clone();
                }
            });
        }
        Ok(Some(outcome))
    }

    /// The saves here and the line went apart: note what the user has to
    /// choose between, for whoever shows it.
    pub(super) fn conflict(&mut self, local: &LocalState, question: Question, trigger: Trigger) -> Result<Outcome> {
        let Question { about, candidates, local_is_candidate, older_app, who_changed } = question;
        // After playing, make sure the new local saves reach the cloud right
        // away even though the user still has to choose.
        if local_is_candidate && matches!(trigger, Trigger::AutoExit | Trigger::Passive) {
            self.protect(local, Trigger::ConflictKeep)?;
        }
        let newest = about
            .as_ref()
            .or(candidates.last())
            .and_then(|id| self.summary(id))
            .ok_or_else(|| anyhow!(crate::tr!("云端找不到这个版本", "This version wasn't found in the cloud")))?;
        state::update_game(self.key(), |g| {
            g.conflict = Some(ConflictInfo {
                cloud_id: newest.id.clone(),
                cloud_device: newest.device_name.clone(),
                cloud_created_at: newest.created_at,
                local_hash: local.hash.clone(),
                detected_at: Utc::now(),
                candidates,
                local_is_candidate,
                who_changed,
            });
        })?;
        log(format!("{}: conflict with {} from {}", self.key(), newest.id, newest.device_name));
        Ok(Outcome::Conflict {
            local_files: local.files.len(),
            local_size: local.total_size,
            local_hash: local.hash.clone(),
            local_at: local.modified(),
            cloud: newest,
            older_app,
            who_changed,
        })
    }
}
