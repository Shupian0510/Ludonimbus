# Several versions of one game

You may own a game more than once: the Steam version and the Xbox app's version, a PC version and one in an emulator, a copy on each of two PCs. Ludonimbus puts them on **one card**, and you decide which of them sync with each other: versions and platforms with the same saves are joined from the start, others can be turned on.

## The "Sync" row on a game's page {#sync-row}

A game has one card in the game library. The row under the cover shows the logos of the platforms it has saves for; the ones that aren't on this PC are greyed out.

Open the game: "Versions" under the artwork switches between its versions, and a page is about one of them at a time. The **"Sync"** row further down shows which devices, and which of the other versions, this version syncs with:

- **What is joined by a line** syncs one progress: play in any of them and go on in another.
- **Every other version has a switch.** Click it to turn syncing with it on, and again to turn it off. Once off, each side keeps its own progress; nothing is deleted.
- What has no switch, only a word or two, can't be turned on yet, see [What can't be turned on yet](#blocked).
- The first one is this device. Its switch says whether this device syncs with your other devices at all, see [Multiple devices](./devices.md#independent).

The switch of another version belongs to the game, not to this device: turn it on or off on one device, and the other devices with that version follow at their next sync. The row isn't there while no other device and no other version has the game.

**When you turn one on** and both sides have the same saves, they are joined at once; if the saves here are older, the newest are fetched; if each side has progress of its own, you choose which to keep, as in a [conflict](./conflicts.md), and the other stays under Saves.

"More" on the action bar has the rest:

| Menu item | What it does |
|---|---|
| Sync automatically | Whether to sync when the game starts and exits; when off, it syncs only when you click "Sync". Games Steam installed choose "Don't back up", "Back up" or "Sync" on the game page's Steam card, see [Games Steam installed](../steam/steam-cloud.md) |
| Online auto-sync | The other devices' new progress comes here in the background, see [Multiple devices](./devices.md#auto) |
| Change the save location… | Opens the Settings tab to change where the saves are |
| Make it a game of its own | Takes it off this card, as a card of its own |
| Link another version… | When two cards are really the same game, puts them on one card |

## What is joined from the start {#defaults}

| Versions | By default |
|---|---|
| The same version on your devices | Synced |
| The same Switch game on a console and in Ryujinx, Eden and other emulators | Synced |
| Versions the rule list says keep the same files, such as Monster Hunter Generations Ultimate on the Switch and its recompilation on PC, see [The Switch and PC versions](#rule) | Synced |
| Another store's version, such as the Steam version and the one from GOG or Epic | Not synced; you can turn it on |
| The Xbox app's version | Not synced; you can turn it on from the Xbox version's page, see [The Xbox app's version](#xbox) |
| Versions with different save formats and a rule that converts them, such as Stardew Valley on PC and on the Switch | Not synced; you can turn it on after converting once by hand, see [Versions with different save formats](#converted) |

- What is synced by default is joined at the first sync of the version that comes second. If both sides have progress by then and it differs, you choose which to keep; nothing is simply overwritten.
- Games that already keep their progress apart aren't joined by themselves. Turn them on in the "Sync" row.
- When a Switch has saves of several users, Ludonimbus can't tell which one to join, so that is yours to turn on too. A version can sync with one of the users at a time.
- To keep other versions and platforms from being joined by themselves, turn off Settings → "General & sync" → "Sync across versions and platforms". You can still turn them on one by one in the "Sync" row.

Games that only have the same name, and can't be told to be the same game, don't go on one card.

## What can't be turned on yet {#blocked}

| It says | Why, and what to do |
|---|---|
| convert once first | The two keep their saves in different formats, such as Stardew Valley on the Switch and on PC. Click it to open [Save conversion](./convert.md) and convert once by hand; after that there is a switch here, see [Versions with different save formats](#converted) |
| from the Xbox version | Turn it on from the Xbox version's page, on the PC it is installed on. Click it to open that page |
| other format | No rule says that version's saves work here, such as a Wii U version linked as the same game by hand |
| Steam Cloud | Steam Cloud syncs the Steam version's saves, and Ludonimbus only backs them up. Change it to "Sync" on the Steam version's page first |
| not synced yet | That device or version hasn't synced yet; sync it once to join it |
| not added | The game is installed on that device but isn't in its library yet |

Another store's version can't be turned on either while this PC has no saves of the game: play once and save first.

## The Switch and PC versions {#rule}

Some games keep the same files on the Switch and on PC, and Ludonimbus's rule list says which games and where their saves are. For these games, the Switch version (in an emulator or on a console) and the PC version sync with each other by default.

- Only the save files the rule names are synced. Each platform's own files, such as settings, stay where they are and aren't replaced.
- An older version of a game can't read a newer save. A save made by a newer version of the game on the other platform isn't brought over by itself: the game page says so; update the game to the same version, then restore the save on the Saves tab.

A console's version syncs through a PC, see [Switch console](../platforms/switch.md).

## Versions with different save formats {#converted}

Some games keep the same progress written differently on each side, and the rule says how to convert it:

| Game | Versions |
|---|---|
| Stardew Valley | PC and the Switch (a console, Ryujinx, Eden). The Switch version keeps each farm's save compressed, the PC version doesn't |
| The Legend of Zelda: Majora's Mask | The recompilation (Zelda 64: Recompiled) and Project64 |

Such versions don't sync with each other by default. To have them sync, convert once by hand first and see that the converted saves are right:

1. In the "Sync" row on the game's page, click the version that says "convert once first". It opens [Save conversion](./convert.md); convert once. What was there is kept first, and you can undo it.
2. Start the game and check that the farm and the progress are right.
3. Back in the "Sync" row, turn that version's switch on.

Every sync converts by itself from then on, and each side keeps its saves the way its own game writes them. One conversion is enough for all your devices.

- Best keep the game as new on both sides: an older version of it may not read a newer one's save.
- Before converting into the recompilation of Majora's Mask, start it once and save: the converted save takes the name of its own.
- Saves that can't be converted (a damaged file, say) are neither uploaded nor written, and you are told why.
- Files only one side has stay on that side, such as the `_old` copies Stardew Valley keeps on PC.
- To convert this once and not sync: just leave the switch off, or use ["Use this save" or "Cross-platform"](#send).

## The Xbox app's version (experimental) {#xbox}

Games installed by the Xbox app (Game Pass) keep their saves in a set of "container" files, named differently from the Steam version's files. Ludonimbus can turn the containers back into ordinary files, so the Xbox version can sync with the Steam version. It doesn't by default; turn it on in the "Sync" row on the Xbox version's page:

- **After playing the Xbox version**, the restored files are uploaded, and the Steam version on your other devices picks them up as usual.
- **Writing into the Xbox version is experimental and never happens by itself.** When the cloud has newer progress, the Xbox version shows "Updated in the cloud" but nothing is written. It is written only when you click "Sync" or "Restore", or choose "Use cloud saves" in a conflict; you're told before it happens, and the saves here are kept first.
- Close the game and the Xbox app before writing. Afterwards, go offline, start the game once and save, then go online; if Xbox asks which copy to keep, choose this PC's. Xbox's own cloud sync may put its copy back.

## Cross-platform {#send}

You can also move saves once by hand between two versions that don't sync with each other, in either direction:

- **Use this save**: on the Saves tab, click "Use this save" on a row in the other version's group. That is this once; each side goes on with its own progress afterwards.
- **Send to another version**: "More → Cross-platform…" on a row of the Saves tab, or ["Save conversion"](./convert.md) in the sidebar.

Two versions with the very same save files need no converting: the Switch's uploaded saves and Ryujinx's or Eden's, say, work as they are when the game versions match. "Use this save" then asks once and replaces the saves, without the "Cross-platform" screen. A version whose saves can't be used here (another format and no rule, such as a Wii U version linked as the same game by hand) isn't on the Saves tab; "Versions" and "Sync" on the game page still show it.

The "Cross-platform" screen that opens says, file by file, how each one is placed:

| Mark | Meaning |
|---|---|
| As is | Both versions keep their saves in the same format; the file is copied as it is |
| Rule | The game is in the rule list (for example Stardew Valley on Switch and PC): placed by the rule; only the saves are moved, and settings files aren't touched; saves written differently on the two sides are converted (such as the Switch's compressed farms) |
| Same name | The target has a file with the same name |
| Same kind | Unreal Engine games: matched by the kind of save |
| Your choice | A file that couldn't be matched: you pick a slot for it, or "Leave out" |
| New | The target doesn't have this file; it goes next to its other saves |

Files that are left out are listed apart, each with its reason (not a save, no matching slot in the target…).

It can't start while something is in the way, and it says what: the game or the Xbox app is running, this version has no saves on this PC yet (start the game once and save), files still need a slot, or the two versions keep their saves in different formats and no rule says how to convert them. If the save was written by a newer version of the game than the target has, you're warned: an older game can't read a newer save, so update the game first.

Before anything is written, the target's current saves are kept, and you can "Undo" afterwards. How long they stay and how to go back later: see [Kept first](./convert.md#kept).

"Save conversion" in the sidebar lists every game with several versions, and converts between two of them even when neither is in the library, see [Save conversion](./convert.md).
