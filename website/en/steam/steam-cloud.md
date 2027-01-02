# Games Steam installed

Games you bought on Steam can be handed to Ludonimbus too: to keep a second copy of what Steam Cloud syncs, with history, or to let Ludonimbus do the syncing so the Steam version syncs one progress with other versions and other devices.

## Three choices

Every game Steam installed has three choices, named the same everywhere:

| Choice | What Ludonimbus does | Good for |
|---|---|---|
| **Don't back up** | Leaves the game alone; Steam Cloud keeps syncing | Games that need no save history |
| **Back up** | Steam Cloud keeps syncing. Ludonimbus keeps a history after the game exits and **never writes into the game's saves** | Save history and going back to an earlier save, with everything else unchanged |
| **Sync** | Ludonimbus syncs instead of Steam Cloud: the newest saves come down before a Steam launch and go up after | Syncing with the Xbox version, another store's version or a device on another account, or letting [one device play its own game](../sync/devices.md#independent) |

Games without Steam Cloud have two: "Leave" and "Sync". With "Sync", Ludonimbus syncs them like non-Steam games.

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
- A newer save in the cloud isn't written into the game: Steam Cloud brings the progress over.
- You can still click "Restore" yourself to go back to a save. The confirmation adds one line: next time Steam Cloud syncs it may ask which saves to keep. **Pick this PC's.**

## Don't back up

Steam Cloud keeps syncing, and Ludonimbus neither backs up nor syncs the game's saves. What was backed up before stays in the cloud: the game is marked "Not backed up" in the game library, opening it shows the earlier saves, and "Back up again" sets it back to "Back up".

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

::: warning Steam Cloud has to stay off
Two services syncing the same game overwrite each other. Ludonimbus looks at the switch again before every sync: if Steam Cloud was turned back on, the game is only backed up, you're told, and nothing is written into the game.
:::

### When it can't be told whether Steam Cloud is still off {#unsure}

Sometimes it can't be told whether this switch is on or off: the drive with Steam isn't connected, say, or Steam is just writing its settings files. The "Steam Cloud saves" panel on the game's page then says "It can't be told…", with the reason. Your choice stays "Sync", but for the time being saves are **only uploaded**:

- After you play, new saves go up as usual.
- Newer saves from other devices stay in the cloud and aren't written into this device by themselves; the tray app tells you about them once. To use them, click "Sync" on the game's page.
- When you start the game from Steam and the cloud has newer saves, or some saves are missing here, you're asked first which ones to use this time.

Ludonimbus doesn't turn Steam Cloud on or off because of this. Once it can be told, everything goes on as usual by itself.

Steam games you add meanwhile are added as "Back up". When it turns out that one has no Steam Cloud, or has it off, its "Steam Cloud saves" panel says that it is only backed up: choose "Sync" to sync it between devices.

| The reason given | What to do |
|---|---|
| Steam isn't found on this device | Connect the drive with Steam. If Steam was installed elsewhere, choose "Steam folder" again in Settings → Steam |
| The Steam found here has no settings of this account | Look at "Steam folder" in Settings → Steam. If it is right, sign in to Steam with this account once, then quit Steam completely |
| Steam's settings can't be read just now | That is mostly over in a moment. If it stays like this, quit Steam completely once |
| Steam's settings files aren't up to date | Connect the [Steam plugin](./status-in-steam.md), or quit Steam completely once |

If this device won't have Steam again and the game should sync as usual: click "Stop managing" on the game's page (its saves stay here and in the cloud), then add it back with ["Add game → Add manually"](../games/manual.md) by picking its program. From then on it syncs like a non-Steam game; if the saves on the two sides differ, the first sync asks which to keep.

### Leaving Steam's launch options alone

Games with anti-cheat or their own launcher may not start through Ludonimbus. Tick "Don't change Steam's launch options" in the dialog: the tray app then syncs in the background (down while the game isn't running, up after it exits). The saves aren't sure to be the newest before a launch; if both sides end up with new progress, you choose, as in a [conflict](../sync/conflicts.md).

### Syncing all of them

"More → Sync all backed-up games…" at the right of the row above the Steam list (in Add game and in Settings) switches every "Back up" game to "Sync" at once. Without the plugin, turn Steam Cloud off for all games first: in Steam, Settings → Cloud → turn off "Enable Steam Cloud". With the plugin, Ludonimbus turns it off game by game and that main switch stays as it is. Games Steam hadn't finished syncing are skipped and stay backed up.

## Going back to Back up

Set the choice from "Sync" back to "Back up": the launch options go back to what they were, and Ludonimbus only keeps a history. With the plugin, Steam Cloud is turned on again for the game; without it, turn Steam Cloud back on for the game in Steam yourself. If Steam asks which saves to keep, **pick this PC's**.

Before uninstalling Ludonimbus, set every synced game back to "Back up".

## When it needs repair

"Repair" in the "Steam Cloud saves" panel means the launch options in Steam were cleared or changed, or Ludonimbus moved, so the game no longer syncs before launch. Click it to put them back.

## Playing in several places

- **One Steam account, several devices**: choose "Sync" on each, and continue as with any other game.
- **The Steam version and the Xbox or another store's version**: choose "Sync" for the Steam version here first, then turn the other version on in the "Sync" row on the game's page, see [Several versions of one game](../sync/game-versions.md).
- **One account, several people playing their own game**: choose "Sync" on each person's device, then turn off this device's switch in the "Sync" row on the game's page, see [Multiple devices](../sync/devices.md#independent).
