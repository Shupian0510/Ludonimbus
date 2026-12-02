# 各平台的游戏时间：读平台自己的计时，加起来不重复（草案 v0.1 · 2026-11-28）

> **背景**（rc16 你提的）：能不能读到在 Xbox 上玩的时间（包括装 Ludonimbus 之前的），其他平台也一样；自动取每个平台的时间加起来。不能按存档时间算：存档被复制过去，时间就算了两遍。
>
> **结论先说**
>
> | | 本地能读 | 要登录才能读 | 这次做了 |
> |---|---|---|---|
> | Steam（商店游戏、非 Steam 快捷方式） | 能：`localconfig.vdf` | — | ✅ |
> | Ryujinx（Ryubing）、Cemu、yuzu 系（Eden 等）、PPSSPP（1.17 起）、Dolphin（2503 起） | 能：模拟器自己的数据文件 | — | ✅ |
> | Xbox / Game Pass（电脑） | **不能**（这台电脑上找过，没有） | Xbox Live 的 `MinutesPlayed`，要用微软账号登录，你要先注册一个应用 | ✅ 1.0：「设置 → 账号」登录后读（`xboxlive.rs`），按包名对上 Xbox 应用版 |
> | GOG Galaxy | 能：`galaxy-2.0.db`（SQLite） | 也能（网页登录） | ❌ 这台电脑没有，要加 SQLite |
> | Epic | 不能 | 只有借用 Epic 启动器身份的接口 | ✅ 1.0：你决定照 Heroic / Legendary / Playnite 的做法登录（2026-11-30），`epicaccount.rs` |
> | EA app、育碧、战网、Amazon | 不能 | 没找到可用的 | ❌ |
> | RPCS3、PCSX2、DuckStation、RetroArch | 能：各自的文件（格式见第 2 节） | — | ❌ 这台电脑没有，没法对着真文件验证 |
>
> 算法（第 1 节）已经能接任何平台：以后加 Xbox、GOG 只是多一个读取器。

---

## 1. 怎么加（已实现：`playtime.rs`、`playclock.rs`）

**两种时间**

- **平台计时**（`clocks`）：平台或模拟器自己记的总时长，在游戏所在的设备上从它自己的文件读出来，包括装 Ludonimbus 之前玩的。
- **Ludonimbus 的场次**（`sessions`）：包装器和托盘看到的每一局（和以前一样）。

**一个游戏的总时长**，是游戏库里同一张卡（`savelib::families`）的所有版本、所有安装加起来，每段时间只算一次：

1. **每个计时只算一次**。按账号记的计时（Steam）在每台设备上读到的是同一个数：几台设备的读数合成一个，绝不相加。设备自己记的计时（模拟器）是那台设备的，几台设备相加。
2. **一次读数** = 读到的值 + 它覆盖的、在读之后才开始的场次（平台还没写进去：Steam 退出时才写文件）。**几次读数取最大的**：计时只会增加，最大的就是最新的；一台很久没开 Steam 的电脑读到旧值也拉不低总数。另外**不少于它覆盖的场次之和**（模拟器数据被重置过时，至少还有 Ludonimbus 看到的）。
3. **每个场次只算一次**：算在它那个安装的计时下面（模拟器的计时包括它运行的所有时间；快捷方式的 Steam 计时只包括从 Steam 启动的），否则算 Ludonimbus 自己记录的。
4. **一个安装只用最能说明问题的那种计时**：模拟器的计时比快捷方式的 Steam 计时全（两个数记的是同一段时间，不能相加）。模拟器的数据暂时读不到时，留着上次读到的，不退回 Steam 的。
5. **不从存档推算**：存档版本里带的 `playtime`（存档那一刻的总时长，给「多玩了…」用）只显示，从不加进任何总数；复制、转换的存档带的是原来那份的值。
6. 0.6 为快捷方式导入过一次的 Steam 分钟数（`steamBaseline`），当作导入那一刻那个快捷方式的 Steam 读数，和现在读到的合成一个。
7. **读到比上次小的数，不替换上次的**（1.0，`DeviceLog::take`）：计时只会增加，变小就是平台丢了它记过的时间（2026-11-30 实际遇到：Steam 把时之笛快捷方式的二十多小时清零了，原因没查到；模拟器数据被重置也一样）。以前这一次读数会盖掉上次的，总数靠第 2 条的「不少于场次之和」和云端合并（取大的）才没掉。现在上次的读数留着，Steam 的数明显少了（少 30 分钟以上，`playtime::steam_gap`）时，游戏页提示，点「恢复」把 Steam 的数改回它记到过的（`playtime::restore_steam`：只改 `localconfig.vdf` 里那个快捷方式的 `Playtime`，先备份，读回不对就放回原样；要关着 Steam 改）。

