# Game backup

Besides the saves, you can back up the game itself to your cloud. After deleting a game, a failed drive or on a new PC, install it back from Ludonimbus or the Steam game page; the saves are pulled automatically.

![The Game files card on a game's page](/screenshots/en/game-files.png)

## What's backed up

Use the "Game files" card on the game's page. Only **third-party games** are backed up: emulated games, recompiled games and games you added yourself. Games a store installed (Steam, Epic, GOG, the Xbox app, EA, Ubisoft) download from that store again and have no such card. Backups leave out **saves, logs and caches** (saves sync separately).

Emulator and recompiled games are backed up in parts:

| Part | Contents |
|---|---|
| Game files | Disc images, ROMs, game folders, updates, DLC |
| Settings and mods | This game's settings, graphic packs, mods |
| Program (recompiled games only, off by default) | The recompiled program: RecompLauncher downloads it again; tick it in the backup settings if you want it |

- The emulator itself isn't backed up: download it from its makers again; a restore uses the emulator on that PC.
- Switch games take their update and DLC along: the update Ryujinx uses (else the newest), and updates and DLC next to the base game whose file names carry its title ids.
- Games you added by hand still back up their whole folder.
- Keys, firmware, BIOS and a console's system storage (NAND and the like) are never backed up, not even next to a ROM.
- Older versions with an emulator program or firmware in them still restore. The card says so once and can "Delete old versions…" to free the space (once a newer version is there).
- What a recompiled game's launcher builds itself isn't backed up; the launcher builds it again after a restore. A few games (fefw recomp, for example) need you to run the launcher once after restoring to build it.
- "Calculate size" lists each part's file count and size without uploading anything. The backup settings can leave a part out.

## Back up and update

- "Back up to the cloud" scans, checks the cloud, uploads (with speed and time left), verifies and saves a version. You can stop it; the next backup doesn't upload what already arrived.
- Later, "Update backup" splits the game files into chunks by content and **uploads only what changed**; with no changes it tells you so.
- Each backup is a version. The newest 2 are kept by default and older ones are deleted after a successful backup; change this in the backup settings. Content shared by versions is stored once.

## Files not uploaded

Game files are often in your cloud already (a folder you keep games in, say), so they needn't go up again. "Change…" next to Big files on the card lists the files of 1 MB and more, and each can be:

| Choice | Backing up | Restoring |
|---|---|---|
| Upload | uploaded as usual | downloaded from the backup |
| Already in my cloud | only where it is in your cloud is kept | downloaded from there and checked |
| Don't upload | only its checksum is kept | you choose the file on this device or in your cloud; it's checked to be the same one, then put into place |

- "Choose from the cloud…": choose the folder that holds your games, or tick one or more files. Ludonimbus takes those of the same size and compares their start, end and a few places in between to tell this game's files, whatever they're called. At most 300 folders are looked into, so choose one close to the files. A file changed in one small place (a patched disc image, say) may look the same that way, so "Upload" is safer for it; restoring checks all of it. With a server that can't give parts of files (a few WebDAV servers), files are told by name and size.
- "Choose from Google Drive…" takes its place when you're connected to Google Drive. Google's file picker opens in the browser; use the account Ludonimbus is connected to, and choose one or more files. Ludonimbus tells this game's files by a checksum of their whole content, whatever they're called. It sees only the files you choose, and only reads them. Renaming or moving them in Drive later is fine (other clouds go by their place: choose a file again after moving it), and other devices needn't choose them again to restore.
- Restoring downloads these files from the cloud, going on where the connection broke off, with progress and Cancel. Ludonimbus only reads them.
- Clouds that work: local or synced folders (in the folder above it), WebDAV (Nutstore too; below the address you entered), S3 (the whole bucket), Quark and Baidu Netdisk (the whole drive), and Google Drive (the files you choose). Connected with your own Baidu app, it is up to Baidu whether that app may read outside its own folder; if not, Ludonimbus says so, and signing in with your Baidu account works.
- Every backup looks at the copy in the cloud again: if it changed or went away, the file is uploaded as usual.
- A file that isn't uploaded can have a small attachment (4 MB at most), such as a .torrent or a note on how to get it again. Restoring can "Open attachment" with the system's program.

## Restore with files you already have

Big files needn't be downloaded from the backup. "Use files I have…" next to Big files in the restore dialog lists them, and each can come from a file on this device or in your cloud instead:

- "Choose on this device…" and "Choose from the cloud…" ("Choose from Google Drive…" when that's connected) take several files at once; Ludonimbus tells which is which by content, whatever they're called. This works for files uploaded to the backup, files already in your cloud and files that weren't uploaded.
- A file on this device is checked completely when you choose it. One in the cloud is compared in a few places first and checked completely once downloaded. A wrong one is never put in place. Backups made before 1.1.0 kept nothing to compare for files that weren't uploaded: in the cloud those are told by name and size, or by size when you choose one file just for it.
- Files that aren't in the backup (not uploaded, or the copy in the cloud was moved, renamed or removed) show as "N files need to be chosen"; the restore starts once they all are.
- Big screen mode has "Use files I have…" too: pick a file, then where it comes from. Choosing from Google Drive needs a browser; where Game Mode has none, choose in desktop mode or on a PC.

## Restore and install from the cloud

- "Restore…" lists the parts in the version. For the program you can keep the emulator already on this PC or restore the backed-up one; pick where to install it and where to put the game files.
- When the game files aren't on this PC, the card says "Not on this PC" and offers "Install from the cloud…".
- With "Afterwards, point Ludonimbus and the Steam shortcut at the new place and pull the saves" ticked, the game's location and launch options are fixed for you and the saves are pulled.
- An emulator's game restored on a device that didn't have it yet gets this device's emulator and the restored game file, ready to start. When the emulator isn't found, Ludonimbus says so: install it, then choose its program on the game's page.
- A stopped restore can be picked up again with "Continue restoring" on the card. Files already on this PC with the same content aren't touched.
- Big screen mode's game page has Game files too: "Back up game files", and "Restore game files" to where they were last time. Choosing a folder, opening an attachment and using files you have work there too.

## In Steam

With the [Steam plugin](../steam/status-in-steam.md), when a game's files aren't on this PC, the Ludonimbus status on its Steam page says "Game files missing · Click to install from the cloud". Clicking opens the restore dialog in Ludonimbus, and Steam shows the progress while it installs.

## Clouds and speed

- Backups go to `Ludonimbus/gamebackup/` in your cloud. They're your own backups; there's no sharing.
- Games are often tens of GB, so mind your cloud space. Google Drive allows about 750 GB of uploads per account per day.
- Baidu Netdisk without a membership downloads slowly (about 80 KB/s), so a restore takes a long time; you're told before backing up.
- Settings → Cloud speed test measures upload and download speed of your cloud and deletes its test files afterwards.

![Settings → Cloud speed test](/screenshots/en/settings-speed.png)
