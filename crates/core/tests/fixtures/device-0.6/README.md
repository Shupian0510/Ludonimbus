# A device as Ludonimbus 0.6.2 left it

What a device keeps of its own after 0.6.2 was used on it for a while, made
by the released 0.6.2 code, not by hand: its data folder (`home/`), the
folders of its games (`pc-a/`) and the cloud it synced with (`cloud/`,
layout 1). It is the input of `tests/device_upgrade.rs`: what a later
Ludonimbus makes of a device that is upgraded. The user's settings, where
each game stood and the versions still waiting to be uploaded must all be
there afterwards, the waiting versions under the ids they had.

**Never edit these files.** They are what a real user's device looks like;
a test that needs something else builds it in the test.

## What is in it

| Path | What it covers |
|---|---|
| `home/config.json` | Every setting 0.6.2 has, changed from its default: Steam folder and account, how many versions are kept, network timeout, the previous cloud, language, the first-run guide, screenshots. Four games: `test-game` (launch arguments, working folder, game folder, an excluded folder, a program to wait for, an extra root, upload when the game exits, a library group), `duel-game`, `ludusavi-game` (a title in Ludusavi's database and a save location of the user's own), `off-game` (sync turned off, a Steam shortcut with what it launched before) |
| `home/state.json` | `duel-game`: an open conflict with PC-B's version. `test-game`: three versions waiting, the last of them the one the device counts as synced |
| `home/pending/test-game/` | The three versions made while the cloud was away: two after playing, one backed up by hand with a note ("before the boss") |
| `home/local-backups/duel-game/` | The copy of this device's side of the conflict |
| `pc-a/` | The games' folders: the saves as they were last played (`test-game/save/cache` is excluded from sync) |
| `cloud/` | What PC-A and PC-B uploaded: `duel-game` d1 by PC-A, d2-b by PC-B, PC-A's d2-a as `conflict-keep`; `test-game` t1 |

`expected.json` is what 0.6.2 itself said when the sample was made: the
versions waiting (id, parent, trigger, note, content hash and the text of
each file), where each game stood, the versions in the cloud, and the
text of every save file.

## How it was made

`make_sample.rs` is the generator. It is not compiled here (it uses the
0.6.2 API); to run it again, on Linux:

```
git worktree add ../ludonimbus-0.6.2 v0.6.2
cp crates/core/tests/fixtures/device-0.6/make_sample.rs ../ludonimbus-0.6.2/crates/core/tests/
cd ../ludonimbus-0.6.2
sudo mkdir /lnfix && sudo chown "$USER" /lnfix
LN_SAMPLE_ROOT=/lnfix cargo test -p ludonimbus-core --test make_sample -- --ignored
```

`LN_SAMPLE_ROOT` must be a short neutral folder: its path ends up in the
configuration and in the snapshots, and nothing personal may be committed.
The tests put the sample in a folder of their own and replace that path in
`config.json`; the paths in the snapshots only say where the files were.

The run writes `home-PC-A/`, `home-PC-B/`, `pc-a/`, `pc-b/`, `cloud/` and
`expected.json`. The sample keeps `cloud/`, `pc-a/`, `expected.json`, and
of `home-PC-A/` the files a later version reads: `config.json`,
`state.json`, `pending/` and `local-backups/`, as `home/`. Logs and PC-B
(only there to make the conflict) are left out. Ids and times differ on
every run, so a new run replaces the whole sample.

## What it doesn't cover

- 1.0.x: `device-1.1/` covers the configuration version 1.0 and 1.1 share.
- A device on Windows or on a Steam Deck: these files were made on Linux.
  `../cloud-0.6/` is a cloud made on Windows.
- Real Steam, Ludusavi or emulator installs, and real users' data.
