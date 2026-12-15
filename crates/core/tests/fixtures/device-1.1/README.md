# A device as Ludonimbus 1.1.1 left it

What a device keeps of its own after 1.1.1 was used on it for a while, made
by the released 1.1.1 code, not by hand: its data folder (`home/`), the
folders of its games (`pc-a/`) and the cloud it synced with (`cloud/`,
layout 2). It is the input of `tests/device_upgrade.rs`: what a later
Ludonimbus makes of a device that is upgraded. The user's settings, where
each game stood and the versions still waiting to be uploaded must all be
there afterwards, the waiting versions under the ids they had.

**Never edit these files.** They are what a real user's device looks like;
a test that needs something else builds it in the test.

## What is in it

| Path | What it covers |
|---|---|
| `home/config.json` | Every setting 1.1.1 has, changed from its default (configuration version 2, as 1.0 and 1.1 write it). Five games: `test-game` (renamed, launch arguments, working folder, game folder, an excluded folder, a program to wait for, an extra root, upload when the game exits, a library group, the platform that installed it, the artwork's game, playtime corrections, a save line declined), `duel-game`, `ludusavi-game` (a title in Ludusavi's database, the locations worked out from it and a save location of the user's own), `off-game` (sync turned off, a Steam shortcut with what it launched before), `steam-game` (installed by Steam, Steam Cloud keeps its saves) |
| `home/config.last.json` | The copy 1.1.1 keeps beside it |
| `home/state.json` | `duel-game`: an open conflict with PC-B's version. `test-game`: three versions waiting, the last of them the one the device counts as synced. The cloud's layout as last seen |
| `home/lines/` | The save lines as this device last read them, and the version each game is based on |
| `home/pending/test-game/` | The three versions made while the cloud was away: two after playing, one backed up by hand with a note ("before the boss") |
| `home/local-backups/duel-game/` | The copy of this device's side of the conflict |
| `pc-a/` | The games' folders: the saves as they were last played (`test-game/save/cache` is excluded from sync) |
| `cloud/` | What PC-A and PC-B uploaded: `duel-game` d1 by PC-A, d2-b by PC-B, PC-A's d2-a as `conflict-keep`; `test-game` t1, kept with a note ("keep this") |

`expected.json` is what 1.1.1 itself said when the sample was made: the
versions waiting (id, parent, trigger, note, content hash and the text of
each file), where each game stood, the versions in the cloud, and the
text of every save file.

## How it was made

`make_sample.rs` is the generator. It is not compiled here (it uses the
1.1.1 API); to run it again, on Linux:

```
git worktree add ../ludonimbus-1.1.1 v1.1.1
cp crates/core/tests/fixtures/device-1.1/make_sample.rs ../ludonimbus-1.1.1/crates/core/tests/
cd ../ludonimbus-1.1.1
sudo mkdir /lnfix && sudo chown "$USER" /lnfix
LN_SAMPLE_ROOT=/lnfix cargo test -p ludonimbus-core --test make_sample -- --ignored
```

`LN_SAMPLE_ROOT` must be a short neutral folder: its path ends up in the
configuration and in the snapshots, and nothing personal may be committed.
The tests put the sample in a folder of their own and replace that path in
`config.json` and `config.last.json`; the paths in the snapshots only say
where the files were.

The run writes `home-PC-A/`, `home-PC-B/`, `pc-a/`, `pc-b/`, `cloud/` and
`expected.json`. The sample keeps `cloud/`, `pc-a/`, `expected.json`, and
of `home-PC-A/` the files a later version reads: `config.json`,
`config.last.json`, `state.json`, `lines/`, `pending/` and
`local-backups/`, as `home/`. Logs, lock files and PC-B (only there to make
the conflict) are left out. Ids and times differ on every run, so a new run
replaces the whole sample.

## What 1.1.1 does with what 1.2 adds

`older_device_writes.rs` runs with the 1.1.1 code like the generator (copy
it next to it, then `cargo test -p ludonimbus-core --test
older_device_writes`). A device on 1.2 adds sync choices (`sync`) and
saves converted by hand (`converted`) to a game's record; the 1.1.1 device
then writes the record again three times (a favourite, online auto-sync,
an upload) and both are still there as 1.2 wrote them. It needs no files
of the sample.

## What it doesn't cover

- 1.0.x itself: its configuration has the same version as 1.1's.
- A device on Windows or on a Steam Deck: these files were made on Linux.
- Save lines of a device's own, versions of one game on two platforms,
  and Switch games: none of these is in the sample.
- Real Steam, Ludusavi or emulator installs, and real users' data.
