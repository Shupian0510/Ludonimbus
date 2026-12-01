# Big screen mode (handhelds and TVs)

On handhelds such as the ROG Ally, Legion Go and Steam Deck, Ludonimbus has two things made for a controller: full-screen questions when a game starts, and a view you can use with the controller alone.

Both are set up in Settings → "Big screen & Switch".

## Questions when a game starts

Starting a game from Steam sometimes needs a choice from you, such as a [conflict](../sync/conflicts.md), or ["Play with this PC's saves"](../sync/how-it-works.md#waiting) while newer saves are downloading. On a handheld these questions are full-screen windows: press the matching controller button, or move with the d-pad and press A.

"Questions when a game starts" has three choices:

| Choice | Meaning |
|---|---|
| Automatic | Full-screen when the game starts from Steam Big Picture or Game Mode, ordinary dialogs otherwise |
| Always full screen | |
| Always system dialogs | |

## Big screen mode

A full-screen game library for the controller alone, on handhelds and on PCs connected to a TV. Opened in SteamOS Game Mode, DroidDeck or the Xbox full screen experience, Ludonimbus starts in it; Settings → Big screen mode can make it Always open the big screen, or Never.

| Button | What it does |
|---|---|
| D-pad / left stick | Move |
| A | Open, choose |
| B | Back |
| LB / RB | Game library: all games, favorites, collections, each platform |
| X | Game library: sort (played last, name, play time) |
| Y | Game library: search (with the big screen's own keyboard) |
| Start | Menu: game library, achievements & shots, add games, settings, switch to the desktop view |
| Right stick | Scroll |

Button glyphs follow the controller (Xbox, PlayStation, Nintendo or Steam Deck); you can choose them in the big screen's settings, where the interface sounds can be turned off too.

![A game's page in big screen mode](/screenshots/en/handheld-game.png)

- **Achievements & shots**: LB / RB switch between achievement progress and screenshots; A opens the game or shows a screenshot large.
- **Add games**: games found on this device that aren't in the library; A ticks, Y adds them together. Choosing programs and folders is done in the desktop view.
- **Settings**: rename this device with the on-screen keyboard, pause auto-sync, check for updates, button style and sounds.
- **A game's page**: achievement progress, which devices have it, the online auto-sync switch.
- **Play**: on a game's page. Games added to Steam start through Steam; the others start through Ludonimbus's launcher, which syncs before and after.

- **Game library**: the saves of all your games with their sync status, including the ones that are only in the cloud.
- **Game page**: when it last synced, "Sync", and the same [list of saves](../sync/versions.md) as on the desktop: pick one, A for "Restore", X for "Cross-platform…". A replacement can be undone.
- **Conflicts**: choose "Use cloud saves" or "Use this PC's saves" right there.
- The saves of the game's other versions, and of devices that keep their own, are in the list too: A for "Use here", X for "Cross-platform…".

Adding games, connecting a cloud and restoring cloud-only saves to this PC need typing and picking files, so they stay in the desktop view; the big screen's settings page has "Switch to the desktop view".

### Opening it

- Settings → "Big screen & Switch" → "Open big screen mode".
- **From the Steam library**: click "Add to Steam" in Settings → "Big screen & Switch", and Ludonimbus appears in your Steam library as a non-Steam game (Steam has to be restarted). Started from Big Picture or Game Mode, it opens big screen mode.
- **From the Xbox app** (Windows handhelds): "My Library → Add game", pick `ludonimbus-app.exe` in Ludonimbus's install folder and set the launch argument to `--handheld`.

::: tip
Games started from the Xbox app don't go through Steam, so their saves are only uploaded after the game exits, by Ludonimbus in the tray. To also pull the newest saves before playing, start the game from Steam.
:::

## Steam Deck

For installing on a Deck and the Decky plugin in Game Mode, see [Linux and Steam Deck](./linux.md).
