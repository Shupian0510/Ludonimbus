# Linux、Steam Deck 和 DroidDeck（预览）

从 1.0 开始有 Linux 版，可以用在 Steam Deck（SteamOS）、Bazzite、一般的 Linux 桌面，以及安卓掌机上的 DroidDeck。x86-64 和 ARM64（aarch64）两种都有。

它是**预览**：同步和 Windows 版是同一套，但在真机上验证得还不够多。遇到问题请到 [GitHub Issues](https://github.com/Shupian0510/Ludonimbus/issues) 反馈。

## 安装

在 Deck 上先切到桌面模式。从 [Releases](https://github.com/Shupian0510/Ludonimbus/releases/latest) 选一种：

**只下载 AppImage**（最简单）：`Ludonimbus-<版本>-x86_64.AppImage`（ARM 设备用 `-aarch64`）。给它执行权限（文件属性里勾「可执行」，或 `chmod +x`），双击打开。AppImage 管理器（Gear Lever、AppImageLauncher）也能用。

**用安装脚本**：下载 `Ludonimbus-linux-x86_64.tar.gz`（ARM 用 `-aarch64`）并解压，在解压出来的文件夹里运行：

```bash
./install-linux.sh
```

它装在你的主目录里，不需要 root；系统分区只读的 SteamOS 和 Bazzite 也能装。

| 装了什么 | 在哪里 |
|---|---|
| 应用（桌面模式用） | `~/.local/share/ludonimbus/Ludonimbus.AppImage`，应用菜单里有「Ludonimbus」 |
| 从 Steam 启动游戏时同步存档的小程序 | `~/.config/Ludonimbus/bin/ludonimbus-run` |
| 后台服务（游戏模式用） | 上面那个 AppImage 加 `--agent` 运行，登录后自动启动 |

- **更新**：在应用里「设置 → 关于」检查更新，下载后自动替换 AppImage 并重启，后台服务也跟着换成新版。也可以下载新版本再运行一次 `./install-linux.sh`。
- **卸载**：`./install-linux.sh --uninstall`。设置和同步记录留在 `~/.config/Ludonimbus`。

只下载 AppImage 时，后台服务在「设置 → 大屏幕与 Switch → 后台服务」里一键开启（安装 Decky 插件时也会先开启它）。移动了 AppImage 的位置，下次打开时后台服务会跟着改。

### DroidDeck {#droiddeck}

在安卓的 DroidDeck 里，「从 GitHub 导入」会选最新的 ARM64 AppImage，直接用它。也可以用 **Desktop → Add app → AppImage** 导入 x86-64 AppImage，`Use FEX` 保持 `Auto`；这时 Ludonimbus 会自动关闭界面的加速合成，避免启动时白屏或退出。

在 DroidDeck 里打开时直接是[大屏幕模式](./handheld.md)，设备名默认是 DroidDeck，在设备列表里显示成掌机。Decky 插件的装法见[在 DroidDeck 里](#decky-droiddeck)。

## 第一次设置

在桌面模式里打开 Ludonimbus，和 Windows 上一样：[连接云盘](../clouds/index.md)、[添加游戏](../games/scan.md)、开启 [Steam 自动同步](../steam/auto-sync.md)。也可以把它加到 Steam 后在游戏模式里打开：大屏幕模式自己的[新手引导](./handheld.md#第一次打开)用手柄做同样的事，连 Decky 插件和后台服务也一起装好。连接和 Windows 电脑同一个云盘，就能在两边接着玩，见[多台设备](../sync/devices.md)。新设备的名字默认是机型（Steam Deck、Steam Deck OLED），可以在设置里改。

用 Proton 运行的 Windows 游戏，存档在 Proton 给这个游戏建的前缀里，Ludonimbus 会到那里去找。游戏在这台设备上还没用 Proton 运行过时，先启动一次，再同步。

模拟器：扫描时会看主目录的 `Applications`、EmuDeck 的 `Emulation/tools`、装好的 Flatpak 和 PATH 里的程序；Steam ROM Manager 用 EmuDeck 启动脚本建的快捷方式也认得出。模拟器的标志用桌面上显示的那个图标。

## 游戏模式

游戏模式里没有窗口和托盘，同步由后台服务负责：从 Steam 启动游戏前拉取，退出后上传。用 Steam 菜单里的「退出游戏」结束游戏时，没来得及上传的存档由后台服务补传。

启动时需要你选择的提示（例如[存档冲突](../sync/conflicts.md)）用全屏窗口显示，可以用手柄选，见[大屏幕模式](./handheld.md)。

### Decky 插件 {#decky}

装了 [Decky Loader](https://decky.xyz/) 的话，可以在快捷菜单里加一个 Ludonimbus 面板：当前游戏的云存档状态、「立即同步」、处理冲突、存档列表和「设为当前」。

在桌面模式里打开「设置 → 大屏幕与 Switch」（或者在大屏幕模式的新手引导、设置里），点「Decky 插件」那一行的「安装」：会打开终端，按提示输入你的密码（sudo）就装好了。还没装 Decky Loader 的话，同一个终端里先用它的官方安装器装上（选 Release）。还没给 Deck 设过密码时，先在终端里运行 `passwd` 设一个。

不想用终端：点「保存 ZIP」，插件存到「下载」文件夹；在游戏模式里打开 Decky 的设置 → 开发者，选「从 ZIP 文件安装插件」，选这个文件。

面板显示「Ludonimbus 没有运行」时：看一下「后台服务」那一行是不是「运行中」，或者在桌面模式里打开一次 Ludonimbus。

#### 在 DroidDeck 里 {#decky-droiddeck}

DroidDeck 自己管 Decky，不用终端，也不用密码：

1. 在 DroidDeck 里点 **Stop session**，打开 **More → Decky**，Release channel 选 **Stable**，装上 Decky Loader，再打开 **Enable**。
2. 在 Ludonimbus 里点「Decky 插件」那一行的「安装」：插件直接装进 DroidDeck 的 Decky。
3. 在 DroidDeck 里点 **Stop session**，再打开 Steam：快捷菜单 → Decky 里就有 Ludonimbus。

DroidDeck 里没有后台服务（它没有 systemd），所以面板只在 Ludonimbus 开着时有数据：从 Steam 打开 Ludonimbus 以后，回到 Steam 时不要退出它。「保存 ZIP」在 DroidDeck 里存到安卓的 Download 文件夹，也可以用 **More → Decky → From ZIP** 导入。

## 和 Windows 版的差别

- [在 Steam 里显示云存档状态](../steam/status-in-steam.md)的插件只用于 Windows 上的桌面版 Steam；游戏模式里用 Decky 插件。
- Xbox 应用（Game Pass）的版本只在 Windows 上有。
- Flatpak 版不能在应用里更新，也不能打开终端：Decky 插件用「保存 ZIP」安装，后台服务用 `install-linux.sh --flatpak`。
