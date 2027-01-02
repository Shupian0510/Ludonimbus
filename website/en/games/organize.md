# Organizing the library

The game library can be organized the way Steam's is: favorites, collections of your own, and an order of your own. They are kept in the cloud, so every device shows the same; with the Steam plugin they also sync with Steam's collections both ways.

## Favorites

Right-click a card (or click "⋯" next to its name) → "Favorite": a star appears after the name. "★ Favorites" in the filter bar shows only your favorites.

## Collections

- Right-click a card → "Collections…": one switch per collection puts the game in it or takes it out; type a name below and click "Create" for a new one.
- Dropping a card on a collection (or on "★ Favorites") in the filter bar puts it there too.
- Each collection has its own filter in the filter bar. Right-click it to rename it, hide it from the bar, take it out of Steam or remove it.
- Names are up to 40 characters, and two collections can't share one, whatever the case. A game that never uploaded saves (the cloud has no record of it yet) can't go in a collection until it syncs once.

### Managing collections {#manage}

"Collections ▾" at the right of the filter bar lists them all, one per row. Settings → Steam → Collections has the same list; in big screen mode, press X in the game library and choose "Collections".

- ✎ renames one, 🗑 removes it (the games stay in the library), and a name typed at the bottom makes a new one. A new one is empty: click it, then "Choose games…". One you take the last game out of stays too, until you remove it.
- **The "Library" switch**: off, the collection isn't shown in the filter bar. To have a look at it all the same, click its name in "Collections ▾".
- **The "Steam" switch**: off, the collection leaves Steam and is no longer synced. If the one in Steam has other games in it too, it stays there and is just no longer synced.
- A collection that is off keeps its games and can be turned on again at any time.
- These choices are the same on every device. On a new PC, or after reinstalling, they are back once you connect the same cloud.

## Your own order

Set the sort to "Custom" and drag a card beside another: a bar shows where it will go, and it moves there when you let go. Keyboard: Alt+← / Alt+→ on a focused card moves it one place; the card menu has "Move to the front". Only the moved card is written, so slow clouds keep up.

## Several at once

Use the select button at the top, or Ctrl+click cards, to select several games; the bar at the bottom has "Favorite", "Collections…" and "Delete…".

## Deleting games in the cloud {#delete}

The grey cards under "In the cloud" at the bottom of the game library (games whose saves are in the cloud but not on this PC) can be deleted: "Delete…" in a card's right-click menu, or select several and click "Delete…" in the bar at the bottom. A game this PC manages can't be deleted this way; "Stop managing" it on its page first.

- The saves of every version go to Settings → General & sync → Recently deleted, and the game leaves the library on every device. The message right after has "Undo".
- For 30 days, "Put back in the library" in Recently deleted brings it back; after that it is deleted for good, or right away with "Delete forever" there.
- When another device still manages the game and uploads saves after it was deleted, it comes back to the library instead of being deleted for good.
- When a game has two cards in the cloud and you deleted only one of them, it is in the library once Ludonimbus finds out that they are one game and makes one card of them; the saves of the deleted card come back with it. With both deleted, the game stays deleted, and the 30 days count from the later day.

## Syncing with Steam {#steam}

With the Steam plugin (on Windows through Millennium, see [Cloud status inside Steam](../steam/status-in-steam.md); in Steam Deck Game Mode through Decky, see [Linux and Steam Deck](../platforms/linux.md)):

- **★ Favorites** go with Steam's own favourites, and **each collection of yours** with Steam's collection of the same name. Games can be added, taken out, renamed and deleted on either side, and the other side follows within seconds; when both sides change the same thing at once, Steam's change wins.
- Steam gets a **"Ludonimbus" collection** with every library game that is in Steam (games Steam installed and non-Steam shortcuts). Games added to the library go into it; a game you take out of it in Steam stays out, and stays in the library.
- If you don't want it, or don't want one of your collections in Steam: turn off its "Steam" switch in ["Collections ▾"](#manage), and it leaves Steam on all your devices; the games stay. Deleting the "Ludonimbus" collection in Steam turns its switch off here, and it can be renamed here or in Steam.
- Removing a collection in Ludonimbus removes the one of that name in Steam too, unless it has other games in it: then it stays as it is.
- While Steam is closed, or its plugin isn't installed or is out of date, "Collections ▾" says when a change takes effect.
- Only the library's games are touched: other games in your Steam collections, Steam's own collections (All, Hidden and so on) and dynamic collections are left alone. Favorites and collections sync only games the cloud has a record of.
- Without the plugin, favorites and collections stay in Ludonimbus.

::: warning Update all your devices to 1.2.0
On devices signed in to the same Steam account, Ludonimbus and its Steam plugin both need version 1.2.0 or newer. An older one takes a collection that was turned off on another device for one you deleted in Steam, and takes the games out of it.
:::
