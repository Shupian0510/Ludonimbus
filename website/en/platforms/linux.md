# Linux, Steam Deck and DroidDeck (preview)

Since 1.0 there is a Linux version, for Steam Deck (SteamOS), Bazzite, ordinary Linux desktops and DroidDeck on Android handhelds. It comes for x86-64 and ARM64 (aarch64).

It is a **preview**: the syncing is the same as on Windows, but it hasn't been tried on enough real devices yet. Please report problems on [GitHub Issues](https://github.com/Shupian0510/Ludonimbus/issues).

## Install

All it takes is one file: the AppImage. It installs itself: no root, nothing to unpack, no script to run in a terminal, also on SteamOS and Bazzite, where the system partition is read-only.

1. On a Deck, switch to Desktop Mode first. From [Releases](https://github.com/Shupian0510/Ludonimbus/releases/latest), download `Ludonimbus-<version>-x86_64.AppImage` (`-aarch64` on ARM devices).
2. In the file manager, right-click it → Properties → Permissions, tick "Is executable" (or `chmod +x`), then double-click it.
3. Ludonimbus copies itself into your home folder, adds "Ludonimbus" to the application menu, turns on the background service and opens again from where it was installed. You can delete the downloaded file afterwards; opening it (or an older file) later opens the installed one.

| What is installed | Where |
|---|---|
| The app | `~/.local/share/ludonimbus/Ludonimbus.AppImage`, with a "Ludonimbus" entry in the application menu |
| The small program that syncs saves when a game starts from Steam | `~/.config/Ludonimbus/bin/ludonimbus-run` |
| The background service (for Game Mode) | the AppImage above, run with `--agent`, started when you log in |

- **Update**: when a new version is out, Ludonimbus says so; "Update and restart" downloads it, replaces the AppImage and reopens it, and the background service and the Decky plugin move to the new version too. Big screen mode asks once after it opens; afterwards it's at the top of Settings, under "Update available". You can also download the new AppImage and double-click it: it replaces the installed one.
- **Uninstall**: run `~/.local/share/ludonimbus/Ludonimbus.AppImage --uninstall` once in a terminal. It removes the background service, the application menu entry, the launch wrapper and the program itself, and, while Steam is closed, Ludonimbus in the Steam library. Settings and sync records stay in `~/.config/Ludonimbus`.

On a Steam Deck that has Decky Loader already, you don't need Desktop Mode: install Ludonimbus's Decky plugin first and Ludonimbus from its panel, see [The plugin came first](#decky-first).

Installed with `install-linux.sh` before? No need to reinstall: it put Ludonimbus in the same place, and in-app updates carry on.

### DroidDeck {#droiddeck}

In DroidDeck on Android, enter `Shupian0510/Ludonimbus` in **Add an app → GitHub**: it picks the latest ARM64 AppImage, use that one. DroidDeck keeps the AppImages it imports, so Ludonimbus doesn't copy itself there. You can also import the x86-64 AppImage in **Add an app → AppImage** with `Use FEX` left at `Auto`; Ludonimbus then turns off accelerated compositing for its window to avoid blank windows and startup crashes.

**Updates**: update from within the app: the window closes and a few seconds later opens again as the new version, and the Ludonimbus in Steam and DroidDeck's list of apps have it too. DroidDeck's list can update it as well. Only the x86-64 build of 1.1.1 and older must not be updated from within the app, it no longer opens afterwards: import the new AppImage again instead. If yours no longer opens already, update it in DroidDeck's list or import the new AppImage again; your settings and saves are kept.

In DroidDeck it opens in [big screen mode](./handheld.md), the device is named DroidDeck by default and shows as a handheld in the device list. The last step of its first-run guide adds Ludonimbus to Steam and installs the Decky plugin (see [In DroidDeck](#decky-droiddeck)), all with the controller: no Desktop Mode, no script.

In DroidDeck 0.8, [Quark](../clouds/quark.md) and [Baidu Netdisk](../clouds/baidu.md) need version 1.2.0 or newer. To type on their sign-in pages, swipe in from the right edge of the screen and pick PC keyboard in DroidDeck's menu.

## First setup

Open Ludonimbus in Desktop Mode and set it up as on Windows: [connect a cloud](../clouds/index.md), [add games](../games/scan.md) and turn on [Steam auto-sync](../steam/auto-sync.md). The last step of the first-run guide, "Set up this device", adds Ludonimbus to Steam (to open it from the library in Game Mode), installs the Decky plugin with one click and turns on the background service. Opened in Game Mode, big screen mode's own [getting started guide](./handheld.md#the-first-time) does the same with the controller. Connect the same cloud as your Windows PC to continue your games on both, see [Multiple devices](../sync/devices.md). A new device is named after its model (Steam Deck, Steam Deck OLED); you can rename it in Settings.

Windows games running through Proton keep their saves in the prefix Proton makes for each game, and Ludonimbus looks for them there. If a game has never run through Proton on this device, start it once before syncing.

Emulators: scanning looks at the home folder's `Applications`, EmuDeck's `Emulation/tools`, installed Flatpaks and programs on PATH, and recognizes Steam ROM Manager shortcuts made with EmuDeck's launchers. An emulator's logo is the icon your desktop shows for it.

## Game Mode

Game Mode has no windows and no tray, so the background service does the syncing: saves are pulled before a game starts from Steam and uploaded after it exits. When you end a game with "Exit game" in the Steam menu, the background service uploads what didn't get uploaded in time.

### Backed up without quitting the game {#playing}

A while after a game saved, once it isn't writing its saves any more, they are uploaded; before the Deck sleeps, too. So let the Deck sleep and pick up your PC: the saves taken before the game starts there are these.

- The saves are only read, nothing is written into the game. Two uploads are at least five minutes apart, more for larger saves; saves over 256 MB wait until you quit the game.
- Only the last one of a session stays, so it doesn't push out the rest of the history.
- After playing on another device, the game still open on the Deck has the old progress: quit it and start it again to get the new one. If you play on and save, you'll choose which saves to use when you quit, see [Conflicts](../sync/conflicts.md).
- Time asleep isn't play time.
- Settings → General & sync → "Back up while playing" (big screen mode: Settings) turns it off. Windows doesn't have it.

Questions that need your choice at launch (a [conflict](../sync/conflicts.md), for example) show as a full-screen window you can answer with the controller, see [Big screen mode](./handheld.md).

### The Decky plugin {#decky}

With [Decky Loader](https://decky.xyz/) installed, you can add a Ludonimbus panel to the Quick Access Menu: the current game's cloud save status, "Sync now", resolving a conflict, the list of saves and "Make current". If the game isn't in the library yet, "Add to Ludonimbus" adds it; choose Sync and from then on the newest saves are taken before it starts and uploaded after you quit (a Steam store game is switched to sync once you quit it). For a game already in the library, "Sync before launch too" does the same. Steam stays open. While a game runs the button is "Back up now", without quitting it.

A dialog tells you when there's something to do: two different progresses (choose one right there), or saves still not uploaded a while after playing. It doesn't interrupt a game you're playing: then it's a Steam notification in the corner, which opens the panel when pressed, such as for newer progress on another device (this one follows "Notify about newer saves in the cloud" in Settings). Nothing pops up while all is well.

In the first-run guide's "Set up this device", or under Settings → Big screen & Switch (big screen mode: Settings › Steam), click Install on the "Decky plugin" row: Decky Loader installs the plugin itself, with no terminal and no password. Installed in Game Mode, the panel shows right away; installed in Desktop Mode, it shows once you switch to Game Mode.

Without Decky Loader, Install opens a terminal that runs its official installer first (choose Release), which asks for your password (sudo); if you haven't set a password on the Deck yet, run `passwd` in a terminal first. Or install Decky Loader by the instructions on [decky.xyz](https://decky.xyz/) first, then come back and install the plugin with one click.

No terminal: click "Save ZIP" and the plugin goes to your Downloads folder; in Game Mode open Decky's settings → Developer, choose "Install Plugin from ZIP File" and pick the file.

If the panel says Ludonimbus isn't running: press "Start Ludonimbus". If that doesn't help, check that the "Background service" row in Settings says Running, or open Ludonimbus once in Desktop Mode.

#### The plugin came first, without Ludonimbus {#decky-first}

The plugin is only a panel; the Ludonimbus app syncs the saves. When the plugin came from a plugin catalog (DeckyHub, a third-party one, for example) or from `Ludonimbus-decky.zip` on the release page and the app isn't on the device yet, or after the app was deleted, the panel says so:

1. Press "Download and install". It downloads the latest AppImage from GitHub (about 110 MB), checks its signature, installs it in your home folder and turns on the background service, the same as downloading and opening it yourself; in DroidDeck, DroidDeck imports the download and has it in its list of apps. You can close the menu: it tells you when it's done. If the connection breaks, it goes on where it stopped; if it didn't work, press "Try again".
2. Press "Open Ludonimbus". It's added to your Steam library and opens in Game Mode, where the [getting started guide](./handheld.md#the-first-time) connects a cloud and adds games with the controller.

This needs version 1.2.0 or later.

#### In DroidDeck {#decky-droiddeck}

DroidDeck manages Decky itself, with no terminal and no password:

1. In DroidDeck, tap **Stop session**, open **More → Decky**, set Release channel to **Stable**, install Decky Loader and turn on **Enable**.
2. In Ludonimbus, click Install on the "Decky plugin" row: the plugin goes straight into DroidDeck's Decky.
3. In DroidDeck, tap **Stop session** and open Steam again: Ludonimbus is in the Quick Access Menu → Decky.

DroidDeck has no systemd, so the Decky plugin runs the background service itself: it starts when Steam opens and stops when Steam closes, and you don't have to open Ludonimbus first. After importing another version of the AppImage beside it in DroidDeck, open Ludonimbus from DroidDeck once (with Steam closed), and the Ludonimbus in your Steam library uses the new one. In DroidDeck, "Save ZIP" puts the file in Android's Download folder, and **More → Decky → From ZIP** can import it too.

## Differences from Windows

- The plugin that [shows cloud status inside Steam](../steam/status-in-steam.md) is for desktop Steam on Windows; in Game Mode, use the Decky plugin.
- The Xbox app (Game Pass) version of a game exists on Windows only.
- The Flatpak can't update itself or open a terminal: install the Decky plugin with "Save ZIP", and the background service with the repository's [`install-linux.sh`](https://github.com/Shupian0510/Ludonimbus/blob/main/scripts/install-linux.sh), run with `--flatpak`.
