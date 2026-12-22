# Multiple devices

To continue your games across devices (a desktop, a laptop, a handheld), install Ludonimbus on each and connect them all to the same cloud.

## Setting up another device

1. Install Ludonimbus.
2. In Settings → Cloud, connect the **same** cloud: the same Google account, the same WebDAV / S3 server and folder, or the same synced folder.
3. In Settings → Devices, click "Rename" on this PC and give it a name you'll recognise, such as "Living room" or "Handheld". It appears in the list of saves and in conflict prompts.
4. Restore the cloud's saves to this device, see the next section.
5. Turn on Steam auto-sync, or use Add to Steam.

## Restoring the cloud's saves to this device

Games another device uploaded that this one doesn't have yet are grey cards under "In the cloud" at the bottom of the game library: they say which platform the saves are from, the device that played last and how long ago. Open one to see its saves and play time.

The first time a new install connects a cloud that already holds saves, the [first-run guide](../guide/first-run.md#joining) takes you through what follows.

**Installed on this PC too**: the top of the game library says once that "N games with saves in the cloud are installed on this PC". "Import…" lists them with what each will do (take the cloud's saves, or compare after importing when there are saves here too); tick the ones you want. Later, a grey card's "Import" does the same. After "Import N" they join the library right away and their saves come several at a time; each row says how far it is and how much is downloaded, and it can "Continue in the background". A game with no progress here takes the cloud's saves; one with progress here too joins the library and its page shows both side by side for you to choose; saves from another platform that need converting open [Save conversion](./convert.md).

Only the version itself counts as being on this PC: an emulator's game needs the same emulator, a recompilation or port its program, the Xbox app's saves the Xbox version. When the cloud has several versions of a game and it can't be told which one is installed here, none is matched by itself: open the grey card and choose. A game another PC plays in an emulator on a Switch's saves counts too when that emulator is here; imported, it goes on saving to the Switch's card.

**After reinstalling Ludonimbus or losing its settings**: games whose Steam shortcut already goes through Ludonimbus are in this list too. Imported, they are as they were before: the shortcut in Steam stays as it is, and no second one is made.

**Option 1: restore from the cloud**

Open a grey card; "Restore from cloud" is at the top:

1. Choose which platform's saves (when the cloud has several versions of this game).
2. Choose which game on this PC they go into: a game found on this PC, one of the "Shortcuts in Steam", or "Choose program…" to pick it yourself. If the game isn't installed yet, choose "Restore the saves only" and set the game location on its page later.
3. Click "Restore".

A game Steam installed (say one you stopped managing and want back): its Steam version on this PC is the first choice in step 2. Below it, choose how: "Back up" leaves Steam Cloud syncing and Ludonimbus keeps a history; "Sync" has Ludonimbus sync instead of Steam Cloud, which turns the game's Steam Cloud off. Click "Add and back up" or "Add and sync…": it returns to the library with the saves this PC has now.

![A game that is only in the cloud: restore from cloud](/screenshots/en/cloud-game.png)

The saves go where this game keeps them. Other progress already on this PC is never overwritten: you see both sides first, and the other one stays under [Saves](./versions.md). If you backed up [the game itself](../features/game-backup.md), "Install from the cloud" is here too.

**Option 2: add the game first**

Click "Add game" in the game library and [add](../games/scan.md) the games on this device. When Ludonimbus recognises one as a game the cloud already has, it continues from that progress: the same version, and other versions and platforms with the same saves, need nothing from you; another store's version is turned on in the "Sync" row on the game's page, see [Several versions of one game](./game-versions.md#defaults).

## Switching between devices

- When you're done on one device, let the game exit normally and finish uploading; then start it from Steam on the other, which pulls the newest saves first.
- If both devices changed the saves, you get a [conflict](./conflicts.md) and both are kept.

## Each device's own save locations {#locations}

A game can keep its saves in a different place on each device: on drive D: on the desktop, in the user folder on the handheld. The [save locations](../reference/settings.md#per-game) in a game's settings apply to this device only and are never sent to other devices. What syncs is the saves, and on another device they go into that device's save locations:

- When this device has saves of the game already and the file names match, they go into the matching folder by themselves.
- When this device has one empty save location, they go there.
- When nothing says, nothing is written, and the game page says "N save files in the cloud have no place on this device yet". Choose the folder once with "Choose save folder…" and they sync there from then on.

The same goes for a game whose saves Ludusavi's database finds: when the database says nothing about it on this device, Ludonimbus never writes files where the saves' own paths point. It asks for the save folder, or writes nothing and says why. Writing the folder this device keeps the saves in under the game's save locations settles it.

Restoring another device's saves removes only files that device syncs too and no longer has: save locations only this device has, and files the other device [excludes](../reference/settings.md#per-game), stay as they are. When you add a game from the cloud, another device's save locations come along only where this device has that folder.

A device's save locations may cover only part of a game's saves: the desktop syncs one more folder, say, and the handheld has no place for it. That device syncs the part it has as usual; the versions it makes take the files it doesn't hold over as they are, so every version in the cloud is whole and the other devices keep those files. Once you give them a save location on this device, restore the cloud's newest version from the [version history](./versions.md) to get them.

## Which devices have a game {#which}

Each device keeps one small list of its own in the cloud: the games in its library, plus the games installed there that the cloud has too but that weren't added. The list holds no folder paths; it's written at most every ten minutes when it changed, and at least once a day.

- **The "Sync" row on the game's page**: the devices that sync with this one are joined to it by a line. One that has the game and never synced it says "not synced yet": sync it once on that device to join it. One that installed it without adding it says "not added": "Import" on the grey card on that device picks it up.
- **Grey cloud cards**: hover one to see which devices have it.
- **Settings → Devices**: each device says how many games it has, and how many more it installed without adding.

Removing a device removes its list too.

## Online auto-sync {#auto}

By default only games started from Steam take the other devices' progress by themselves; for the others (started directly, in an emulator, recomps) you're told when the cloud has something newer and you click "Sync". To keep a game up to date across devices by itself: turn on "Online auto-sync" under "More" on the game's page.

- The devices joined in the "Sync" row share the switch: turning it on on any of them is the same. A small icon on the game library's cards marks the games that have it on.
- When another device played, this device brings its new progress here in the background: Ludonimbus in the tray looks every few minutes (1 minute for a local folder; 3 for WebDAV, S3 and Google Drive; 5 for Jianguoyun; 10 for Baidu Netdisk and Quark), and right away when the window comes to the front. In the Steam Deck's Game Mode the background service does it, and looks right away after waking too.
- **It writes only when nothing can be lost**: once the game (and its emulator) has been closed for two minutes, the saves here haven't changed since the last sync, and the cloud's version comes after them. The saves here are kept first; "Undo" is on the game page for a day, and in the toast.
- Both devices changed the saves: nothing is written, and you're asked to choose; auto-sync carries on after that.
- A Steam game, while [it can't be told whether its Steam Cloud is still off](../steam/steam-cloud.md#who-syncs): nothing is brought here, you're told, and you click "Sync".
- While a game is open here and another device has newer progress, nothing is written and you're told to quit it first, whether or not online auto-sync is on ("Notify about newer saves in the cloud" in Settings turns that off).
- Where it can't be on, the menu says why: Steam Cloud keeps the game's saves; the Xbox app's saves (writing into the Xbox app is experimental and only done when you say so); the game syncs by hand on this device; it hasn't synced once yet.
- Another version of the same game (the Steam version here, the Epic one there) that isn't joined isn't brought here by itself: turn it on in the "Sync" row first. When the two keep their saves in different formats, convert once by hand with [Save conversion](./convert.md); after that it can be turned on there too, see [Versions with different save formats](./game-versions.md#converted).

## Turning sync off on a device {#independent}

The same game syncs between your devices by default. To let one device play its own game (a child's PC, a handheld lent to a friend), open the game's page on that device and turn off the switch of **this device** in the "Sync" row.

- From then on the game's progress stays on this device, still backed up to the cloud with its history. It doesn't take the other devices' progress and doesn't change theirs.
- Turning it off loses nothing: the device goes on from the saves it has, and the other devices keep their progress and go on syncing with each other.
- When you turn it on again and the saves here differ from the newest of the other devices, you choose which to keep.
- On the other devices' game pages, this device says "off". Its saves are on their Saves tab too, marked "Sync off"; "Use this save" brings one over, that once.
- **Syncing with one device only**: say a parent's desktop and handheld sync with each other, and the child's PC, on the same cloud, plays its own game. Turn sync off on the desktop, then choose "Sync only with (the desktop's name)" under "More" on the game's page on the handheld.
- Play time and achievements are recorded per device anyway.

To keep every game added to this device from now on from syncing by itself, turn off Settings → "General & sync" → "Sync new games". Games that already sync are not changed, and each game can still be turned on in its "Sync" row.

## Devices in Settings {#devices}

![Settings → Devices](/screenshots/en/settings-devices.png)

Settings → Devices lists the devices connected to the same cloud: the kind of device (desktop, laptop, handheld, Steam Deck), its name, when it was last seen and how many games it has (and how many more it installed without adding), this PC first.

- **Rename**: only this PC has it; the new name goes to the cloud.
- **Remove**: for a device you no longer use. Only its entry and its list of games in the cloud are deleted; the saves and history it uploaded stay.
- A device still running an older Ludonimbus is marked "Needs update", see the next section.

Which devices a game syncs with is in the "Sync" row on its page, where you can change it too, see [Several versions of one game](./game-versions.md#sync-row).

## Upgrading from 0.6 to 1.0 {#upgrade}

1.0 stores saves in the cloud in a new way. Upgrading needs nothing from you:

- The first device to upgrade tidies the cloud once, in the background. **None of the old files are changed, moved or deleted.** On a slow cloud this can take a few minutes; games can be played meanwhile, and their saves wait in the queue until it is done.
- Games, saves and play time carry over. Versions that were "locked" or made by "manual backup" become [backups](./versions.md), and their note becomes the name.
- **Update your other devices soon.** A device still on 0.6 can't see saves made by 1.0. If you play the same game on it meanwhile, the updated devices notice what it uploaded and ask you to choose, as in a [conflict](./conflicts.md).
- Before 1.0 changes the settings on a PC for the first time, it saves a copy as `config.v1.json` in the data folder.

## Emulators on several devices

- Emulators can live in different folders on each device; saves are tracked by the emulator's data folder.
- **Switch emulators**: Ryujinx syncs game by game and finds the current user profile's save on each device, creating it when missing (Ryujinx must be closed). Eden, Citron, Sudachi, Suyu and yuzu also sync game by game, using the user profile currently selected in the emulator on each device. One game also carries on between Ryujinx and these emulators. See [Emulators](../supported/emulators.md).
