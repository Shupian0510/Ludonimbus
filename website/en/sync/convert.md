# Save conversion

"Save conversion" in the sidebar uses one version's saves in another version of the same game. The usual case is saves from another store or the Switch going to the Steam version, which Steam Cloud then syncs as usual, with nothing for Ludonimbus to manage. **Neither version has to be in the library.**

<!-- screenshot: convert -->

## Games you can convert

A game shows up here when it has two or more versions. A version can be:

- installed on this PC, also when it isn't in the library (such as a Steam version left to Steam Cloud);
- in the library;
- saved in the cloud, the Switch and emulators included.

Ludonimbus tells versions apart by the game itself (the store's game id, the Switch title id, the rule list), not by guessing from names. With many games, search at the top.

## From which version, to which

Open a game:

- **From**: pick a version. One on this PC says "This PC"; one only in the cloud shows the time of its newest save; one outside the library says "Not in the library".
- **To**: pick a version on this PC, in the library or not.

By default "To" is the Steam version outside the library, and "From" the other version played last. "Convert…" opens the conversion screen: where each file goes and why, what stays behind and what is in the way, the same as [Cross-platform](./game-versions.md#send).

## Kept first, so it can be undone

- **Into a game in the library**: its current saves are kept in the cloud first, and "Undo" in the message afterwards puts them back.
- **Into a game outside the library**: its current saves are kept on this PC (`conversions` in the data folder). Nothing goes to the cloud, and the game isn't added to the library. "Recent conversions" at the bottom of the page lists these, and "Undo" puts the saves back; progress made in that game since the conversion is replaced. The last 20 are kept, for up to 30 days.

## Opened from elsewhere

These open the page too, with From and To already picked:

- "Cross-platform…" on a game page's version strip;
- restoring a game from the cloud when the cloud's saves are another platform's;
- "Convert…" in the setup step after adding a game.
