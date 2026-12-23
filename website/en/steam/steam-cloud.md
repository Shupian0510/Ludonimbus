# Games Steam installed

Games you bought on Steam can be handed to Ludonimbus too: to keep a second copy of what Steam Cloud syncs, with history, or to let Ludonimbus do the syncing so the Steam version syncs one progress with other versions and other devices.

## Three choices

Every game Steam installed has three choices, named the same everywhere:

| Choice | What Ludonimbus does | Good for |
|---|---|---|
| **Don't back up** | Leaves the game alone; Steam Cloud keeps syncing | Games that need no save history |
| **Back up** | Steam Cloud keeps syncing. Ludonimbus keeps a history after the game exits and **never writes into the game's saves** | Save history and going back to an earlier save, with everything else unchanged |
| **Sync** | Ludonimbus syncs instead of Steam Cloud: the newest saves come down before a Steam launch and go up after | Syncing with the Xbox version, another store's version or a device on another account, or letting [one device play its own game](../sync/devices.md#independent) |

Games without Steam Cloud have two: "Leave" and "Sync". With "Sync", Ludonimbus syncs them like non-Steam games. The same goes for a game whose Steam Cloud you had turned off in Steam before adding it, if Steam never synced it on this device.

## Where to choose

- **When adding: "Add game → Game platforms → Steam"** lists every game Steam installed. The ones not added yet are added one by one with "Add", or ticked and added with "Add as Back up / Sync" at the bottom. Back up is the default; with Sync, the games Steam Cloud keeps go on to the confirmation described under "Sync" below.
- **Once added**: change it on the game page's Steam card; Settings → Steam → "Steam games" → "Choose…" lists every Steam game, a row each, with the three choices to switch right there. Picking Steam under "Platform ▾" in the game library shows only them.
- **"Choose…" under Settings → Steam → "Steam games"**: one list of every game Steam installed, added or not.
- **The game page**: for a game Steam installed, the "Steam Cloud saves" card under the action bar has the same three choices.

Ludonimbus never adds Steam's games by itself: only when you pick them here, turn on "Back up Steam games installed from now on", or tick "Back up the saves of Steam games too" in the first-run guide.

![Add game → Game platforms: games Steam installed](/screenshots/en/add-game-platforms.png)

Above the list there is also:

- **Back up all**: adds every game not added yet, set to "Back up". Steam Cloud keeps syncing, and Ludonimbus keeps its own copies.
- **Back up Steam games installed from now on**: games you install in Steam later are added and backed up by themselves. The ones installed now are yours to choose.

"Back up" carries no risk: Ludonimbus reads and never writes.

## Back up

- After the game exits, Ludonimbus saves a copy, which appears on the [Saves tab](../sync/versions.md).
- A newer save in the cloud isn't written into the game: Steam Cloud brings the progress over. While [nothing syncs it](#who-syncs), open the game's page and click "Sync" to get it.
- You can still click "Restore" yourself to go back to a save. The confirmation adds one line: next time Steam Cloud syncs it may ask which saves to keep. **Pick this PC's.**

## Don't back up

Syncing is left to Steam Cloud, and Ludonimbus neither backs up nor syncs the game's saves. While its Steam Cloud is off, nothing syncs it, and the game page [says so](#who-syncs). What was backed up before stays in the cloud: the game is marked "Not backed up" in the game library, opening it shows the earlier saves, and "Back up again" sets it back to "Back up".

## Sync {#take-over}

Choosing "Sync" opens the dialog "Sync … with Ludonimbus".

**With the [Steam plugin](./status-in-steam.md)**, Ludonimbus turns off "Keep games saves in the Steam Cloud" for this game through the plugin and sets its launch options, without restarting Steam.

**Without the plugin**, the dialog has two checks, ticked by themselves when they hold:

1. **Steam has finished syncing it with its cloud.** Until then, this device may not have the newest saves. Open Steam and let it finish; start the game once and quit if needed.
2. **Steam Cloud is off for this game.** In Steam: Properties → General → turn off "Keep games saves in the Steam Cloud" ("Open properties" in the dialog goes straight there). Ludonimbus doesn't change this switch for you. Steam may note the change a little later, or when it quits.

Then click "Sync". Ludonimbus:

- first keeps the current saves in the cloud;
- changes the game's launch options in Steam so it starts through Ludonimbus, keeping your own launch options. Without the plugin, if Steam is running, it says "Steam needs to close for a moment": click "Close Steam and continue", and Steam reopens when the change is made.

From then on, starting the game from Steam works like [auto-sync for non-Steam games](./auto-sync.md): down before launch, up after exit.