**以前会重复的地方**（这次一起改了）

| 哪里 | 以前 | 现在 |
|---|---|---|
| 游戏库卡片、列表的时长 | 把卡上每个版本的总数相加；两个版本在同一条游戏记录里时（合并过的卡、接着别的卡的安装），每个版本的总数都已经包含对方，于是算了两遍 | 每个版本带的都是整个游戏的总数，卡片取它，不再相加 |
| 两台设备都导入了同一个账号、同一个快捷方式的 Steam 分钟数 | 相加 | 合成一个 |
| 同一个游戏的 Steam 版在两台电脑上 | 各记各的场次，Steam 自己的时间没算 | Steam 的计时算一次，Ludonimbus 的场次不再加在上面 |

**存在哪里**：每个安装自己的 `playtime/<设备>.json` 里多一个 `clocks`（单设备写，plan-v2 3.2），每项是 `source`（`steam`、`ryujinx`、`cemu`）、`account`（按账号记的计时才有：Steam 的账号文件夹名）、`title`（Steam app id、主机标题 ID）、`secs`、`at`（第一次读到这个值的时间：值不变就不改，所以不会每次都上传）、`lastPlayed`、`only`（`steam`：只算从 Steam 启动的）。旧版本不认识这个字段，照常读文件，只是总数里没有平台计时；同一个安装降级后重写自己的文件会丢掉它，下次读平台时又补上。从来没玩过、平台也没记时间的游戏不建文件。

**开销**：不多任何请求。读平台文件在本机（Steam 的 `localconfig.vdf` 一次解析给所有游戏用）；计时变了，游戏下一次同步时顺带上传自己那个小文件，和多玩了一局一样。

**什么时候读**：应用启动时（所有游戏）、包装器启动游戏前、每局结束后、每次同步游戏时间前。

**界面**：游戏库卡片和列表的时长、游戏页的 ⏱、只在云端的游戏页的「游戏时间」都显示整个游戏的总数；悬停时按来源列出（Steam 20 小时、Ryujinx 3.7 小时、Ludonimbus 记录 1 小时），再按设备。只在云端的游戏页里按来源和按设备各一组条形图，「?」说明怎么算。只有 Ludonimbus 记录的时间时和以前一样只列设备。Steam 插件把快捷方式在 Steam 里显示的时长换成这个总数（照旧取它和 Steam 自己的值中较大的）；Steam 商店游戏在 Steam 里照旧显示 Steam 自己的。

## 2. 各平台能从哪里读

