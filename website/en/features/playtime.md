# Play time

Ludonimbus records how long each PC plays each game, and the cloud adds it up over all your PCs. Switch PCs or go back and forth between a laptop and a handheld, and you always see the total.

## How it's recorded

- **Started from Steam** (with [Steam auto-sync](../steam/auto-sync.md) on): from game start to exit. Syncing saves before launch and after exit doesn't count.
- **Started directly, without Steam**: recorded too while Ludonimbus is in the tray, from when it sees the game running until it exits.
- **What platforms and emulators count themselves**: the time Steam, Ryujinx (Ryubing), Cemu, the yuzu-family emulators such as Eden, PPSSPP (1.17 and later) and Dolphin (2503 and later) counted (also before Ludonimbus) is included, and every hour counts once. Signed in to Xbox in Settings → Accounts, Xbox app games add the time Xbox counted too (consoles included); signed in to Epic Games, games the Epic Games Launcher installed add the time Epic counted.
- Starts shorter than 10 seconds (a failed launch, say) don't count.

## Where you see it

- **Game library**: below each cover in the grid, and in the "Playtime" column of the list.
- **Game page**: "played …" at the top; hover for the time by source (Steam, Ryujinx, Eden…) and by PC, or click it for the Play time panel, where you can also fix it (see below).
- **Steam game page**: with the [Steam plugin](../steam/status-in-steam.md), Steam's own "Play time" shows the total over all PCs, and so do the hover in Steam's library and its sorting by play time.

::: info Only Steam's display changes
Steam keeps counting on its own and Ludonimbus doesn't write Steam's files. If Steam counted more than Ludonimbus (a session Ludonimbus didn't see, say), the higher number is shown. Quit Ludonimbus and restart Steam, and you see Steam's own number for this PC again.
:::

## Counted wrongly or missed {#fix}

Click the play time on a game's page to open the Play time panel:

- **Sources**: each line says who counted it (Steam, Epic or Xbox for the account, or an emulator on one of your devices), which game it counted (name or id) and how long. If one isn't this game (another game's Steam app, a demo with the same name), click Leave out and it no longer counts toward the total; Count puts it back.
- **Missing time?**: pick a platform (for an emulator game, only its emulator) to list the games it counted time for that aren't counted yet, and click Count on this one: say the game changed its Steam app number, or the emulator's title id doesn't match the saves. Titles you added say "added by you"; Stop counting takes them out.

The corrections go to your other devices with the game, so every device shows the same total.

## Sync

Nothing to set up: each PC writes only its own record, which syncs together with the saves, so PCs playing at the same time don't overwrite each other. Offline play is recorded too and uploaded later.

In the cloud it's `Ludonimbus/games/<game>/playtime/<device>.json`.
