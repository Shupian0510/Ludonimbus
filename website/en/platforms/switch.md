# Switch console (preview)

A Switch running Atmosphère can sync its saves through Ludonimbus on your PC. The saves on the console and the same game in Ryujinx or Eden are one progress: play on the console, continue in the emulator, and the other way round. While the PC is off, the Switch can back up straight to the cloud too.

The client on the Switch is [Ludonimbus-NX](https://github.com/Shupian0510/Ludonimbus-NX) (preview). It looks and works like the Switch's own menus, in English, or in Chinese when the console's language is Simplified Chinese. Download `ludonimbus.nro` from its [Releases](https://github.com/Shupian0510/Ludonimbus-NX/releases/latest), copy it to `/switch/` on the SD card and open it from the homebrew menu. Use it on emuMMC, and back your saves up with a tool such as JKSV before the first time.

From 0.4.0 on it updates itself: when it opens, it asks GitHub whether there is a newer version, and About → Update on the Switch downloads it, checks its checksum and opens the new version by itself. Turn the question off with "Check for updates when opened". 0.3.0 and older are replaced by hand once: copy the new `ludonimbus.nro` over the old one.

## How it works

- The Switch normally talks to your PC over the **local network**. The cloud, the history of saves and conflicts are handled by Ludonimbus on the PC.
- In Ludonimbus the Switch is one more device; its saves are on the same card as that game in the emulator. Users with the same name sync with each other across your Switches.
- The client reads and writes the saves the system holds; it doesn't need `prod.keys`. When a game has no save of that user on this Switch yet, taking a save makes one; a save too small for what's written is made bigger.

## Turning it on, on the PC

1. In Settings → Big screen & Switch, turn on "Allow Switch connections". It is off by default.
2. The first time Windows asks whether Ludonimbus may access the network, choose Private networks.
3. Open Ludonimbus on the Switch, pick this PC from the list and compare the certificate fingerprint. If it isn't listed (some routers don't pass broadcasts on), choose "Enter the PC's address…": the address is shown on the PC under Settings → Big screen & Switch.
4. Click "Pair a new Switch" on the PC and type the pairing code on the Switch. The code is good for 5 minutes and stops working after 5 wrong tries. After that the Switch only accepts this PC.

Settings → Big screen & Switch lists the paired consoles: rename one, choose which users sync and whether they sync with users of the same name on your other Switches, or remove it.

![Settings → Switch](/screenshots/en/settings-switch.png)

## On the Switch

There's a tab per user that syncs, and each game shows its icon and status: Backed up, New saves on this Switch, Newer (another Switch or a version on the PC), Both changed, Not backed up. Y backs up everything, X refreshes, A opens a game:

- **Back up** puts its saves in the cloud and never overwrites: if another Switch saved meanwhile, both are kept. While the PC is still checking the game with the cloud, it waits for that first.
- **Take a save…** lists what can be taken, grouped by where it comes from: this Switch, kept saves, your other Switches, the versions on the PC (Ryujinx, for example). The saves on this Switch are kept in the cloud first.
- **Undo the last take** puts back what was there before (while you haven't played since).

On the Switch, Settings → Sync through chooses how it syncs: Automatic (the PC while it's on, the cloud directly while it's off), Only the PC, or Only the cloud, directly.

## Straight to the cloud (PC off) {#direct}

On the PC, under Settings → Big screen & Switch, turn on "Reach the cloud directly" for this Switch. The next time it connects to the PC it gets what it needs (kept encrypted on the SD card, with a key only this Switch has). From then on, when it can't reach the PC (or always, with "Only the cloud, directly" chosen on the Switch):

- **Back up** puts the saves straight into this Switch's inbox in the cloud, shown as "Backed up (waiting for the PC)". While Ludonimbus runs on the PC, it files them into the history every 5 minutes (or when you click "Take in now"), and the game library says how many are waiting and how many came in; a Switch back on the network has the PC take them in at once. A game only the Switch has gets a cover from the PC automatically (with a SteamGridDB API key).
- **Take a save** gets this user's newest save, and the newest of each version on the PC: Ryujinx, Eden, recompilations, and the PC version of games with a rule (Stardew Valley, for example). The PC readies them for it beforehand, converted where needed. Older versions are taken while the PC is on; for anything the PC hasn't readied yet, the Switch says to take it through the PC.

Works with WebDAV (Nutstore too), S3 and Google Drive. Google Drive gets a sign-in in the browser for this Switch alone. After you turn direct access off or remove the Switch, it deletes the connection it was given the next time it connects to the PC; until then that stays valid (Ludonimbus 0.3.0 on a Switch set to "Only the cloud, directly" doesn't ask the PC: choose Automatic under Sync through first; newer versions ask). If the Switch is lost, change the WebDAV password or S3 key at the cloud; for Google Drive, remove Ludonimbus at [myaccount.google.com/permissions](https://myaccount.google.com/permissions), which signs out every device, so connect each one again (Google can't revoke a single device). Quark, Baidu Netdisk and folders on the PC are only reached through the PC: the switch is greyed out and says why.

## With the other versions

- **Switch emulators**: the same game syncs between the console, Ryujinx and Eden by default: the one added later goes on from the progress there is. Where each already has progress of its own, turn it on in the "Sync" row on the game's page on the PC; with several users on this Switch, that is also where you choose which one to sync with.
- **Recompilations**: the recompilations of Monster Hunter Generations Ultimate, Super Smash Bros. Ultimate, Pokémon Legends: Z-A, Metroid Prime 4, The Legend of Zelda: Skyward Sword HD and Hyrule Warriors: Definitive Edition keep the same files as the Switch version and sync with it by default too, see [Several versions of one game](../sync/game-versions.md#rule).
- **The PC version**: its save format is usually different, so the two don't sync by default. For games in the rule list (such as Stardew Valley), [Save conversion](../sync/convert.md) on the PC, or taking the save on the Switch, brings the progress over and converts it for you. After one such conversion you can also turn on syncing on the PC, and the PC version then stays in step, see [Versions with different save formats](../sync/game-versions.md#converted).
- A save made by a newer version of the game in an emulator may not be readable by an older version on the console: update the game on the console to the same version first.
