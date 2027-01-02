# Conflicts

A conflict means that saves differ and nothing says which are the newer ones. For example, two devices **both changed** the saves since they last synced, or nobody can tell whether one went on from the other. Ludonimbus doesn't decide for you: it keeps them all and asks which to use.

It tells this from what every save records (which ones it went on from), not from the clock: one PC's later time never quietly overwrites the other's progress.

## Starting from Steam

A window shows both sides: which device saved the cloud's saves and when, with the file count and size, and the file count and size on this PC. Its title says [why you are asked](#why).

- **Use cloud saves**: continue from the other device.
- **Use this PC's saves**: continue from this PC.
- **Don't start**: decide later (for example after looking at the Saves tab).

<!-- screenshot: runner-conflict (real-environment screenshot needed) -->

**The side you don't choose stays under [Saves](./versions.md)** (source "Kept in a conflict"), so you can restore it at any time.

When this PC has no saves (for example after reinstalling the game), "Use this PC's saves" gives way to "Play without saves": you start from the beginning, everything in the cloud stays, and you are asked again later which to use. Until you choose, what you play isn't replaced either, even when it comes out exactly like an older version in the cloud, or like one of several to choose from. Only when the cloud has a single newest version and yours is exactly the same is there nothing to choose: this PC goes on from that one.

When there are several in the cloud to choose from, you are shown one at a time, and after each choice comes the next. If the cloud can't be reached halfway, or you click "Play with this PC's saves" instead of waiting, the game starts first; what you weren't asked about comes before the next launch, or you choose in Ludonimbus. If you picked the cloud's and it can't be fetched then, you are told so first and asked whether to start anyway.

## Why you are asked {#why}

The window before launch and the game page both say it:

| It says | Meaning |
|---|---|
| **Both changed** (the window before launch says "Save conflict") | This device and another one both played, and the saves differ |
| **Different saves in the cloud** | Other devices uploaded saves that differ, nobody can tell which of them went on from which, and nobody chose between them yet. This device has no new progress, but it needs that choice before it can go on |
| **The saves differ** | Nobody can tell whether one went on from the other, or the saves on this device were gone and the game has been played from the beginning since |

Below "The saves differ" there may be a line naming a device: it made saves with an older Ludonimbus, which doesn't say which ones they went on from, so whether this device's progress is in them can't be told, and you have to choose. Update Ludonimbus there if you haven't yet. A device you have updated already may be named too, as it made saves before its update. Choose one and you can go on playing; your other devices may each need that choice too.

## In Ludonimbus

The game page has one card for the cloud and one for this PC saying which device saved each and when, and the same "Use cloud saves" and "Use this PC's saves" choices. With no saves on this PC there is only "Use cloud saves". "Sync" is unavailable until the conflict is resolved.

A game with a conflict is marked "Save conflict" in the game library, and the "Needs you" filter lists it too.

![Game page: save conflict](/screenshots/en/game-detail-conflict.png)

## When it happens

- **You played on two devices, and one hadn't finished uploading when you switched.** For example, you shut it down while the upload was still going in the background, or played offline for a while.
- **Another device uploaded while you were playing.** For example, the same game was open on two devices at once. When you quit, Ludonimbus tells you that the other device also uploaded new saves: both are in the cloud, and you're asked which to use at the next launch (or you can sort it out in Ludonimbus).
- **You chose "Play with this PC's saves" at launch.** The cloud had newer saves and you started before they were downloaded, see [How long it waits](./how-it-works.md#waiting).
- **You chose "Play without saves" at launch, or the saves on this device were gone and you started over.** What you played from the beginning and what the cloud has are different progress, and the one from before isn't simply replaced. Ludonimbus has to have seen once that the saves were gone: start the game from Steam, or have it in the tray. When it never saw that, what you play counts as going on from the saves before and is uploaded, and those are still under [Saves](./versions.md).
- **What you played on this device came out exactly like saves in the cloud.** Two devices got to the same save point, for example. The other devices chose or played on from those in the cloud, and nobody was asked about the progress here, so you are asked once.
- **A new device that already has saves.** At its first sync, the saves on it differ from the newest in the cloud.
- **The cloud has several saves that differ, and nobody chose between them yet.** Most often two other devices were played apart from each other; one may also have gone on from the other, and nothing shows it. The next device that uses the game asks, even when it has no new progress of its own or no saves yet.
- **Ludonimbus didn't see a session.** The game wasn't started from Steam and Ludonimbus wasn't in the tray, so it doesn't know which saves that session went on from. If one of your devices then went back to earlier saves, or you chose between two there, you may be asked, whichever device that session was on.
- **One device went back to earlier saves, or you chose between two there, while another was playing on from those same saves.** If other progress came to the cloud meanwhile, you are asked once: that may be what this device has just played, replaced on the other one, and Ludonimbus can't tell.
- **The same Steam game is set to "Back up" on one device and "Sync" on another.** The one that backs up never takes another device's progress, so you are asked whenever both have been played, see [Games Steam installed](../steam/steam-cloud.md#backup).
- **You have just changed a Steam game from "Back up" to "Sync".** Steam kept its saves until then, so there may be progress that Ludonimbus didn't see and never uploaded. It can't tell which saves such progress went on from, so the first sync asks you once, and your choice settles it.
- **One device still has 1.1.1 or older.** See "The saves differ" above. Saves from before the update may still need a choice afterwards, for example on a device that wasn't used for more than a month: some of the saves the others uploaded meanwhile with the older version were cleaned up, and nothing shows whether the newest one has this device's progress in it.
- **You turn on sync between two versions** and each has progress of its own, see [Several versions of one game](./game-versions.md#sync-row).

When both sides hold exactly the same saves, it isn't a conflict.

## Avoiding conflicts

- Update Ludonimbus on all your devices. Progress you turned down on one that isn't updated yet may come back later; if it does, restore the one you want under [Saves](./versions.md).
- For the same Steam game, choose the same on every device: "Sync" on all of them, or "Back up" on all of them.
- Before switching devices, let the game exit normally and finish uploading. "Synced" in the game library, or the status on the game's Steam page, tells you it's done.
- On a device you shut down or put to sleep right after playing, turn on Settings → "General & sync" → "Always wait until it's done".
- Keep Ludonimbus in the tray, so games started outside Steam are uploaded when they exit and unfinished uploads are completed in the background.
- If you played on two devices while both were offline, a conflict is expected once they're back online; just pick one.
