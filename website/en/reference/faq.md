# FAQ and troubleshooting

## FAQ

### Does it sync if I don't start the game from Steam?

It uploads, but it can't pull before launch. With Ludonimbus in the tray, it notices the game exiting and backs it up. To get the newest saves before you play, start games from Steam.

### I played on two PCs and now there's a conflict. What do I do?

Before the game starts, Ludonimbus asks whether to use the cloud's saves or this PC's. Both stay on the game's Saves tab, so you can make the other one current at any time. See [Conflicts](../sync/conflicts.md).

### Can I use Baidu Netdisk, Aliyun Drive or Quark?

Quark connects in one click with a QR code (experimental); see [Quark](../clouds/quark.md). Baidu Netdisk and Aliyun Drive have no one-click sign-in; connect them through [OpenList](https://github.com/OpenListTeam/OpenList) / AList: mount your netdisk in OpenList, then connect Ludonimbus to OpenList over WebDAV with the folder inside the mounted netdisk. See [WebDAV → OpenList / AList](../clouds/webdav.md#openlist).

### Can I switch the interface to English or Chinese?

Yes. Pick it in Settings → "Language / 语言"; it applies right away. By default it follows the Windows display language. See [Settings](./settings.md#language).

### Quark says the sign-in has expired. What do I do?

Click "Scan to sign in again" in Settings → Cloud and scan with the Quark app once more. The component isn't downloaded again and your saves aren't affected. See [Quark](../clouds/quark.md#when-the-sign-in-expires).

### Do Xbox app (PC Game Pass) games work?

They can be added to Steam. An Xbox game's own program is protected and can't be started by other programs, so Ludonimbus starts it through `gamelaunchhelper.exe` in the game folder and uploads saves after the game itself exits. When picking a program by hand, choose `gamelaunchhelper.exe` in the `Content` folder too. See [Add to Steam](../steam/add-to-steam.md#xbox).

### Why does the scan list some games under "With Steam Cloud"?

Those games are installed in Steam and have Steam Cloud. While it is on, Steam syncs them, so Ludonimbus usually doesn't need to. If you uninstall one from Steam and play it on another store, it shows up under "Ready to add".

### What happens to my saves when I switch clouds?

After you connect the new cloud, Settings offers to copy the saves from the old one, with their full history. The old cloud is never changed. See [Switching clouds](../clouds/switching.md).

### Are my saves still there after deleting a game or reinstalling Windows?

Yes. They're in your cloud: reinstall Ludonimbus, connect the same cloud and add the same game, and they're restored on the first launch.

### Does Ludonimbus change my Steam?

Only the non-Steam shortcuts you turned auto-sync on for, or that it added to Steam for you. Turning auto-sync off restores the original shortcut. The Steam plugin is optional and only installed when you click Install.

### What should I do before uninstalling Ludonimbus?

Turn off "Steam auto-sync" on each game's page so its Steam shortcut goes back to how it was. Your saves and versions stay in the cloud. See [Download and install → Uninstall](../guide/install.md#uninstall).

### Does it support macOS, Linux or the Steam Deck?

Windows 10 / 11 is the main platform. Since 1.0 there is a Linux, Steam Deck and DroidDeck version (preview), see [Linux and Steam Deck](../platforms/linux.md); for the Switch console see [Switch console](../platforms/switch.md). macOS isn't supported yet.

## Troubleshooting

### Where are the logs?

Logs are in `%APPDATA%\Ludonimbus\logs\` (Settings → About → Data folder opens the parent folder):

| File | What it records |
|---|---|
| `runner.log` | Syncing when a game is started from Steam |
| `sync.log` | The result of every sync |
| `watcher.log` | The tray watcher (games started outside Steam) |
| `agent.log` | The local interface used by the Steam plugin |
| `steam-plugin.log` | Installing and updating the Steam plugin |

When reporting a problem, the relevant log helps a lot (have a look first and remove any paths or names you'd rather not share).

### Common problems

| What you see | What to do |
|---|---|
| The sidebar says the cloud needs reconnecting | The sign-in expired or the password changed; reconnect in Settings → Cloud |
| "Test connection" reports a certificate error | The NAS has no trusted HTTPS certificate; use an `http://` address |
| Jianguoyun / Nextcloud say the user name or password is wrong | They need an app password, not your sign-in password; see [WebDAV](../clouds/webdav.md) |
| S3 says the bucket doesn't exist, or a signature error | Check the endpoint, region and bucket name; see [S3-compatible storage](../clouds/s3.md#troubleshooting) |
| Starting from Steam doesn't sync | Check that "Steam auto-sync" on the game page says newer saves come down first when the game is started from Steam; click "Repair" if the shortcut was changed |
| `ludonimbus-run.exe` can't be found | Reinstall Ludonimbus |
| No cloud status in Steam | Make sure Ludonimbus is running in the tray; the status only shows in desktop mode and for games Ludonimbus manages; after a plugin update, restart Steam |
| The Steam play bar says Ludonimbus isn't running | Open Ludonimbus (it stays in the tray when you close the window) |
| An old Millennium (2.x) is detected | Update it with Millennium's official installer first |
| "Play and find" found no changes | Make sure the game really saved and that you quit it; or choose the folder yourself |
| Large saves, may include caches | Click "View" to see what's inside, and exclude cache folders under the game's Settings → Exclude (on every device you play it on) |
| Ryujinx asks to be closed on another PC | Ryujinx can't be open while Ludonimbus creates the save on this PC; close it and start again |
| Antivirus blocks it | The installer isn't code-signed, so some antivirus tools may flag it; add the Ludonimbus install folder to the trusted list |

### Still stuck? {#still-stuck}

Report it from Ludonimbus: for a game recognised wrongly, "Recognised wrongly…" in the game card's menu or the game page's More; when a conversion rule is missing or Find the saves finds nothing, the "Report…" link there; anything else, Feedback at the bottom of the sidebar (or in Settings → About), where you first pick what it's about: a missing rule, a misdetected game, saves not found, a conversion that fails, or something else. It's the quickest way to report a game the built-in rules don't cover yet. Ludonimbus writes in the version, system, kind of cloud, the game and the latest log lines (with your user name in paths, e-mail addresses and tokens taken out), and once you've read and changed it:

- "Send to the developer" needs no GitHub account and opens a public issue on GitHub; it can attach the game's saves, for the developer only and deleted after 90 days (see the [privacy policy](../privacy.md#problem-reports)).
- "Open on GitHub" opens GitHub's new-issue page with the text already on the clipboard: paste it and submit.

![Report a problem](/screenshots/en/report.png)

You can also open an issue on [GitHub Issues](https://github.com/Shupian0510/Ludonimbus/issues) yourself, with your Ludonimbus version (Settings → About), the cloud you use, the game and the steps, plus the relevant logs.
