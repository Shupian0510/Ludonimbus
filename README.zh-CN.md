<p align="center">
  <img src="app/public/app-icon.svg" width="112" alt="Ludonimbus">
</p>

<h1 align="center">Ludonimbus</h1>

<p align="center">
  <b>你的个人云端游戏数据中心</b><br>
  存档、游戏时间、成就和截图，都放在你自己的云盘里。给非 Steam 游戏、模拟器和重编译游戏补上 Steam 云存档。
</p>

<p align="center">
  <a href="https://github.com/Shupian0510/Ludonimbus/releases/latest"><img alt="下载" src="https://img.shields.io/badge/%E4%B8%8B%E8%BD%BD-1a9fff?style=for-the-badge&logo=github&logoColor=white"></a>
  &nbsp;
  <a href="https://discord.gg/Y6vJfBtfeF"><img alt="加入 Discord" src="https://img.shields.io/badge/%E5%8A%A0%E5%85%A5%20Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white"></a>
  &nbsp;
  <a href="https://shupian0510.github.io/Ludonimbus/"><img alt="官网与文档" src="https://img.shields.io/badge/%E5%AE%98%E7%BD%91%E4%B8%8E%E6%96%87%E6%A1%A3-2b3a55?style=for-the-badge&logo=readthedocs&logoColor=white"></a>
</p>

<p align="center">
  <a href="https://github.com/Shupian0510/Ludonimbus/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/Shupian0510/Ludonimbus?label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&color=1a9fff"></a>
  <img alt="Windows · Linux · Steam Deck" src="https://img.shields.io/badge/Windows%20%C2%B7%20Linux%20%C2%B7%20Steam%20Deck-0078d4">
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-4c1"></a>
  <a href="https://discord.gg/Y6vJfBtfeF"><img alt="Discord" src="https://img.shields.io/badge/%E4%BA%A4%E6%B5%81-Discord-5865F2?logo=discord&logoColor=white"></a>
</p>

<p align="center">
  <a href="README.md">English</a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Shupian0510/Ludonimbus/issues">反馈问题</a>
</p>

<p align="center">
  <img src="website/public/showcase/library.webp" width="900" alt="Ludonimbus 的游戏库：每个游戏的封面、同步状态和游戏时间">
</p>

---

Steam 云存档只对 Steam 商店里的游戏有效。你加进 Steam 的模拟器、重编译 / 移植游戏和其他游戏，存档只留在本机：重装游戏、换文件夹、更新模拟器或者换电脑时，很容易就丢了。同一个游戏在 Steam、Xbox 应用、模拟器和 Switch 上各有一份进度，也很难接着玩。

Ludonimbus 是免费开源的工具，把这些都放进**你自己的**云盘（Google Drive、坚果云、NAS、WebDAV / S3、百度网盘、夸克网盘或任意文件夹），没有第三方服务器：

- 存档总是自动上传，每个版本都留着；
- 从 Steam 启动的游戏，启动前自动同步到最新进度，和 Steam 云存档一样；
- 其他平台、其他版本、模拟器之间什么时候换存档，由你决定。

