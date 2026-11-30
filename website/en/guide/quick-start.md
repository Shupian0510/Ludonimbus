# Quick start

Once Ludonimbus is installed, four steps get you going. The [first-run guide](./first-run.md) that opens the first time covers step 1 and makes the first backup of one game.

## 1. Connect a cloud

Open Settings → Cloud and pick one:

| Cloud | How to connect |
|---|---|
| **Google Drive** | Click "Connect Google Drive" and sign in in your browser. See [Google Drive](../clouds/google-drive.md) |
| **Quark** | Scan a QR code with the Quark app (experimental). See [Quark](../clouds/quark.md) |
| **WebDAV** | A NAS (Synology, QNAP…), Nextcloud, Jianguoyun, or a WebDAV service you run yourself, such as OpenList / AList. Enter the address, user name and password, then click "Test connection". See [WebDAV](../clouds/webdav.md) |
| **S3-compatible storage** | MinIO on a NAS, Cloudflare R2, Aliyun OSS, Tencent COS. See [S3-compatible storage](../clouds/s3.md) |
| **Folder** | A OneDrive / Google Drive desktop sync folder, a NAS share, a USB drive. See [Local / synced folder](../clouds/folder.md) |

Not sure which? See [Choosing a cloud](../clouds/index.md).

![Settings → Cloud](/screenshots/en/settings-cloud.png)

## 2. Add games

Open "Games" in the sidebar, click "Add game" at the top right and pick the games whose saves Ludonimbus should manage:

- **Game platforms**: the games Steam, Xbox, Epic, GOG and other platforms installed, listed by platform. Tick the ones you want and click "Add N", or "Add all"; Steam's games are added as "Back up" or "Sync", and other platforms' games can be added to Steam at the same time. A platform that wasn't found can be scanned for, or you choose the folder it installs games to.
- **Scan folders**: non-Steam games in Steam, games inside emulators, recomps, and PC games whose saves were found. Tick the ones whose saves are known and click "Add to the save library"; for the others click "Find the saves…" and follow the [save finder](../games/save-finder.md). For games kept elsewhere, click "Scan folder…" and pick the folder.
- **Add manually**: choose a game's program, a game inside an emulator, or only its saves.

See [Add games from this PC](../games/scan.md). The games you add show up on the Games page and in the "Save library".

![Add game → Scan folders](/screenshots/en/add-game-scan.png)

## 3. Turn on Steam auto-sync

- **Games already in Steam**: on the Settings tab of the game's page, turn on "Steam auto-sync". See [Steam auto-sync](../steam/auto-sync.md).
- **Games not in Steam yet**: click "Add to Steam…". You can add several at once, with artwork. See [Add to Steam](../steam/add-to-steam.md).

Changing Steam shortcuts requires closing Steam briefly; Ludonimbus closes and reopens it for you.

![Game page](/screenshots/en/game-detail.png)

## 4. Play as usual

From now on, start games from Steam: newer saves are pulled before the game starts and new saves are uploaded after it exits.

When you close the window, Ludonimbus stays in the system tray. Games you start outside Steam are backed up after they exit, too.

## Optional: see the status in Steam

In Settings → "Show cloud save status in Steam", click "Install". The play bar of a game's Steam library page then shows statuses like "up to date" or "uploading", with a sync button. See [Cloud status inside Steam](../steam/status-in-steam.md).

## Interface language {#labels}

Ludonimbus shows its interface in English when Windows uses a language other than Chinese, and you can pick the language in Settings → "Language / 语言" (see [Settings](../reference/settings.md#language)). Version 0.4 was Chinese only; update to follow this guide.

## What next

- Several PCs? See [Multiple devices](../sync/devices.md).
- Want to restore an earlier save? See [Saves](../sync/versions.md).
- Something wrong? See [FAQ and troubleshooting](../reference/faq.md).
