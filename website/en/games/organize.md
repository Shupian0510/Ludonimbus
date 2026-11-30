# Organizing the library

The game library can be organized the way Steam's is: favorites, collections of your own, and an order of your own. They are kept on the games' records in the cloud, so every device shows the same; with the Steam plugin they also sync with Steam's collections both ways.

## Favorites

Right-click a card (or click "⋯" next to its name) → "Favorite": a star appears after the name. "★ Favorites" in the filter bar shows only your favorites.

## Collections

- Right-click a card → "Collections…": one switch per collection puts the game in it or takes it out; type a name below and click "Create" for a new one.
- Dropping a card on a collection (or on "★ Favorites") in the filter bar puts it there too.
- Each collection has its own filter in the filter bar. Right-click it to "Rename…" or "Remove collection": removing only drops the collection, the games stay in the library.
- Names are up to 40 characters. A game that never uploaded saves (the cloud has no record of it yet) can't go in a collection until it syncs once.

## Your own order

Set the sort to "Custom" and drag a card beside another: a bar shows where it will go, and it moves there when you let go. Keyboard: Alt+← / Alt+→ on a focused card moves it one place; the card menu has "Move to the front". Only the moved card is written, so slow clouds keep up.

## Several at once

Use the select button at the top, or Ctrl+click cards, to select several games; the bar at the bottom has "Favorite", "Collections…" and "Delete…".

## Deleting games in the cloud {#delete}

The grey cards under "In the cloud" at the bottom of the game library (games whose saves are in the cloud but not on this PC) can be deleted: "Delete…" in a card's right-click menu, or select several and click "Delete…" in the bar at the bottom. A game this PC manages can't be deleted this way; "Stop managing" it on its page first.

- The saves of every version go to Settings → General & sync → Recently deleted, and the game leaves the library on every device. The message right after has "Undo".
- For 30 days, "Put back in the library" in Recently deleted brings it back; after that it is deleted for good, or right away with "Delete forever" there.
- When another device still manages the game and uploads saves after it was deleted, it comes back to the library instead of being deleted for good.

## Syncing with Steam {#steam}

With the Steam plugin (on Windows through Millennium, see [Cloud status inside Steam](../steam/status-in-steam.md); in Steam Deck Game Mode through Decky, see [Linux and Steam Deck](../platforms/linux.md)):

- **★ Favorites** go with Steam's own favourites, and **each collection of yours** with Steam's collection of the same name. Games can be added, taken out, renamed and deleted on either side, and the other side follows within seconds; when both sides change the same thing at once, Steam's change wins.
- Steam gets a **"Ludonimbus" collection** with every library game that is in Steam (games Steam installed and non-Steam shortcuts). Games added to the library go into it; a game you take out of it in Steam stays out, and stays in the library.
- **Settings → Steam → "Steam collection"**: rename that collection (renaming it in Steam works too), or turn it off. Turning it off deletes the collection in Steam, and the games stay; deleting it in Steam turns the switch off here.
- Only the library's games are touched: other games in your Steam collections, Steam's own collections (All, Hidden and so on) and dynamic collections are left alone. Favorites and collections sync only games the cloud has a record of.
- Without the plugin, favorites and collections stay in Ludonimbus.
