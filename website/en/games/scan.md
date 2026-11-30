# Add games from this PC

"Games" in the sidebar lists the games on this PC:

- **Managed**: games handed to Ludonimbus. Their saves are backed up and synced by themselves. Each row has the auto-sync switch, a Steam column ("Added", "Needs a fix", or a button to add the game to Steam) and the artwork.
- **Not managed**: games found on this PC and not handed to Ludonimbus yet. Their saves aren't backed up. Click "Manage" on a row to add the game.

Under the two tabs are **categories**: the game platforms first (Steam, Xbox, Epic Games…), then emulators, recomps and PC games; click one to see only those. With Steam picked, a row on top has "Back up all" and "Back up Steam games installed from now on", see [Games Steam installed](../steam/steam-cloud.md); with another category picked under "Not managed", the table head has "Manage all", which adds every game of the category whose saves are known.

A game the Games page doesn't list is found through "Add game" at the top right. It has three tabs:

| Tab | What it does |
|---|---|
| Game platforms | Where Steam, Xbox, Epic, GOG, EA, Ubisoft, Rockstar, Amazon and Battle.net are and how many games they installed; a platform that wasn't found can be scanned for or chosen by hand |
| Scan folders | Games no platform installed: non-Steam games in Steam, emulators and their games, recomps, and games Ludusavi found saves for on this PC |
| Add manually | Choose a game's program, a game inside an emulator or just its saves yourself, see [Add manually](./manual.md) |

Games you add show up in the "Save library".

## Game platforms {#platforms}

![Add game → Game platforms](/screenshots/en/add-game-platforms.png)

The row at the top lists every game platform. The ones found on this PC show how many games they installed; the ones not found have a dashed outline.

**A platform found**: where its program is, how many games it installed and how many are managed, and the names of those games. "See them on the Games page" opens the Games page on that category, where you manage them; games Steam installed are set to "Don't back up", "Back up" or "Sync" there, see [Games Steam installed](../steam/steam-cloud.md).

**A platform not found** says "… wasn't found", with two ways to find it:

- **Scan for it**: looks in the folders the platform usually uses on each drive, such as `Epic Games`, `GOG Games`, `EA Games`, `XboxGames` and `Amazon Games\Library`. A folder with games it installed is remembered and read from then on.
- **Choose manually…**: pick the folder it installs games to (or one game's own folder). This is how games left on another drive after reinstalling Windows come back.

Ludonimbus tells a game's folder by what the platform leaves in it: Epic's `.egstore`, GOG's `goggame-*.info`, EA's `__Installer`, Amazon's `fuel.json`, Battle.net's `.build.info`, the Xbox app's `Content\MicrosoftGame.config`. Ubisoft and Rockstar leave nothing, so in a folder chosen for them each subfolder with a game program counts as a game.

A platform that was found can also get another folder ("Add a folder…") or be scanned for again. The chosen folders are listed under its program; ✕ stops reading one. The same is in Settings → Steam → "Other game platforms". Steam's own folder is Settings → Steam → "Steam folder", and it can be changed here too.

## Scan folders {#scan}

![Add game → Scan folders](/screenshots/en/add-game-scan.png)

Without choosing a folder first, this tab lists:

| Source | What it is |
|---|---|
| Steam shortcut | Non-Steam games you added to Steam |
| RecompLauncher | Recompiled games installed with [RecompLauncher](https://recomplauncher.com/) |
| Saves in an emulator | Games with saves inside an emulator, listed one by one; no Steam shortcut needed first. See [Emulators](../supported/emulators.md) |
| Saves found | PC games in the Ludusavi database that already have saves on this PC. This step takes about half a minute |
| Folder | Games found in a folder you chose with "Scan folder…", see [Scan a folder](./scan-folder.md) |

A game found through several sources is listed once. Games installed by a platform aren't on this tab: they are on the Games page, by platform.

### How results are grouped

- **Ready to add**: the save location is already known (a built-in rule or the Ludusavi database). You can "Select all".
- **Need a save location**: Ludonimbus doesn't know where these games keep their saves yet. Click "Find the saves…" and tick them among the suggestions of the [save finder](./save-finder.md).
- **Already synced by Steam Cloud**: usually no need to add them; tick them if you want a cross-platform backup.
- **Saves in the registry**: games that store saves in the Windows registry, which isn't supported yet.
- **Saves only, game not installed**: the game was uninstalled and only its saves are left. You can still add it to back the saves up to the cloud; once it's installed again, choose its program on the game page.
- **Already added**: already managed.

Each game shows a few labels:

| Label | Meaning |
|---|---|
| Recognized: … | Matched by a built-in rule, for example an emulator or a recompiled game |
| Ludusavi knows the saves | The save location comes from the Ludusavi database |
| Found where it's installed (Epic…) | For a game found by its saves: its program was found in this platform's install folder |
| Installed in Steam | Steam has this game installed |
| Very large saves; may include caches | The saves are over 200 MB. Click "View" to see what's inside |

"N save files on this PC" are the saves on this PC right now. Games marked "The game's program wasn't found (maybe uninstalled)" can still be added: the saves sync all the same, and you can set the game location on the game page later.

With many games, use the box at the top to filter by name.

### Adding

Tick the games you want and click "Add to the save library" at the bottom.

If the games you just added aren't in Steam yet, a notice at the top offers "Add to Steam…". Once in Steam, starting them from Steam syncs their saves automatically. See [Add to Steam](../steam/add-to-steam.md).

For games already in Steam, turn on "Steam auto-sync" on the Settings tab of the game page afterwards, see [Steam auto-sync](../steam/auto-sync.md).

## Games already in your cloud

Games another device uploaded that this PC doesn't have yet aren't added here: they are the grey "Only in the cloud" cards in the save library. Open one and choose "Restore from cloud…", see [Multiple devices](../sync/devices.md).

## My game isn't listed

- A platform such as Epic or GOG installed the game, but the platform wasn't found or the game is on another drive: pick the platform on the "Game platforms" tab and use "Scan for it" or "Choose manually…".
- The game is in another folder: click "Scan folder…" on the "Scan folders" tab.
- The game has no saves yet: Ludusavi only finds games that already have saves. Play a bit first, or use [Add manually](./manual.md).
- Nothing works: use [Add manually](./manual.md) together with "Play and find" in the [save finder](./save-finder.md).
