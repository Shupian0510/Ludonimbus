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

A full-screen game library for the controller alone, on handhelds and on PCs connected to a TV. Opened in SteamOS Game Mode, DroidDeck (not its desktop mode) or the Xbox full screen experience, Ludonimbus starts in it; Settings → Big screen mode can make it Always open the big screen, or Never. Touch and the mouse work too: tap a section at the top, Back or the menu button at the top right, and a button hint at the bottom does what its button does.

| Button | What it does |
|---|---|
| D-pad / left stick | Move |
| A | Open, choose |
| B | Back |
| LB / RB | The sections at the top: game library, save conversion, achievements & screenshots, add games, settings |
| X | Game library: filter & sort (all, favorites, collections, platforms; played last, name, play time), managing collections; game page: options |
| Y | Game library: search (with the big screen's own keyboard); game page: sync |
| Start | Menu: the sections, switch to the desktop view |
| Right stick | Scroll |

Button glyphs follow the controller (Xbox, PlayStation, Nintendo or Steam Deck); you can choose them in the big screen's settings, where the interface sounds can be turned off too.

![A game's page in big screen mode](/screenshots/en/handheld-game.png)

### The first time

A handheld opens straight into the big screen, so the big screen has its own getting started guide, all with the controller:

1. **Connect a cloud**: the same clouds as on the desktop. Nutstore, WebDAV and S3 are filled in with the big screen's own keyboard (Nutstore's step has a QR code that opens the page for an app password on your phone); Google Drive shows a code on screen to enter at google.com/device on your phone (when this build has the TV app built in; otherwise a browser opens); Quark and Baidu Netdisk open a sign-in window to scan with the phone app; a local folder is one kept in sync, or any folder picked with the big screen's own file browser (an SD card too). Or not now.
2. **A first game**: with an empty cloud, pick one of this device's games, look at the saves found and back them up; with games in the cloud already, tick the ones you play here too, and their progress comes down from the cloud.
3. **Set up this device**: its name, Ludonimbus in the Steam library (to open it from Game Mode); on Linux the Decky plugin and the background service too.

The guide can be skipped at any point (Y skips a step, B on the first page skips it all) and opened again under the big screen's Settings → About → "Open the getting started guide again"; while no cloud is connected, the library starts with a "Connect a cloud" row.

- **Game library**: the highlighted game is shown large at the top, its art behind; a row of the games played last follows. Press X and choose "Collections" to rename, add or remove [collections](../games/organize.md#manage) and choose which show in the library and in Steam (also in Settings, under Steam).
- **Game page**: Play, Sync, achievements & screenshots and game settings on the left, the details on the right (last sync, play time, saves here, achievements, devices, online auto-sync, Steam). X opens the options: favorite, add to a collection, a named backup, Add to Steam or Steam auto-sync, online auto-sync, misdetected, stop managing. Game settings finds the game's location automatically or picks its program with the file browser.
- **Save conversion**: the same games as the desktop's [save conversion](../sync/convert.md); pick which version's saves go into which, see how the files match before they're written, and undo a recent conversion.
- **Achievements & shots**: LT / RT switch between achievement progress and screenshots; A opens the game or shows a screenshot large. Each game's own achievements and screenshots are on its page.
- **Add games**: games found on this device that aren't in the library, the ones downloaded through Steam too; A ticks, X ticks everything, Y adds them together. Games whose saves aren't known yet are listed separately: A finds them, with the likely place already ticked, and Y adds the game; you can also choose the folder, play and find them, or look up another name. "Add an emulator…" takes the emulator's program or its folder (a portable one too) and lists all its games; "Scan a folder…" finds the games in a folder (an SD card, a games folder, one game's own), or takes a game's program. Folders are picked with the big screen's own file browser: A opens (or picks a program), X chooses the folder shown, LB goes up, Y shows hidden folders, and the top row has the home folder, the drives and SD cards.
- **Updates**: after it opens, it looks for a new version of Ludonimbus, and on Linux of its Decky plugin. If there is one, it asks once and shows what is new: A updates and opens Ludonimbus again when it's done; B is for later, and a dot stays at Settings.
- **Settings**: one list in groups, the highlighted setting explained large on the right. Connect or change the cloud, rename this device with the on-screen keyboard, pause auto-sync, your other devices, Xbox and Epic accounts, language, cloud update notifications, backing up while playing (Linux), recently deleted, when to use the big screen, button style and sounds, add to Steam, the Decky plugin and the background service (Linux), Switch connections and pairing, check for updates (at the top when there is one), the Discord community (scan the code to join on your phone), report a problem, open the guide again.
- **A game's page**: achievement progress, which devices have it, the online auto-sync switch.
- **Play**: on a game's page. Games added to Steam start through Steam; the others start through Ludonimbus's launcher, which syncs before and after while auto-sync is on.

- **Game library**: the saves of all your games with their sync status, including the ones that are only in the cloud: open one and press "Restore to this device"; with the game found here it uses this device's program, otherwise it adds the saves alone, then takes the progress from the cloud.
- **Game page**: when it last synced, "Sync", and the same [list of saves](../sync/versions.md) as on the desktop: pick one, A for "Restore", X for "Cross-platform…". A replacement can be undone.
- **Conflicts**: choose "Use cloud saves" or "Use this PC's saves" right there.
- The saves of versions that don't sync with this one, and of devices with their sync off, are in the list too: A for "Use this save", X for "Cross-platform…".
- **Who it syncs with**: at the top of "Game settings", one row per device or version. The joined ones sync one progress; press A to turn one on or off, the same as in the ["Sync" row](../sync/game-versions.md#sync-row) on the desktop.
- **Game files**: back up and restore. Where this device doesn't know where they go yet, a folder is picked with the file browser; files that weren't uploaded back then are picked there one by one too.

Changing the save location of a game already in the library is still done in the desktop view; the big screen's settings page and menu have "Switch to the desktop view".

### Opening it

- Settings → "Big screen & Switch" → "Open big screen mode".
- **From the Steam library**: click "Add to Steam" in Settings → "Big screen & Switch", and Ludonimbus appears in your Steam library as a non-Steam game (Steam has to be restarted). Started from Big Picture or Game Mode, it opens big screen mode.
- **From the Xbox app** (Windows handhelds): "My Library → Add game", pick `ludonimbus-app.exe` in Ludonimbus's install folder and set the launch argument to `--handheld`.

::: tip
Games started from the Xbox app don't go through Steam, so their saves are only uploaded after the game exits, by Ludonimbus in the tray. To also pull the newest saves before playing, start the game from Steam.
:::

## Steam Deck

For installing on a Deck and the Decky plugin in Game Mode, see [Linux and Steam Deck](./linux.md).
