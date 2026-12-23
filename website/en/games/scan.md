# Add games from this PC

The game library holds the games whose saves you hand to Ludonimbus. Games installed on this PC don't show up there by themselves, and neither do Steam's games: you pick them under "Add game" at the top right of the game library. "Add game" has three tabs:

| Tab | What it does |
|---|---|
| Platform games | The games Steam, Xbox, Epic, GOG, EA, Ubisoft, Rockstar, Amazon and Battle.net installed, listed by platform: added one by one, ticked and added together, or all at once; a platform that wasn't found can be scanned for or chosen by hand |
| Emulator games | The emulator first, then its games that have saves; each can get its game file, and they can go into Steam right after |
| Other games | Recomps, PC games of their own and games Ludusavi found saves for on this PC; or choose a game's program or folder, add saves alone, or scan a folder, see [Add manually](./manual.md) and [Scan a folder](./scan-folder.md) |

Right after a game is added, what's left to set for it follows, one button per row: where its saves are, Add to Steam, its cover; when the cloud already has this game, a "Cloud saves" row takes them, compares, or offers "Convert…" when they are another platform's (it opens [Save conversion](../sync/convert.md)). "Done" opens the game's page. Games you add show up in the game library.

## Platform games {#platforms}

![Add game → Platform games](/screenshots/en/add-game-platforms.png)

The row at the top lists every game platform. The ones found on this PC show how many games they installed; the ones not found have a dashed outline.

**A platform found** shows how many games it installed and how many are added, then the games, the ones still to add first:

- Click "Add" on a row to add that game, or tick several and click "Add N" at the bottom.
- "Add all (N)" adds every game of the platform whose saves are known. For Steam it is "Back up all", and "Back up Steam games installed from now on" next to it adds the games you install in Steam later by themselves, see [Games Steam installed](../steam/steam-cloud.md).
- With games ticked, the bottom row has what to set as they are added: for Steam's games, "Add as Back up / Sync" (Back up by default; with Sync, the games Steam Cloud keeps go on to the confirmation of handing them to Ludonimbus); for other platforms' games, "Add to Steam too", which adds them to Steam right after.
- A game whose saves aren't known yet can't be ticked: click "Find the saves…" and add it once the [save finder](./save-finder.md) has found them.
- The games added are dimmed, with how they are set now; "View" opens a game's page. When some are added, "See them in the library" at the top right opens the game library showing only that platform.

Where the platform is sits folded in a "Location" line; open it to change it (see below).

**A platform not found** says "… wasn't found", with two ways to find it:

- **Scan for it**: looks in the folders the platform usually uses on each drive, such as `Epic Games`, `GOG Games`, `EA Games`, `XboxGames` and `Amazon Games\Library`. A folder with games it installed is remembered and read from then on.
- **Choose manually…**: pick the folder it installs games to (or one game's own folder). This is how games left on another drive after reinstalling Windows come back.

Once found, the games there show up in the platform's list right away, ready to add.

Ludonimbus tells a game's folder by what the platform leaves in it: Epic's `.egstore`, GOG's `goggame-*.info`, EA's `__Installer`, Amazon's `fuel.json`, Battle.net's `.build.info`, the Xbox app's `Content\MicrosoftGame.config`. Ubisoft and Rockstar leave nothing, so in a folder chosen for them each subfolder with a game program counts as a game.

A platform that was found can also get another folder under "Location" ("Add a folder…"), or be scanned for again. The chosen folders are listed under its program; ✕ stops reading one. The same is in Settings → Steam → "Other game platforms". Steam's own folder is Settings → Steam → "Steam folder", and it can be changed here too.

## Other games and emulator games {#scan}

![Add game → Other games](/screenshots/en/add-game-scan.png)

Without choosing a folder first, the "Other games" and "Emulator games" tabs list:

| Source | What it is |
|---|---|
| Steam shortcut | Non-Steam games you added to Steam |
| RecompLauncher | Recompiled games installed with [RecompLauncher](https://recomplauncher.com/) |
| Saves in an emulator | Games with saves inside an emulator, listed one by one; no Steam shortcut needed first. See [Emulators](../supported/emulators.md) |
| Saves found | PC games in the Ludusavi database that already have saves on this PC. This step takes about half a minute |
| Folder | Games found in a folder you chose with "Scan folder…", see [Scan a folder](./scan-folder.md) |

A game found through several sources is listed once. Games installed by a platform are on the "Platform games" tab.

### How results are grouped

- **Ready to add**: the save location is already known (a built-in rule or the Ludusavi database). You can "Select all".
- **Need a save location**: Ludonimbus doesn't know where these games keep their saves yet. Click "Find the saves…" and tick them among the suggestions of the [save finder](./save-finder.md).
- **With Steam Cloud**: while Steam Cloud is on for them there is usually no need to add them; tick them if you want a cross-platform backup.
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

Tick the games you want and click "Add N" at the bottom.

If the games you just added aren't in Steam yet, a notice at the top offers "Add to Steam…". Once in Steam, starting them from Steam syncs their saves automatically. See [Add to Steam](../steam/add-to-steam.md).

For games already in Steam, turn on "Steam auto-sync" under the game page's action bar afterwards, see [Steam auto-sync](../steam/auto-sync.md).

## Games already in your cloud

Games another device uploaded aren't added here: they are the grey cards under "In the cloud" at the bottom of the game library. Click "Import" on one that is installed on this PC too; open one that isn't and choose "Restore from cloud". See [Multiple devices](../sync/devices.md).

## My game isn't listed

- A platform such as Epic or GOG installed the game, but the platform wasn't found or the game is on another drive: pick the platform on the "Platform games" tab and use "Scan for it" or "Choose manually…".
- The game is in another folder: click "Scan folder…" on the "Other games" tab.
- The game has no saves yet: Ludusavi only finds games that already have saves. Play a bit first, or use [Add manually](./manual.md).
- Nothing works: use [Add manually](./manual.md) together with "Play and find" in the [save finder](./save-finder.md).
