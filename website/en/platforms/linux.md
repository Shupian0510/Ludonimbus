# Linux, Steam Deck and DroidDeck (preview)

Since 1.0 there is a Linux version, for Steam Deck (SteamOS), Bazzite, ordinary Linux desktops and DroidDeck on Android handhelds. It comes for x86-64 and ARM64 (aarch64).

It is a **preview**: the syncing is the same as on Windows, but it hasn't been tried on enough real devices yet. Please report problems on [GitHub Issues](https://github.com/Shupian0510/Ludonimbus/issues).

## Install

On a Deck, switch to Desktop Mode first. From [Releases](https://github.com/Shupian0510/Ludonimbus/releases/latest), pick one:

**Just the AppImage** (simplest): `Ludonimbus-<version>-x86_64.AppImage` (`-aarch64` on ARM devices). Make it executable (tick "Is executable" in its properties, or `chmod +x`) and double-click it. AppImage managers (Gear Lever, AppImageLauncher) work too.

**With the install script**: download `Ludonimbus-linux-x86_64.tar.gz` (`-aarch64` on ARM), unpack it, and in the unpacked folder run:

```bash
./install-linux.sh
```

It installs into your home folder and needs no root, so it also works on SteamOS and Bazzite, where the system partition is read-only.

| What is installed | Where |
|---|---|
| The app (for Desktop Mode) | `~/.local/share/ludonimbus/Ludonimbus.AppImage`, with a "Ludonimbus" entry in the application menu |
| The small program that syncs saves when a game starts from Steam | `~/.config/Ludonimbus/bin/ludonimbus-run` |
| The background service (for Game Mode) | the AppImage above, run with `--agent`, started when you log in |

- **Update**: check for updates in Settings → About; the app downloads the new version, replaces its AppImage and restarts, and the background service moves to the new version too. Or download the new version and run `./install-linux.sh` again.
- **Uninstall**: `./install-linux.sh --uninstall`. Settings and sync records stay in `~/.config/Ludonimbus`.

With just the AppImage, turn the background service on in Settings → Big screen & Switch → Background service (installing the Decky plugin turns it on first too). If you move the AppImage, the background service follows it the next time you open it.

### DroidDeck {#droiddeck}

In DroidDeck on Android, "Import from GitHub" picks the latest ARM64 AppImage: use that one. You can also import the x86-64 AppImage from **Desktop → Add app → AppImage** with `Use FEX` left at `Auto`; Ludonimbus then turns off accelerated compositing for its window to avoid blank windows and startup crashes.

In DroidDeck it opens in [big screen mode](./handheld.md), the device is named DroidDeck by default and shows as a handheld in the device list. For the Decky plugin, see [In DroidDeck](#decky-droiddeck).

## First setup

Open Ludonimbus in Desktop Mode and set it up as on Windows: [connect a cloud](../clouds/index.md), [add games](../games/scan.md) and turn on [Steam auto-sync](../steam/auto-sync.md). Or add it to Steam and open it in Game Mode: big screen mode's own [getting started guide](./handheld.md#the-first-time) does the same with the controller, the Decky plugin and the background service included. Connect the same cloud as your Windows PC to continue your games on both, see [Multiple devices](../sync/devices.md). A new device is named after its model (Steam Deck, Steam Deck OLED); you can rename it in Settings.

Windows games running through Proton keep their saves in the prefix Proton makes for each game, and Ludonimbus looks for them there. If a game has never run through Proton on this device, start it once before syncing.

Emulators: scanning looks at the home folder's `Applications`, EmuDeck's `Emulation/tools`, installed Flatpaks and programs on PATH, and recognizes Steam ROM Manager shortcuts made with EmuDeck's launchers. An emulator's logo is the icon your desktop shows for it.

## Game Mode

Game Mode has no windows and no tray, so the background service does the syncing: saves are pulled before a game starts from Steam and uploaded after it exits. When you end a game with "Exit game" in the Steam menu, the background service uploads what didn't get uploaded in time.

Questions that need your choice at launch (a [conflict](../sync/conflicts.md), for example) show as a full-screen window you can answer with the controller, see [Big screen mode](./handheld.md).

### The Decky plugin {#decky}

With [Decky Loader](https://decky.xyz/) installed, you can add a Ludonimbus panel to the Quick Access Menu: the current game's cloud save status, "Sync now", resolving a conflict, the list of saves and "Make current".

In Desktop Mode, open Settings → Big screen & Switch (or use big screen mode's guide or settings) and click Install on the "Decky plugin" row: a terminal opens, type your password (sudo) when asked and it's done. Without Decky Loader, the same terminal runs its official installer first (choose Release). If you haven't set a password on the Deck yet, run `passwd` in a terminal first.

No terminal: click "Save ZIP" and the plugin goes to your Downloads folder; in Game Mode open Decky's settings → Developer, choose "Install Plugin from ZIP File" and pick the file.

If the panel says Ludonimbus isn't running: check that the "Background service" row says Running, or open Ludonimbus once in Desktop Mode.

#### In DroidDeck {#decky-droiddeck}

DroidDeck manages Decky itself, with no terminal and no password:

1. In DroidDeck, tap **Stop session**, open **More → Decky**, set Release channel to **Stable**, install Decky Loader and turn on **Enable**.
2. In Ludonimbus, click Install on the "Decky plugin" row: the plugin goes straight into DroidDeck's Decky.
3. In DroidDeck, tap **Stop session** and open Steam again: Ludonimbus is in the Quick Access Menu → Decky.

DroidDeck has no background service (there's no systemd), so the panel only has data while Ludonimbus is open: after opening Ludonimbus from Steam, don't quit it when you go back to Steam. In DroidDeck, "Save ZIP" puts the file in Android's Download folder, and **More → Decky → From ZIP** can import it too.

## Differences from Windows

- The plugin that [shows cloud status inside Steam](../steam/status-in-steam.md) is for desktop Steam on Windows; in Game Mode, use the Decky plugin.
- The Xbox app (Game Pass) version of a game exists on Windows only.
- The Flatpak can't update itself or open a terminal: install the Decky plugin with "Save ZIP", and the background service with `install-linux.sh --flatpak`.
