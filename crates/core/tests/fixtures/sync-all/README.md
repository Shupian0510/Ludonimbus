# Scenarios of 「全部同步」

`scenarios.json` is one set of starting points and expected results for
「全部同步」, shared by every place that offers it. Each scenario is set up
from scratch for each run, and each run must come to the same results:

- the core's batch ([`sync::batch`](../../../src/sync/batch.rs)) called
  directly, for every scope;
- the local API (`POST /v1/sync-all`, the Decky panel) served by a host with
  a window and by one without, for the scenarios over the whole library: the
  API has no other scope;
- the desktop app's commands, once they run the same batch (roadmap B3).

The runner is in [`sync_all.rs`](../../sync_all.rs) (`shared_scenarios`).
Nothing here is real: a temporary data folder, a made-up Steam folder and a
local folder as the cloud.

## A game

| Field | Meaning |
|---|---|
| `key` | The game's key. |
| `kind` | `own` (added by the user, the default), `backup` (installed by Steam, Steam Cloud keeps its saves) or `managed` (installed by Steam, Steam Cloud off). |
| `backup` | `false`: auto-sync off, which for a Steam game means 「不备份」. Turned off once its saves are set up, so a game that was uploaded before keeps that version. Default `true`. |
| `saves` | Its saves before the run, see below. |
| `running`, `busy` | The program says it is being played, or synced by it already. |
| `broken` | The cloud refuses to store its files: its upload fails. |
| `absent` | Not in the library at all (a card of saves that are only in the cloud). |
| `expect` | What came of it, see below. |
| `versions`, `waiting` | Afterwards, with the cloud back: its versions in the cloud, and the ones waiting on this device (default 0). |

The saves here are never changed by 「全部同步」: every run checks that too.

`saves`: `new` (saves here, nothing in the cloud), `synced` (uploaded once,
not changed since), `changed` (uploaded once, changed here since), `newer`
(uploaded once, then another device uploaded a newer version), `both` (as
`newer`, and changed here too), `waiting` (uploaded once, changed while the
cloud couldn't be reached: the new version waits in the queue).

`expect`: `uploaded`, `unchanged`, `queued` (waits in the queue), `choose`
(the user chooses: newer saves in the cloud, or a conflict), `failed`,
`skipped:<why>` (left as it was when it was its turn: `running`, `busy`,
`notBackedUp`, `notHere`), `out:<why>` (left out from the start:
`notBackedUp`, `notHere`, `itself`) and `untouched` (not in the scope).

`count` is how many games it goes through, what the panel is told when it
starts (`games`): not how many go up.

What went up of each game (`uploaded` in the core's report) is the version
it says was uploaded, and nothing for the others: none of these scenarios
sends only part of what waits in a game's queue. Those cases have tests of
their own: in the runner's file, in sync_versions.rs (a line another device
set, then the sync on it doesn't go) and in sync_incomplete.rs (a version set
aside).
