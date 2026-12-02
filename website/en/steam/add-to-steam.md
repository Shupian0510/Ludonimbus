# Add to Steam

Games that aren't in Steam (Epic, GOG and Xbox app games, portable games, emulated games…) can be added to Steam in one click. The new shortcut syncs saves from the very first launch, and you get Steam's play time, screenshots and controller settings.

## Add

One at a time or several at once:

- **One game**: click "Add to Steam…" on the Steam card under the game page's action bar, or in the card's right-click menu in the game library. The game program must be set first.
- **A game with several versions** (say the Steam store's and an emulator's): the version added is the one whose card is lit in the game page's progress, and the button says "Add the X version to Steam…"; the card's menu has one row per version that can be added. The Steam store's version is in Steam already and has no such row. The shortcut's name says the version, such as "The Legend of Zelda: Breath of the Wild (Ryujinx)", so you can tell them apart in Steam; the game page's Steam card says which version is in Steam, with its icon.
- **Several games**: after adding games in "Add game", a banner says which of them aren't in Steam yet; click "Add to Steam…".

In the dialog:

1. Choose the **Steam account** (if you have several).
2. Turn **automatic artwork** on or off: Ludonimbus picks the top-rated cover, background, logo and icon from SteamGridDB. This needs a SteamGridDB API key in Settings; see [Artwork and SteamGridDB](./artwork.md).
3. Click "Add to Steam". If Steam is running it is closed briefly and reopened afterwards.

![Add to Steam](/screenshots/en/add-to-steam.png)

If some games couldn't be added, Ludonimbus says how many failed (the others are added) and shows the reason next to each one; click "Retry".

## Xbox app (PC Game Pass) games {#xbox}

An Xbox game's own program is protected by Windows and can't be started by other programs. Ludonimbus starts it through `gamelaunchhelper.exe` in the game folder, and uploads saves after the game itself exits.

If the game page says this is a protected Xbox app game, click "Use gamelaunchhelper.exe".

Xbox games usually have Xbox cloud saves already; if Ludusavi's database knows where the saves are, Ludonimbus keeps another copy with version history.

## Rename and repair

The name in Steam is only for you to read and follows the game's name in Ludonimbus: rename the game in its Settings or with Rename on its Steam card, and Steam's shortcut follows (through the Steam plugin while Steam runs, or asked once to close Steam without it). Saves, artwork and the game's other versions are still found by its original name, so a rename changes none of that. If the name in Steam was changed elsewhere, the Steam card says so; click Update.

When a shortcut goes wrong (it no longer starts through Ludonimbus, its number changed, or it was deleted), click Repair shortcut on the Steam card: it starts through Ludonimbus again, and a shortcut Ludonimbus made is made again if it's gone. When Steam counts less play time than it had, the card has Restore play time.

## Remove

For shortcuts made by Ludonimbus, click "Remove from Steam" on the game page. This deletes the shortcut and its artwork; the game, its saves and its entry in Ludonimbus are untouched, and you can add it again later.

Clicking "Stop managing" on a game also deletes the Steam shortcut Ludonimbus made for it.
