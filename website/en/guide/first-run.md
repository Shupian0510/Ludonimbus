# First-run guide

The first time you open Ludonimbus (no cloud connected, no games added), a short guide opens: connect a cloud, then get one thing done right away. On your first device that is the first backup of one game; on a device whose cloud already holds saves, it is restoring your progress here.

Every step can be skipped, and the close button in the top right ends it; you can open it again from Settings → About → "Show the first-run guide again".

## 1. Welcome

What Ludonimbus does. Below it you can switch the interface language (简体中文 / English); you can also change it later in [Settings](../reference/settings.md#language).

![First-run guide: welcome](/screenshots/en/guide-welcome.png)

## 2. Connect a cloud

Your saves go to your own cloud. Connecting works exactly as in Settings, see [Choosing a cloud](../clouds/index.md); the common ones come first and the rest are under "More clouds…".

If you already use Ludonimbus on another device, connect the **same** cloud here, see [Multiple devices](../sync/devices.md). Once connected, the guide looks at what the cloud holds, and the next steps depend on it.

![First-run guide: connect a cloud](/screenshots/en/guide-cloud.png)

## Your first device {#first-device}

When the cloud is empty, the guide takes you to a first backup.

### 3. Pick a game

Lists the games found on this PC; pick one. Add the rest later with "Add game" in the game library.

"Back up the saves of Steam games too" below the list is off by default. Ticked, every game Steam installed is added and gets a history of its own while Steam Cloud keeps syncing, and so are the ones installed later, see [Games Steam installed](../steam/steam-cloud.md); left off, you pick them later under "Add game".

![First-run guide: pick a game](/screenshots/en/guide-pick.png)

If no game was found that can be backed up right away, the guide offers "Add game", where you can [add one manually](../games/manual.md).

### 4. Look at the saves it found

Shows this game's save files on this PC. This step only reads; the saves on this PC aren't changed. Click "Back up to the cloud" to upload them as the first backup, kept for good.

![First-run guide: the saves it found](/screenshots/en/guide-saves.png)

### 5. First backup done

Shows the save that was just uploaded, and how this game syncs from now on. Click "Add game" to go on with other games, or "Go to the game library".

![First-run guide: first backup done](/screenshots/en/guide-first.png)

## A device whose cloud already holds saves {#joining}

When the cloud already has games another device uploaded, the guide connects them to this device.

### 3. Games already in the cloud

Tick the ones to play on this device. Games found here use their program on this PC; the others are added as saves only, and you can choose the game's program on its page later.

![First-run guide: games already in the cloud](/screenshots/en/guide-games.png)

### 4. Restore your progress from the cloud

The games you ticked join the library right away, and their saves come from the cloud several at a time; each row says how far it is and how much is downloaded. Saves that aren't here yet, or are older than the cloud's, become the cloud's; the ones replaced are kept first, and you can undo it. A game with other progress here stays as it is and says "Progress here too": [choose which to keep](../sync/conflicts.md) on its page afterwards. No need to wait: "Continue in the background" takes you to the next step.

![First-run guide: restore your progress from the cloud](/screenshots/en/guide-take.png)

### 5. This device is connected

Shows how many games had their progress restored.

![First-run guide: this device is connected](/screenshots/en/guide-joined.png)

## Set up this device {#device}

On a PC where Steam is found, and on Linux, there is one more step before the last page:

- **Open Ludonimbus from the Steam library**: click "Add to Steam and continue" and Ludonimbus is in your Steam library; opened from it in Big Picture or in a Steam Deck's Game Mode, it starts in [big screen mode](../platforms/handheld.md). While Steam runs, it's added through the Steam plugin when that is installed; otherwise Ludonimbus asks first, then closes and reopens Steam.
- **Decky plugin** (Linux): click Install and Decky Loader puts it in itself, with no terminal or password, see [the Decky plugin](../platforms/linux.md#decky).
- **Background service** (Linux): syncs in Game Mode, where the desktop app doesn't run. An AppImage that installed itself has turned it on already; otherwise click "Turn on".

You can skip this step; all of it is in Settings → Big screen & Switch later.

## Not in the guide

Artwork (SteamGridDB) is under "Change artwork" on a game's page, see [Artwork and SteamGridDB](../steam/artwork.md). The Steam plugin and handheld setup are in Settings, see [Cloud save status in Steam](../steam/status-in-steam.md) and [Handhelds and the gamepad interface](../platforms/handheld.md).

If you find Ludonimbus useful, the "Star on GitHub" button on the last page is a great way to support it.

## What next

Follow steps 2–4 of the [Quick start](./quick-start.md) to add your other games and turn on Steam auto-sync.
