# How sync works

Ludonimbus syncs the way Steam Cloud does: **pull before launch, upload after exit**. Every upload leaves a save in the cloud. Once written it is never changed; it records the device, the time and which save it follows.

The rule is: **playing never waits for the cloud, unless there really is newer progress to fetch.**

## When it syncs

| When | What happens |
|---|---|
| Before a game starts from Steam | Newer saves in the cloud are pulled; saves that weren't uploaded yet are uploaded first |
| After the game and its launcher exit | If the saves changed, they are uploaded |
| A game started outside Steam | With Ludonimbus in the tray, it notices the game exiting and uploads |
| You press "Stop" in Steam | The tray app notices and uploads right away |
| You click "Sync" | On the game page, "Sync all" in the game library, or the sync button on the game's Steam page |
| In the background | Every few minutes the tray app looks at the other devices' records in the cloud; when one uploaded, it checks that game and notifies you. It also finishes uploads that weren't done; the statuses in the game library follow |
| Games with [online auto-sync](./devices.md#auto) on | Other devices' new progress comes here in the background |

**Uploading is always automatic.** Writing another device's progress into a game happens by itself only when the game starts from Steam; for a game started outside Steam, the game library tells you when the cloud has something newer, and you click "Sync", unless you turned on [online auto-sync](./devices.md#auto) for it. Cross-platform and restoring from the cloud are yours to start too.

Only one sync runs for a game at a time: the app, the tray watcher, the small program that starts the game from Steam and the sync button in Steam take turns.

## How long it waits {#waiting}

**Before launch** it waits for the cloud for at most **10 seconds** (Settings → "General & sync" → "Wait for the cloud"):

- No newer saves in the cloud: usually one request settles it, and the game starts.
- Time is up and the cloud hasn't answered: the game starts, and this round syncs after exit instead.
- Time is up while newer saves are downloading: the download goes on, and a small window says how much there is, with a "Play with this PC's saves" button. If you click it, both are kept and you're asked later which one to use.

**After exit** it waits for the upload for at most **10 seconds** ("Wait for the upload"). If the upload isn't done by then, it carries on in the background and Steam shows the game as stopped, so you aren't kept waiting. With "Always wait until it's done" turned on it waits to the end, which suits devices you shut down or put to sleep right after playing.

Shutting down before the upload is done is fine: the saves are queued on this PC and the upload continues next time. An upload cut off halfway never leaves half a save in the cloud.

## How it decides

Every save records which ones it went on from. Ludonimbus tells newer from older by that, **not by the clock**: PCs with a wrong time or different time zones make no difference.

| This PC | Cloud | Result |
|---|---|---|
| Unchanged | Nothing newer | Nothing to do |
| Unchanged | Newer saves that went on from this PC's | Pull them (keeping this PC's saves first) |
| Unchanged | Newer saves, and nothing says whether they went on from this PC's | **Conflict**: you choose. For example, when another device still has an older Ludonimbus |
| Changed | Nothing newer | Upload |
| Changed | Newer saves | **Conflict**: both are kept and you choose. See [Conflicts](./conflicts.md) |
| No saves | Has saves | Pull (for example after reinstalling) |
| No saves | Several, and nothing says which went on from which | You choose which to use, see [Conflicts](./conflicts.md#why) |
| New device, first sync | Has saves | Same content counts as synced, otherwise it's a conflict |
| Cloud unreachable | — | Start anyway and queue the saves for later. See [Playing offline](./offline.md) |

A sync that wasn't waited for ("start anyway" above) can at worst become a conflict: it is noticed and you're asked. Nothing is overwritten silently.

Apart from cleaning up old automatic history by your settings, Ludonimbus never deletes a save. Backups, the newest save and the save each device last synced are never cleaned up. See [Saves](./versions.md).

## Statuses in the game library {#status}

A dot under each card's cover in the game library shows its status; hover for the name. Statuses that need you (a conflict, an error) are written out next to the dot.

| Status | Meaning |
|---|---|
| Synced | This PC and the cloud match |
| Ready to upload | This PC has new saves that aren't uploaded yet |
| Updated in the cloud | Another device uploaded newer saves. They sync by themselves before a launch from Steam, or you click "Sync" |
| Can restore from cloud | No saves on this PC, but the cloud has some |
| Saves missing here | The save files this device synced can't be found any more. Nothing is written back by itself: you click "Restore from cloud…" |
| Some saves missing here | The folder of one save location is gone or can't be read while the others are here, see [A save folder that is gone](#missing) |
| Not uploaded yet | Saves on this PC, nothing in the cloud yet |
| Save conflict | Both sides changed, the cloud has several saves that differ, or nobody can tell whether one went on from the other; you need to choose |
| Cloud offline | The cloud can't be reached right now |
| No cloud connected | No cloud is connected in Settings |
| No saves yet | No saves on this PC or in the cloud yet |
| Error | The last sync didn't finish; the game page says why |
| Playing | The game is running; it syncs after exit |
| Not backed up | A Steam game set to "Don't back up", see [Games Steam installed](../steam/steam-cloud.md) |

Grey cards are saves that are **only in the cloud**: another device uploaded them and they haven't been restored to this PC yet, see [Multiple devices](./devices.md).

When games differ from the cloud, a line above the game library says "N games differ from the cloud": click "Review" to decide one by one; "Needs you" at the top shows only those games. "Sync all ▾" has "Check again"; pausing auto-sync and every game's "Recently deleted" are in Settings → "General & sync".

## Waiting for the game to really exit

Some games open a launcher that then opens the game, or keep writing saves for a moment after closing. Ludonimbus:

- waits until the game **and its launcher** have exited; built-in rules list the game's real process name, so the game is still recognised as running when the launcher exits first;
- waits for a lock file to be released when a game leaves one while writing saves (for at most 20 s);
- can upload as soon as the game process exits for launchers that stay open; see [Steam auto-sync](../steam/auto-sync.md#launcher).

## Writing into the game

Putting a save into the game's save folder (a sync or a restore) happens as a whole: each file is first written next to its place and checked, and only when all of them are right are they swapped in. If something fails or the power goes out halfway, the saves are either the new ones or exactly what they were, never half of each.

Before the swap, saves on this PC that weren't uploaded yet are kept; a wrong swap can be [undone](./versions.md#make-current).

## A save folder that is gone {#missing}

When the folder of a save location is gone as a whole or can't be read (an SD card or external drive isn't connected, the folder was renamed or deleted), Ludonimbus doesn't take it as you deleting the saves, and your other devices keep theirs:

- **All of them are gone**: nothing is uploaded, and the game says "Saves missing here". If you start over then, you are [asked which saves to use](./conflicts.md).
- **Only some are gone**: the game says "Some saves missing here", and the "?" next to that title on the game page says which folder. Playing on uploads as usual; the versions made take the missing files along as they are, so every version in the cloud is whole.

Once the folder is back, all is as before and there is nothing to do. Until then you choose:

- **Restore from cloud**: only what is missing is written back, the saves here stay as they are. Started from Steam, a game gets this by itself before it launches.
- **Use this PC's saves**: what is missing counts as deleted, on your other devices too; the old saves stay under [Saves](./versions.md).

To really delete some saves, delete them in the game, or delete the files in the folder and leave the folder itself: that does sync to your other devices.

## Several versions of one game

Versions of one game with the same saves sync with each other by default (a Switch and its emulators, for example), and another store's version can be turned on, see [Several versions of one game](./game-versions.md). For games bought on Steam, see [Games Steam installed](../steam/steam-cloud.md).

To look at saves, back them up and clean them up, see [Saves](./versions.md).
