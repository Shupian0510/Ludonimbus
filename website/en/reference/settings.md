# Settings

## Settings page {#app}

Click "Settings" in the sidebar.

![Settings](/screenshots/en/settings.png)

### Cloud

Connect, switch or disconnect your cloud; see [Choosing a cloud](../clouds/index.md). Once connected it shows the cloud type, account or address, and the space used (where the cloud reports it). If something is wrong with the cloud, it says it needs attention and why.

### Language / 语言 {#language}

Interface language: "Same as Windows", 简体中文 or English; it applies right away. By default it follows the Windows display language (Chinese for a Chinese Windows, English otherwise). The tray menu, the dialogs shown when a game starts from Steam and the [cloud status inside Steam](../steam/status-in-steam.md) use it too.

![Settings → Language](/screenshots/en/settings-language.png)

### General & sync

| Setting | Default | What it does |
|---|---|---|
| Pause auto-sync | Off | When on, this device neither uploads nor takes saves; they queue on this PC and go up in order once you continue. While paused, a line at the top of the game library has "Resume syncing" |
| Recently deleted | — | Games deleted from the library (see [Organizing the library](../games/organize.md#delete)) and the deleted saves of every game, which can be put back for 30 days (each game's own saves are on its Saves tab) |
| Automatic saves | The last 20, plus one a day for 30 days | Automatic saves beyond that (the automatic history on the Saves tab) are cleaned up. Backups stay for good, see [Saves](../sync/versions.md) |
| Network timeout | 8 seconds | The longest one request to the cloud may take |
| Wait for the cloud | 10 seconds | The longest a game waits for the cloud before it starts. When time is up the game starts and this round syncs after exit instead; a download of newer saves is waited for (you can choose "Play with this PC's saves") |
| Wait for the upload | 10 seconds | The longest the upload is waited for after a game exits. After that it carries on in the background and Steam shows the game as stopped |
| Always wait until it's done | Off | When on, quitting a game waits until the upload is done. For devices you shut down or put to sleep right after playing |
| Back up while playing | On | Only on the Steam Deck and other Linux devices. Uploads a game's saves now and then without quitting it, and before the device sleeps, see [Linux and Steam Deck](../platforms/linux.md#playing) |
| Sync new games | On | Games added on this device sync with the same version on your other devices by themselves. When off, turn it on in the "Sync" row on the game's page. Games that already sync are not changed, see [Multiple devices](../sync/devices.md#independent) |
| Sync across versions and platforms | On | Other versions and platforms with the same saves (a Switch and an emulator on the PC, for example) sync with each other by themselves. When off, turn it on in the "Sync" row on the game's page. Games that already sync are not changed, see [What is joined from the start](../sync/game-versions.md#defaults) |

The waiting times are explained in [How sync works](../sync/how-it-works.md#waiting). The switches apply at once; for the rest, click "Save" when done.

### Devices

The devices connected to the same cloud, this PC first. This PC can be renamed ("Rename"; the name shows in the list of saves and in conflict prompts, so with several devices pick names you'll recognise); a device you no longer use can be removed ("Remove"), which only deletes its entry in the cloud and keeps its saves. See [Multiple devices](../sync/devices.md#devices).

### Steam

| Setting | What it does |
|---|---|
| Steam location | The Steam folder Ludonimbus uses, detected automatically. With several Steam installs, or when none was found: "Quick scan" looks in the registry and the usual folders on each drive (click one if it finds several); "Choose again…" lets you pick the folder Steam is installed in (it has `steam.exe`). After picking one by hand, "Detect automatically" goes back |
| Steam account | With several Steam accounts, which account's shortcuts Ludonimbus reads and changes |
| Steam games | How many are backed up and how many are synced. "Choose…" opens the list where each game is set to "Don't back up", "Back up" or "Sync". See [Games Steam installed](../steam/steam-cloud.md) |
| Screenshot sync | Off (default) / Upload this PC's screenshots / Upload, and download other PCs' screenshots; see [Screenshot sync](../features/screenshots.md) |
| Launch wrapper | Where `ludonimbus-run.exe` is. If it says `ludonimbus-run.exe` can't be found, Steam auto-sync won't work; reinstall Ludonimbus |

### Collections {#collections}

One row per collection: rename, remove or add one, and choose where it shows with its "Library" and "Steam" switches. "Ludonimbus" at the top is the collection in Steam with your whole library; turn off its "Steam" switch if you don't want it. It is the same list as "Collections ▾" in the library's filter bar, and the same on every device. Showing them in Steam needs the Steam plugin. See [Organizing the library](../games/organize.md#manage).

### Other game platforms

One row each for Xbox, Epic Games, GOG, EA, Ubisoft Connect, Rockstar Games, Amazon Games and Battle.net: where its program is, and the folders chosen for it. "Scan for it" looks in the folders it usually uses on each drive; "Choose manually…" / "Add a folder…" picks the folder it installs games to; ✕ stops reading a chosen folder. The games in these folders show up under Add game → Platform games. See [Add games from this PC](../games/scan.md#platforms).

### Show cloud save status in Steam

Install, enable or remove the Steam plugin, and see the state of Millennium and the plugin. See [Cloud status inside Steam](../steam/status-in-steam.md).

### Achievements {#achievements}

| Setting | What it does |
|---|---|
| Show Steam's achievement popup for newly linked games | Each game can also turn popups on or off on its own Achievements tab |
| When Steam can't show it, use a small Ludonimbus window | That window is only visible over windowed or borderless fullscreen games |
| Test popup / Test in 8 seconds | Sends a test achievement to check that popups appear |
| PS4 trophy key | Needed for official PS4 trophy names, kept only on this PC; shadPS4's key is used automatically when set there. See [Achievements](../features/achievements.md#ps4-trophy-key) |
| RetroAchievements account | User name and Web API key (copy it from Settings → Keys on the RetroAchievements site); the key is kept in Windows Credential Manager |

### Cloud speed test {#speed-test}

Measures upload and download speed of your cloud and deletes its test files afterwards. Useful for estimating how long a [game backup](../features/game-backup.md) takes.

### Artwork (SteamGridDB)

Enter or delete your SteamGridDB API key. See [Artwork and SteamGridDB](../steam/artwork.md).

### About

| Item | What it is |
|---|---|
| Version | The current version; "Check for updates" checks right away |
| Game rules | Where games keep their saves, which versions have the same saves, and how the others are converted. New ones are downloaded once a day, without waiting for a release. Turn off "Update automatically", or check right away |
| Data folder | `%APPDATA%\Ludonimbus`: settings, sync records and logs; click to open. Don't let OneDrive, Syncthing or similar tools sync it: these are this device's own records, and several devices would overwrite each other's |
| Ludusavi | Where the bundled Ludusavi is; "Not found" only affects adding PC games from Ludusavi's database |
| Device id | This PC's unique id in the cloud |
| Links | Documentation, GitHub, reporting a problem, and "Show the first-run guide again" (see [First-run guide](../guide/first-run.md)) |

## Per-game settings {#per-game}

Open the "Settings" tab on a game's page.

![Game page: settings](/screenshots/en/game-settings.png)

| Setting | What it does |
|---|---|
| Name | The name shown in Ludonimbus |
| Source group | The game library groups games by this name; leave empty to detect it automatically. See [Game sources and groups](../games/sources.md) |
| Auto-sync | When off, starting / quitting the game no longer syncs; manual actions (Sync, backups) still work. It can also be changed under "More" on the game page |
| Upload timing | Tick "Upload when the game process exits, without waiting for the launcher to close" for launchers that stay open; needs "Game process" |
| Save locations | Folders or files to sync, one per line. Leave empty to use the built-in rule (the grey hint shows what it uses); for a game whose saves Ludusavi's database finds, empty means the locations in the database. Once you write some, only those are synced: see [`{ludusavi}`](#ludusavi-line) below. "Find saves…" lists folders with a similar name to tick and add; "Add folder…" lets you pick one |
| Exclude | Files not to sync, written the same way. "Exclude folder…" adds a folder you pick. It applies to this device only: other devices go on syncing their copies, and excluding files here never deletes them there. To keep the files out of the cloud, exclude them on every device |
| Game process | The game's real process name, for example `game.exe`, used to tell whether it's still running. Leave empty to use the built-in rule. "Choose program…" adds the file name of a program you pick |
| Launch options | Extra arguments passed to the game |

Click "Save settings" when done. The game's id on this device is shown at the bottom.

Save locations apply to this device only: other devices have their own, and the cloud's saves go into each device's, see [Each device's own save locations](../sync/devices.md#locations).

When this version syncs with another one (see [Several versions of one game](../sync/game-versions.md)), changing its save locations undoes the folders that were matched: its sync with that version is turned off and it goes back to its own progress. Turn it on again in the "Sync" row if you want it.

"Stop managing" at the bottom only makes Ludonimbus stop handling the game: the save files on this PC aren't deleted and the game plays as before, but nothing is uploaded, synced or checked any more. The saves already in the cloud stay; the game turns grey in the game library and can be restored from the cloud at any time. A Steam shortcut made by Ludonimbus is deleted too.

### Writing save locations

Each line starts with a root folder followed by a relative path; `*` matches any file name and `**` any number of folders.

| Root | Points to |
|---|---|
| `{install}` | The game folder (where the game program is) |
| `{appdata}` | `%APPDATA%` (`AppData\Roaming`) |
| `{localappdata}` | `%LOCALAPPDATA%` (`AppData\Local`) |
| `{documents}` | Your Documents folder |
| `{home}` | Your user folder |

Examples:

```text
{install}/save/**
{appdata}/MyGame/Saves/**
{documents}/My Games/MyGame/*.sav
```

Locations written with `{install}` follow the game folder, so saves go back to the right place after moving the game or switching PCs.

#### `{ludusavi}` {#ludusavi-line}

For a game whose saves Ludusavi's database finds, the save locations you write are the only ones synced; the database's are no longer used (that is how to correct them when they are wrong). To use both, keep a `{ludusavi}` line: it stands for the database's locations.

```text
{ludusavi}
{documents}/MyGame/Extra/**
```

When the list is empty, "Add folder…" and ticking folders in "Find saves…" put this line in first. "Exclude" applies to the files the database finds too.

## Tray

When you close the window, Ludonimbus stays in the system tray, where it watches games started outside Steam and answers the Steam plugin. The tray menu has "Open Ludonimbus" and "Quit".