| 平台 | 哪里 | 登录 | 账号还是设备 | 多新 | 现在 |
|---|---|---|---|---|---|
| Steam 商店游戏 | `userdata/<账号>/config/localconfig.vdf` → `apps/<appid>`：`Playtime`（分钟）、`LastPlayed`（Unix 秒） | 不用 | 账号（Steam 服务器记，每台电脑的文件跟着同步：这台电脑上有 2024 年在别处玩的游戏的时间） | Steam 退出时写文件 | ✅ |
| 非 Steam 快捷方式 | 同上，键是 app id 的有符号 32 位写法（`4079546474` → `-215420822`） | 不用 | 不确定：快捷方式 id 由程序路径和名字算出，换台电脑一般就不同；同一个 id 在两台电脑上算账号的（宁少不多） | 同上 | ✅ |
| Xbox / Game Pass（电脑） | 本地没有：找过 Xbox 应用的包数据（`Microsoft.GamingApp`、`XboxGamingOverlay`、`XboxIdentityProvider`）和 `%LOCALAPPDATA%\Microsoft\XboxLive`，没有任何时长。只有游戏目录 `Content\MicrosoftGame.config` 里的 `<TitleId>`（Denshattack! `6e9eb5d6`，Doom Eternal `7803BEF0`） | 微软账号 → Xbox Live 令牌 → `userstats.xboxlive.com/batch` 的 `MinutesPlayed` | 账号（主机、电脑、云游戏都算） | 服务器上的值 | ❌ 第 4 节 |
| GOG Galaxy | `C:\ProgramData\GOG.com\Galaxy\storage\galaxy-2.0.db`，表 `GameTimes`：`releaseKey`（`gog_<id>`）、`minutesInGame`（分钟）。Galaxy 也替别的平台记（`steam_…`、`xboxone_…`），**只能读 `gog_` 的**，否则和 Steam 的重复 | 不用（网页接口 `gog.com/u/<用户>/games/stats` 要登录） | 账号（Galaxy 和服务器同步） | Galaxy 运行时 | ❌ 这台电脑没有；要加 SQLite 依赖 |
| Epic | 本地没有时长 | `library-service…/library/api/public/playtime/account/<id>/all`（`totalTime` 秒，按 `artifactId`），但要用 Epic 启动器自己的客户端身份登录 | 账号 | — | ✅ 1.0：「设置 → 账号」登录后读（启动器的公开客户端，和 Heroic、Legendary、Playnite 一样） |
| EA app | 没找到本地或公开接口（Playnite 已经不维护 EA 插件） | — | — | — | ❌ |
| 育碧、战网、Amazon | 没找到（Playnite 的这几个插件都不导入时长） | — | — | — | ❌ |
| Ryujinx | `<数据文件夹>/games/<标题 ID>/gui/metadata.json`：`timespan_played`（`[天.]时:分:秒[.小数]`）、`last_played_utc`；更早的版本是 `time_played`（秒） | 不用 | 设备 | 游戏停止时写 | ✅ 这台电脑：怪物猎人 XX `03:44:38` |
| Cemu | Cemu 2：MLC 里 `usr/save/system/pdm/80000001/PlayStats.dat`（大端，条目数 + 每条 0x14 字节：标题 ID 高低、分钟、启动次数、首末日期）；再加上 `settings.xml` `<GameCache>` 里 Cemu 1 记的 `time_played`（秒），Cemu 2 自己也是这么加的 | 不用 | 设备 | 每分钟 / 退出时 | ✅ 这台电脑是 Cemu 1 的写法：旷野之息 `time_played` 600；`PlayStats.dat` 按源码实现，没见过真文件 |
| RPCS3 | `GuiConfigs/persistent_settings.dat`（INI）：`[Playtime]` 序列号 = 毫秒、`[LastPlayed]` 序列号 = ISO 日期 | 不用 | 设备 | 退出游戏时 | ❌ 没验证 |
| yuzu 系（yuzu、Eden、Citron、Sudachi、Suyu） | `<用户文件夹>/play_time/`：Eden 是一个 `playtime.bin`（所有档案共用），yuzu 是每个档案一个 `<档案>.bin`（加起来，都是这台设备玩的）；无文件头，每条 16 字节（程序 ID u64、秒 u64，小端） | 不用 | 设备 | 每 30 秒 | ✅ 这台电脑：Eden v0.2.1 的 `playtime.bin`，星露谷 52 秒；yuzu 的每档案文件按源码实现，没见过真文件 |
| Dolphin | `User/Config/TimePlayed.ini`：`[TimePlayed]` 游戏 ID = 毫秒 | 不用 | 设备 | 退出时 | ✅ 已读（按 Dolphin 源码核对格式；Wii 存档只知道光盘 ID 前四位，取以它开头的那一项） |
| PCSX2 | 设置文件夹里的 `playtime.dat`：每行定宽，序列号（32）、总时长秒（20）、最后游玩 Unix 秒（20） | 不用 | 设备 | 退出时 | ❌ 没验证 |
| DuckStation | 数据文件夹里的 `playtime.dat`，和 PCSX2 同一种写法（PCSX2 的这部分来自它） | 不用 | 设备 | 退出时 | ❌ 没验证 |
| RetroArch | `logs/`（播放列表文件夹下，或者设置的文件夹；按核心分子文件夹）里每个游戏一个 JSON：`runtime`（`H:MM:SS`）、`last_played`（本地时间） | 不用 | 设备 | 退出时 | ❌ 没验证 |

