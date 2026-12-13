# Switch 主机（预览）

装了 Atmosphère 的 Switch 可以通过电脑上的 Ludonimbus 同步存档：Switch 上的存档和 Ryujinx、Eden 里的同一个游戏是同一个进度，在主机上玩完，到模拟器里接着玩，反过来也行。电脑关着时，Switch 也能直接备份到云盘。

Switch 上的客户端是 [Ludonimbus-NX](https://github.com/Shupian0510/Ludonimbus-NX)（预览），界面和 Switch 自带的菜单一样，主机语言是简体中文时界面就是中文。从它的 [Releases](https://github.com/Shupian0510/Ludonimbus-NX/releases/latest) 下载 `ludonimbus.nro`，放进 SD 卡的 `/switch/`，从自制软件菜单打开。建议在 emuMMC 上用，第一次用之前先用 JKSV 之类的工具备份存档。

从 0.4.0 起能自己更新：打开时会问 GitHub 有没有新版本，在 Switch 上的「关于 → 更新」按一下就下载、核对校验值，然后自动重新打开。不想问的话，关掉「打开时检查更新」。0.3.0 和更早的版本要手动换一次：把新的 `ludonimbus.nro` 复制过去覆盖。

## 怎样工作

- Switch 平时在**局域网**里和你的电脑通信。云盘、存档历史和冲突都由电脑上的 Ludonimbus 处理。
- 在 Ludonimbus 里，Switch 是另一台设备；它的存档和模拟器里的那个游戏在同一张游戏卡上。几台 Switch 上同名的使用者互相同步。
- Switch 上的客户端读写的是系统里的存档本身，不需要 `prod.keys`。游戏在这台 Switch 上还没有这个使用者的存档时，取回存档会自动建好；存档空间不够时自动扩大。

## 在电脑上打开

1. 「设置 → 大屏幕与 Switch」打开「允许 Switch 连接」。这个开关默认是关的。
2. Windows 第一次问是否允许 Ludonimbus 访问网络时，选「专用网络」。
3. 在 Switch 上打开 Ludonimbus，从列表里选这台电脑，核对证书指纹。列表里没有时（有的路由器不转发局域网广播），选「输入电脑的地址…」，地址在电脑的「设置 → 大屏幕与 Switch」里写着。
4. 在电脑上点「配对新的 Switch」，把显示的配对码输进 Switch。配对码 5 分钟内有效，输错 5 次后失效。之后 Switch 只认这台电脑。

「设置 → 大屏幕与 Switch」里列出配对过的 Switch：改名、选哪些使用者同步、是否和其他 Switch 上同名的使用者同步、移除。

![设置 → Switch](/screenshots/zh-CN/settings-switch.png)

## 在 Switch 上用

左边每个同步的使用者一个页签，游戏带图标和状态：已备份、这台 Switch 有新存档、有更新的进度（另一台 Switch 或电脑上的版本）、两边都改过、还没备份。Y 全部备份，X 刷新，A 打开游戏：

- **备份**：把存档放进云端，从不覆盖：另一台 Switch 同时也存过的话，两份都留着。电脑还在和云端核对这个游戏时，先等核对完再备份。
- **取回存档…**：按来源分组列出能取的存档：这台 Switch 的、保留的、其他 Switch 的、电脑上的版本（比如 Ryujinx）。写入前这台 Switch 上的存档先保留在云端。
- **撤销上次取回**：换回取回之前的存档（之后还没玩过时）。

Switch 上「设置 → 同步方式」选怎么同步：「自动」（电脑开着时通过电脑，关着时直连云盘）、「只通过电脑」或「只用直连云盘」。

## 直连云盘（电脑关着时） {#direct}

在电脑的「设置 → 大屏幕与 Switch」里，给这台 Switch 打开「直连云盘」。Switch 下次连上电脑时拿到连接信息（加密存在 SD 卡上，用的是只有这台 Switch 有的密钥），之后连不上电脑时（或者在 Switch 上选了「只用直连云盘」时）：

- **备份**直接放进云盘里这台 Switch 的收件箱，显示「已备份（等电脑收进）」。电脑上的 Ludonimbus 开着时每 5 分钟（或点「现在收取」）把它们收进存档历史，游戏库顶上会提示有几个在等、收完收进了几个；Switch 回到局域网时会让电脑当场收下。只有 Switch 有的游戏，电脑会自动给它配封面（需要 SteamGridDB API Key）。
- **取回存档**能取这个使用者最新的一份，以及电脑上 Ryujinx、Eden、重编译版和 PC 版（有规则的游戏，例如星露谷物语）各自最新的一份。这些都是电脑提前为它准备好的，需要转换的已经转换好。更早的版本要等电脑开着再取；电脑还没准备好的，Switch 会提示要通过电脑取。

支持 WebDAV（含坚果云）、S3 和 Google Drive。Google Drive 会在浏览器里给这台 Switch 单独登录一次。关掉直连或移除这台 Switch 后，它下次连上电脑时会删掉手里的连接信息；在那之前这些信息仍然有效（Switch 上的 Ludonimbus 0.3.0 选了「只用直连云盘」时不问电脑，先在「同步方式」里改成「自动」；更新的版本会问）。Switch 丢了的话，WebDAV 密码和 S3 密钥到云盘那边改；Google Drive 在 [myaccount.google.com/permissions](https://myaccount.google.com/permissions) 里移除 Ludonimbus，这会让所有设备都退出登录，各自重新连接一次即可（Google 不能只撤销一台设备）。夸克、百度网盘和电脑上的文件夹只能经电脑，开关是灰的，写着原因。

## 和其他版本

- **Switch 模拟器**：同一个游戏在主机、Ryujinx 和 Eden 之间默认一起同步：后加入的那个接着已有的进度玩。已经各有各的进度的，在电脑上游戏页的「同步」一行打开；这台 Switch 上有几个使用者时，也在那里选和哪一个同步。
- **重编译版**：怪物猎人 XX、任天堂明星大乱斗 特别版、宝可梦传说 Z-A、Metroid Prime 4、塞尔达传说 御天之剑 HD 和 Hyrule Warriors DE 的重编译版和 Switch 版存的是同样的文件，也默认一起同步，见[同一个游戏的几个版本](../sync/game-versions.md#rule)。
- **PC 版**：存档格式通常不同，默认不一起同步。规则列表里的游戏（例如星露谷物语）可以在电脑上用[存档转换](../sync/convert.md)，或者在 Switch 上取回，把进度带过来，转换是自动的。这样转换过一次以后，还可以在电脑上打开同步，让 PC 版一直跟着，见[存档格式不同的版本](../sync/game-versions.md#converted)。
- 在模拟器上用更新版本的游戏存的档，主机上的旧版本游戏可能读不了：先把主机上的游戏更新到同一个版本。
