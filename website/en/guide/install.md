# Download and install

Ludonimbus is downloaded from [GitHub Releases](https://github.com/Shupian0510/Ludonimbus/releases/latest) (x.y.z is the version):

| Device | Download |
|---|---|
| Windows 10 / 11 (64-bit) | `Ludonimbus_x.y.z_x64-setup.exe` |
| Linux (x86-64), Steam Deck | `Ludonimbus-x.y.z-x86_64.AppImage` (a Flatpak too, preview) |
| Linux (ARM64), DroidDeck | `Ludonimbus-x.y.z-aarch64.AppImage` |
| Switch (Atmosphère) | `ludonimbus.nro` from [Ludonimbus-NX](https://github.com/Shupian0510/Ludonimbus-NX) |

## Windows

1. Download `Ludonimbus_x.y.z_x64-setup.exe` and run it. It installs for the current user and **does not need administrator rights**.
2. Open Ludonimbus and follow the [Quick start](./quick-start.md). It starts with your computer by default and syncs from the tray.

Besides Ludonimbus itself, the installer contains:

- `ludonimbus-run.exe`: the small program Steam shortcuts start; it pulls before launch and uploads after exit.
- The official [Ludusavi](https://github.com/mtkennerly/ludusavi) program, used to find the saves of thousands of PC games.
- The Steam plugin file. It is only installed into Steam when you click Install in Settings; see [Cloud status inside Steam](../steam/status-in-steam.md).

The first time you open it, the [first-run guide](./first-run.md) helps you connect a cloud and start adding games.

### If Windows or your browser blocks it

The installer is not code-signed yet, so it may be stopped on the way:

- **The browser says the file "isn't commonly downloaded"**: in Edge, hover over the download, click "…" → "Keep" → "Show more" → "Keep anyway"; in Chrome, click "Keep".
- **Running it shows "Windows protected your PC" or "Unknown publisher"**: click "More info" → "Run anyway".

<!-- screenshot: smartscreen-warning (real-environment screenshot needed) -->

::: tip Why it isn't signed
Code-signing certificates cost money every year. Ludonimbus has applied for the free code signing that SignPath Foundation offers open-source projects; installers released after the approval will be signed (see the [Code signing policy](#code-signing-policy)). Until then, the installer is built automatically by GitHub Actions from the [public source code](https://github.com/Shupian0510/Ludonimbus), and you can build it yourself too.
:::

## Linux and Steam Deck

1. Download the AppImage for your architecture, make it executable (Properties → "Allow executing file as program" in the file manager, or `chmod +x`) and open it.
2. On a Steam Deck: open it in Desktop Mode, and under Settings → Big screen & Switch click "Install the Decky plugin". Type your password when the terminal asks (Decky Loader is installed first with its official installer if needed). From then on it syncs in Game Mode, and the quick access menu shows status and conflicts.

More (Flatpak, the background service, games on the SD card, EmuDeck): [Linux and Steam Deck](../platforms/linux.md).

## DroidDeck

In DroidDeck, "Import from GitHub" this repository; it picks the ARM64 AppImage. For the Decky plugin, "Save ZIP" under Settings → Big screen & Switch and import it in DroidDeck's plugin import. Opened in DroidDeck, Ludonimbus starts in [big screen mode](../platforms/handheld.md).

## Switch console

Copy `ludonimbus.nro` to `/switch/` on the SD card, open it from the homebrew menu and pair it with Ludonimbus on your PC. See [Switch console](../platforms/switch.md).

## Code signing policy {#code-signing-policy}

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Only installers that GitHub Actions builds from the [public source code](https://github.com/Shupian0510/Ludonimbus) are signed, and the maintainer approves every release before it is signed. Signed files show "SignPath Foundation" as the publisher.
- Committers and reviewers: [Shupian0510](https://github.com/Shupian0510)
- Approvers: [Shupian0510](https://github.com/Shupian0510)
- Privacy: Ludonimbus connects only to the services you set up (your cloud storage, SteamGridDB with your own key, the Xbox / Epic accounts you sign in to) and to GitHub, to check for updates and to download Ludusavi's game database; reports are sent only when you click. See the [Privacy policy](../privacy.md).
- The application to SignPath Foundation is in progress; installers are unsigned until it is approved.

::: info Interface language
Ludonimbus shows its interface in English when the system uses a language other than Chinese, and you can pick the language in Settings, see the [Quick start](./quick-start.md#labels).
:::

## Updates

When a new version is out, the Ludonimbus sidebar shows "New version x.y.z available". Open it to read what changed:

- "Update and restart" downloads and installs it, then reopens Ludonimbus. The installer's signature is verified, and your saves and settings are not affected. AppImages update the same way, and the background service moves to the new version.
- "Later" reminds you next time.
- You can also click "Check for updates" in Settings → About.

See the [Changelog](../reference/changelog.md) for what changed in each version.

## Uninstall {#uninstall}

Before uninstalling, put Steam back the way it was:

1. On the Settings tab of each game's page, turn off "Steam auto-sync"; its Steam shortcut goes back to how it was. For games Ludonimbus added to Steam, click "Remove from Steam". Steam games synced by Ludonimbus go back to Back up or Don't back up first, which turns their Steam Cloud on again.
2. If you installed the Steam plugin, click "Remove plugin" in Settings → Steam.
3. On Windows, uninstall Ludonimbus in Windows Settings → Apps; on Linux, delete the AppImage.

Your saves and versions stay in the cloud; reinstall Ludonimbus and connect the same cloud to get them back. Local settings and sync records are in `%APPDATA%\Ludonimbus` (Linux: `~/.config/Ludonimbus`); delete that folder if you no longer need it.