模拟器的读取器都很小（`playclock.rs` 加一个函数和测试）。等你或别人有这些模拟器的真文件时再加，免得照着源码猜错格式（比如单位）。

**参考的做法**：Playnite 的库插件（MIT，能照着写）：Xbox 用 `userstats` 的 `MinutesPlayed`，GOG 用网页的 stats，Epic 用 library-service 的 playtime，其余不导入时长。Heroic / Legendary / Nile（GPL，只看不抄）：Legendary 没有时长接口，Heroic 只记自己启动的时间。xbox-webapi-python（MIT）：`userstats` 的 batch 请求。

## 3. 这台电脑上看过的（只读）

- Steam：两个账号的 `localconfig.vdf`。商店游戏有 `Playtime`、`LastPlayed`（MiSide 23 分钟；Denshattack 在一个账号下 138 分钟，另一个账号下只有云存档状态、没有时长）；四个快捷方式按有符号 id 记着时长（时之笛 Longshot 1297 分钟），没有 `LastPlayed`。
- Ryujinx（`%APPDATA%\Ryujinx`）：三个 `metadata.json`，新写法。
- Cemu（便携版，`settings.xml` 在程序旁边，MLC 在别处）：`<GameCache>` 有 `time_played`、`last_played`，MLC 里没有 `pdm`。
- Xbox 应用：见上表，没有时长；`MicrosoftGame.config` 有标题 ID。
- 没有：GOG Galaxy、Epic 启动器的本地数据（只有 `C:\ProgramData\Epic` 的安装清单）、EA、育碧、战网、Amazon、RPCS3、yuzu 系、Dolphin、PCSX2、DuckStation、Playnite、Heroic。

## 4. Xbox（下一步：需要你注册一个应用）

**流程**（Prism Launcher 用的设备码登录，加上 Playnite 读时长的请求）：

1. 设备码登录：`POST https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode`，`client_id` + `scope=XboxLive.signin offline_access`；界面显示网址和代码，用户在浏览器里登录微软账号；轮询 `…/oauth2/v2.0/token`（`grant_type=urn:ietf:params:oauth:grant-type:device_code`）拿到 refresh token，存进系统的凭据管理（`credstore.rs`，和云盘密码一样）。
2. 每次读：refresh token 换 access token → `POST https://user.auth.xboxlive.com/user/authenticate`（`RpsTicket: "d=<access token>"`，`RelyingParty: http://auth.xboxlive.com`）→ `POST https://xsts.auth.xboxlive.com/xsts/authorize`（`RelyingParty: http://xboxlive.com`，`SandboxId: RETAIL`）拿到 `uhs`、`xid`（XUID）和令牌。
3. `POST https://userstats.xboxlive.com/batch`，头 `x-xbl-contract-version: 2`、`Authorization: XBL3.0 x=<uhs>;<令牌>`，正文 `{"arrangebyfield":"xuid","xuids":["<xid>"],"groups":[{"name":"Hero","titleId":"<十进制标题 ID>"}],"stats":[{"name":"MinutesPlayed","titleId":"<十进制标题 ID>"}]}`，每个 Xbox 游戏一组，一次请求。
4. 标题 ID 从本机游戏目录的 `MicrosoftGame.config` 读（十六进制转十进制）；不在本机的版本以后用 `titlehub.xboxlive.com/titles/batch/decoration/detail`（按包名 `pfns`）查。
5. 结果就是一个按账号记的计时：`source: xbox`、`account: <XUID>`、`title: <标题 ID>`、`secs`，按第 1 节的规则合并：主机上、云游戏里玩的时间也在里面；Xbox 版用 Ludonimbus 记录的场次不再另加。

**开销**：登录一次；之后每天最多一次（应用启动时）4 个请求（换令牌、XBL、XSTS、一次 batch），不管有几个 Xbox 游戏。没注册应用的发布包里这部分不出现。

**你要做的**（和 Google Drive 那份一样，做一次）：