If switching stops halfway (say you didn't close Steam when asked), Steam Cloud may already be off for the game while it isn't on "Sync" yet, and then nothing syncs it. The game page [says so](#who-syncs): choose "Sync" to go on, or click "Turn Steam Cloud on" (without the plugin, turn it on in the game's properties in Steam).

::: warning Steam Cloud has to stay off
Two services syncing the same game overwrite each other. Ludonimbus looks at the switch again before every sync: if Steam Cloud was turned back on, the game goes back to "Back up", you're told, and nothing is written into the game. While it can't be told whether it is still off, saves are [only uploaded](#who-syncs).
:::

### Leaving Steam's launch options alone

Games with anti-cheat or their own launcher may not start through Ludonimbus. Tick "Don't change Steam's launch options" in the dialog: the tray app then syncs in the background (down while the game isn't running, up after it exits). The saves aren't sure to be the newest before a launch; if both sides end up with new progress, you choose, as in a [conflict](../sync/conflicts.md).

### Syncing all of them

"More → Sync all backed-up games…" at the right of the row above the Steam list (in Add game and in Settings) switches every "Back up" game to "Sync" at once. Without the plugin, turn Steam Cloud off for all games first: in Steam, Settings → Cloud → turn off "Enable Steam Cloud". With the plugin, Ludonimbus turns it off game by game and that main switch stays as it is. Games Steam hadn't finished syncing are skipped and stay backed up.

## Going back to Back up

Going from "Sync" to "Back up" or "Don't back up" gives the game back to Steam Cloud first, and its launch options go back to what they were. With "Back up", Ludonimbus keeps a history.

- **With the plugin**, Steam Cloud is turned on again for the game in Steam. If that doesn't work, nothing changes and the game stays on "Sync": turn it on in Steam and try again.
- **Without the plugin**, turn Steam Cloud back on for the game in Steam yourself. Until you do, nothing syncs it, and the game page keeps saying so. Steam may note your change a little later, or when it quits; the page changes then.

If Steam asks which saves to keep, **pick this PC's**. If you cancel the confirmation, the game stays on "Sync". Games Steam installed have no separate "Auto-sync" switch: these three choices alone decide who syncs them.

"Stop managing" a game on "Sync" gives it back too. The confirmation says first what becomes of its Steam Cloud:

- With the plugin it is turned on again, and if Steam asks which saves to keep, **pick this PC's**; without it, you turn it on in Steam.
- If you turned it off yourself, or Steam Cloud is off for all games, Ludonimbus doesn't turn it on for you. Until it is on, nothing syncs the game.
- If it can't be told who turned it off (Steam's settings can't be read just now), it isn't turned on for you either, and you're asked to look in Steam.

Before uninstalling Ludonimbus, set every synced game back to "Back up".

## Who syncs it now {#who-syncs}

The top of the game page and the "Steam Cloud saves" panel say who really syncs the game now. When that isn't what you chose, the panel says why and what to do. In the lists of Steam games, the Steam Cloud mark changes color too, and pointing at it shows the same sentence.

| The game page says | What happened | What to do |
|---|---|---|
| **Nothing syncs it now** | Steam Cloud is off, and Ludonimbus doesn't sync the game either. For example, you turned its Steam Cloud off in Steam, haven't turned it on there yet after going back to "Back up", switching to "Sync" stopped halfway, or an older version didn't give it back to Steam Cloud | Turn its Steam Cloud on in Steam, or choose "Sync" |
| **It can't be told…** | Ludonimbus can't tell whether Steam Cloud is on or off, and says why in brackets: Steam's settings files aren't up to date (Steam writes them when it quits), Steam's settings can't be read just now, or Steam isn't found | It mostly can be told in a moment, or once you quit Steam completely. Until then, a game on "Sync" only uploads and doesn't download newer saves from other devices by itself. Choosing which saves to use, uploading, and changing to "Back up" or "Don't back up" work as usual |
| **Steam Cloud is on: changes to Back up at the next sync** | The game is on "Sync", but its Steam Cloud was turned on in Steam | To have Ludonimbus sync it, turn its Steam Cloud off in Steam first, then choose "Sync" |

In the first two cases, newer saves from other devices don't come here by themselves: the game library says which device has them, Ludonimbus tells you as well while it's in the tray, and you open the game's page and click "Sync".

Ludonimbus only tells you: it doesn't change Steam's settings or the saves by itself.

## When it needs repair

"Repair" in the "Steam Cloud saves" panel means the launch options in Steam were cleared or changed, or Ludonimbus moved, so the game no longer syncs before launch. Click it to put them back.

## Playing in several places

- **One Steam account, several devices**: choose "Sync" on each, and continue as with any other game.
- **The Steam version and the Xbox or another store's version**: choose "Sync" for the Steam version here first, then turn the other version on in the "Sync" row on the game's page, see [Several versions of one game](../sync/game-versions.md).
- **One account, several people playing their own game**: choose "Sync" on each person's device, then turn off this device's switch in the "Sync" row on the game's page, see [Multiple devices](../sync/devices.md#independent).
