<p align="center">
  <img src="app/public/app-icon.svg" width="112" alt="Ludonimbus">
</p>

<h1 align="center">Ludonimbus</h1>

<p align="center">
  <b>Your personal cloud hub for game data</b><br>
  Saves, play time, achievements and screenshots in your own cloud storage. Steam Cloud for non-Steam games, emulators and recompiled games.
</p>

<p align="center">
  <a href="https://github.com/Shupian0510/Ludonimbus/releases/latest"><img alt="Download" src="https://img.shields.io/badge/Download-1a9fff?style=for-the-badge&logo=github&logoColor=white"></a>
  &nbsp;
  <a href="https://discord.gg/Y6vJfBtfeF"><img alt="Join the Discord" src="https://img.shields.io/badge/Join%20the%20Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white"></a>
  &nbsp;
  <a href="https://shupian0510.github.io/Ludonimbus/en/"><img alt="Documentation" src="https://img.shields.io/badge/Docs-2b3a55?style=for-the-badge&logo=readthedocs&logoColor=white"></a>
</p>

<p align="center">
  <a href="https://github.com/Shupian0510/Ludonimbus/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Shupian0510/Ludonimbus?label=latest&color=1a9fff"></a>
  <img alt="Windows · Linux · Steam Deck" src="https://img.shields.io/badge/Windows%20%C2%B7%20Linux%20%C2%B7%20Steam%20Deck-0078d4">
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-4c1"></a>
  <a href="https://discord.gg/Y6vJfBtfeF"><img alt="Discord" src="https://img.shields.io/badge/chat-Discord-5865F2?logo=discord&logoColor=white"></a>
</p>

<p align="center">
  <a href="README.zh-CN.md">简体中文</a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Shupian0510/Ludonimbus/issues">Report a problem</a>
</p>

<p align="center">
  <img src="website/public/showcase/library.webp" width="900" alt="The Ludonimbus game library: covers of every game with their sync status and play time">
</p>

---

Steam Cloud only works for games bought in the Steam store. The emulators, recompiled games, ports and other games you add to Steam keep their saves on your PC only, so they are easy to lose when you reinstall a game, move it to another folder, update an emulator or switch PCs. And one game on Steam, in the Xbox app, in an emulator and on a Switch has four separate progresses.

Ludonimbus is a free, open-source tool that puts all of it in **your own** cloud storage (Google Drive, Nutstore, a NAS, WebDAV / S3, Baidu Netdisk, Quark or any folder), with no third-party servers:

- saves are always uploaded, and every version is kept;
- games started from Steam are brought up to date before they start, like Steam Cloud;
- when to carry saves between platforms, versions and emulators is up to you.

