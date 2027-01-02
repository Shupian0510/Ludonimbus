# Save conversion

"Save conversion" in the sidebar uses one version's saves in another version of the same game. The usual case is saves from another store or the Switch going to the Steam version, which Steam Cloud then syncs as usual, with nothing for Ludonimbus to manage. **Neither version has to be in the library.**

![Save conversion](/screenshots/en/convert.png)

## Games you can convert

A game shows up here when it has two or more versions whose saves carry over. A version can be:

- installed on this PC, also when it isn't in the library (such as a Steam version left to Steam Cloud);
- in the library;
- saved in the cloud, the Switch and emulators included. Each user of a Switch is a version of its own, called "Switch · user".

Ludonimbus tells versions apart by the game itself (the store's game id, the Switch title id, the rule list), not by guessing from names. With many games, search at the top.

Only versions whose saves carry over are listed:

- **The same format**: the PC versions (Steam, Xbox, Epic, GOG) among themselves; one console's emulators and the console itself, such as Ryujinx, Eden and the Switch.
- **A rule for converting them**: such as Stardew Valley's Switch and PC versions. After one conversion, two such versions can also [sync with each other](./game-versions.md#converted), with nothing more to convert by hand.
- A game's Wii U and Switch versions don't share saves, so they aren't listed, even when linked as one game by hand.
- Versions with the very same save files need no converting: the Switch's saves and Ryujinx's or Eden's [sync with each other](./game-versions.md#defaults) by default; where they don't, click "Use this save" on the game page's Saves tab.
- Saves in the cloud that are a version's own on this PC (both Steam's, or both the same emulator's) come back with "Import" or "Restore from cloud" in the library, not here.

A version's name says which saves it has: Steam, Xbox, Cemu, Switch…

## From which version, to which

Open a game:

- **From**: pick a version. One on this PC says "This PC"; one only in the cloud shows the time of its newest save; one outside the library says "Not in the library".
- **To**: pick a version on this PC, in the library or not.

By default "To" is the Steam version outside the library, and "From" the other version played last. "Convert…" opens the conversion screen: where each file goes and why, what stays behind and what is in the way, the same as [Cross-platform](./game-versions.md#send).

## Pick two versions

For a game the list doesn't have (say two installs that weren't recognized as one game), use "Pick two versions" at the top:

- **From**: any version: in the library on this PC, found here and not added, or in the cloud. "Not added" scans this PC the way "Add game" does: games the game platforms installed, games in emulators, Steam shortcuts, games Ludusavi's database knows. The menu has a search.
- **To**: a version on this PC.

When the two keep saves in different formats, a line below says so, and the conversion screen says which files can't go; when they keep the same files, it says they're simply replaced.

## Kept first, so it can be undone {#kept}

- **Into a game in the library**: its current saves are kept in the cloud first, and "Undo" in the message afterwards puts them back. They stay for at least 30 days: to go back later, [restore](./versions.md#make-current) them from the Saves tab on the game's page.
- **Into a game outside the library**: its current saves are kept on this PC (`conversions` in the data folder). Nothing goes to the cloud, and the game isn't added to the library. "Recent conversions" at the bottom of the page lists these, and "Undo" puts the saves back; progress made in that game since the conversion is replaced. The last 20 are kept, for up to 30 days.

## Into the Xbox app version {#xbox}

Writing into the Xbox app (Game Pass) version is experimental: only its existing save slots are replaced, written the way the Xbox app writes them, and the Xbox app uploads them the next time it's online.

- Slots it doesn't have yet (the Steam version has one more save, say) are listed as "N files have no save slot in the Xbox version"; "Make new save slots" makes them, named by the game's rule (only for games whose rule gives the name back; for the others it says why).
- The Xbox version's current saves are kept in the cloud first, every file is read back after writing, and a file that doesn't read back puts everything back as it was; it can be undone.
- The game may not pick up a new slot: check that the Xbox version reads it.
- Close the game and the Xbox app before writing.

## Opened from elsewhere

These open the page too, with From and To already picked:

- a version that says "convert once first" in the "Sync" row on a game's page, which opens again when you are done;
- "More → Cross-platform…" on a save on the Saves tab;
- restoring a game from the cloud when the cloud's saves are another platform's;
- "Convert…" in the setup step after adding a game.
