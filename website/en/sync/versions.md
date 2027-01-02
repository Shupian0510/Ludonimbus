# Saves

Every upload leaves a save in the cloud. Open the "Saves" tab on a game's page to see the progress saved on all your devices and in every version of the game.

![The Saves tab](/screenshots/en/versions.png)

The app uses three words for saves: **current**, **backups** and **automatic history**.

## What the list shows

At the top is the progress this device follows, drawn as a branch tree: each save under the one it was played on from. Going back to an older save and playing on, or two devices playing on from the same save, starts a new branch.

- **Current**: the save this device is using now, a green dot.
- **Backups**: the saves you starred and named. They are kept for good, as diamonds.
- The newest 12 show first; "N earlier saves" opens the rest.

Further down, grouped by where they come from, are the saves from elsewhere: versions of the game that don't sync with this one (the Steam version, the Xbox version, an emulator…) and devices with their sync off (marked "Sync off"), see [Multiple devices](./devices.md#independent).

A row shows the platform's logo, the time, the device, the play time when it was saved (and how much more or less than the save here), how much newer it is, and the size, each in its own column. The save put aside before this device's saves were replaced is marked "Replaced". Hover over a row for the exact time and where the save came from (the table below). Click a row to see its files.

| Source | When it's made |
|---|---|
| After the game exited | A game started from Steam exited and its saves were uploaded |
| Exit seen in the background | A game started outside Steam exited and the tray app uploaded its saves |
| While playing | Uploaded without quitting the game (Steam Deck and other Linux devices); only the last one of a session stays, see [Linux and Steam Deck](../platforms/linux.md#playing) |
| Uploaded before launch | Saves that couldn't be uploaded earlier, sent before the next launch |
| Synced by hand | You clicked "Sync" |
| Manual backup | You clicked "Back up" |
| Restored | After a save was restored |
| Kept before replacing | Saves on this PC that weren't uploaded yet, put aside before they were replaced |
| Kept in a conflict | The side you didn't choose in a conflict |
| Shared by someone | An imported `.lnsave` file |

## Restore {#make-current}

"Restore" on a row replaces the saves on this device with that one. The confirmation says whose save it is and when it was made; the saves you have now are kept first, so nothing is lost.

The message afterwards has "Undo". The game page also keeps a line "Replaced with …" for a day, with the same Undo, as long as you haven't saved new progress since.

- It isn't available while the game is running.
- For the saves of another version, or of a device with its sync off, click "Use this save" in their group further down. When the two versions store their saves differently this opens "Cross-platform", see [Several versions of one game](./game-versions.md#send).
- The other devices that sync with this one get it at their next sync.

## Backups

Click the star on a row and that save turns into a backup, **kept for good**: clean-up never removes it. Click again to undo that.

"More → Rename…" gives it a name, such as "Before the boss" or "End of year one". A named save becomes a backup as well.

"Back up" on the game page stores the saves you have now as a backup, and you can name it right there.

## How much automatic history stays

Automatic history is cleaned up by Settings → "General & sync" → "Automatic saves":

- the last **20** stay;
- plus one a day for **30** days;
- a save you didn't choose, or one replaced by restoring, stays for at least **30** days from then on, whatever the first two numbers say;
- backups stay for good. The newest save, the newest of each platform and the save each device last synced are never cleaned up either.

The first two numbers can be changed, see [Settings reference](../reference/settings.md).

The 30 days for a save you didn't choose or replaced count once all your devices have 1.2.0: a device still on 1.1.1 cleans up by the old rules.

## Deleting and Recently deleted

"More → Delete" moves a save to "Recently deleted" at the bottom of the list, where you can **put it back for 30 days**; after that it is removed. You can also "Delete for good" there yourself. The recently deleted saves of all games are also listed under Settings → "General & sync" → "Recently deleted".

A backup has to stop being a backup before it can be deleted. The newest save can't be deleted.

## Export and import {#share}

"More → Export…" writes a save to a `.lnsave` file you can copy elsewhere or give to a friend. The file doesn't hold your device's name or your folders.

Your friend clicks "Import…" on the Saves tab of the same game and picks the file. They get one more backup; the saves on their PC and their sync state don't change until they click "Restore".

Ludonimbus first checks that the file belongs to the same game and isn't damaged. If it doesn't fit, nothing is imported and the reason is shown.

## From Steam {#restore-from-steam}

With the [Steam plugin](../steam/status-in-steam.md), clicking "Ludonimbus cloud saves" on a game's Steam page opens the same list: time, device, file count and size. The plugin doesn't use the desktop app's words yet: its marks are "Latest", "Current" and "Kept", and its button for restoring a save is "Make current". Pick a save, click it and confirm. The dialog also has "Sync now" and "Open in Ludonimbus" at the bottom.

## What it looks like in your cloud

Everything of a game is under `Ludonimbus/games/<game>/` in your cloud: `packs/` holds zips with the save files themselves, and `saves/` holds one small record per save, listing its files, the device and the time.

- For saves up to 16 MB (nearly all games), each save is one complete zip in `packs/`, which you can download and unpack from your cloud's website without Ludonimbus.
- Larger saves upload only the files that changed; unchanged files stay in the earlier zips, so the whole thing isn't sent every time. To get one complete save, export it from the Saves tab.

For games that came from 0.6, the zips in the old `snapshots/` folder are left where they are and still appear under Saves.
