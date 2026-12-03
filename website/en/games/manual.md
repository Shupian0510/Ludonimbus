# Add manually

For games the scan doesn't find, or that you want to set up yourself, use "Add game → Add manually". First choose what it is:

| Choice | For |
|---|---|
| PC game | Choose its program or folder |
| Emulator game | Switch, Wii U, GameCube, PS2… one game at a time |
| Only saves | No program: find the saves |

![Add game → Add manually](/screenshots/en/add-game-manual.png)

## PC game

Click "Choose a program or game file…" and pick the game's exe, or click "Choose game folder…". Ludonimbus uses it to tell whether the game is running, to look for saves near the game folder, and to add the game to Steam later.

- Below are shortcuts to the install folders of the game platforms; click one to open that folder.
- **Xbox app (PC Game Pass) games**: choose `gamelaunchhelper.exe` in the game's `Content` folder. The game's own program is protected by Windows and can't be chosen or started directly.
- You can also pick an emulator's game file (`.nsp`, `.xci`, `.wua`, `.rpx`, `.iso`, `.rvz`…): Ludonimbus recognises the emulator and the game.

When the program is recognized, you'll see "Recognized as …. Its built-in save rule is used, so you don't need to find the saves." Check the name and click "Add".

Games that aren't recognized go to the [save finder](./save-finder.md): tick one of the suggested locations, look the game up by name in the Ludusavi database, use "Play and find", or choose the folder yourself.

## Emulator game {#emulator}

1. Choose the emulator. The list shows the ones found on this PC and how many of their games have saves. If yours isn't listed (a portable one that has not been run yet, for example), click "Browse…" and pick its program.
2. Tick the games to add and click "Add". Each game is backed up and synced on its own, and can be restored or used cross-platform on its own.
3. Click "Game file…" on a row and pick that game's file (`.nsp`, `.iso`…): with it, Ludonimbus can start the game and add it to Steam.

![Add manually → Emulator game](/screenshots/en/add-game-emulator-games.png)

::: tip Backing up the whole emulator
"Back up the whole emulator (not by game)" below the list keeps all games' saves as one entry: backed up and synced together, never restored or used cross-platform game by game. For the emulators that can only be synced as a whole, see [Emulators](../supported/emulators.md).
:::

## Only saves

Choose this when there is no program (the game was uninstalled, or you only want to back up a save folder). It goes straight to the [save finder](./save-finder.md). You can set the game's program later on the game page's "Game location" card.

## After adding

- On the game page's "Settings" tab you can change the name, save locations, excluded files, game process and launch arguments. See [Settings reference](../reference/settings.md#per-game).
- To start from Steam with automatic sync: turn on "Steam auto-sync" for games already in Steam, or click "Add to Steam…" for the others.
