# Save finder

When Ludonimbus doesn't know where a game keeps its saves, it opens the save finder: click "Find the saves…" under "Add game → Scan folders", or choose a game's program under "Add manually".

The finder lists the likely locations together, with the surest ones marked "Likely". Tick the right ones and you can add the game. If none is right, there are three more ways below the list.

![Save finder](/screenshots/en/save-finder.png)

## 1. Suggested locations

- Games with the same or a similar name in the **Ludusavi database**. It knows the save locations of well over ten thousand PC games (data from PCGamingWiki); pick the game and you don't need to choose folders yourself.
- **Where the game's engine or Steam keeps saves**: Unity, Unreal, Godot, Ren'Py, GameMaker and RPG Maker games save in fixed places, listed even before you've played.
- **Folders Steam Cloud syncs**: for a game Steam installed, Steam itself notes which files it syncs and where they are (Saved Games, Documents, AppData or the game folder), so the folder is found even when its name is nothing like the game's, such as `Saved Games\FALCOM\ed8_psv3` for Trails of Cold Steel III. Only the kinds of files Steam syncs count, not logs next to them. For a game not synced on this device yet (just installed, or played with Steam Cloud off), it's the location its developer set up in Steam; each edition of a game (the Asian one, for example) has its own.
- **Common save locations**: folders in Documents, Saved Games, AppData and the game folder whose names resemble the game, most recently changed first.

Each candidate shows the number of files, size, last change and a few sample file names.

## 2. Look up another name

If the game isn't among the suggestions, type its English name into the box below the list to search the Ludusavi database. "Save locations on PCGamingWiki" next to it opens the website so you can look it up yourself.

## 3. Play and find

For games that can't be recognized or guessed, this is the most reliable way. Click "Play and find":

1. Recording starts and the game launches (without a game program, open the game yourself).
2. Play for a bit, **save once**, then quit the game.
3. Click "Done".

Ludonimbus lists the folders that were written to in the meantime (caches, logs and the like are filtered out). The first one is usually the save folder. If nothing obvious changed, try again and make sure you really saved, or use the fourth way.

## 4. Choose the folder yourself

Click "Choose folder…" and pick the save folder directly. This is the fastest way when you know where the saves are.

## After choosing

The bottom shows "N save locations selected" or "Using Ludusavi's database: …". Check the name and click "Add".

::: warning Don't select the whole game folder
If the selected folders are over 200 MB, Ludonimbus warns that this may be the whole game folder. Saves are usually a few KB to a few dozen MB; treating the whole game folder as saves would upload the entire game on every sync.
:::

You can change save locations and excluded files later on the game page's "Settings" tab. See [Settings reference](../reference/settings.md#per-game).
