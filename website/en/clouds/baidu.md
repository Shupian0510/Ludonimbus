# Baidu Netdisk

Sign in with your Baidu account to connect (experimental). The Baidu Netdisk open platform opens its API only to reviewed apps, so Ludonimbus connects through the open-source [OpenList](https://github.com/OpenListTeam/OpenList), as it does for [Quark](./quark.md), using the Baidu app of OpenList's token service (api.oplist.org): no app of your own is needed.

## Connect

1. Open Settings → Cloud, find "Baidu Netdisk (experimental)" and click "Download and connect". The first time, the OpenList component is downloaded (shared with Quark, about 57 MB, from OpenList's official GitHub releases, checked against its SHA-256).
2. A "Sign in to Baidu Netdisk" window opens OpenList's token page and goes on to Baidu's sign-in page. Sign in to your Baidu account and allow access.
3. The window closes by itself and Settings shows Baidu Netdisk as connected.

Saves go into a "Ludonimbus" folder at the top of your netdisk.

::: info About OpenList's token service
Baidu's access token has to be renewed every so often; the OpenList on your computer does that through api.oplist.org (run by the OpenList project, not by the Ludonimbus developer). Saves travel only between your computer and Baidu, never through that service. See the [privacy policy](../privacy.md).
:::

## With your own Baidu app (advanced)

If you created an app on the Baidu Netdisk open platform yourself, you can skip OpenList: on the Baidu Netdisk row choose "⋯ → Use your own Baidu app…", enter the AppKey, SecretKey and app name, and authorize as shown. Saves go into `我的应用数据/<app name>`.

## Speed

Baidu throttles downloads for non-members, so pulling large saves (or a [game backup](../features/game-backup.md)) takes a while.

## Other choices

[Quark](./quark.md) connects with a QR code, and [Jianguoyun](./webdav.md#jianguoyun) only needs an app password made in three steps. If you change clouds later, your saves can be copied over in one click; see [Switching clouds](./switching.md).