1. 在 Azure 门户「应用注册」新建一个应用：名字 `Ludonimbus`，「受支持的帐户类型」选**仅个人 Microsoft 帐户**（或「任何组织目录中的帐户和个人 Microsoft 帐户」）。
2. 「身份验证」里打开「允许公共客户端流」（设备码登录要这个），不需要密钥、不需要重定向网址。
3. 把「应用程序（客户端）ID」放进 GitHub 仓库的 Secrets，名字 `LUDONIMBUS_MSA_CLIENT_ID`（构建时由 `option_env!` 读进去，和 `LUDONIMBUS_GOOGLE_CLIENT_ID` 一样）。
4. Xbox Live 的登录和读时长不需要另外申请（Playnite 用它自己注册的 ID 就能读）；Minecraft 那样的游戏接口才要审核，和这里无关。使用时遵守微软的 API 使用条款。

做完后告诉我，我再接上登录界面（设置里一行「Xbox 游戏时间 · 登录」，没注册时隐藏）和读取器，补一份 `docs/xbox-live-setup.md`。

## 5. 已知的局限

- 非 Steam 快捷方式的时间是否跨电脑同步没查实：同一个 id 在两台电脑上按一个计时算（取大的），宁可少算。不同 id（几乎都是）各算各的。
- 同一台设备上两份同一个模拟器（便携版和安装版）记的同一个游戏，按一个计时算（取大的）。
- 混用版本时：还在用这次之前的版本的设备，玩 Steam 商店游戏记下的场次没有平台计时，会和新版本设备读到的 Steam 计时各算一次。只发生在 RC 测试期间（0.6 没有 Steam 商店游戏）。
- RC 里在这次之前存的存档版本，`playtime` 是旧算法的总数，这次之后的第一个版本和它比的「多玩了…」会偏大一次。正式版用户没有旧值（这个字段还没发布过）。
- Steam 商店游戏在 Steam 里仍然显示 Steam 自己的时长，没有换成跨平台的总数。

## 来源

- Steam 文件格式：本机只读查看；`localconfig.vdf` 的快捷方式写法见现有的 `steam.rs` / `playclock.rs` 测试
- [Ryujinx `ApplicationMetadata`](https://github.com/Ryubing/Ryujinx)（`timespan_played`、`last_played_utc`、旧的 `time_played`）
- [Cemu `iosu_pdm.cpp`](https://github.com/cemu-project/Cemu/blob/main/src/Cafe/IOSU/PDM/iosu_pdm.cpp)（`PlayStats.dat`，`GetStatForGamelist` 加上 `legacy_time_played / 60`）、[`CemuConfig.cpp`](https://github.com/cemu-project/Cemu/blob/main/src/config/CemuConfig.cpp)（`time_played`、`last_played`）
- [RPCS3 `persistent_settings.h` / `.cpp`](https://github.com/RPCS3/rpcs3/tree/master/rpcs3/rpcs3qt)
- [yuzu `play_time_manager.cpp`](https://huggingface.co/GilbertClaus/Emulator/blob/main/Source%20Code/Yuzu/src/yuzu/play_time_manager.cpp)（镜像；Citron 的同名文件一样）
- [Dolphin `TimePlayed.cpp`](https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/Core/TimePlayed.cpp)
- [PCSX2 `GameList.cpp`](https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GameList.cpp)（`playtime.dat`）
- [RetroArch `runtime_file.c`](https://github.com/libretro/RetroArch/blob/master/runtime_file.c)
- [Playnite 库插件](https://github.com/JosefNemec/PlayniteExtensions/tree/master/source/Libraries)（MIT）：`XboxLibrary/Services/XboxAccountClient.cs`（`userstats` `MinutesPlayed`、`titlehub`）、`EpicLibrary/Services/EpicAccountClient.cs`（playtime 接口）、`GogLibrary/Services/GogAccountClient.cs`（网页 stats）
- [xbox-webapi-python](https://github.com/OpenXbox/xbox-webapi-python)（MIT）：`api/provider/userstats`
- [Prism Launcher `CMakeLists.txt`](https://github.com/PrismLauncher/PrismLauncher/blob/develop/CMakeLists.txt)（`Launcher_MSA_CLIENT_ID`：改名发布的要换成自己注册的 ID）
- GOG Galaxy `GameTimes` / `minutesInGame`：[GOG 论坛](https://gog.com/forum/general/desktop_shortcut_for_manually_added_game_without_game_id)（没有官方文档）
- [Legendary](https://github.com/derrod/legendary)（GPL，只看）：`api/egs.py` 没有时长接口
