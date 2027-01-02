# 下载与安装

Ludonimbus 都在 [GitHub Releases](https://github.com/Shupian0510/Ludonimbus/releases/latest) 下载（x.y.z 是版本号）：

| 设备 | 下载 |
|---|---|
| Windows 10 / 11（64 位） | `Ludonimbus_x.y.z_x64-setup.exe` |
| Linux（x86-64）、Steam Deck | `Ludonimbus-x.y.z-x86_64.AppImage`（预览） |
| Linux（ARM64）、DroidDeck | `Ludonimbus-x.y.z-aarch64.AppImage` |
| Switch（Atmosphère） | [Ludonimbus-NX](https://github.com/Shupian0510/Ludonimbus-NX/releases/latest) 的 `ludonimbus.nro` |

## Windows {#windows}

1. 下载 `Ludonimbus_x.y.z_x64-setup.exe`，运行安装程序。装在当前用户下，**不需要管理员权限**。
2. 安装完成后打开 Ludonimbus，按[快速上手](./quick-start.md)配置。默认开机启动，在托盘里后台同步。

Windows 上也可以运行 `winget install Shupian0510.Ludonimbus` 安装。新版本发布一两天后才会出现在 winget 里。

安装包里除了 Ludonimbus 本身，还有：

- `ludonimbus-run.exe`：Steam 快捷方式实际启动的小程序，负责启动前拉取、退出后上传。
- [Ludusavi](https://github.com/mtkennerly/ludusavi) 的官方程序：用来查找上万款 PC 游戏的存档位置。
- Steam 插件文件：只有你在设置里点「一键安装」时才会装进 Steam，见[在 Steam 里显示云存档状态](../steam/status-in-steam.md)。

第一次打开时会弹出[首次使用引导](./first-run.md)，带你连接云盘、开始添加游戏。

### 安装时被 Windows 或浏览器拦下

安装包暂未进行代码签名，下载和安装时可能会被拦一下：

- **浏览器提示「通常不会下载此文件」**：Edge 里把鼠标移到这条下载上，点「…」→「保留」→「显示更多」→「仍然保留」；Chrome 里点「保留」。
- **运行时提示「Windows 已保护你的电脑」或「未知发布者」**：点「更多信息」→「仍要运行」。

<!-- screenshot: smartscreen-warning (需要真实环境截图) -->

::: tip 为什么没有签名
代码签名证书需要每年付费购买。Ludonimbus 已经申请 SignPath Foundation 为开源项目提供的免费代码签名，通过后发布的安装包会带签名（见下面的[代码签名政策](#code-signing-policy)）。在那之前，安装包由 GitHub Actions 从[公开的源码](https://github.com/Shupian0510/Ludonimbus)自动构建，你也可以自己从源码构建。
:::

## Linux 和 Steam Deck {#linux}

只有一个文件：AppImage。它会自己安装，不用解压，也不用在终端里运行脚本。

1. 在 Steam Deck 上先切到桌面模式。下载对应架构的 AppImage（Steam Deck 和一般电脑用 `x86_64`）。
2. 在文件管理器里右键它 → 属性 → 权限，勾上「可执行」（或者 `chmod +x`），然后双击打开。
3. Ludonimbus 把自己装进主目录（`~/.local/share/ludonimbus`）、在应用菜单里加上「Ludonimbus」、开启后台服务，然后从装好的位置打开。下载的那个文件之后可以删掉。
4. [首次使用引导](./first-run.md)的最后一步「设置这台设备」：点「加到 Steam 并继续」，游戏模式里就能从游戏库打开 Ludonimbus；装了 [Decky Loader](https://decky.xyz/) 时，Decky 插件那一行点「安装」，一键装好，不用终端和密码。

反过来也行：先有了 Ludonimbus 的 Decky 插件时，在它的面板里按「下载并安装」，不用切到桌面模式，见[先装了插件](../platforms/linux.md#decky-first)。

以后的新版本在应用里一键更新。更多（游戏模式里怎么同步、Decky 插件、SD 卡上的游戏、EmuDeck）见 [Linux 和 Steam Deck](../platforms/linux.md)。

## DroidDeck {#droiddeck}

1. 在 DroidDeck 的「添加应用 → GitHub」里填这个仓库（`Shupian0510/Ludonimbus`），它会选 ARM64 的 AppImage。先有了 Decky 插件时，也可以在插件的面板里按「下载并安装」。
2. 在 DroidDeck 里打开 Ludonimbus，默认就是[大屏幕模式](../platforms/handheld.md)，新手引导用手柄走完。
3. Decky 插件：先在 DroidDeck 的 **More → Decky** 里装好 Decky Loader、打开 **Enable**；再在 Ludonimbus 的新手引导或「设置 → Steam」里点「安装」，插件直接装进 DroidDeck 的 Decky。不用切到桌面模式，也不用运行脚本。

详细见 [Linux 和 Steam Deck › DroidDeck](../platforms/linux.md#droiddeck)。

## Switch 主机 {#switch}

把 `ludonimbus.nro` 放进 SD 卡的 `/switch/`，从自制软件菜单打开，和电脑上的 Ludonimbus 配对。见 [Switch 主机](../platforms/switch.md)。

## 代码签名政策 {#code-signing-policy}

免费代码签名由 [SignPath.io](https://about.signpath.io/) 提供，证书由 [SignPath Foundation](https://signpath.org/) 颁发（Free code signing provided by SignPath.io, certificate by SignPath Foundation）。

- 只有 GitHub Actions 从[公开源码](https://github.com/Shupian0510/Ludonimbus)自动构建的安装包才会签名，每个版本签名前都由维护者手动批准。签名后的文件里，发布者显示为「SignPath Foundation」。
- 提交者与审核者：[Shupian0510](https://github.com/Shupian0510)
- 签名批准者：[Shupian0510](https://github.com/Shupian0510)
- 隐私：Ludonimbus 只连接你自己设置的服务（你的云盘、用你自己 Key 的 SteamGridDB、你登录的 Xbox / Epic 账号），以及 GitHub：检查更新、下载 Ludusavi 的游戏数据库；报告问题只在你点了才发。详见[隐私政策](../privacy.md)。
- 目前正在向 SignPath Foundation 申请，通过之前的安装包没有签名。

## 更新

有新版本时，Ludonimbus 左侧栏会出现「新版本 x.y.z 可用」，点开能看到更新内容：

- 点「更新并重启」：自动下载并安装，完成后重新打开。安装包经过签名校验，存档和设置不受影响。AppImage 也能这样更新，后台服务跟着换成新版。
- 大屏幕模式（游戏模式、掌机）打开后自己检查，有新版本时弹窗问一次，按 A 就更新。之后在设置最上面的「有新版本」里也能更新。Linux 上 Decky 插件跟着一起更新。
- 点「以后再说」：下次再提醒。
- 也可以在「设置 → 关于」里点「检查更新」。

每个版本改了什么见[更新日志](../reference/changelog.md)。

## 卸载 {#uninstall}

卸载前建议先做这几件事，让 Steam 恢复原样：

1. 在每个游戏的游戏页关闭「Steam 自动同步」，Steam 快捷方式会恢复成原来的样子。Ludonimbus 帮你加进 Steam 的游戏，可以点「从 Steam 移除快捷方式」。由 Ludonimbus 同步的 Steam 游戏先改回「备份」或「不备份」，Steam 云会重新打开。
2. 装过 Steam 插件的话，在「设置 → Steam」里点「移除插件」。
3. Windows 上在「设置 → 应用」里卸载 Ludonimbus。Linux 上在终端里运行一次 `~/.local/share/ludonimbus/Ludonimbus.AppImage --uninstall`：它移除后台服务、应用菜单项、启动包装器和程序本身（Steam 关着时也从 Steam 游戏库移除 Ludonimbus）。

云端的存档和版本都会保留，以后重新安装 Ludonimbus 并连接同一个云盘就能找回。本机的设置和同步记录在 `%APPDATA%\Ludonimbus`（Linux：`~/.config/Ludonimbus`），不再需要时可以手动删除。