Use cases: [cloud saves for non-Steam games](https://shupian0510.github.io/Ludonimbus/en/non-steam-cloud-saves/) · [emulator save sync](https://shupian0510.github.io/Ludonimbus/en/emulator-cloud-saves/) · [recompiled game saves](https://shupian0510.github.io/Ludonimbus/en/recompiled-game-saves/) · [syncing saves with Google Drive](https://shupian0510.github.io/Ludonimbus/en/google-drive-save-sync/) · [how it compares to Ludusavi and OpenSave](https://shupian0510.github.io/Ludonimbus/en/comparison/)

## Features

**Saves and sync**

- **Works like Steam Cloud**: press Play in Steam as usual. Newer saves in the cloud are pulled before the game starts and new saves are uploaded after it exits. Steam still tracks your play time, and a game's page in Steam shows the cloud save status with a one-click sync.
- **One card per game**: the Steam, Xbox app, Epic, GOG, emulator and Switch versions of a game sit on one card. The Sync row on its page shows which devices and versions it syncs with, and turns them on and off: those with the same saves (a Switch and its emulators, say) are joined by default, another store's can be turned on. When a version that isn't joined has newer progress, you're told.
- **Save conversion**: use saves in another version of the same game: Xbox app ↔ Steam, Switch ↔ Ryujinx / Eden, Stardew Valley PC ↔ Switch, Majora's Mask N64 recompilation ↔ Project64, and six Switch games' recompilations ↔ the Switch. What was there is kept first, so it can be undone.
- **Online auto-sync**: turned on for a game, newer progress from your other devices comes in by itself in the background, also for games not started from Steam. It's only written while the game is closed and the saves here haven't changed, with a copy kept first.
- **Version history**: every sync leaves a save with its time, device, source and how long you had played, also shown as a branch tree. Restore any of them (with undo), keep one as a backup, name it, or export it for a friend. Deleted ones go to Recently deleted first.
- **Deleting a game doesn't lose its saves**: after reinstalling, moving the game or switching PCs, they come back on the first launch. Saves that went missing here are never uploaded as empty.
- **Conflicts keep both sides**: when two devices both changed the saves, you choose which one to use, and the other is kept. Which one is newer is never decided by the PC's clock.
- **Works offline**: if the cloud can't be reached, the game starts anyway; saves are uploaded once you're back online.

<table>
  <tr>
    <td width="50%"><img src="website/public/showcase/save-conversion.webp" alt="Save conversion between the Xbox app and Steam versions of a game"></td>
    <td width="50%"><img src="website/public/showcase/version-history.webp" alt="Version history of a game's saves, with a branch tree"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Save conversion</b>: carry saves from the Xbox app to Steam, and back</sub></td>
    <td align="center"><sub><b>Version history</b>: every save kept, restore any of them</sub></td>
  </tr>
</table>

**Library**

- **Add games without hunting for saves**: games installed by Steam, the Xbox app, Epic, GOG, EA, Ubisoft and others, listed by platform; an emulator's folder lists all its games, even those without saves yet; recompiled games, standalone PC games and thousands of games with saves on this PC are recognised. For the rest, "play and find" lists the folders a game just wrote to.
- **One place per emulator**: each emulator has a Manage panel: change its program once for all its games, add game folders, and add new games by themselves once they have saves.
- **One-click Add to Steam**: games that aren't in Steam (Xbox app games too) are added in one click, with Steam still running. Cover, background, logo and icon are set from SteamGridDB automatically or by you, and follow you to Steam and your other devices. Rename a game and Steam follows; if Steam loses play time or shows achievements wrong, one click puts them right.
- **Organized like Steam**: favourites, collections and your own order (drag the cards), synced both ways with Steam's collections.
- **Play time, achievements and screenshots**: play time counted by Steam, Xbox, Epic, Ryujinx, Eden, Cemu, PPSSPP and Dolphin, each hour counted once, with where each part comes from and a fix for anything counted wrong or missed; achievements from Steam, Xbox and RetroAchievements; Steam screenshots in your cloud.
- **Game files backup**: emulated games, recompiled games and games you added can have their game files backed up too (Switch games with their update and DLC), never with keys, firmware or BIOS; files already in your cloud are referenced instead of uploaded again.

<table>
  <tr>
    <td width="50%"><img src="website/public/showcase/game-page.webp" alt="A game's page with its Ryujinx, Cemu and Switch versions"></td>
    <td width="50%"><img src="website/public/showcase/artwork.webp" alt="Choosing a game's cover from SteamGridDB"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>One card per game</b>: the Ryujinx, Cemu and Switch versions side by side</sub></td>
    <td align="center"><sub><b>Artwork</b>: covers, logos and backgrounds, in Ludonimbus and in Steam</sub></td>
  </tr>
</table>

**Everywhere you play**

- **Windows, Linux, Steam Deck and DroidDeck** (Linux in preview): x86-64 and ARM64 AppImages for Linux; on Steam Deck and DroidDeck the Decky plugin installs in one click, syncs in Game Mode, and shows status and conflicts in the quick access menu.
- **Big screen mode**: an interface for controllers, on handhelds and TVs, with the glyphs of your controller and Play right there.
- **Switch console** (homebrew, preview): an app that looks and works like the Switch's own menus, syncing through your PC, or straight to the cloud while the PC is off.
- **One-click feedback**: Feedback at the bottom of the sidebar, for a misdetected game, a missing conversion rule or saves that weren't found: a report without personal data goes to the developer, no GitHub account needed.
- **English and Chinese**: the interface follows the system language and can be switched in Settings. A first-run guide helps you get started.

<p align="center">
  <img src="website/public/showcase/big-screen.webp" width="760" alt="Big screen mode for controllers, on handhelds and TVs"><br>
  <sub><b>Big screen mode</b>: made for controllers, on handhelds and TVs</sub>
</p>

## Download and install

From [Releases](https://github.com/Shupian0510/Ludonimbus/releases/latest):

| Device | Download | How to install | Notes |
|---|---|---|---|
| Windows 10 / 11 (64-bit) | `Ludonimbus_x.y.z_x64-setup.exe` | [Windows](https://shupian0510.github.io/Ludonimbus/en/guide/install.html#windows) | Installs for the current user, no administrator rights needed |
| Linux (x86-64), Steam Deck | `Ludonimbus-x.y.z-x86_64.AppImage` | [Linux and Steam Deck](https://shupian0510.github.io/Ludonimbus/en/guide/install.html#linux) | Preview; one file that installs itself, Decky plugin with one click |
| Linux (ARM64), DroidDeck | `Ludonimbus-x.y.z-aarch64.AppImage` | [DroidDeck](https://shupian0510.github.io/Ludonimbus/en/guide/install.html#droiddeck) | Preview; DroidDeck's "Import from GitHub" picks it |
| Switch (Atmosphère) | `ludonimbus.nro` from [Ludonimbus-NX](https://github.com/Shupian0510/Ludonimbus-NX/releases/latest) | [Switch](https://shupian0510.github.io/Ludonimbus/en/guide/install.html#switch) | Copy to `sdmc:/switch/`, pair under Settings → Big screen & Switch on the PC |

On Windows you can also run `winget install Shupian0510.Ludonimbus`. A new version reaches winget a day or two after its release.

Ludonimbus offers one-click updates when a new version is out (Windows and Linux, also in big screen mode). Each release's notes list the files for every platform with their install guides; all of them: [installation](https://shupian0510.github.io/Ludonimbus/en/guide/install.html).

> The Windows installer isn't code-signed yet, so you may see warnings while downloading or installing:
>
> - **The browser says the file "isn't commonly downloaded"**: in Edge, hover the download, click "…" → "Keep" → "Show more" → "Keep anyway"; in Chrome, click "Keep".
> - **Running it shows "Windows protected your PC" or "Unknown publisher"**: click "More info" → "Run anyway".

## Quick start

1. **Connect a cloud**: the first-run guide walks you through it; you can change it later under Settings → Cloud & network:
   - **Google Drive**: sign in in your browser.
   - **Nutstore**: create an app password on Nutstore's website and enter your account and that password.
   - **Baidu Netdisk, Quark** (experimental): sign in with a Baidu account or scan a QR code with the Quark app; connected through the open-source OpenList.
   - **WebDAV**: a NAS such as Synology or QNAP, Nextcloud, or [OpenList](https://github.com/OpenListTeam/OpenList) / AList.
   - **S3-compatible storage**: MinIO on a NAS, Aliyun OSS, Tencent COS, Cloudflare R2.
   - **Folder**: a folder synced by OneDrive / Google Drive for desktop, a NAS share, an external drive.
2. **Add games**: Add game has a tab each for platform games, emulator games and other games; tick and add, then it shows what's left to set up.
3. **Add to Steam**: games that aren't in Steam get "Add to Steam", and sync by themselves when started from Steam.
4. **A second device**: install Ludonimbus and connect the same cloud; games already in the cloud show as grey cards, open one and "Restore from cloud".

When you close the window, Ludonimbus stays in the system tray; it starts with your computer by default and uploads new saves in the background. Detailed steps for each cloud and feature: [documentation](https://shupian0510.github.io/Ludonimbus/en/guide/quick-start.html).

## Cloud save status inside Steam

<p align="center">
  <img src="website/public/showcase/steam-page.webp" width="760" alt="A game's page in Steam showing Ludonimbus cloud saves: up to date, with a sync button">
</p>

Under Settings → Steam, click "Install" for the Steam plugin ([Millennium](https://github.com/SteamClientHomebrew/Millennium) on Windows, [Decky](https://decky.xyz/) on Steam Deck). Then:

- the play bar of a game's page in Steam shows its cloud save status, live while starting, playing and uploading, with a sync button;
- "Play time" shows the time from all your devices;
- adding to Steam, changing artwork and syncing collections don't need Steam to restart.

It only shows for games Ludonimbus manages; other Steam games are untouched. Millennium and Decky aren't official Valve components; Ludonimbus downloads them from their official release pages only when you click Install, and the plugin can be removed in the same place.

## Supported games

**Recompiled games and ports** (recognized by their program, 140+): Ship of Harkinian, 2 Ship 2 Harkinian, Zelda 64: Recompiled, Unleashed Recompiled, OpenGOAL (Jak 1–3), Longshot (Ocarina of Time), MHGU Recomp, Skyward Recomp and more, plus the projects in [RecompLauncher](https://recomplauncher.com/)'s catalog that declare where they save. Games installed with RecompLauncher are listed straight away when scanning.

**Emulators**:

| Emulator | Platform | Sync |
|---|---|---|
| Ryujinx, Ryubing | Switch | Per game; finds the current user profile's saves on each PC and creates them on a new PC |
| Eden, Citron, Sudachi, Suyu, yuzu | Switch | Per game; the same saves as Ryujinx and the Switch console |
| Dolphin | GameCube / Wii | Per game (GameCube needs GCI folder memory cards, Dolphin's default) |
| Cemu | Wii U | Per game; reads the MLC folder set in Cemu |
| Project64 | N64 | Per game (by the name in the ROM) |
| Azahar, Citra, Lime3DS | 3DS | Per game |
| RPCS3 | PS3 | Per game |
| shadPS4 | PS4 | Per game |
| PPSSPP | PSP | Per game |
| Vita3K | PS Vita | Per game |
| RetroArch | Many | Per game (by file name) |
| PCSX2 | PS2 | Whole emulator (memory cards are shared by all games) |
| DuckStation | PS1 | Whole emulator |
| Xenia | Xbox 360 | Whole emulator |

Portable and installed builds are both found, and on Linux also Flatpaks, AppImages and EmuDeck's folders; only saves are synced, never keys, firmware or caches.

**Other games**: where ordinary PC games save comes from [Ludusavi](https://github.com/mtkennerly/ludusavi)'s database, which covers thousands of games. For games it doesn't know, pick from suggestions by game engine and common locations, "play and find", or choose the folder yourself.

Rules are welcome in [`rules/games`](rules/games) (games and conversion), [`adapters/builtin.yaml`](adapters/builtin.yaml) (recompiled games) and [`adapters/emulators.yaml`](adapters/emulators.yaml) (emulators), or send one from the app with "Report this problem".

## How it works

```text
Play in Steam
  ↓
ludonimbus-run: pull newer saves from your cloud
  ↓
start the game, wait until it and its launcher have fully exited
  ↓
upload the new saves as a new version
```

For games added to Steam, the shortcut first starts Ludonimbus's small helper `ludonimbus-run`, which syncs before and after the game; the shortcut's name, icon, artwork and play time stay the same. A save uploaded once is never modified afterwards and records its device, time and the save it follows, so any sync can be taken back.

## Privacy and security

- **Saves only travel between your devices and your cloud.** The developer has no save servers and collects no data.
- **Google Drive access is limited to files Ludonimbus created**, and ones you choose in Google's picker for a game-file backup. Your saves are in a "Ludonimbus" folder in your Drive, viewable and downloadable on the web.
- **Passwords and sign-ins stay on this device**: WebDAV / S3 passwords in the system's credential store; Quark and Baidu sign-ins in an OpenList that only listens on this PC; Xbox and Epic sign-ins too. Baidu tokens are refreshed through OpenList's token service.
- **A Switch with direct cloud access** keeps the connection encrypted on its SD card, with a key only that Switch has; Google Drive gets a sign-in for that Switch alone. After you turn direct access off on the PC, the Switch deletes it the next time it connects to the PC.
- **Reports are sent only when you click**: you see and can edit the whole text first, with user names, emails and tokens removed from paths. Reports sent through the developer's server become public GitHub issues; attached saves are seen by the developer only and deleted after 90 days.
- **The Steam plugin only shows status and edits shortcuts**: it talks to Ludonimbus through a local interface that only listens on this PC and needs a token made at each start; it never touches your cloud account.
- See the [privacy policy](https://shupian0510.github.io/Ludonimbus/en/privacy.html).

## FAQ

<details>
<summary><b>Does it sync games I don't start from Steam?</b></summary>

It uploads them: while Ludonimbus is in the tray, it notices when the game exits and backs it up. Pulling the newest saves before the game starts needs a start from Steam; or turn on online auto-sync for the game, and newer progress from your other devices comes in by itself.
</details>

<details>
<summary><b>I played on two PCs and the saves conflict. What now?</b></summary>

Before the game starts you're asked whether to use the cloud's saves or this PC's. Both stay in the game's Saves tab, so you can switch back at any time.
</details>

<details>
<summary><b>Can I use Baidu Netdisk, Nutstore or Quark?</b></summary>

Yes. Nutstore connects with an app password; Baidu Netdisk (sign in with a Baidu account) and Quark (scan a QR code with the Quark app) connect through the open-source OpenList, downloaded the first time (both experimental). Speed and reliability depend on the netdisk and OpenList's driver. See the [documentation](https://shupian0510.github.io/Ludonimbus/en/clouds/).
</details>

<details>
<summary><b>Do Xbox app (PC Game Pass) games work?</b></summary>

They can be added to Steam: Ludonimbus starts them through `gamelaunchhelper.exe` in the game folder and uploads once the game itself exits. Their saves can be carried to the Steam version (writing into the Xbox version is experimental and only done when you choose it). Signed in to Xbox, you also see the play time and achievements Xbox counted.
</details>

<details>
<summary><b>Should I add games from the Steam store?</b></summary>

You don't have to: Steam Cloud already syncs them. Choose Back up for a second copy with history (Steam Cloud keeps syncing, Ludonimbus only keeps a copy), or Sync to sync it with other versions and devices; see the [documentation](https://shupian0510.github.io/Ludonimbus/en/steam/steam-cloud.html).
</details>

<details>
<summary><b>What happens to my old saves when I switch clouds?</b></summary>

After connecting a new cloud, Settings offers to copy the saves from the old one. All versions are copied and the old cloud isn't modified; if it's interrupted, click again and it continues where it stopped.
</details>

<details>
<summary><b>What should I do before uninstalling Ludonimbus?</b></summary>

Turn off Steam auto-sync on each game's page, and the Steam shortcut goes back to how it was; Steam games synced by Ludonimbus go back to Back up or Don't back up first, which turns their Steam Cloud on again. Your saves and versions stay in the cloud: reinstall Ludonimbus and connect the same cloud to get them back.
</details>

<details>
<summary><b>Does it support macOS?</b></summary>

Not yet. Windows, Linux (Steam Deck and DroidDeck included) and the Switch console: see the download table above.
</details>

More questions and troubleshooting: [FAQ and troubleshooting](https://shupian0510.github.io/Ludonimbus/en/reference/faq.html).

## Roadmap

- [x] Cloud sync, auto-sync, version history, conflicts, auto-update; WebDAV, S3, Google Drive, Nutstore, Baidu Netdisk, Quark
- [x] Scanning for games; one-click Add to Steam; SteamGridDB artwork; the Steam plugin
- [x] Play time, achievements, screenshot sync; game files backup
- [x] One card per game, save conversion, online auto-sync, several devices (1.0)
- [x] Linux, Steam Deck, DroidDeck; big screen mode; the Switch console through the PC or straight to the cloud (1.0)
- [x] Xbox and Epic accounts; one-click reports (1.0)

**Later**

- [ ] Discord status
- [ ] Ludonimbus's game info and settings on a game's page in Steam
- [ ] macOS

## Contributing

Issues and pull requests are welcome, especially new emulator and game save rules. Questions, ideas and preview builds: [Discord](https://discord.gg/Y6vJfBtfeF). Building from source and development notes: [`docs/development.md`](docs/development.md).

## Credits

- [Ludusavi](https://github.com/mtkennerly/ludusavi) (MIT): the save location database and lookup; the installer bundles its official program.
- [RecompLauncher](https://recomplauncher.com/): save locations of recompiled games come from its game catalog.
- [Millennium](https://github.com/SteamClientHomebrew/Millennium) (MIT) and [Decky Loader](https://github.com/SteamDeckHomebrew/decky-loader) (GPL-2.0): Steam client plugin frameworks. Ludonimbus doesn't bundle them; they are downloaded from their official release pages only when you click Install.
- [OpenList](https://github.com/OpenListTeam/OpenList) (AGPL-3.0): connects Quark and Baidu Netdisk, downloaded from its official release page when first used.
- [XGP-save-extractor](https://github.com/Z1ni/XGP-save-extractor) (MIT): how Xbox app save containers are read, and what each game's save files are called; its per-game rules are in `adapters/xbox-saves.yaml`. Writing follows [AbioticEditor's notes on the Game Pass format](https://christophervr.github.io/AbioticEditor/reference/game-pass-format).
- [borealis](https://github.com/xfangfang/borealis) (Apache-2.0): the Switch app's interface.
- [Kenney Input Prompts](https://kenney.nl/assets/input-prompts) (CC0): the big screen's controller button glyphs.
- [Tauri](https://tauri.app/)
- [SQLite](https://sqlite.org/) (public domain) and [rusqlite](https://github.com/rusqlite/rusqlite) (MIT): the database of this device's sync records.

## License

[MIT](LICENSE) © Shupian0510
