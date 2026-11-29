# Add games from this PC

"Games" in the sidebar lists the games on this PC:

- **Managed**: games handed to Ludonimbus. Their saves are backed up and synced by themselves. Each row has the auto-sync switch, a Steam column ("Added", "Needs a fix", or a button to add the game to Steam) and the artwork.
- **Not managed**: games found on this PC and not handed to Ludonimbus yet. Their saves aren't backed up. Click "Manage" on a row to add the game.

More games are under "Add game" at the top right. It has three tabs:

| Tab | What it lists |
|---|---|
| Game platforms | Games that Steam, Xbox, Epic, GOG, EA, Ubisoft, Rockstar, Amazon and Battle.net installed on this PC |
| Scan folders | Games no platform installed: non-Steam games in Steam, emulators and their games, recomps, and games Ludusavi found saves for on this PC |
| Add manually | Choose a game's program, a game inside an emulator or just its saves yourself, see [Add manually](./manual.md) |

Games you add show up in the "Save library".

## Game platforms {#platforms}

![Add game → Game platforms](/screenshots/en/add-game-platforms.png)

The row at the top lists the platforms found on this PC. Click one to see its games, then "Add" on a row. A row says so when the game's saves aren't known yet, or when there are no saves on this PC yet.

Games installed through Steam have no "Add": each one is set to "Don't back up", "Back up" or "Sync", see [Games Steam installed](../steam/steam-cloud.md).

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

A game found through several sources is listed once. Games installed by a platform aren't on this tab; a line at the top right takes you to "Game platforms".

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

- The game is in another folder: click "Scan folder…" on the "Scan folders" tab.
- The game has no saves yet: Ludusavi only finds games that already have saves. Play a bit first, or use [Add manually](./manual.md).
- Nothing works: use [Add manually](./manual.md) together with "Play and find" in the [save finder](./save-finder.md).