使用场景：[非 Steam 游戏云存档](https://shupian0510.github.io/Ludonimbus/non-steam-cloud-saves/) · [模拟器存档同步](https://shupian0510.github.io/Ludonimbus/emulator-cloud-saves/) · [重编译游戏云存档](https://shupian0510.github.io/Ludonimbus/recompiled-game-saves/) · [用 Google Drive 同步游戏存档](https://shupian0510.github.io/Ludonimbus/google-drive-save-sync/) · [和 Ludusavi、OpenSave 的对比](https://shupian0510.github.io/Ludonimbus/comparison/)

## 功能

**存档和同步**

- **和 Steam 云存档一样**：照常从 Steam 点「开始游戏」。启动前拉取云端较新的存档，退出后上传新存档，Steam 照常记录游戏时间。Steam 游戏页里能看到云存档状态，可以一键同步。
- **一个游戏一张卡**：同一个游戏的 Steam 版、Xbox 应用、Epic、GOG、模拟器和 Switch 版本放在一张卡里。和哪些设备、哪些版本同步，在游戏页的「同步」一行看和开关：存档通用的（比如 Switch 和模拟器）默认连在一起，别的商店的可以自己打开。没有一起同步的版本有更新的进度时会提示你。
- **存档转换**：把存档用到同一个游戏的另一个版本：Xbox 应用 ↔ Steam、Switch ↔ Ryujinx / Eden、星露谷物语 PC ↔ Switch、塞尔达传说 魔吉拉的假面 N64 重编译版 ↔ Project64，以及 6 个 Switch 游戏的重编译版和 Switch。写入前先留一份，可以撤销。
- **联网自动同步**：给一个游戏打开以后，别的设备玩过的新进度在后台自动取回，不从 Steam 启动的游戏也一样。只在游戏关掉、这里的存档没改过时才写入，写入前留一份。
- **版本历史**：每次同步都留下一份存档，记着时间、设备、来源和当时玩了多久，可以按分支树查看。任何一份都能恢复（可以撤销）、标为备份保留、起名字、导出给朋友。删除的先进「最近删除」。
- **删游戏不丢存档**：重装游戏、换文件夹、换电脑后，第一次启动就会自动恢复。本机存档不见了时不会把空的传上去。
- **冲突时两份都留**：两台设备都改过存档时让你选择用哪一份，没选的也留着。判断新旧不看电脑的时钟。
- **离线也能玩**：连不上云端就直接启动游戏，联网后自动补传。

<table>
  <tr>
    <td width="50%"><img src="website/public/showcase/save-conversion.webp" alt="在一个游戏的 Xbox 应用版和 Steam 版之间转换存档"></td>
    <td width="50%"><img src="website/public/showcase/version-history.webp" alt="一个游戏的存档版本历史和分支图"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>存档转换</b>：Xbox 应用版的存档拿到 Steam 版接着玩，反过来也行</sub></td>
    <td align="center"><sub><b>版本历史</b>：每份存档都留着，哪一份都能恢复</sub></td>
  </tr>
</table>

**游戏库**

- **添加游戏不用自己找存档**：Steam、Xbox 应用、Epic、GOG、EA、Ubisoft 等平台装的游戏按平台列出；模拟器选文件夹就列出它的所有游戏（还没存档的也行）；重编译游戏、独立 PC 游戏和本机已有存档的上万款游戏自动认出。认不出的游戏可以「玩一下再找」。
- **模拟器一个入口**：每个模拟器一个「管理」面板：换模拟器程序时所有游戏跟着换，添加游戏文件夹，新游戏有了存档就自动加入。
- **一键加入 Steam**：不在 Steam 里的游戏（包括 Xbox 应用的游戏）点一下就能加进 Steam，Steam 开着也不用关。封面、背景、Logo 和图标可以从 SteamGridDB 自动配好或自己挑，换了的图会同步到 Steam 和其他设备。游戏改了名，Steam 里跟着改；Steam 少记了游戏时间、成就显示不对时，点一下就能恢复。
- **像 Steam 一样整理**：收藏、收藏夹、自定义顺序（拖动卡片就行），和 Steam 的收藏夹双向同步。
- **游戏时间、成就和截图**：Steam、Xbox、Epic、Ryujinx、Eden、Cemu、PPSSPP、Dolphin 自己记的游戏时间合在一起，同一段时间只算一次，看得到每部分从哪来，算错、漏算的可以自己改；Steam、Xbox 和 RetroAchievements 的成就；Steam 截图同步到云端。
- **游戏本体备份**：模拟器游戏、重编译游戏和自己添加的游戏可以把游戏本体也备份到云盘（Switch 游戏带上更新和 DLC），从不包含密钥、固件和 BIOS；云盘里已经有的文件只记位置不重复上传。

<table>
  <tr>
    <td width="50%"><img src="website/public/showcase/game-page.webp" alt="一个游戏的页面，列出 Ryujinx、Cemu 和 Switch 三个版本"></td>
    <td width="50%"><img src="website/public/showcase/artwork.webp" alt="从 SteamGridDB 挑选游戏封面"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>一个游戏一张卡</b>：Ryujinx、Cemu 和 Switch 版本并排放着</sub></td>
    <td align="center"><sub><b>封面图</b>：封面、Logo 和背景，Ludonimbus 和 Steam 里都用上</sub></td>
  </tr>
</table>

**到处都能用**

- **Windows、Linux、Steam Deck 和 DroidDeck**（Linux 版是预览）：Linux 有 x86-64 和 ARM64 的 AppImage；Steam Deck 和 DroidDeck 上一键装 Decky 插件，游戏模式里后台同步，快捷菜单里看状态、处理冲突。
- **大屏幕模式**：用手柄操作的界面，掌机和电视都适用，按键图标跟着手柄变，能直接开始游戏。
- **Switch 主机**（自制软件，预览）：和 Switch 自带菜单一样的界面，经电脑同步；电脑关着时也能直连云盘备份。
- **一键反馈**：侧栏左下角的「反馈」：认错游戏、缺少转换规则、找不到存档时，写好一份去掉了个人信息的报告，不需要 GitHub 账号就能发给开发者。
- **中文 / English**：界面跟随系统语言，也可以在设置里切换。第一次打开时有引导。

<p align="center">
  <img src="website/public/showcase/big-screen.webp" width="760" alt="大屏幕模式：用手柄操作，适合掌机和电视"><br>
  <sub><b>大屏幕模式</b>：为手柄设计，掌机和电视都合适</sub>
</p>

## 下载与安装

从 [Releases](https://github.com/Shupian0510/Ludonimbus/releases/latest) 下载：

| 设备 | 下载 | 安装说明 | 说明 |
|---|---|---|---|
| Windows 10 / 11（64 位） | `Ludonimbus_x.y.z_x64-setup.exe` | [Windows](https://shupian0510.github.io/Ludonimbus/guide/install.html#windows) | 装在当前用户下，不需要管理员权限 |
| Linux（x86-64）、Steam Deck | `Ludonimbus-x.y.z-x86_64.AppImage` | [Linux 和 Steam Deck](https://shupian0510.github.io/Ludonimbus/guide/install.html#linux) | 预览；一个文件，打开就自己安装，Decky 插件一键装好 |
| Linux（ARM64）、DroidDeck | `Ludonimbus-x.y.z-aarch64.AppImage` | [DroidDeck](https://shupian0510.github.io/Ludonimbus/guide/install.html#droiddeck) | 预览；DroidDeck 的「从 GitHub 导入」会选它 |
| Switch（Atmosphère） | [Ludonimbus-NX](https://github.com/Shupian0510/Ludonimbus-NX/releases/latest) 的 `ludonimbus.nro` | [Switch](https://shupian0510.github.io/Ludonimbus/guide/install.html#switch) | 放进 `sdmc:/switch/`，在电脑的「设置 → 大屏幕与 Switch」里配对 |

Windows 上也可以运行 `winget install Shupian0510.Ludonimbus` 安装。新版本发布一两天后才会出现在 winget 里。

以后有新版本时，Ludonimbus 会提示你一键更新（Windows 和 Linux，大屏幕模式里也一样）。每个版本的发布说明里都列着各平台的文件和对应的安装说明；全部步骤见[安装文档](https://shupian0510.github.io/Ludonimbus/guide/install.html)。

> Windows 安装包暂未进行代码签名，下载和安装时可能会被拦一下：
>
> - **浏览器提示「通常不会下载此文件」**：Edge 里把鼠标移到这条下载上，点「…」→「保留」→「显示更多」→「仍然保留」；Chrome 里点「保留」。
> - **运行时提示「Windows 已保护你的电脑」或「未知发布者」**：点「更多信息」→「仍要运行」。

## 快速开始

1. **连接云盘**：第一次打开时的引导会带你完成这一步，以后也可以在「设置 → 云盘与网络」更换：
   - **Google Drive**：在浏览器里登录即可。
   - **坚果云**：在坚果云网页上生成一个应用密码，填上账号和密码。
   - **百度网盘、夸克网盘**（实验性）：用百度账号登录或用夸克 App 扫码，经开源工具 OpenList 连接。
   - **WebDAV**：群晖 / 威联通等 NAS、Nextcloud，或者 [OpenList](https://github.com/OpenListTeam/OpenList) / AList。
   - **S3 兼容存储**：NAS 上的 MinIO，或阿里云 OSS、腾讯云 COS、Cloudflare R2。
   - **文件夹**：OneDrive / Google Drive 电脑版同步的文件夹、NAS 共享目录、移动硬盘。
2. **添加游戏**：「添加游戏」按平台游戏、模拟器游戏、其他游戏分页，勾选就加入，加完会提示还要设置的几件事。
3. **加入 Steam**：不在 Steam 里的游戏点「加到 Steam」，以后从 Steam 启动就会自动同步。
4. **第二台设备**：装上 Ludonimbus、连上同一个云盘，云端已有的游戏会显示成灰色的卡片，点开「从云端恢复」。

关闭窗口后 Ludonimbus 会留在系统托盘，默认开机启动，在后台上传新存档。每种云盘和功能的详细步骤见[使用文档](https://shupian0510.github.io/Ludonimbus/guide/quick-start.html)。

## 在 Steam 里显示云存档状态

<p align="center">
  <img src="website/public/showcase/steam-page.webp" width="760" alt="Steam 游戏页上显示 Ludonimbus 云存档状态：已是最新，带同步按钮">
</p>

打开「设置 → Steam」，点「一键安装」Steam 插件（Windows 用 [Millennium](https://github.com/SteamClientHomebrew/Millennium)，Steam Deck 用 [Decky](https://decky.xyz/)）。之后：

- Steam 游戏页的「开始游戏」栏里多出一项云存档状态，从 Steam 启动、游戏中、退出上传时实时更新，点一下立即同步；
- 「游戏时间」显示所有设备加起来的时间；
- 加到 Steam、换封面、收藏夹同步都不用重启 Steam。

只对 Ludonimbus 管理的游戏显示，普通 Steam 游戏不受影响。Millennium 和 Decky 不是 Valve 官方组件；Ludonimbus 只在你点「一键安装」时从它们的官方发布页下载，插件可以随时在同一个地方移除。

## 支持的游戏

**重编译 / 移植游戏**（按游戏程序自动识别，140 多个）：Ship of Harkinian、2 Ship 2 Harkinian、Zelda 64: Recompiled、Unleashed Recompiled、OpenGOAL（Jak 1–3）、Longshot（时之笛）、MHGU Recomp、Skyward Recomp 等，以及 [RecompLauncher](https://recomplauncher.com/) 游戏目录里声明了存档位置的项目。用 RecompLauncher 安装的游戏，扫描本机时会直接列出来。

**模拟器**：

| 模拟器 | 平台 | 同步方式 |
|---|---|---|
| Ryujinx、Ryubing | Switch | 按游戏；每台电脑上找到当前用户档案的存档，换电脑后没有就自动新建 |
| Eden、Citron、Sudachi、Suyu、yuzu | Switch | 按游戏；和 Ryujinx、Switch 主机用同一套存档 |
| Dolphin | GameCube / Wii | 按游戏（GameCube 需要 GCI 文件夹记忆卡，这是 Dolphin 的默认设置） |
| Cemu | Wii U | 按游戏；会读取你在 Cemu 里设置的 MLC 文件夹 |
| Project64 | N64 | 按游戏（按 ROM 里的游戏名） |
| Azahar、Citra、Lime3DS | 3DS | 按游戏 |
| RPCS3 | PS3 | 按游戏 |
| shadPS4 | PS4 | 按游戏 |
| PPSSPP | PSP | 按游戏 |
| Vita3K | PS Vita | 按游戏 |
| RetroArch | 多平台 | 按游戏（按游戏文件名） |
| PCSX2 | PS2 | 整个模拟器（记忆卡是所有游戏共用的） |
| DuckStation | PS1 | 整个模拟器 |
| Xenia | Xbox 360 | 整个模拟器 |

便携版和安装版都能找到，Linux 上也认得 Flatpak、AppImage 和 EmuDeck 的目录；只同步存档，不碰密钥、固件和缓存。

**其他游戏**：普通 PC 游戏的存档位置来自 [Ludusavi](https://github.com/mtkennerly/ludusavi) 的数据库，覆盖上万款游戏；数据库里没有的，可以按游戏引擎和常见位置的建议挑、「玩一下再找」，或者手动指定。

欢迎为 [`rules/games`](rules/games)（游戏和转换规则）、[`adapters/builtin.yaml`](adapters/builtin.yaml)（重编译游戏）和 [`adapters/emulators.yaml`](adapters/emulators.yaml)（模拟器）补充规则，也可以直接在应用里用「报告这个问题」发过来。

## 工作原理

```text
Steam「开始游戏」
  ↓
ludonimbus-run：从你的云盘拉取较新的存档
  ↓
启动游戏，等它和启动器完全退出
  ↓
把新存档作为一个新版本上传
```

加到 Steam 的游戏，快捷方式会先启动 Ludonimbus 的小程序 `ludonimbus-run`，由它在游戏前后完成同步；快捷方式的名称、图标、封面和游戏时间都不变。每次上传留下的存档写好以后不会再被修改，记着设备、时间和它接在哪一份后面，所以任何一次同步都可以撤回。

## 隐私与安全

- **存档只在你的设备和你的云盘之间传输**，开发者没有存档服务器，也收集不到任何数据。
- **Google Drive 只能访问 Ludonimbus 自己创建的文件**，以及备份游戏本体时你在 Google 的选择器里选的文件。存档在你 Drive 里的「Ludonimbus」文件夹，网页版也能直接查看和下载。
- **密码和登录只保存在本机**：WebDAV / S3 的密码在系统的凭据存储里；夸克、百度网盘的登录在只监听本机的 OpenList 里；Xbox、Epic 的登录也只在这台设备上。百度的令牌经 OpenList 的令牌服务刷新。
- **Switch 直连云盘**的连接信息加密存在 SD 卡上，用的是只有这台 Switch 有的密钥；Google Drive 给每台 Switch 单独登录；电脑上关掉直连后，Switch 下次连上电脑时删掉它。
- **报告问题只在你点了才发**：发之前能看到并修改全文，路径里的用户名、邮箱和令牌已经去掉；经开发者服务器发出的报告会公开在 GitHub 上，附带的存档只给开发者看，90 天后删除。
- **Steam 插件只负责显示和改快捷方式**：它通过本机接口和 Ludonimbus 通信，接口只监听本机，需要每次启动随机生成的令牌，不接触你的网盘账号。
- 详见[隐私政策](https://shupian0510.github.io/Ludonimbus/privacy.html)。

## 常见问题

<details>
<summary><b>不从 Steam 启动游戏也能同步吗？</b></summary>

能上传：Ludonimbus 在托盘里时，会发现游戏退出并自动备份。启动前拉取最新存档需要从 Steam 启动；也可以给这个游戏打开「联网自动同步」，别的设备的新进度会在后台自动取回。
</details>

<details>
<summary><b>两台电脑都玩过，存档冲突了怎么办？</b></summary>

启动游戏前会弹窗让你选择使用云端还是本机的那份。两份都会留在游戏的「存档」页签里，选错了随时可以用回去。
</details>

<details>
<summary><b>能用百度网盘、坚果云或夸克吗？</b></summary>

能。坚果云生成应用密码后直接连接；百度网盘用百度账号登录、夸克网盘用夸克 App 扫码（都是实验性的），经开源工具 OpenList 连接，第一次会下载它。速度和稳定性取决于对应网盘和 OpenList 的驱动。见[使用文档](https://shupian0510.github.io/Ludonimbus/clouds/)。
</details>

<details>
<summary><b>Xbox 应用（PC Game Pass）的游戏能用吗？</b></summary>

能加进 Steam，Ludonimbus 会用游戏文件夹里的 `gamelaunchhelper.exe` 启动它并等游戏本身退出后再上传。存档可以转到 Steam 版接着玩（写入 Xbox 版是实验性的，只在你自己选择时才写）。登录 Xbox 账号后还能看到 Xbox 记的游戏时间和成就。
</details>

<details>
<summary><b>Steam 商店的游戏要加进来吗？</b></summary>

不用也行，Steam 云存档已经在同步它们。想要带历史的备份可以选「备份」（Steam 云照常同步，Ludonimbus 只多留一份）；想让它和其他版本、其他设备同步可以选「同步」，见[文档](https://shupian0510.github.io/Ludonimbus/steam/steam-cloud.html)。
</details>

<details>
<summary><b>换云盘之后，以前的存档怎么办？</b></summary>

连接新云盘后，设置页会询问是否把原来云盘里的存档复制过去。复制会保留全部历史版本，原来的云盘不会被修改；中途断开也没关系，再点一次会从没复制的部分继续。
</details>

<details>
<summary><b>卸载 Ludonimbus 之前需要做什么？</b></summary>

在每个游戏的游戏页关闭「Steam 自动同步」，Steam 快捷方式会恢复成原来的样子；由 Ludonimbus 同步的 Steam 游戏先改回「备份」或「不备份」，Steam 云会重新打开。云端的存档和版本都会保留，以后重新安装 Ludonimbus 并连接同一个云盘就能找回。
</details>

<details>
<summary><b>支持 macOS 吗？</b></summary>

暂时不支持。Windows、Linux（含 Steam Deck 和 DroidDeck）和 Switch 主机见上面的下载表。
</details>

更多问题和故障排查见[常见问题与故障排查](https://shupian0510.github.io/Ludonimbus/reference/faq.html)。

## 路线图

- [x] 云盘同步、自动同步、版本历史、冲突处理、自动更新；WebDAV、S3、Google Drive、坚果云、百度网盘、夸克网盘
- [x] 扫描添加游戏；一键加入 Steam；SteamGridDB 封面；Steam 插件
- [x] 游戏时间、成就、截图同步；游戏本体备份
- [x] 一个游戏一张卡、存档转换、联网自动同步、多设备（1.0）
- [x] Linux、Steam Deck、DroidDeck；大屏幕模式；Switch 主机经电脑或直连云盘（1.0）
- [x] Xbox、Epic 账号；一键报告问题（1.0）

**以后再做**

- [ ] Discord 状态显示
- [ ] 在 Steam 游戏页里显示和修改 Ludonimbus 的游戏信息与设置
- [ ] macOS

## 参与开发

欢迎提交 [Issue](https://github.com/Shupian0510/Ludonimbus/issues) 和 Pull Request，尤其是新的模拟器 / 游戏存档规则。提问、建议和预览版测试可以来 [Discord](https://discord.gg/Y6vJfBtfeF)（有中文频道）。从源码构建和开发说明见 [`docs/development.md`](docs/development.md)。

## 致谢

- [Ludusavi](https://github.com/mtkennerly/ludusavi)（MIT）：存档位置数据库与查找，安装包附带它的官方程序。
- [RecompLauncher](https://recomplauncher.com/)：重编译游戏的存档位置来自它的游戏目录。
- [Millennium](https://github.com/SteamClientHomebrew/Millennium)（MIT）和 [Decky Loader](https://github.com/SteamDeckHomebrew/decky-loader)（GPL-2.0）：Steam 客户端插件框架。Ludonimbus 不附带它们，只在你点「一键安装」时从官方发布页下载。
- [OpenList](https://github.com/OpenListTeam/OpenList)（AGPL-3.0）：连接夸克和百度网盘，第一次使用时从它的官方发布页下载。
- [XGP-save-extractor](https://github.com/Z1ni/XGP-save-extractor)（MIT）：Xbox 应用存档容器的读法，以及每个游戏的存档文件叫什么；它的单个游戏规则在 `adapters/xbox-saves.yaml`。写入的做法参考 [AbioticEditor 的 Game Pass 格式说明](https://christophervr.github.io/AbioticEditor/reference/game-pass-format)。
- [borealis](https://github.com/xfangfang/borealis)（Apache-2.0）：Switch 客户端的界面。
- [Kenney Input Prompts](https://kenney.nl/assets/input-prompts)（CC0）：大屏幕模式的手柄按键图标。
- [Tauri](https://tauri.app/)
- [SQLite](https://sqlite.org/)（公有领域）和 [rusqlite](https://github.com/rusqlite/rusqlite)（MIT）：这台设备上的同步记录存在它的数据库里。

## 许可

[MIT](LICENSE) © Shupian0510
