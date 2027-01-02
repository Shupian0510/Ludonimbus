Effective date: December 3, 2026 (updates the December 2, 2026 version: for backing up and restoring game files, you can choose files already in your cloud, and Ludonimbus reads those files: in Google's file picker for Google Drive, in Ludonimbus for other clouds, also when connected with your own Baidu app)

Ludonimbus is an open-source desktop application, mainly for Windows and also for Linux and the Steam Deck, that backs up and syncs game save files. It runs entirely on your computer. Normally it contacts no server run by the developer: the developer runs one service, which forwards problem reports, and it is used only when you report a problem and click "Send to the developer" (see [Problem reports](#problem-reports)). Apart from reports you send this way, the developer does not collect, receive, or store any of your data.

## Google user data the app accesses

If you choose to connect Google Drive, Ludonimbus asks for these permissions:

- `https://www.googleapis.com/auth/drive.file` — to create, read, update, and delete **only the files that Ludonimbus itself creates** in your Google Drive, and to access **files you choose yourself in Google's file picker**. It cannot see or change any other file in your Drive.
- `openid` and `email` — to show which Google account is connected inside the app.

## How the data is used

- Ludonimbus creates a folder named `Ludonimbus` in your Google Drive and stores in it: compressed copies of your game save files; information about each save (which device, when, file names, sizes, checksums, the game version that wrote it, a name you gave it); a record per game (its name, its identifiers on each platform, where its saves are kept, the shelves you put it on such as "Finished"); and a small file per device with its device name, operating system, app version and which games it has.
- These files are used only to provide the app's features: restoring a save, showing the list of saves, and syncing between your own devices.
- If you choose files already in your Drive in Google's file picker when backing up or restoring game files, Ludonimbus reads their names, sizes, checksums and a few short parts to tell which are the game's files. A backup keeps the matching files' ids, names and checksums, and restoring downloads them. Ludonimbus does not change or delete these files.
- Your email address is only displayed in the app's settings, and given to Google when its file picker is opened, so that it uses the same account.

## How the data is stored

- Data is transferred directly between your computer and Google's servers over HTTPS. It never passes through any server run by the developer.
- The Google sign-in token is stored on your computer in the Windows Credential Manager (on Linux the system keyring, or a file only your account can read on a Steam Deck and other systems with Game Mode, or when there is no keyring). App settings and sync state are stored locally in `%APPDATA%\Ludonimbus` (`~/.config/Ludonimbus` on Linux); logs stay on your computer, except the latest lines in a problem report you send (with your user name and the like taken out, see [Problem reports](#problem-reports)).
- Saves you delete in Ludonimbus stay in the `Ludonimbus` folder. You can put them back under Recently deleted in Ludonimbus for 30 days; after that Ludonimbus deletes them for good.

## Sharing

Ludonimbus does not sell, share, or transfer your data to anyone. The only data on the developer's server is saves you chose to attach to a report (see [Problem reports](#problem-reports)), deleted after 90 days and never passed on. It contains no advertising, analytics, or telemetry.

Ludonimbus's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.

## Your choices

- Disconnect Google Drive at any time in Ludonimbus under Settings → Cloud. This deletes the stored sign-in token from your computer.
- Revoke the app's access at [myaccount.google.com/permissions](https://myaccount.google.com/permissions). This signs out every device.
- Delete all data the app stored in your Drive by deleting the `Ludonimbus` folder in Google Drive.
- If you use a local or synced folder instead of Google Drive, no Google data is involved.
- If you connect Baidu Netdisk, see [Baidu Netdisk](#baidu-netdisk) below.
- If you connect Quark, Ludonimbus runs the open-source tool OpenList on your computer (listening only on this computer) and uses it to read and write the "Ludonimbus" folder in your Quark drive. The Quark sign-in is kept only in OpenList's data folder on your computer, and saves travel only between your computer and Quark; the sign-in is deleted when you disconnect.
- If you connect Baidu Netdisk through OpenList (experimental), the OpenList on your computer reads and writes the "Ludonimbus" folder in your netdisk the same way. You sign in on the page of OpenList's token service (api.oplist.org, run by the OpenList project, not by the developer), with that service's Baidu app: you sign in and allow access on Baidu's own page, Baidu hands the authorization to the token service, and the service hands the tokens back to the sign-in window. Afterwards the OpenList on your computer sends the refresh token to api.oplist.org now and then to renew Baidu's access token. The refresh token is kept only in OpenList's data folder on your computer and deleted when you disconnect; saves travel only between your computer and Baidu, never through api.oplist.org. To withdraw the authorization for good, remove OpenList in Baidu's account settings → authorization management. Connecting with your own Baidu app doesn't use this service; see [Baidu Netdisk](#baidu-netdisk).
- If you use a WebDAV server or S3-compatible storage, saves are sent only to the server you entered. Which server you connect to, and what runs behind it, is your own configuration. Its password or secret key is stored in the Windows Credential Manager on your computer and removed when you disconnect.
- If you enter a SteamGridDB API key to pick artwork, Ludonimbus sends the game names you search for to SteamGridDB with your key and downloads the images you choose. The key is stored in the Windows Credential Manager and can be deleted in Settings. No save data is sent to SteamGridDB.
- If you sign in to Xbox in Settings → Accounts, you enter a code on Microsoft's own page; Ludonimbus only receives the token Microsoft issues to it (scoped to `XboxLive.signin` and staying signed in) and uses it to ask the Xbox network (xboxlive.com) for the games you played, their play time and your achievements. The refresh token is kept in the credential store and what was read stays on this device; neither goes through the developer's servers. Signing out in Settings deletes the token, and you can also revoke it in your [Microsoft account's app permissions](https://account.live.com/consent/Manage).
- If you sign in to Epic Games in Settings → Accounts, you sign in on Epic's own login page (the window Ludonimbus opens keeps no cookies or history). Ludonimbus exchanges the result for your token with the Epic Games Launcher's public client and uses it to ask Epic for your play time in each game. The refresh token is kept in the credential store and what was read stays on this device; neither goes through the developer's servers. Signing out in Settings deletes the token.
- If you enter a RetroAchievements user name and Web API key, Ludonimbus uses them to ask retroachievements.org for your achievements in the games you linked and for those games' achievement lists, and downloads the achievement icons. The key is stored in the Windows Credential Manager and can be deleted in Settings.
- Ludonimbus connects to GitHub to check for new versions of itself, downloads new game rules from GitHub once a day (the request holds nothing about you; when GitHub can't be reached, they come from jsDelivr's mirror; Settings → About turns this off), lets Ludusavi download its game database from GitHub, downloads Millennium from its official GitHub releases when you install the Steam plugin, and downloads the open-source TrophyNX achievement rules for Switch games (the request holds only the game's Switch title id). The app on the Switch (from 0.4.0) also asks GitHub for a newer version when it opens, which can be turned off in its About. These requests contain no save data or account information.
- Ludonimbus reads the shortcuts, library and Steam Cloud settings in your Steam folder, to add games and to tell whether Steam Cloud syncs a game. When you turn on auto-sync or choose "Sync" for a game Steam installed, it changes that game's shortcut or launch options, keeping a copy of the original file on your computer. All of this stays on your computer.
- If you turn on "Allow Switch connections" (off by default), Ludonimbus accepts connections from the Switch consoles you paired, on your local network only, encrypted and with the certificate checked. Saves the Switch sends go to your cloud as described above; the pairing is kept only on your computer.
- If you turn on "Reach the cloud directly" for a Switch (off by default, per Switch), this computer hands that Switch your cloud's sign-in over the encrypted local connection (a WebDAV app password, an S3 key, or a Google sign-in made in the browser for that Switch alone). The Switch keeps it encrypted on its SD card with its own console's key, and while the computer is off it goes to your cloud itself: its backups go into its own folder there, and the computer takes them into the save library when it runs next. Saves travel only between the Switch and your cloud, never through the developer's servers. When you turn it off or remove the Switch, the computer deletes its own copy of the Google sign-in made for the Switch, and the Switch deletes the connection it was given the next time it connects to the computer; until then that stays valid. To end it right away, change the WebDAV password or S3 key at the cloud, or for Google remove Ludonimbus at [myaccount.google.com/permissions](https://myaccount.google.com/permissions) (Google can't revoke a single device, so every device is signed out).
- A `.lnsave` file you export from the Saves tab holds the save files themselves and the game's name, its identifiers on each platform, the platform, the time and the game version. It holds no device name, device ID, account or local folders. It stays where you save it, and you decide whom to give it to.

## Game files already in your cloud {#files-in-cloud}

When backing up or restoring game files you can click "Choose from the cloud…" to say that a big file is already in your cloud: a backup then needn't upload it, and a restore downloads it from there. Only then does Ludonimbus look outside its own folder (in Google Drive it sees only the files you choose in Google's file picker, as described above):

- It lists the folders you open in the dialog and, with "Find in this folder", that folder and those below it.
- Of files of the same size as your game's (or, when restoring, the backup's), it reads a few short parts to compare them.
- For the files it recognizes when backing up, it keeps their place in your cloud, size and checksum in the backup; later backups check that they are still there, and restoring downloads them.

These files are only read. They are never changed, moved or deleted, and not sent anywhere else.

## Baidu Netdisk {#baidu-netdisk}

Ludonimbus has no built-in Baidu Netdisk app. This applies only if you connect Baidu Netdisk with an app you registered on the Baidu Netdisk open platform yourself; the folder in your netdisk and the name shown in Baidu's authorization list are your app's name, with Ludonimbus used as the example below.

**Authorization.** Ludonimbus connects through the official API of the Baidu Netdisk open platform with the OAuth 2.0 device-code flow: it shows a code and a QR code, and you sign in to your Baidu account on Baidu's own authorization page (`openapi.baidu.com`) or in the Baidu Netdisk app, review the permissions and confirm. Your Baidu password is only entered on Baidu's page; Ludonimbus never sees it. The requested scope is `basic` and `netdisk`, as shown on the authorization page. Ludonimbus does not request or use full-drive access or user-level file deletion.

**Data processed.**

| Data | Purpose | Where it is kept |
|---|---|---|
| Authorization tokens (access / refresh token) | Access Baidu Netdisk on your behalf | Only in the Windows Credential Manager on your computer; deleted when you disconnect |
| Netdisk nickname | Show the connected account in Settings | Local settings file `%APPDATA%\Ludonimbus\config.json`, and its copy `config.last.json` in the same folder (what lost settings are put back from; removed from both when you disconnect) |
| Used / total space | Show storage use in Settings | Not stored; read when Settings opens |
| The saves and related data you choose to sync | Backup, restore and sync between your own computers | The folder 我的应用数据/Ludonimbus (My App Data/Ludonimbus) in your Baidu Netdisk |

The account-info API also returns fields such as the membership type; Ludonimbus neither stores nor uses them. The app folder (`/apps/Ludonimbus` in the netdisk) holds compressed copies of your saves with the information of each save (time, device name, file names, sizes, checksums, game version, a name you gave it), one small file per device (device name, operating system, app version, which games it has), the game definitions and records (identifiers on each platform, where the saves are kept, shelves), and, if you turn those features on, play time, Steam screenshots, custom artwork, achievement records and game backups.

**Access scope.** Ludonimbus writes only to that one folder and never changes or deletes any other file in your netdisk; normally it lists and reads only that folder too. The one exception is when you [choose game files already in your cloud](#files-in-cloud): it then lists the folders you open and reads the files you choose. Apart from that, Ludonimbus drops `..` from paths so that no path can point outside the folder, and Baidu's open platform restricts where an app may write on the server side.

**Revoking access.**

1. In Ludonimbus: Settings → Cloud → Disconnect. This deletes the Baidu authorization stored on your computer, and Ludonimbus stops accessing your Baidu Netdisk.
2. On Baidu's side: sign in to your Baidu account and open 账号设置 → 授权管理 (Account settings → Authorization management, [passport.baidu.com/v6/appAuthority](https://passport.baidu.com/v6/appAuthority)), find Ludonimbus and click 取消授权 (Revoke). The Ludonimbus authorization on every computer stops working at once.

The Baidu Netdisk entry in Ludonimbus's Settings explains both steps under "How do I revoke access?" and opens Baidu's page directly.

**Deleting data.**

- Deleting a save from a game's Saves tab ("More → Delete") moves it to Recently deleted, where you can put it back for **30 days**; after that it is deleted for good. You can also delete it for good from Recently deleted yourself.
- Automatic cleanup deletes older automatic history according to your retention settings. Backups, the newest save and the save each device last synced are never cleaned up automatically; a save you didn't choose, or one replaced by restoring, stays for at least 30 days.
- To delete everything Ludonimbus stored in Baidu Netdisk, delete the folder 我的应用数据/Ludonimbus. Revoking access does not delete these files by itself.
- All of these deletions happen only inside 我的应用数据/Ludonimbus.

**Your Baidu app's keys.** You enter your app's AppKey, SecretKey and app name to connect. The SecretKey is kept only in the Windows Credential Manager (the system keyring on Linux, or a file only your account can read on a Steam Deck and other systems with Game Mode, or when there is no keyring) and is never written to the settings file; it is deleted when you disconnect or switch to another app. The AppKey and app name are not secret and are kept in the local settings file. All three are sent only to Baidu (`openapi.baidu.com`, when signing in and renewing the authorization), never to the Ludonimbus developer or any third party.

## Problem reports {#problem-reports}

When a game was recognised wrongly, a conversion rule is missing, saves can't be found, or you give feedback in Settings → About, Ludonimbus writes a report for you. It is sent only when you click a button, and you see and can change the whole text first.

- **What a report holds**: the kind of problem; the game's name, platform, store IDs and the rule used; its save files' names and sizes (not their content); the Ludonimbus version, operating system and kind of cloud (no account); the latest few dozen log lines; and what you write yourself. Your user name in paths, e-mail addresses, passwords in web addresses, tokens and keys are taken out before you see it, and checked again when it is sent.
- **"Send to the developer"** opens an issue on GitHub through a forwarding service the developer runs. The issue's title and text **are public**: anyone can read them. The service doesn't store your IP address; it only counts briefly in memory to limit how many reports are sent.
- **Attaching saves** (optional, off by default): when ticked, the game's save files go with the report. They are kept only on the forwarding service's server, are not public, are used only by the developer to write rules and track problems down, and are **deleted after 90 days**. Tick it only for your own saves.
- **"Open on GitHub"** doesn't go through the developer's server: Ludonimbus opens GitHub's new-issue page and puts the report's text on the clipboard, and you paste and submit it (this needs a GitHub account).
- To have a report or its attachments sent with "Send to the developer" deleted, contact the developer as described under Changes and contact below with the issue's number; the developer deletes the issue's content and the attachments.

## Children

Ludonimbus is not directed at any particular age group, collects no one's personal information, and does not specifically process information about minors.

## Changes and contact

Changes to this policy will be published on this page and in the [GitHub repository](https://github.com/Shupian0510/Ludonimbus), and the effective date at the top will be updated. Questions: please open an issue at [github.com/Shupian0510/Ludonimbus/issues](https://github.com/Shupian0510/Ludonimbus/issues). Security issues: please report them privately through [GitHub private vulnerability reporting](https://github.com/Shupian0510/Ludonimbus/security/advisories/new) rather than in public. See also the [Terms of Service](./terms.md).
