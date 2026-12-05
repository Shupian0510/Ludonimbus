# PC games (Ludusavi)

Save locations for regular PC games come from [Ludusavi](https://github.com/mtkennerly/ludusavi)'s database (sourced from PCGamingWiki), which covers thousands of games. The Ludonimbus installer includes Ludusavi's official program.

## How to add them

- **Scan**: "Add game → Scan folders" uses Ludusavi to find every game that already has saves on this PC (source "Saves found"); it takes about half a minute. For games found by their saves, Ludonimbus also looks for the game program in the install folders of Epic, GOG, Xbox, EA, Ubisoft and others, and in common game folders. See [Add games from this PC](../games/scan.md).
- **Look up by name**: for games the scan didn't find or that have no saves on this PC yet, use [Add manually](../games/manual.md) and search the Ludusavi database by the game's English name in the [save finder](../games/save-finder.md). The first search downloads the database, so give it a moment.
- Games that aren't in the database: use the [save finder](../games/save-finder.md) to pick from common locations, "play and find", or choose the save folder yourself.

## Store games

| Store | Notes |
|---|---|
| Epic, GOG | "Add game → Game platforms" lists the games they installed |
| Xbox app (PC Game Pass) | Can be added to Steam and started through `gamelaunchhelper.exe` in the game folder; see [Add to Steam](../steam/add-to-steam.md#xbox) |
| Steam store games | Games installed in Steam that Steam Cloud already syncs are listed apart; you normally don't need to add them |

## When the database's locations are wrong

Write the right save locations in the game's Settings tab: once you write some, only those are synced. To keep the database's locations as well, keep a `{ludusavi}` line; see [Writing save locations](../reference/settings.md#ludusavi-line). Reporting it in Ludonimbus, or correcting it on PCGamingWiki, fixes it for everyone.

## Not supported

- Games that keep their saves **in the registry** can't be synced yet (the scan lists them separately as "Saves in the registry").
- Ludonimbus only syncs save files, never the games themselves.

## Ludusavi not found

If Settings → About → Ludusavi says "Not found", only adding PC games from Ludusavi's database is affected; emulators and recomps work as usual. Reinstalling Ludonimbus fixes it.
