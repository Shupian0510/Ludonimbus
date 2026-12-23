# Steam 插件与本机接口

Ludonimbus 0.2 起可以在 Steam 游戏库的游戏页里显示云存档状态。分三部分：

```text
Steam 客户端
  └─ Millennium（第三方开源插件框架，Ludonimbus 一键安装）
       └─ Ludonimbus 插件（plugin-millennium/，打包成 ludonimbus.star）
            ├─ 前端（TypeScript）：在「开始游戏」栏插入状态项，轮询状态
            └─ 后端（Lua）：读 agent.json，调用本机接口
                              │  HTTP，127.0.0.1，Bearer token
桌面应用（托盘）  ┐
                  ├─ 本机接口（crates/core/src/localapi）── core 同步引擎
ludonimbus-agent ┘   （没有窗口的后台服务：Steam Deck 游戏模式的 Decky 插件，或没开托盘应用的 Linux 桌面）
```

插件只负责显示和转发点击：没有网盘凭据，不做同步判定。Ludonimbus 没在运行时状态栏显示「Ludonimbus 未运行」，不影响 Steam 和游戏本身。

## 本机接口

本机接口只有一份实现：core 的 `localapi`。托盘里的桌面应用（`app/src-tauri/src/agent.rs`）和不带界面的 `ludonimbus-agent`（`crates/agent`）都用它，两边不同的地方通过 `localapi::Host` 提供（见下面「两个程序」）。

启动时在 `127.0.0.1` 的随机端口上监听，并写入数据文件夹里的 `agent.json`（Windows 是 `%APPDATA%\Ludonimbus\agent.json`，Linux 是 `~/.config/Ludonimbus/agent.json`）：

```json
{ "port": 54262, "token": "<64 位十六进制，每次启动都会变>", "pid": 48080, "version": "1.2.0", "apiVersion": 13, "headless": false }
```

`headless` 为 `true` 时是 `ludonimbus-agent` 写的。Flatpak 版写的文件多一个 `"flatpak": true`：沙箱内外进程号不一样，另一边判断它还在不在时看端口有没有回应。桌面应用启动时直接写这个文件，正常退出时删除（只删自己写的）；被强制结束时文件会留下，插件连不上就当作「未运行」。`ludonimbus-agent` 每 5 秒看一次：文件里的进程不在了（或没有文件）就写自己的，桌面应用在运行时让开。

### 安全和限制

- 只监听回环地址。
- 每个请求必须带 `Authorization: Bearer <token>`，否则 401。token 只在 `agent.json` 里（当前用户的数据文件夹；Linux 上文件权限是 0600）。
- 带 `Origin` 头的请求一律 403：网页里的脚本发出的跨域请求都会带它，所以浏览器里的网页无法调用。
- `Host` 必须是 `127.0.0.1:<端口>` 或 `localhost:<端口>`，防 DNS rebinding。
- 一个连接一个请求（回答带 `Connection: close`）。同时最多处理 16 个连接，更多的在系统里排队等着被接受；请求要在 10 秒内发完，请求行和头最多 16 KiB（超过 431），请求体最多 16 KiB（没有接口要请求体，带了就读完丢掉：按 `Content-Length`，或者分块 `Transfer-Encoding: chunked`——Millennium 的 `http.request` 遇到空的 `data` 不设请求体，curl 就分块上传，所以插件 POST 时带 `{}`；超过 413，别的传输编码 501）。

### 接口（v1）

除了 `ping`，`{key}` 不在 Ludonimbus 里时都是 404。版本 id（`restore`、`newer/{id}`）只能是字母和数字，否则 400。出错时返回 `{ "error": "<说明>" }`。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/v1/ping` | `{ app: "ludonimbus", version, apiVersion, lang, headless }` |
| GET | `/v1/steam/apps/{appid}?account={id}&refresh=1` | Steam 快捷方式（或 Steam 安装的游戏，API 4）对应游戏的云存档状态。`account` 是 Steam 账号 id（`userdata` 下的文件夹名），同一个快捷方式在多个账号下时用来区分。`refresh=1` 时，如果缓存的检查结果超过 60 秒、或者之后又同步过，就重新向云端检查一次 |
| POST | `/v1/games/{key}/sync?resolution=cloud\|local&cloud={id}&local={hash}` | 在后台开始「立即同步」，立即返回 `{ started: true }`。游戏运行中或已在同步时返回 409。`resolution`（API 3）是冲突时用哪一份，其他值 400。`cloud` 和 `local`（API 7）是用户选的时候看到的：云端那份的 id（状态里的 `cloudHead.id`）和本机存档的内容（`local.hash`），要么都带要么都不带（只带一个 400）。带了就只在两样都没变时照做；云端那份已经不是这次比较的那份（另一台设备刚上传）、或者本机的存档变了，什么都不写，`lastError` 写上「请重新选一份」，状态重新检查。「取回」也用 `resolution=cloud` 带上这两样。不带时（旧插件）照旧：用冲突记下的那份，它还是最新的版本时；否则用和本机不一样的最新那份 |
| POST | `/v1/games/{key}/open` | 显示 Ludonimbus 窗口并打开这个游戏（只有桌面应用） |
| GET | `/v1/games/{key}/snapshots` | （API 2，0.6）云端版本列表，新的在前，外加 `headId`、`lastSyncedId`、`deviceId`、`pending`，以及现在不能恢复的原因 `busy`（游戏运行中、正在同步）。API 7 起还有 `currentId`：内容和本机存档（上次检查时）一样的那份，本机改过之后是 `null`，「当前」只标它，不再标上次同步的那份；`localHash`；`line`：这台设备跟的存档线是 `shared`（共用）、`own`（自己单独存）还是 `follow`（跟着别的设备单独存的线），「设为当前」的确认按它说会影响到哪些设备。API 13 起还有 `writeNotes`：换成其中一份之前要先说的，和状态里的一样，只是不说「来自更新的游戏版本」（那只是最新的一份） |
| POST | `/v1/games/{key}/restore/{id}` | （API 2）在后台恢复这个版本，立即返回 `{ started: true }`，进行中状态是 `syncing`。游戏运行中或已在同步时 409。和应用里的「恢复到这个版本」走同一个 `sync::restore` |
| GET | `/v1/steam/playtime?account={id}` | （API 2）每个关联了快捷方式的游戏在所有设备上的总时间（分钟）：`{ apps: [{ appid, key, minutes }] }`，插件用它替换 Steam 显示的游戏时间 |
| GET | `/v1/games/{key}/playtime` | （API 2）所有设备的游戏时间：`totalSecs`、`lastPlayed`、各设备明细 |
| GET | `/v1/games/{key}/gamebackup` | （API 2，只有桌面应用）游戏本体备份的状态：`{ exeMissing, checked, latest: { versionId, createdAt, totalSize, deviceName } \| null, job: { kind, phase, done, total, … } \| null, lang }`。不等云端：本体缺失时在后台查一次最新备份（缓存 5 分钟），还没查到时 `checked` 为 `false`。见[本体备份验证](testing-game-backup.md) |
| POST | `/v1/games/{key}/gamebackup/install` | （API 2，只有桌面应用）显示 Ludonimbus 窗口，打开这个游戏的「从云端恢复」对话框（安装位置在应用里选） |
| GET | `/v1/games/{key}/newer` | （API 3）同一个游戏的另一个版本（例如 Steam 版和重编译版）在云端有更新的存档时返回 `{ key, name, label, snapshot }`，否则 `null` |
| POST | `/v1/games/{key}/newer/{id}/apply` | （API 3）在后台把这份存档应用到这个游戏，立即返回 `{ started: true }`；`{id}` 不是 `newer` 给的那份时 404，游戏运行中或正在同步时 409 |
| POST | `/v1/games/{key}/newer/{id}/dismiss` | （API 3）这份不再提示 |
| GET | `/v1/steam/plugin/poll?session=&kind=&version=&caps=&account=&cs=&run=&notice=` | （API 5）插件每 2 秒问一次：报上自己能做什么（`caps`：`cloud`、`launchOptions`，API 7 起还有 `artwork`、`shortcutIcon`，API 8 起还有 `collections`，API 9 起还有 `addShortcut`，API 10 起还有 `shortcutName`，API 13 起还有 `collectionSwitches`），取走等着它的请求。`cs`（API 8）是它同步收藏夹走到哪了（`noapi`、`nobackend`、`wait`、`more`、`ok`、`err:<原因>`），变了就写进 `steamplugin.log`。`run`（API 12，只有 Decky 插件带）是 Steam 正在运行的游戏的 appid，逗号隔开，没有在运行的就是空的，读不到时不带，见下面「Steam 正在运行什么」。`notice`（API 12，只有 Decky 插件带）是它最后显示的那条提示的 `seq`，带了的话返回值里多一个 `notices`，见下面「在 Steam 里提示」。返回 `{ requests: [{ id, appid, account, kind: "read" \| "cloud" \| "launchOptions" \| "artwork" \| "clearArtwork" \| "shortcutIcon" \| "shortcutName" \| "addShortcut", on?, value?, asset?, path?, name?, exe?, startDir?, launchOptions? }], watch: [appid…], resend, apiVersion }`。见下面「经插件改 Steam 的设置」和「Steam 里的封面」 |
| GET | `/v1/steam/plugin/art/{id}?session=` | （API 7）插件取走的 `artwork` 请求的图片 `{ data, mime }`（base64；`image/png`、`image/jpeg`、`image/webp`）。只给取走它、还没回答的那次插件运行（`session`），否则 404；最大 6 MiB |
| POST | `/v1/steam/plugin/done/{id}?session=&ok=1\|0&error=&<报告>` | （API 5）插件做完一个请求，带上 Steam 现在的设置（封面的请求不带） |
| POST | `/v1/steam/apps/{appid}/report?session=&account=&<报告>` | （API 5）插件主动报告 `watch` 里的游戏在 Steam 里的设置（变了才报） |
| POST | `/v1/steam/plugin/collections?session=&account=&d=&left=&error=` | （API 8）插件同步收藏夹：`d` 是 Steam 里上次同步以来的变化（JSON `{ add: [[tag, appid]…], remove, rename: [["col:旧", "col:新"]…], name?, deleted? }`，`tag` 是 `favorite` 或 `col:<名字>`；不带就只问），`error` 是插件上次在 Steam 里出的错（只写进日志）。不带 `account`（插件读不到 Steam 登录的账号）时用这次插件运行 `poll` 时定下的账号，都不知道时 400。返回 `{ applied, more, account, want: { enabled, name, apps, cards, favorite, collections: { 名字: [appid…] } } }`，`account` 是按哪个账号回答的；`d` 不是 JSON 时 400。API 13 多出来的几样（`d` 的 `gone`、`stray`，`left`，`want` 的 `own`、`favoriteOff`、`off`、`gone`、`renamed`）见下面「收藏夹」的「单个收藏夹的选择」 |
| POST | `/v1/games/{key}/steam-cloud/take-over` | （API 5）Steam 游戏页上的「改成同步」：只给「只备份」的游戏，插件连着时在后台接管，立即返回 `{ started: true }`；不是只备份、插件没连上、游戏在运行或在同步时 409 |
| GET | `/v1/games?refresh=1` | （API 6）游戏库里的每个游戏，只用本机有的（不问云端）：`{ games: [{ key, name, appid, autoSync, store, backlog, phase, status, lastSyncAt, lastSyncedDevice, cloudHead, local, writeNotes, pending, conflict, lastError, syncNote, checkedAt, cover, wide }], paused, cloud, lang, apiVersion }`（`cloudHead`、`local`、`writeNotes` 是 API 7，`syncNote` 是 API 13，和状态里的一样；`cloud` 是 API 13，这台设备连没连云盘）。`status` 是上次检查的结果；`cover` / `wide` 是封面 / 横幅图片文件的时间（秒），没有时 `null`。`refresh=1` 时，缓存超过 10 分钟的游戏在后台一个接一个重新检查（同时只有一轮） |
| GET | `/v1/games/{key}/status?refresh=1` | （API 6）按 key 取一个游戏的状态，返回值和 `/v1/steam/apps/{appid}` 一样 |
| POST | `/v1/games/{key}/keep?comment=` | （API 6）「保留这一份」：在后台把现在的存档永久保留（`sync::backup_now`，备注默认「在 Steam 里保留」），立即返回 `{ started: true }`；游戏运行中或正在同步时 409。暂停同步时或连不上云端时这一份先排在本机的上传队列里 |
| POST | `/v1/sync-all` | API 6 起。异步只上传，不覆盖本机。返回 `{ started: true, games }`，games 为启动时列出的本机条目数（排除应用自身和选了“不备份”的 Steam 游戏），并非成功数。执行时跳过运行或忙碌项，遇暂停停止后续项。轮到每款游戏时按最新设置再核对，中途改成“不备份”或已移除的跳过，换了云盘或读不出设置就停止后续项。已暂停或批次重入返回 409。云端更新和冲突留给用户决定 |
| GET | `/v1/sync/pause` | （API 6）`{ paused, since }` |
| POST | `/v1/sync/pause`、`/v1/sync/resume` | （API 6）暂停这台设备的同步 / 继续，返回同上。见下面「暂停同步」 |
| GET | `/v1/changes?after={seq}&wait={秒}` | （API 6）等到面板显示的东西可能变了（最多 `wait` 秒，上限 25）再返回 `{ seq, paused, apiVersion }`。见下面「变化」 |
| POST | `/v1/steam/apps/{appid}/add?account={id}&sync=1` | （API 11）把 Steam 里的游戏加入游戏库，存档位置用已经知道的（`discover::add_steam_game`）：Steam 装的游戏和「添加游戏」里一样（Steam 云管着的加成备份，没有 Steam 云的加成同步），快捷方式保留快捷方式。返回 `{ ok, key, name, store }`，已经在库里时也是。带 `sync=1`（API 12）时加完再做一遍 `steam-sync?on=1`，结果在 `sync` 里，没做成的原因在 `syncError` 里（游戏照样加进来了）。不知道存档在哪里时 409，错误里写原因；Steam 里没有它、或者不能加时 404。可能要先读一次 Ludusavi 的数据库，插件后端等 120 秒 |
| POST | `/v1/games/{key}/steam-sync?on=1\|0` | （API 12）启动前也同步，Steam 开着就改。快捷方式：插件在 Steam 里把包装器写进它的启动选项（Linux；Windows 上还要改目标程序，要关 Steam），返回 `sync: "on" \| "off"`；插件没连上、Steam 没改过来时 409，原因在 `error` 里。Steam 安装的游戏：记下来（`StoreLink.wants_sync`，状态里是 `wantsSync`），返回 `sync: "waiting"`，等它没在运行、Steam 云也同步完了，由提供接口的程序经插件接管（`steamcloud::finish_wanted`）；一直做不成的试 5 次后放弃，原因写进 `lastError`。`on=0` 撤回还没做的 |
| POST | `/v1/games/{key}/checkpoint` | （API 12）游戏在运行时把现在的存档上传一份（`checkpoints::now`，只读存档）：等到有 2 秒没在写，最多试 12 秒。返回 `{ kept }`：`uploaded` 上传了、`unchanged` 没有新的改动、`writing` 一直在写、`held` 云端有更新的或分叉了（退出后再选）、`later` 退出后再传（存档太大，或云端要先升级）、`offline` 没连上。包装器正在启动前 / 退出后同步、正在同步、暂停时 409。插件后端等 120 秒 |
| POST | `/v1/sleep` | （API 12）设备马上要睡眠：正在玩的游戏各做一次（`checkpoints::before_sleep`，关了「玩的时候也备份」时不做），马上返回 `{ started }` |
| GET | `/v1/steam/plugin/caps?account={id}` | （API 12）给这台设备上别的程序（大屏幕、命令行）：连着这里的插件能为这个账号做什么，`{ connected, signedIn, left }`（没有时 `null`；`left` 是 API 13，关掉了却还在 Steam 里的收藏夹） |
| POST | `/v1/steam/plugin/ask?account=&appid=&wait={秒}&want={JSON}` | （API 12）同上：让插件在 Steam 里做一件事（`plugin::Want`），等它回答，返回 `{ report, appid }`；做不到时 409，原因在 `error` 里 |
| POST | `/v1/steam/ludonimbus?account={id}` | （API 13）Ludonimbus 自己在 Steam 里的快捷方式，给 Decky 面板打开它用：返回 `{ ok, appid, added }`。没有时经插件加一个，Steam 不用关，图片随后放上（`added` 为 `true`）；刚加过、Steam 还没写进文件的也认得，不会加两个。已有的那条指向的文件不在了（Ludonimbus 删掉后又装到了别处），就多给 `target`（`exe`、`startDir`、`launchOptions`），插件先照着改好再打开。不带 `account` 时用 Steam 登录的账号。插件没连上、Steam 没加上时 409，没有 Steam 时 404，原因在 `error` 里 |
| GET | `/v1/games/{key}/art/{kind}` | （API 6）游戏的图片 `{ dataUrl, version }`：`kind` 是 `cover`、`wide`、`hero`、`logo`、`icon`，和应用显示的一样（Steam 里的游戏用 Steam 的自定义图片和在 Ludonimbus 里选的之中较新的一张，否则用在 Ludonimbus 里选的；`icon` 还会用程序自己的图标）。最大 6 MiB；没有时 404，别的 `kind` 400 |

`<报告>` 是 Steam 的 app details 里的几项：`available`、`accountEnabled`、`appEnabled`（`bCloudAvailable`、`bCloudEnabledForAccount`、`bCloudEnabledForApp`，1 或 0）、`status`（`eCloudStatus`）、`launchOptions`（`strLaunchOptions`，转义后的；读不到时不带）。

在后台做的事（同步、恢复、应用另一个版本的存档）结束后，失败时把错误写进这个游戏的 `lastError`；成功且没有剩下要做的事时清掉它；版本还在排队上传、或者没连上云端时，保留同步自己记下的原因。

状态的返回值（没有关联到 Ludonimbus 的游戏返回 `{ "managed": false, "addable", "name", "kind", "steamCloud", "apiVersion" }`：`addable`（API 11）是能不能从这里加入，Steam 自己的工具、商店的客户端和 Ludonimbus 自己不能，`name` 是它在 Steam 里的名字，`kind`（API 12）是 `store`（Steam 装的）还是 `shortcut`，`steamCloud` 是 Steam 云管不管它的存档，加进来是备份还是同步就看它（插件报告过就按报告，没有才看 Steam 的文件）；API 11 以前只有 `managed`）：

```jsonc
{
  "managed": true,
  "key": "zelda-oot-longshot",
  "name": "塞尔达传说：时之笛",
  "autoSync": true,
  "steamEnabled": true,            // 快捷方式经过 ludonimbus-run
  "health": "ok",                  // ok | disabled | changed | runnerMoved | shortcutMissing | …
  "phase": "idle",                 // idle | syncing | preLaunch | playing | uploading
  "status": "synced",              // 同 sync::Status；还没检查过时为 null
  "message": null,
  "lastSyncAt": "2026-11-23T04:24:06Z",
  "lastSyncedDevice": "DESKTOP-MAIN",
  // 这次比较的云端那份：「取回」「使用云端存档」取的就是它（API 7 起有 id、totalSize、playtime）
  "cloudHead": { "id": "01J…", "deviceName": "LAPTOP", "createdAt": "…", "totalSize": 1258291, "playtime": 74520 },
  "local": { "hash": "…", "files": 14, "size": 1258291, "at": "…" },   // API 7：上次检查时本机的存档
  "writeNotes": [],                // API 7：写进本机前要先说的（写入 Xbox 版是实验性的、存档来自更新的游戏版本、Steam 云可能会问保留哪一份）
  "pending": 0,
  "conflict": false,
  "lastError": null,               // 没有错误、有 syncNote 时和它一样：不认得 syncNote 的旧面板也看得到
  "syncNote": null,                // API 13：Steam 安装的游戏没有谁在同步，或者说不准时的一句说明，见下面「谁在同步」
  "checkedAt": "…",
  "lang": "zh-CN",
  "playtime": { "totalSecs": 74520, "lastPlayed": "…", "devices": [ /* 各设备明细 */ ] },   // 0.6
  "store": null,                   // API 4：Steam 安装的游戏由谁管存档：steam | backup | managed（autoSync 是 false 的：接管过，Ludonimbus 现在不同步）。1.2.0 起也由核心给，见下面「谁在同步」
  "backlog": null,                 // API 4：玩完后还没传完的：{ state: "uploading" | "waiting", versions, bytes }
  "paused": false,                 // API 6：这台设备暂停了同步
  "wantsSync": false,              // API 12：选了「同步」的 Steam 游戏，等退出后改
  "appid": 3000000001,             // API 6：这台设备启动它用的 Steam app id（快捷方式的，或 Steam 装的游戏的）
  "apiVersion": 13
}
```

`apiVersion` 从 0.6 起是 2，0.7 是 3，1.0 是 8（4–7 是 1.0 的测试版）。`status` 多了 `savesMissing`（API 6）：这台设备同步过这个游戏的存档，现在一个文件都找不到了（删了，或者存档所在的 SD 卡没插）。不会把空的存档当成最新版本上传，玩完后和后台的同步也不会自己写回去；用户点「立即同步」/「取回」时取回最新的一份，经 Steam 启动时包装器在启动前照常取回。旧插件不认识这个值时什么都不显示。1.2.0 起，只少了一部分时也是 `savesMissing`：某个存档位置的文件夹不见了或读不了，别的还在，这时 `local.files` 大于 0，插件写「本机少了部分存档」。取回时只写回不见了的，`/keep` 照常备份（不见了的那些原样带着）；一个文件都不剩时 `/keep` 没有东西可留。插件按它决定点击状态项是打开版本列表（2 起）还是打开 Ludonimbus（旧版应用）。

`phase` 的来源：提供接口的程序自己正在同步（桌面应用里界面、本机接口、托盘监视共用一把锁，同一个游戏不会同时跑两个同步）→ `syncing`；`ludonimbus-run` 在 `running/<key>.json` 里写的阶段 → `preLaunch` / `playing` / `uploading`；否则看游戏进程是否在运行。

### Steam 正在运行什么（API 12）

Decky 插件每次 `poll` 带上 Steam 自己列出的正在运行的游戏（`Router.RunningApps`），Steam 装的和快捷方式都有，不用 `RegisterForAppLifetimeNotifications`（它对快捷方式常常只给 0）。实现在 `localapi::plugin::Running`，谁在玩由 `crates/core/src/played.rs` 统一判断：

- 「游戏在运行」= 包装器的标记，或者它的程序在运行，或者 Steam 说它在运行。应用、后台服务、接口都用这一处（`played::Playing`），所以启动器打开的、程序名对不上的游戏，同步、取回、「设为当前」也不会在玩的时候动它的存档。
- 后台服务跟着每个没走包装器的游戏（`played::Played`）：Steam 说的先算数，说退出就是退出，哪怕还开着崩溃报告之类的程序；插件没连上时退回按程序名看。Steam 说在运行、隔一次再看还没有包装器，才算没走包装器。
- 写进 `steam-plugin.json`（变了马上写，有游戏在运行时每 20 秒写一次），大屏幕这样的别的程序也读得到；60 秒没更新就不算。

### 玩的时候上传（API 12）

掌机上常常不退出游戏就睡眠，退出后的那次同步要等很久，别的设备拿不到进度。所以正在玩的游戏（经包装器或没走包装器都算）隔一阵把存档上传成一份普通的版本（`Trigger::Playing`，`sync/playing.rs` 的 `checkpoint`），什么时候传在 `crates/core/src/checkpoints.rs`：

- **什么时候**：后台服务（Linux 上应用的托盘监视也是）每 30 秒看一次。游戏开始 60 秒以后，存档变了、又有 15 秒没再写（一直在写、停不下来的，10 分钟后 2 秒也行）就上传；两次之间至少 5 分钟，存档每 4 MB 多一分钟，最多 30 分钟；超过 256 MB 的等退出。看有没有变只看文件时间（`Marks`），不重新扫描；没变时 20 分钟才重新找一次。没连上 2 分钟后再试。
- **只读、只加**：不写存档；云端有更新的、或分叉了就放着，退出后的同步或用户来定；没连上时不排队；退出后欠着的那次同步照旧欠着。读之前和读完都要没在写，打包时每个文件再核对一次。
- **只留最后一份**：同一台设备后面又有新的版本时，前面那些「玩的时候」的在这一局结束时清掉（置顶、设备的基准等照样留），不占「最近 20 份」的名额。
- **睡眠前**：Decky 插件监听 Steam 的睡眠请求（`src/sleep.ts`：`SteamClient.System.RegisterForOnSuspendRequest`，没有时找 Steam 页面里的 `RegisterForNotifyRequestSuspend`），调 `/v1/sleep`；有 systemd 时后台服务用 `systemd-inhibit --mode=delay` 请它等一下（系统一般最多等 5 秒）。DroidDeck 的睡眠是从外面把整个会话停住，插件听不到，靠平时那几次。
- **不在 Windows 上自动做**：Windows 上别的程序开着文件时，游戏可能换不掉它。
- **睡眠不算游戏时间**：后台服务、包装器、应用的循环发现两次之间的时钟多走了 30 秒以上，就是睡眠（`process::rest`），从这一局里扣掉（`played::Sitting`）。包装器每分钟重写一次标记（`aliveAt`、`asleepSecs`），和会话一起没了的（没电、关机），这一局记到最后一次。

### 在 Steam 里提示（API 12）

只在要用户处理时说，一切正常时不说话。实现在 `crates/core/src/notices.rs`：提示排在提供接口的程序里（最多 10 条、留 30 分钟），插件下次 `poll` 取走（`notices: [{ seq, kind, key, title, text }]`），显示后在下一次 `poll` 的 `notice` 里说看到哪一条了；文字由应用按界面语言给，怎么显示见下面「面板怎么说话」。同一件事只说一次，程序重新启动也一样（`notified.json`，和托盘的通知共用）。

| `kind` | 什么时候 |
|---|---|
| `conflict` | 后台的同步发现两边都有新的进度。包装器自己会问的不重复说 |
| `notUploaded` | 玩完 4 分钟存档还没传上去（有网络时），带上原因；一局只说一次 |
| `newer` | 游戏开着，别的设备上有更新的进度，而 Steam 云不会带过来。按它怎么到这里来说（`Comes`）：先退出、再从 Steam 启动（启动前取回），先退出、等几分钟（在后台取回），或者先退出、在 Ludonimbus 里选用那一份、再启动（只备份的游戏这次又存了档时，它成了历史里的一份，没有「取回」）。暂停着同步时不说。跟着设置「云端有更新时通知」 |
| `store` | 没能改成同步，或者 Steam 云又打开了 |
| `other` | 应用开着时（游戏模式里桌面通知显示不出来）它要说的 |

「别的设备」的消息从 `crates/core/src/news.rs` 来，托盘应用和后台服务共用：每隔几分钟列一次 `devices/`（`sync::auto::Doorbell`），有人传了新的就看那几个游戏；游戏开始 30 秒后、唤醒 10 秒后也看一次，没连上就 30 秒后再看（最多 10 次）。开着的游戏只看、不写；没开着的、打开了「联网自动同步」的在关了两分钟后同步，同步后还留在云端、要用户自己取的，和别的游戏一样告诉用户。后台服务在没有游戏开着、也没有打开联网自动同步的游戏时，15 分钟看一次。

### 没有接口的程序怎么用插件（API 12）

大屏幕（`--handheld`）自己不提供接口，插件连着的是后台服务。它要在 Steam 里改东西时（Steam 自动同步、加入 Steam、改名、封面、接管）经后台服务的接口问（`localapi::client`）：`plugin::connected` / `connected_caps` 在本进程没有插件时看 `/v1/steam/plugin/caps`（记 2 秒），请求走 `/v1/steam/plugin/ask`。所以在游戏模式里这些都不用关 Steam。

### 两个程序

| | 桌面应用（托盘） | `ludonimbus-agent` |
|---|---|---|
| `ping` / `agent.json` 的 `headless` | `false` | `true` |
| 「正在同步」 | 和窗口、托盘监视共用的那一份（`app/src-tauri/src/busy.rs`） | 只有这个进程自己的 |
| 「游戏在运行」 | `watcher::game_running` | 包装器的标记文件 + 游戏进程（core 里同样的判断） |
| 后台的同步结束时 | 通知窗口（`sync-finished` 事件） | — |
| `open`、`gamebackup`、`gamebackup/install` | 有 | 404（没有窗口） |
| 成就 | 托盘里的检测线程往事件队列里放新解锁 | 读得到成就列表和图标，但不检测新解锁，`events` 一直是空的 |
| 等着上传的 | 托盘的监视：交过来的玩完后同步、上传队列 | 同样的两件事，每 3 分钟一次，继续同步后马上一次（API 6 起） |
| 不经过包装器启动的游戏（多是 Steam 装的） | 托盘的监视：退出后记时长、在后台同步一次 | Steam 说在运行什么（每 5 秒看一次），再按程序名看（每 15 秒，Steam 在说的时候每分钟），退出后一样；看到它启动就先记下「欠一次玩完后的同步」，会话连同后台服务一起被关掉时，下次启动补上（1.0.2 起） |
| Steam 装的游戏 | 新装的自动备份、不经包装器的取回更新的存档；接管过、现在不同步的只看 Steam 云是不是又打开了（`steamcloud::polls`） | 同样，每 10 分钟（1.0.2 起） |

### 暂停同步（API 6）

Decky 面板（和 `POST /v1/sync/pause`）可以暂停这台设备的同步，记在数据文件夹的 `paused.json` 里，所有程序（包装器、后台服务、应用）都按它办，重启后也还在，直到继续。实现在 `crates/core/src/pause.rs`。

- 暂停时这台设备不往云端传、也不从云端取：后台的同步、等着上传的、截图、成就和游戏时间的上传都不做。
- 包装器不做启动前的同步，游戏直接启动；玩完后存档作为一个版本排进本机的上传队列（和连不上云端时一样）。「保留这一份」也排进队列。
- 要用云端的操作（立即同步、全部同步、恢复版本、应用另一个版本的存档、改成同步）返回 409「同步已暂停」。面板和应用里显示「同步已暂停」和「继续同步」。
- **继续以后**：提供本机接口的程序（应用或后台服务）马上在后台把队列里的版本按顺序一个接一个传上去（每个建在前一个上面），并补做欠着的玩完后同步。继续时不取回任何东西：别的设备在这期间玩过的更新存档留在云端，等用户取回或下次经 Steam 启动时取回；本机和它走了不同的路就是冲突，由用户选，和离线玩过之后一样。

### 变化（API 6）

Decky 面板不再每 5 秒问一次状态，而是等 `GET /v1/changes`：服务端在有人等的时候每 0.7 秒看一次配置、状态文件、`paused.json`、包装器的运行标记、欠着的同步和上传队列，以及这个程序正在同步哪些游戏；变了就让等待的请求马上返回新的序号，插件再读一次要显示的东西。本机接口自己开始和结束的后台操作，还有插件报告的 Steam 设置变了，会直接通知。同时最多 4 个请求在等（更多的立即拿到当前序号），每个最多 25 秒；没人等时什么都不看。序号从启动时间开始，`after=0` 或拿着上次运行的序号时马上返回。旧应用对它回 404，插件就退回每 5 秒问一次。

### 经插件改 Steam 的设置（API 5，1.0）

单个游戏的 Steam 云开关存在哪里没有官方说法，Steam 运行时还会覆盖自己的文件，所以 Ludonimbus 请插件让 Steam 自己改（`SteamClient.Apps`，两个插件都能用）。实现在 `crates/core/src/localapi/plugin.rs`，插件端是 `plugin-millennium/frontend/hands.ts` 和 `plugin-decky/src/hands.ts`。

- **问答**：插件是本机接口的客户端，所以 Ludonimbus 把请求放进队列，插件每 2 秒 `poll` 一次时取走。读、切换云开关、设启动选项三种：先读（云开关是「切换」不是「设置」），不一样才改，等 Steam 显示出改动（最多 5 秒），再读一次，用 `done` 带回 Steam 现在的设置。请求只交给登录同一个 Steam 账号的插件；10 秒没被取走、或取走后 25 秒没回答，就算插件没回应，错误里说清是哪种：没有插件在 `poll`、插件登录的是别的账号、插件不知道自己的账号（封面要知道）、插件太旧做不了、插件忙没取、取走了没回答。
- **账号**：插件每次 `poll` 都重新读登录的账号：先问 Steam 客户端（`SteamClient.WebChat.GetCurrentUserAccountID()`），再看页面里的 `App.m_CurrentUser.strSteamID`（SteamID64 减去 76561197960265728）；读不到、或读到 0（Steam 的页面还没准备好时就是 0）时报空：宁可不报，也不报一个错的账号。应用这边也把 0 和空当成不知道，改用 Steam 自己记下的登录账号：Windows 是注册表 `HKCU\Software\Valve\Steam\ActiveProcess\ActiveUser`，Linux 是 `~/.steam/registry.vdf` 里同一项（Flatpak、Snap 版的 Steam 各有一份），没有这个文件时用 `loginusers.vdf` 里唯一的 `MostRecent`。都不知道时和以前一样：除了封面，什么请求都交给它。没带账号的 `report` 算在这个插件 `poll` 时用的账号上。
- **报告**：`poll` 的 `watch` 是游戏库里 Steam 装的游戏。插件对它们注册 `RegisterForAppDetails`，设置一变就 `report`。报告写进数据文件夹的 `steam-plugin.json`，别的程序（包装器）也读得到。这个文件一时读不出来或写不进时，报告先留着，下次 `poll` 再写，不会盖掉里面别的游戏的（1.2.0）。发报告的那个插件还在 `poll`（60 秒内）时，报告就是现在的样子；Steam 关了、插件没了，就回到读 Steam 的文件，但插件最后说的比文件新时还算数（1.2.0，见下一条）。这个程序第一次听到某个插件时 `resend` 为真，插件把报告全部重发一遍。
- **Steam 云开没开（1.2.0）**：一个游戏的 Steam 云现在开着、关着、没有还是说不准，只在 `steamcloud::known` 一处判断。显示、同步、接管、交还和不再管理都按它来，不各读各的。
  - 插件还在 `poll` 就按它的报告，不看文件。
  - 否则看 Steam 的文件。开关写在 `sharedconfig.vdf` 里，Steam 退出时才写，所以 Steam 自己在那以后说过的先算数：条目里记着的关掉的时间（`cloudTurnedOffAt`，插件关掉开关时和接管完成时记），或者插件最后一次报告。和文件不一样就是说不准，等文件比它新才按文件。
  - 说不准的原因有三种，页面和提示都说明是哪一种：找不到 Steam（`noSteam`）；Steam 的文件或插件的报告读不出来、不完整，可能正在写（`cantRead`）；文件还没更新（`notWritten`）。
  - Steam 在这台设备上同步过它、给它留了云空间、文件里写着它的开关关着，或者 Steam 自己说过它有，有一样就算有 Steam 云。都读过了、一样都没有，才算没有。
  - **读不出来不等于没有。** 每份依据都分有、没有、读不出来三种，读不出来又会影响结论的就是说不准。只有三种情况例外：插件还在 `poll`，说这个游戏没有 Steam 云，就不用再看文件。Ludonimbus 同步的游戏，条目和读得出的文件都没提过它有 Steam 云，只是 `appinfo.vdf` 或 `sharedconfig.vdf` 读不出来，仍当作没有，和以前一样。只备份的游戏，`appinfo.vdf` 不在或没写到它，也算没有。
  - 要按它做事时，读不全的文件和报告隔 50 毫秒再读，最多再读三次。锁着设置文件时只读一遍，不等。
- **谁在同步（1.2.0）**：由条目选的是哪一项和 Steam 云开没开得出一个结论（`steamcloud::Syncs`），也只在一处。游戏页、列表、确认框、操作后的提示和两个面板都照它说，下一次同步也照它做。

  | 结论 | 意思 |
  |---|---|
  | `ludonimbus` | Ludonimbus 在同步 |
  | `uploadsOnly` | Ludonimbus 在同步，但说不准 Steam 云是不是还关着，所以只上传，不下载 |
  | `steamCloud` | Steam 云在同步 |
  | `steamCloudAgain` | 设成「同步」的游戏，Steam 云又打开了。下次同步前退回「备份」，由 Steam 云同步 |
  | `unsure` | 归 Steam 云，但说不准开没开。关着的话就没有谁同步它 |
  | `halfway` | 没有谁：改成「同步」时停在一半，Steam 云已经关掉。说不准是不是还关着时也是它，同时带着原因 |
  | `stopped` | 没有谁：接管过，Ludonimbus 现在不同步，也没有交还给 Steam 云。以前的版本会留下这样的游戏 |
  | `off` | 没有谁：Steam 云关着（这个游戏的开关，或者所有游戏的总开关），Ludonimbus 也没在同步 |
  | `noCloud` | 没有谁：它没有 Steam 云，Ludonimbus 也没在同步 |

  两个面板拿到的是一句现成的话（`syncNote`，只有 `ludonimbus` 和 `steamCloud` 时为 `null`）。游戏正在同步、启动前同步或上传时不给：这时可能正在改由谁同步。`store` 仍是 API 4 的那几个词，不加新词：旧面板会把不认得的词当成正常同步。它也由核心给（`Shown::store`）：接管过、现在没在同步，而 Steam 云又开着的游戏是 `steam`，面板就和其他由 Steam 云同步的一样，不说没有谁同步。没有错误时 `lastError` 也放这句话，旧面板照样看得到。
- **同步前（1.2.0）**：每次同步轮到一个游戏时，由 `steamcloud::recheck` 判断一次谁在同步它。整次同步、改设置和做完告诉用户的话都用这一份结论（`Found`），不再各问一遍。
  - Steam 云又开着，就退回「只备份」。判断和写入是同一步：锁住设置文件，按那时的条目和依据重新判断再写，变了就按新的来，先前的结论作废。后台的检查排着队时用户可能又改成了「同步」，不能按排队前读到的写。
  - 启动前的同步和后台取回，轮到时确实归 Ludonimbus 同步才做。不归它就什么都不做，把结论交回去（`NotOurs`），包装器照着告诉用户是 Steam 云又打开了，还是说不准。玩完以后的同步才发现 Steam 云打开了的，包装器也会说，一次启动只说一次。
  - 说不准时不退回，条目里的记号也不动。这次同步只上传、不下载，冲突留给用户，能确认以后照常。依据一直读不出来也不拦着用户：选用哪一边的存档、手动上传、恢复、改成「备份」「不备份」、移出游戏库都照常。要等的只有两件：改成「同步」，要能确认 Steam 云关了；启动选项经过包装器、又读不出来的，先不能移出游戏库或随卸载交还，不恢复启动选项就移除，以后从 Steam 打不开它。这样的游戏改成「备份」「不备份」时启动选项先留着，移除或卸载时再恢复。
  - 改「同步」停在一半的游戏也看：用户自己在 Steam 里打开了 Steam 云，就去掉 `cloudTurnedOff`，以后再关就算用户自己关的，不再管理时不替他打开。
- **接管**（`take_over_through`）：读 Steam → Steam 没同步完就拒绝（`eCloudStatus` 说了算，没说才看文件；没有 Steam 云、或者开关已经关着而 Steam 又从没在这台设备上同步过它的不等）→ 存「接管前」→ 插件关掉云开关并核实 → 插件设启动选项并核实（失败就把云开关开回去）→ 改条目。关之前先在条目里记下它是为 Ludonimbus 关的（`cloudTurnedOff`）。插件能关开关但不能设启动选项时，关掉开关后照旧改 `localconfig.vdf`（要关 Steam）。没有插件时（`take_over`）用户自己关开关，还说不准是不是关了就拒绝，请用户完全退出 Steam 再试。
- **交还**（`hand_back_through`）：先让 Steam 打开云开关，再把启动选项放回去，改条目。开关没读到打开（插件说还关着，或插件出错、再读一次也不是开着）就整步失败，什么都不改，应用也不接着关同步（1.2.0）。没有插件时（`hand_back`）只改条目，开关由用户自己在 Steam 里打开；上次说它关着的时间留着，比它旧的文件说开着也不算。
- **应用里**：插件连着时，接管对话框就是一个确认框（「会关掉这个游戏的 Steam 云存档」，细节在「?」里），不用重启 Steam；「全部接管」也不再要求关掉 Steam 的总开关。交还前确认一次（会重新打开 Steam 云存档）。没有插件、或插件是旧版：和以前一样手动关开关。窗口不自己判断（1.2.0）：给几个选项、亮哪一个、Steam 云标成什么、谁在同步，用核心给的 `Shown`；选一项之前要先接管还是先交还，用 `Firsts`；这些结论怎么说都在 `app/src/steamCloudBack.ts`，漏写一种编译不过。在 Ludonimbus 里归 Steam 云的（「备份」「不备份」）总是给三个选项，选「同步」都走接管：只打开自动同步的话，它还是只备份。做完一步先重新读状态，再按读到的结论提示；有要用户处理的说明时，游戏页每 3 秒再看一次。
- **不再管理（1.2.0）**：Steam 云为 Ludonimbus 关着的游戏离开游戏库时，插件先读开关，关着就让 Steam 打开（`steamcloud::cloud_back`），和改回「备份」一样提示 Steam 问保留哪一份时选本机的。确认框先说会怎样（`Leaving`），移除时再判断一次，做完照结果提示（`CloudBack`）。
  - 怎么知道是为 Ludonimbus 关的：条目里记着（`cloudTurnedOff`）。以前的版本接管的没有这个记号，看 Steam 的文件：Steam 在这台设备上同步过它才算。一开始就由 Ludonimbus 同步的不算，开关可能是用户自己关的。
  - 文件读不出来、分不清是不是为 Ludonimbus 关的：插件只读开关、不打开，请用户去 Steam 里看。替用户打开自己关掉的开关，Steam 可能拿云端的旧存档换掉本机的。
  - 没有插件时不改开关，确认框和结果都请用户去 Steam 的属性里打开。
  - 用户自己关的不替他打开，对所有游戏的总开关也不动。确认框写明不再管理以后没有谁同步它。
- **停止「同步」（1.2.0）**：应用里从「同步」改成「备份」或「不备份」都先交还 Steam 云，用户取消或交还失败就保持「同步」。没有 Steam 云、也不是为 Ludonimbus 关的游戏可以直接停（「不管」）。只关自动同步会让它没有谁同步，核心直接拒绝（`may_stop_syncing`）。交还以后 Steam 云还没打开、或者用户自己关了 Steam 云，游戏页一直写明现在没有谁同步它，不替用户改 Steam 的设置。以前的版本留下的「接管过、没在同步」的游戏也一样，请用户重新选；用户自己在 Steam 里打开了它的 Steam 云，它就归 Steam 云了。
- **Steam 里**：「只备份」的游戏，点状态项弹出的版本列表里有「改成同步…」，Steam 自己的确认框，确认后在应用里接管，列表一直跟到结束；Decky 面板里是同样的按钮。插件能设启动选项时用包装器，否则在后台同步。
- 旧插件从不 `poll`，什么都不报；旧应用对 `poll` 回 404，插件就每 15 秒才问一次，别的都不做。

### Steam 里的封面（API 7，1.0）

在 Ludonimbus 里换的封面、横版封面、背景大图、Logo、图标也用到 Steam 里（「更换封面」里的「同时用在 Steam 里」，默认开着）。实现在 `crates/core/src/steamart.rs`。

- **哪些地方**：Ludonimbus 创建或关联的非 Steam 快捷方式（它所在的账号，用 32 位的快捷方式 id），Steam 安装的游戏（游戏库条目的账号，以及游戏库里同一个游戏在别的账号下的条目的账号，用 app id）。这台电脑的 Steam 里没有那个账号的就跳过。
- **文件**：Steam 的自定义图片按账号放在 `userdata/<账号>/config/grid/`：`<id>p`（竖版封面）、`<id>`（横版封面）、`<id>_hero`、`<id>_logo`，`.png` / `.jpg`。Steam 启动时读，所以 Steam 开着时写的文件要重启 Steam 才显示。快捷方式的图标是 `shortcuts.vdf` 里那一项的 `icon`，图片放在 `grid/<id>_icon.<ext>`（和「加入 Steam」一样）；Steam 运行时会覆盖 `shortcuts.vdf`，所以只在 Steam 关着时改。Steam 自己的游戏没有自定义图标，图标只用在 Ludonimbus 里。Logo 的位置（`<id>.json`）不动。
- **经插件**：插件 `caps` 里有 `artwork`（Steam 有 `SetCustomArtworkForApp` 和 `ClearCustomArtworkForApp`）时，Ludonimbus 排一个 `artwork` 请求（`asset` 是 Steam 的 `ELibraryAssetType`：0 竖版封面 Capsule、1 Hero、2 Logo、3 横版封面 Header），插件用 `art/{id}` 取图片，调 `SteamClient.Apps.SetCustomArtworkForApp(appid, base64, "png" | "jpg", asset)`，Steam 马上显示并自己写文件；WebP 等别的格式插件先在画布里转成 PNG。恢复成 Steam 没有自定义图片时是 `clearArtwork`（`ClearCustomArtworkForApp(appid, asset)`）。`shortcutIcon`（Steam 有 `SetShortcutIcon`）：Ludonimbus 先把图标写进 grid 文件夹，插件调 `SetShortcutIcon(appid, path)`。回答不带报告。插件没连上、旧插件（`caps` 里没有这些，永远拿不到这类请求）、插件失败、图片超过 6 MiB 时，改写文件。封面请求取走后 8 秒（不是 25 秒）没回答就算没回应：Steam 收图是一下子的事，没回应时写文件就好。插件失败一次后，这次运行的 Ludonimbus 十分钟内不再把封面交给插件，直接写文件（以前每张图都要等它）。插件里每一步（取图、转格式、`SetCustomArtworkForApp` / `ClearCustomArtworkForApp`）各有时限（4 / 3 / 5 秒），Steam 的调用一直不返回时插件照样回答（错误里写是哪一步），轮询不会卡住。在「更换封面」里选图时，图片先存进 Ludonimbus 并马上显示，放进 Steam 在后台一张一张做（同一个游戏同一种图只放最新选的那张），做完发 `art-steam` 事件（`{ key, kind, outcome }` 或 `{ key, kind, error }`）。
- **没有插件时**：Steam 关着就写文件（图标同时改 `shortcuts.vdf`）；Steam 开着也写文件，应用里提示一行「Steam 重启后显示」；图标只有在快捷方式已经指向同名文件时才换文件，否则什么都不改，提示「Steam 开着时换不了快捷方式的图标」。Flatpak 版看不到 Steam 在不在运行，按开着处理。
- **保留原来的**：替换前，grid 里那张图如果不是 Ludonimbus 给的，先复制到数据文件夹的 `steam-art/<账号>/<id>/`，`kept.json` 记下每种图 Ludonimbus 给过 Steam 的图片（哈希）和保留的原图（没有原图时为空，恢复时就清掉 Ludonimbus 的）；图标还记下原来的 `icon`。之后在 Steam 里又换过的，下次替换前保留的就是那一张。「恢复 Steam 原来的」只在 Steam 现在显示的还是 Ludonimbus 给的那张时出现，放回原图（同样先经插件，否则写文件）并忘掉记录；Ludonimbus 自己的图片不动。「加入 Steam」创建的快捷方式没有原图，不提供恢复。从 Steam 删除快捷方式时一起删掉记录。
- **应用里显示哪张**：Steam 里的游戏（快捷方式或 Steam 安装的游戏）在 Steam 的自定义图片和你在 Ludonimbus 里选的之间显示较新的一张（一样新时用 Steam 的），所以关掉「同时用在 Steam 里」换的图片在应用里照样看得到，在 Steam 里换的也看得到；都没有时 Steam 安装的游戏显示 Steam 自己的图片（游戏库缓存），再没有才是自动配的（`artsync::shown`）。
- **别的设备上选的**：你在别的设备上选的图片（或在那台设备的 Steam 里换的），这台设备同步时取回来，也用到这里的 Steam 里，路子和上面一样；「改回自动」时放回 Steam 原来的。在这里的 Steam 里换的图片也算你选的，会传到别的设备，见 [artsync](../crates/core/src/artsync.rs)。

### Steam 开着时加快捷方式（API 9，1.0）

游戏模式里关不了 Steam，桌面上关 Steam 也打断人。插件 `caps` 里有 `addShortcut`（Steam 有 `SteamClient.Apps.AddShortcut`）、Steam 正开着、插件登录的就是这个账号时（`steam::can_add_live`），「加到 Steam」（游戏的，和 Ludonimbus 自己的）不关 Steam：Ludonimbus 排一个 `addShortcut` 请求（`appid` 是 0，带 `name`、`exe`、`startDir`、`launchOptions`），插件调 `AddShortcut(name, exe, startDir, launchOptions)`，各版本 Steam 从参数里取的东西不一样，所以再分别调 `SetShortcutName`、`SetShortcutExe`、`SetShortcutStartDir`（路径带引号）和 `SetAppLaunchOptions`，回答时 `done` 带上 Steam 给的 `appid`。之后的图片照常写进 grid 文件夹，再用 `artwork` / `shortcutIcon` 请求让 Steam 马上显示（失败也没关系，文件在，Steam 下次启动会读）。插件没连上或是旧的时照旧：关掉 Steam，写 `shortcuts.vdf`。Ludonimbus 自己的快捷方式只在还没有时经插件加；已经有一个时（要替换）照旧关 Steam。

### Steam 开着时改快捷方式的名字（API 10，1.0）

Steam 里快捷方式的名字只是给人看的，跟着 Ludonimbus 里的游戏名走（`games::steam_name`：游戏名，库里还有别的版本时后面括号写版本）；Steam 认快捷方式只认 appid，改名不动 appid，封面、时长、收藏夹都还在。游戏改名后（或游戏页 Steam 卡片的「改名」「修复快捷方式」），插件 `caps` 里有 `shortcutName`（Steam 有 `SteamClient.Apps.SetShortcutName`）、Steam 正开着、插件登录的就是这个账号时（`plugin::can_rename_shortcut`），Ludonimbus 排一个 `shortcutName` 请求（带 `name`），插件调 `SetShortcutName(appid, name)`，和图片请求一样回答 `done`。插件没连上或是旧的时：问一次要不要关 Steam，关了以后改 `shortcuts.vdf` 的 `AppName`，再打开 Steam。

### 收藏夹（API 8，1.0）

游戏库的收藏夹和 Steam 的收藏夹保持一致：★ 收藏对 Steam 自己的「收藏」，你建的每个收藏夹对 Steam 里同名的收藏夹；另外 Steam 里有一个收藏夹（默认叫「Ludonimbus」，在设置 › Steam 里改名或关掉）装着游戏库里所有在 Steam 中的游戏。应用这边在 `crates/core/src/steamcollections.rs`，插件这边是两个插件的 `collections.ts`（`plugin-millennium/frontend/` 和 `plugin-decky/src/`，两份一样）。

- **哪些游戏**：游戏库里在这个 Steam 账号下的游戏：Steam 装的游戏（app id）和非 Steam 快捷方式（快捷方式 id）。★ 收藏和你建的收藏夹只同步云端有卡片的游戏，因为它们是卡片上的标签（`shelf.rs`）；还没上传过存档的游戏只进「Ludonimbus」收藏夹。Steam 收藏夹里别的游戏、Steam 自己的收藏夹（全部、隐藏、未分类等）和动态收藏夹一概不碰。
- **怎么同步**：应用回应时插件每 5 秒同步一次。先读 Steam 的收藏夹（`collectionStore.collectionsFromStorage`），把上次同步以来 Steam 里的变化发给应用（`d`：加进或移出收藏夹的游戏、改了名的收藏夹、「Ludonimbus」收藏夹改了名或被删了）；应用写进卡片的标签（只写和本机记下的标签不一样的，一张卡片读一次写一次），回答 Steam 应该是什么样（`want`）；插件再只改 Steam 里不一样的地方。两边同时改了同一项时听 Steam 的。两边上次一致的样子，插件按账号记在 Steam 页面的 localStorage 里：一个游戏只有两边上次都在某个收藏夹里，才会因为一边移出而在另一边也移出；第一次同步（或记录丢了）把 Steam 有的全部发过去，只加不删。
- **「Ludonimbus」收藏夹**：按 Steam 的收藏夹 id 认（第一次按名字找，没有就建）。在 Steam 里改名，应用记下新名字；在设置里改名，Steam 里跟着改。游戏加进库就进这个收藏夹；在 Steam 里把某个游戏移出去，插件记住、不再放回（在 Steam 里放回去就又算进来），也绝不会因此把游戏从库里删掉。在 Steam 里删掉它，Ludonimbus 里的开关就关上；在 Ludonimbus 里关掉，插件把它从 Steam 里删掉，游戏不受影响。开关和名字每台设备都一样（1.2 以前是每台各管各的：在一台上关掉，另一台又建回来，关掉的那台还把它当成用户自己的收藏夹）。叫这个名字的收藏夹从不算用户的。
- **名字**：Steam 存一个新收藏夹时会删掉同名（按 Steam 自己的比较方式）的别的收藏夹，所以插件从不建同名的第二个，Steam 有这个名字的就用它。Steam 收藏夹的名字按应用的规矩取（去掉控制字符和首尾空格，最多 40 个字）。在 Ludonimbus 里改名，插件把 Steam 里那个收藏夹改成新名字（游戏和上次一致时）；在 Ludonimbus 里删掉收藏夹，Steam 的那个里只有库里的游戏时一起删掉，还有别的游戏时原样留着、不再同步（API 13 以前的插件：库里的游戏从里面移出，空了就删掉它）。
- **单个收藏夹的选择（API 13，1.2）**：哪些不显示在 Steam 里、改了什么名、删了哪些，记在云端根目录的 `collections.json`（[`collections.rs`](../crates/core/src/collections.rs)：每一项带时间，新的算数，写之前先重读合并），每台设备都照它做。插件报 `collectionSwitches` 时，`want` 多几样：`own`（装着整个游戏库的那个叫什么、可能叫什么）、`favoriteOff`（★ 收藏不同步）、`off`（不该在 Steam 里的，带它的游戏）、`gone`（在 Ludonimbus 里删掉的）、`renamed`（旧名 → 新名）。`off` 和 `gone` 的，只有里面全是 Ludonimbus 知道的游戏时插件才从 Steam 里删掉；还有别的游戏的原样留着，名字经 `left` 报上来，界面用「?」说明。再打开时照原样建回来。
  - Steam 会把一台设备做的事带到登录同一个账号的别的设备，可能比 Ludonimbus 先到：一个收藏夹在 Steam 里不见了，不等于用户不要里面的游戏了。所以 Steam 的变化要改卡片之前，应用先重读一次选择（`steamcollections::apply`），连不上云端时什么也不改。`d` 的 `gone` 是在 Steam 里删掉的收藏夹，`stray` 是问：Steam 里有一个装着整个游戏库、这台设备不认识的收藏夹，该不该有（最多 10 分钟问一次）。刚连上云盘、还没读过选择的设备，读到以前什么也不告诉插件。
  - 旧插件（没有 `collectionSwitches`）照旧同步关掉的收藏夹，直到更新：它不会单独放过一个，照做会把游戏从还装着别的游戏的收藏夹里拿出来。还在用 1.2 以前的应用和插件、登录同一个 Steam 账号的设备，会把在 Steam 里消失的收藏夹当成用户删的，把标签摘掉：所有设备都要更新。
  - 测试：`npm test`（`plugin-decky/test_collections.mjs`，两个插件的 `collections.ts` 各跑一遍，用假的 Steam）、`crates/core/tests/collections.rs`、`steam_plugin.rs`。没有在真的 Steam 里跑过。
- **等 Steam 准备好**：Steam 启动后过一会儿才读出收藏夹，在那之前它对每个游戏都说「是收藏」。插件等收藏夹读出来（`favorite` 和 `hidden` 两个系统收藏夹都在）、隔 5 秒再看一次没变，才开始同步；一直在变（比如有动态收藏夹）的，最多看 6 次（30 秒）也开始。
- **账号**：插件不用自己读出 Steam 登录的账号：读不到时不带 `account`，应用按这次插件运行 `poll` 时定下的账号（读不到时是 Steam 自己记下的登录账号）回答，并把账号告诉插件，插件按它记两边上次一致的样子。rc.23 的插件读不到账号就不同步，这是 rc.23 里收藏夹没同步到 Steam 的原因之一。
- **看它走到哪了**：插件每次 `poll` 带上 `cs`（`noapi` Steam 没有收藏夹接口、`nobackend` 插件后端少了这个函数、`wait` 等 Steam 的收藏夹、`more` 应用下次接着写、`ok`、`err:<原因>`），应用在它变的时候写进 `steamplugin.log`（`… plugin <run>: collections ok`）。
- **慢和失败**：应用一次最多写 8 秒（插件的后端只等 20 秒），写不完回答 `more: true`，插件下次把剩下的再发，这次不改 Steam；同时只有一次在写（另一次直接回答 `more`）。插件里 Steam 存或删一个收藏夹最多等 5 秒。Steam 不回应、应用出错时这次结束，下一次等得更久（30 秒起，每次翻倍，最多 10 分钟），出的错下次带在 `error` 里写进 `steamplugin.log`。没有插件或插件太旧时，收藏夹只在 Ludonimbus 里。`collectionStore` 是 Steam 的内部接口，Steam 更新可能改它：做不到就不做，Ludonimbus 里的收藏夹照常用。

## Decky 插件（游戏模式）

源码在 `plugin-decky/`：前端 `src/index.tsx`，后端 `main.py`（读 `agent.json` 转发请求，启动后台服务，没装 Ludonimbus 时装上它）。快捷菜单面板里：

- 有 `syncNote`（API 13）的游戏：显示这句话。归 Steam 云的，和接管过、现在不同步的，只有这句话，没有「立即同步」，在「全部游戏」里那一行也按不了：没有谁在同步它，要去电脑上的游戏页重新选。不带 `syncNote` 的旧应用照旧。
- 正在玩（或最近启动）的游戏：封面（`art/wide`，没有时 `art/cover`）、状态、立即同步 / 取回 / 冲突二选一（两份各一行：云端的设备和时间、本机的时间和大小；按钮下面一行说选了会怎样）、「保留这一份」、另一个版本的更新存档、版本列表和「设为当前」（先用 Steam 的对话框确认，说法和应用里一样：换掉这里的存档、会影响哪些设备、现在的先保留）、「改成同步」（只备份的 Steam 游戏）。玩的时候不显示「等待上传」（欠着的是玩完后的那一次）。
- 正在玩的游戏（没有时是 Steam 里打开着页面的那个）不在游戏库里：「加入 Ludonimbus」（API 11），不知道存档在哪里时写原因，去 Ludonimbus 的「添加游戏」里指定。连的是 API 11 以前的应用时照旧只写一句话。
- 启动前也同步（API 12，插件连着时）：没走包装器的快捷方式和没有 Steam 云的 Steam 游戏有「启动前也同步」，备份中的 Steam 游戏有「改成同步」（玩的时候也能按，退出后才改，可以「不改了」）；加入游戏时在 Steam 的对话框里一起选「同步」还是「只备份」。
- 玩的时候（API 12）：那个按钮是「立即备份」（`checkpoint`），完了说结果；睡眠前自己来一次，见上面「玩的时候上传」。
- 全部游戏（API 6）：每个游戏一行（图标、名字、状态），一个按钮：立即同步，云端更新或本机存档不见了时「取回」，冲突时「选一份…」（Steam 的对话框：两份的事实、用云端的 / 用本机的）；上面是「全部同步」。需要处理的排在前面。
- 「取回」和「使用云端存档」带上看到的那份和本机存档（API 7），有 `writeNotes` 时先用 Steam 的对话框说一遍再做。连的是 API 7 以前的应用时照旧（不带，也没有那几行）。
- 暂停同步 / 继续同步。
- 收藏夹和 Steam 同步（API 8，`src/collections.ts`），和 Millennium 插件一样，见上面「收藏夹」。
- 没有 systemd 时（DroidDeck）插件一加载就自己运行后台服务（`~/.config/Ludonimbus/bin/ludonimbus-open --agent --parent <插件后端的 pid>`，去掉 Decky 的 `LD_LIBRARY_PATH`；DroidDeck 里刚导入、还没打开过的没有这个脚本，就直接运行导入的那一份），插件卸载或后端没了它就停；有 systemd 但没装服务时，「启动 Ludonimbus」也这样运行。应用更新以后它自己换成新版，进程不变（[development.md](development.md) 的「在应用里更新」）。
- Ludonimbus 连不上时：「启动 Ludonimbus」，装了服务的话后端运行 `systemctl --user start ludonimbus-agent.service`（插件后端没有用户会话，所以带上 `XDG_RUNTIME_DIR` 和会话总线；以 root 运行时用 `--machine=<用户>@`），等它回应最多 15 秒；没装服务、启动失败、启动了但没回应时分别说明。
- 这台设备上没有 Ludonimbus 时（插件是从插件目录或 ZIP 装的，或者应用被删掉了）：说清这只是面板，给一个「下载并安装」，见下面「从面板安装 Ludonimbus」。
- 还没连接云盘时（API 13，`cloud`）：「打开 Ludonimbus」，经 `/v1/steam/ludonimbus` 拿到它的快捷方式，用 `SteamClient.Apps.RunGame` 像游戏一样打开大屏幕模式，在那里连接云盘、添加游戏。
- 面板打开时等 `/v1/changes`，有变化才重新读；旧应用退回每 5 秒一次。

### 面板怎么说话（1.2.0）

Steam 右下角的通知在掌机上太小，所以按下去的结果、应用的提示（「在 Steam 里提示」）、装好没装好，都用 Steam 自己的对话框说，提问也是（`src/say.tsx` 的 `say`、`ask`，字比 Steam 的大一点，一行一句）。

- **正在玩、面板又没开着时不打断**：游戏模式里对话框会盖在游戏上、拿走手柄，所以这时还是 Steam 的通知，点一下打开面板。
- **面板上看得到的不说**：开始同步、暂停、继续，面板自己会变；没做成的原因要说。
- 默认选中「知道了」，按 B 也只是关掉。面板没开着时第二个按钮是「打开面板」（直接到 Ludonimbus 这一页）；冲突的第二个按钮是「选一份…」，接着就是二选一，选完打开面板看结果。
- 对话框开着时又来的，合在同一个里。
- Steam 弹对话框时会收起快捷菜单，关掉后自己放回来，面板是重新画的：没做完的事（加入、备份、改成同步、启动）记在面板外面（`useGoing`），回来时还看得到。

### 从面板安装 Ludonimbus（1.2.0）

前端是 `src/setup.tsx`，后端是 `main.py` 的 `_Install`：一个线程，前端每 0.7 秒问一次走到哪了（`install_state`），菜单关着、Steam 的页面重新加载也不影响，结束时说一声。

1. **下载**：读最新 Release 的 `latest.json`（应用自己更新读的那一份，ARM64 的条目是 `linux-aarch64-v2`），下载里面写的版本、这个架构的 AppImage，放在插件的数据文件夹（`~/homebrew/data/Ludonimbus/download`）。断了从断的地方接着下；一个字节也没有多拿到、试过几次还是这样时才算失败，已经下好的部分留给「重试」。先看空间够不够。取消、装好、插件下次加载时删掉。
2. **检查签名**：更新公钥写死在 `main.py` 里（`KEY`，和 `tauri.conf.json` 的 `plugins.updater.pubkey` 一样，有测试看着），`latest.json` 里的 minisign 签名要对得上整个文件、文件名和那条受信任的注释，对不上就删掉。Decky 自带的 Python 里没有能用的 Ed25519，所以验签是 `main.py` 里的一小段纯 Python。
3. **安装**：运行 `<AppImage> --install --lang <Steam 的语言>`（[development.md](development.md) 的「AppImage 自己安装」），出错时面板显示它说的最后一行。DroidDeck 里请它导入，见下面。
4. **启动**：等后台服务回应（第一次要先放好启动包装器和 Ludusavi，所以最多等 60 秒）。

- 1.2.0 以前的 AppImage 不认识 `--install`（`FIRST`）；比这个插件旧的也不装，因为这里的设置可能是更新的版本写的。最新的 Release 是这样的时候不下载，直接说等新版。
- 「没有 Ludonimbus」的意思：没有 Flatpak，DroidDeck 里没有导入的 `ludonimbus*`，也没有后台服务或 `bin/ludonimbus-open`；或者它们启动的程序（`app-path` 里写的）已经被删掉了：删掉应用以后，后台服务和 `bin/` 里的脚本都还在。
- **DroidDeck** 自己管 AppImage（解开放在 `/opt/appimages/user/<id>/app`，没有 FUSE）。它在会话里留了一个口子，桌面上双击 AppImage 的 `droiddeck-open` 用的就是它：在 `$DD_LAUNCH_DIR` 里放一个 `desktop-import-<16 位十六进制>.request`（`id`、`kind=appimage`、`path`），DroidDeck 拿走、导入，在同名的 `.result` 里回答 `ok <文件夹>` 或 `error <原因>`。面板下载、验签以后照这样请它导入（`have_it_imported`），20 秒没拿走就算没回应；装好后在那个文件夹里记下 `github-repo`、`github-tag`、`github-asset`，和 DroidDeck 自己从 GitHub 装的一样，它的列表以后也能更新它。总是下载 ARM64 的。没有 `$DD_LAUNCH_DIR` 时只说怎么在 DroidDeck 里添加。这个口子从 DroidDeck 0.7.11 的源码里看到，没有公开的约定。
- 后端以用户身份运行，不用 root；Decky 给插件设的 `LD_LIBRARY_PATH` 不传给 AppImage。Python 在 Decky 里没有默认的 CA 证书，用的是系统的和它自带的 certifi。
- 测试是 `plugin-decky/test_main.py`（`python3 -m unittest test_main`，只在 Linux 上跑，CI 的 `linux` 任务里有）：断线续传、坏签名、别的文件名、空间、取消、安装失败，请假的 DroidDeck 导入（成功、出错、不回应），删掉应用以后怎么判断，和 RFC 8032 的验签样例。

## 插件

源码在 `plugin-millennium/`，用 Millennium 官方的 [starlight](https://github.com/SteamClientHomebrew/Millennium/tree/main/starlight) 打包：

```powershell
./scripts/build-plugin.ps1     # npm ci → 类型检查 → starlight pack --release → app/src-tauri/plugin/ludonimbus.star
```

`prepare-sidecars.ps1` 会调用它，所以 CI 和发布构建都会带上插件；安装包里的位置是 `<安装目录>\millennium\ludonimbus.star`。插件版本号跟应用一致（`bump-version.ps1` / `check-versions.ps1` 都覆盖了）。

- 插件 id：`io.github.shupian0510.ludonimbus`（写进 Millennium 配置的 `enabledPlugins`）。
- 前端通过 `MainWindowBrowserManager.m_lastLocation.pathname` 得到当前游戏页的 appid，用 Millennium SDK 的 `playSectionClasses` 找到 Steam 的 `GameStatsSection`，插入一个和「最后运行日期」「游戏时间」同样样式的状态项。Steam 的类名是哈希过的，只能这样查；找不到时退而插在 PlayBar 下面。React 重绘会删掉它，`MutationObserver` 会补回来。
- Lua 后端返回 JSON 文本，但 Millennium 的 FFI 会先把它解析成对象再交给前端，所以前端两种都要接受（`parseReply`）。
- 状态项只借用 Steam 的类名（`GameStat`、`GameStatIcon`、`PlayBarLabel`、`PlayBarDetailLabel`）来获得原生的字体和颜色；只有找不到这些类名时才用插件自带的备用样式。
- 只在 `SP Desktop` 窗口里工作（不处理大屏幕模式）。普通 Steam 游戏、没有加进 Ludonimbus 的快捷方式不显示任何东西。
- 每 5 秒读一次缓存状态（很便宜），有同步在进行时改为 1.5 秒；每 2 分钟、切换游戏、同步结束时请求一次 `refresh`。
- 点击状态项（0.6）：用 Millennium SDK 的 `showModal` + `ModalRoot` / `DialogButton` 弹出版本列表（`frontend/versions.tsx`），可以恢复、立即同步、打开 Ludonimbus。存档冲突和快捷方式失效时仍然直接打开 Ludonimbus，因为只有应用里能处理。
- 游戏时间（0.6，`frontend/steamplaytime.ts`；1.0 改）：Steam 把快捷方式的分钟数存在两处，都是 MobX 可观察字段：应用概览 `window.appStore.GetAppOverviewByAppID(appid).minutes_playtime_forever`（游戏库悬停、按游戏时间排序、网格的时长分组用它），和应用详情 `window.appDetailsStore.GetAppDetails(appid).nPlaytimeForever`（游戏页的「游戏时间」用它，Steam 的 `sp.js` 里 `details.nPlaytimeForever`）。0.6 只改了概览，所以游戏页一直显示 Steam 自己的数（2026-11-30 在 Steam 客户端 1794536281 上查实）。插件每 30 秒取一次 `/v1/steam/playtime`，两处都改成所有设备的总时间。应用详情只在有东西显示这个游戏时才加载，而且每次变化 Steam 都换一个新对象，所以插件每秒看一次打开的是哪个游戏页（`currentAppId`），是 Ludonimbus 的游戏就用详情仓库自己的监听（`appDetailsStore.RegisterForAppData(appid, cb)`：注册时马上回调一次，之后 Steam 每换一次详情回调一次）立刻再改；离开游戏页就注销。取总时间最多等 10 秒，卡住的调用不会让轮询停下。只改显示：Steam 照常自己计时，不写它的文件；Steam 自己更新某个字段时（它计过时的一局之后、新的详情）取两者中较大的，所以 Ludonimbus 没看到的时间不会被盖掉；游戏不再由 Ludonimbus 管理或插件停止时，放回 Steam 自己的值。Steam 自己的数被清零时，应用游戏页的「恢复」改的是 Steam 的文件（`playtime::restore_steam`），和插件无关。
- 「开始游戏」栏里 Ludonimbus 的项目排在 Steam 自己的项目后面，顺序是云存档、成就。这一行放不下时会换行，而第二行不显示，所以最重要的云存档排在最前，窗口窄时先藏起来的是后面的项。成就区块只插在右栏最外层的容器里：Steam 把「录像及截图」等区块包在右栏里的另一个容器中，那个容器不算单独的一栏。
- 对齐（rc14 修）：Steam 的游戏开着 Steam 云时，「云状态」把它的另外四种状态隐藏着叠在一个 grid 里（`PlayBarCloudStatusContainer` / `SuperimposedGridItems`），这一行因此比一个统计项高一倍。状态项和 Steam 的一样贴着这一行的顶部，不居中（以前居中，在这样的页面上掉到下面、被截掉一半）。它从 120px 起、最多长到自己需要的宽度，放不下时文字用「…」截断，不会因为长被挤到看不见的第二行。Steam 装的游戏旁边就是 Steam 自己的「云状态」，所以标题只写「Ludonimbus」；「只备份」时只显示「已备份 · 2 小时前」，没有同步按钮。有 `syncNote`（API 13）时提示里带上这句话，状态也不显示成一切正常：「不备份」的和接管过、现在不同步的写「没在同步」，没有同步按钮，点了打开 Ludonimbus；「备份」的写「只备份」。现在只上传的，云端有更新或本机的存档不见了时也没有同步按钮，按了什么都不会下载：点开版本列表，在那里「设为当前」。版本列表里的「立即同步」这时同样不出现（「备份」的也是）。这些在一个按 Steam 的类名和样式（客户端的 `ui.css`）搭的模拟「开始游戏」栏里核对过。

## 一键安装做了什么

「设置 → 在 Steam 中显示云存档状态 → 一键安装」（`app/src-tauri/src/steam_plugin.rs`，核心逻辑在 `crates/core/src/millennium.rs`）：

1. 检查 Steam 文件夹：`wsock32.dll` 和 `millennium\lib\millennium.dll` 都在 → 已安装 Millennium；有 `user32.dll` + `ext\` → 旧版 2.x，提示用官方安装程序更新，不自动处理。
2. 没装 Millennium 时：从 GitHub API 取最新正式版（不含 beta），下载 `millennium-<版本>-windows-x86_64.zip` 和同名 `.sha256`，校验后才继续。压缩包必须包含 `wsock32.dll` 和 `millennium/lib/millennium.dll`，且没有指向 Steam 文件夹外的路径，否则拒绝安装。
3. 关闭 Steam（`steam.exe -shutdown`），解压到 Steam 文件夹，复制插件到 `millennium\plugins\ludonimbus.star`，在 `millennium\config\config.json` 的 `plugins.enabledPlugins` 里加上插件 id（保留其他设置；配置文件损坏时不覆盖，直接报错）。Millennium 会在 Steam 退出时重写这个文件，所以必须在 Steam 关闭时改。
4. 如果 Steam 原来在运行，重新打开它。

这和 Millennium 官方安装程序的步骤相同（它也是下载 zip、校验 SHA-256、解压到 Steam 文件夹）。之后 Millennium 自己负责更新。

应用每次启动时，如果 Steam 里已经装了插件、但和安装包里的不一样，会直接替换文件（Steam 运行时也可以），下次打开 Steam 生效。

「移除插件」会删除插件文件并从 `enabledPlugins` 里去掉；Millennium 本身保留。

## 成就

成就的实测范围见[专题清单](testing-achievements.md)。本机接口里成就的端点（`crates/core/src/localapi`；事件队列在 `localapi::events`，桌面应用的检测线程 `app/src-tauri/src/achievements.rs` 往里放新解锁）：

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/v1/steam/apps/{appid}/achievements?account={id}` | 游戏页的成就进度和列表；没有关联来源时 `source` 为 `null`；Steam 安装的游戏用 Steam 自己的成就，返回 `{ "managed": false }` |
| GET | `/v1/games/{key}/achievements/{id}/icon` | 本地奖杯图标，`{ dataUrl }`；没有时 404 |
| GET | `/v1/games/{key}/icon` | 游戏的图标，`{ dataUrl }`，给没有图标的成就用；没有时 404 |
| GET | `/v1/achievements/events?after={seq}` | 游戏运行中新解锁的成就：`{ seq, events, lang }`；`after=0` 只返回当前序号（插件重新加载后不补弹旧的）。序号从启动时间开始，重启应用后继续变大 |
| POST | `/v1/achievements/events/{seq}/ack?shown=steam\|failed&reason=` | 插件报告弹窗结果；3.5 秒内没有 `steam`（或插件 10 秒内没来取过事件）时，桌面应用用自己的置顶小窗口提醒。`shown` 是别的值、`seq` 不是数字时 400 |

插件里：

- `frontend/toast.ts` 每 2 秒取一次新事件，用 Steam 前端的 `window.NotificationStore` 弹出 Steam 自己的成就通知：在 `GetNotificationTargets()` 里按 `strTest === "Achievement"` 找到通知类型和 protobuf 类，照 Steam 的 `TestAchievement` 构造数据；这个游戏的 Overlay 在运行时用 `AddAppOverlayNotification`（游戏内），否则用 `OnNotification`（桌面）。都是没有文档的内部接口，按名字查找，找不到时把原因报给应用。
- `frontend/achievements.ts` 放在 Steam 给自己游戏显示成就的位置：「开始游戏」栏的「成就 x/y」（Steam 的 `GameStat MiniAchievements` 等类名，每一行统计都放，紧跟在云存档项之后）和右栏最上面的「成就」区块（`findClassModule` 找 `AppDetailsSection` / `RightColumnSection` / `SectionHeader`；右栏里还有包住「录像及截图」等区块的子容器，只在最外层放一个）。点开是插件自己画的列表，每 20 秒或收到解锁时刷新。
