# Linux、Steam Deck 和 DroidDeck（预览）

从 1.0 开始有 Linux 版，可以用在 Steam Deck（SteamOS）、Bazzite、一般的 Linux 桌面，以及安卓掌机上的 DroidDeck。x86-64 和 ARM64（aarch64）两种都有。

它是**预览**：同步和 Windows 版是同一套，但在真机上验证得还不够多。遇到问题请到 [GitHub Issues](https://github.com/Shupian0510/Ludonimbus/issues) 反馈。

## 安装

只要一个文件：AppImage。它会自己安装：不需要 root，不用解压，也不用在终端里运行脚本；系统分区只读的 SteamOS 和 Bazzite 也一样。

1. 在 Deck 上先切到桌面模式。从 [Releases](https://github.com/Shupian0510/Ludonimbus/releases/latest) 下载 `Ludonimbus-<版本>-x86_64.AppImage`（ARM 设备用 `-aarch64`）。
2. 在文件管理器里右键它 → 属性 → 权限，勾上「可执行」（或者 `chmod +x`），然后双击打开。
3. Ludonimbus 把自己复制到主目录、在应用菜单里加上「Ludonimbus」、开启后台服务，然后从装好的位置重新打开。下载的那个文件之后可以删掉；以后再打开它（或者更旧的文件），打开的也是装好的那一个。

| 装了什么 | 在哪里 |
|---|---|
| 应用 | `~/.local/share/ludonimbus/Ludonimbus.AppImage`，应用菜单里有「Ludonimbus」 |
| 从 Steam 启动游戏时同步存档的小程序 | `~/.config/Ludonimbus/bin/ludonimbus-run` |
| 后台服务（游戏模式用） | 上面那个 AppImage 加 `--agent` 运行，登录后自动启动 |

- **更新**：有新版本时 Ludonimbus 会提示，点「更新并重启」就下载、替换 AppImage 并重新打开，后台服务和 Decky 插件也跟着换成新版。大屏幕模式打开后自己弹窗问一次，之后在设置最上面的「有新版本」里也能更新。也可以下载新版本的 AppImage 双击打开，它会替换装好的那个。
- **卸载**：在终端里运行一次 `~/.local/share/ludonimbus/Ludonimbus.AppImage --uninstall`。它移除后台服务、应用菜单项、启动包装器和程序本身，Steam 关着时也从 Steam 游戏库里移除 Ludonimbus。设置和同步记录留在 `~/.config/Ludonimbus`。

Steam Deck 上已经有 Decky Loader 的话，也可以不进桌面模式：先装 Ludonimbus 的 Decky 插件，再从它的面板里装 Ludonimbus，见[先装了插件](#decky-first)。

以前用 `install-linux.sh` 装过的不用重装：它装的位置就是这里，应用内更新照常。

### DroidDeck {#droiddeck}

在安卓的 DroidDeck 里，「添加应用 → GitHub」填 `Shupian0510/Ludonimbus`，它会选最新的 ARM64 AppImage，直接用它。导入的 AppImage 由 DroidDeck 自己管，Ludonimbus 不会再复制一份。也可以用「添加应用 → AppImage」导入 x86-64 AppImage，`Use FEX` 保持 `Auto`；这时 Ludonimbus 会自动关闭界面的加速合成，避免启动时白屏或退出。

**更新**：在应用里更新就行：窗口会关掉，过几秒再打开就是新版，Steam 里的 Ludonimbus 和 DroidDeck 的应用列表也跟着是新版。也可以在 DroidDeck 的应用列表里更新。只有 x86-64 版的 1.1.1 和更早的版本不要在应用里更新，更新以后会打不开，请重新导入新的 AppImage。已经打不开的，在 DroidDeck 的应用列表里更新或者重新导入就好，设置和存档都在。

在 DroidDeck 里打开时直接是[大屏幕模式](./handheld.md)，设备名默认是 DroidDeck，在设备列表里显示成掌机。新手引导的最后一步把 Ludonimbus 加到 Steam、装 Decky 插件（见[在 DroidDeck 里](#decky-droiddeck)），全程用手柄，不用切到桌面模式，也不用运行脚本。

[夸克网盘](../clouds/quark.md)和[百度网盘](../clouds/baidu.md)在 DroidDeck 0.8 里要用 1.2.0 或更新的版本。登录页上要打字时，从屏幕右边缘往里滑，在 DroidDeck 的菜单里点 PC keyboard。

## 第一次设置

在桌面模式里打开 Ludonimbus，和 Windows 上一样：[连接云盘](../clouds/index.md)、[添加游戏](../games/scan.md)、开启 [Steam 自动同步](../steam/auto-sync.md)。新手引导的最后一步「设置这台设备」把 Ludonimbus 加到 Steam（游戏模式里从游戏库打开它），一键装好 Decky 插件，开启后台服务。在游戏模式里打开时，大屏幕模式自己的[新手引导](./handheld.md#第一次打开)用手柄做同样的事。连接和 Windows 电脑同一个云盘，就能在两边接着玩，见[多台设备](../sync/devices.md)。新设备的名字默认是机型（Steam Deck、Steam Deck OLED），可以在设置里改。

用 Proton 运行的 Windows 游戏，存档在 Proton 给这个游戏建的前缀里，Ludonimbus 会到那里去找。游戏在这台设备上还没用 Proton 运行过时，先启动一次，再同步。

模拟器：扫描时会看主目录的 `Applications`、EmuDeck 的 `Emulation/tools`、装好的 Flatpak 和 PATH 里的程序；Steam ROM Manager 用 EmuDeck 启动脚本建的快捷方式也认得出。模拟器的标志用桌面上显示的那个图标。

## 游戏模式

游戏模式里没有窗口和托盘，同步由后台服务负责：从 Steam 启动游戏前拉取，退出后上传。用 Steam 菜单里的「退出游戏」结束游戏时，没来得及上传的存档由后台服务补传。

### 不退出游戏也备份 {#playing}

游戏存档以后过一会儿，没再写存档了，就上传一份；Deck 睡眠前也会上传。所以让 Deck 直接睡眠，拿起电脑就能接着玩：在电脑上启动游戏前取到的就是这一份。

- 只读存档，不往游戏里写。两次上传之间至少隔 5 分钟，存档越大隔得越久；超过 256 MB 的存档等退出游戏后再传。
- 同一局只留最后一份，不会挤掉别的历史。
- 在别的设备上玩过以后，Deck 上那个还开着的游戏里是旧的进度：先退出它，再重新启动，就会取回新的。要是接着玩、又存了档，退出时会让你选用哪一份，见[存档冲突](../sync/conflicts.md)。
- 睡眠的时间不算游戏时间。
- 「设置 → 常规与同步 → 玩的时候也备份」（大屏幕模式：设置）可以关掉。Windows 上没有这一项。

启动时需要你选择的提示（例如[存档冲突](../sync/conflicts.md)）用全屏窗口显示，可以用手柄选，见[大屏幕模式](./handheld.md)。

### Decky 插件 {#decky}

装了 [Decky Loader](https://decky.xyz/) 的话，可以在快捷菜单里加一个 Ludonimbus 面板：当前游戏的云存档状态、「立即同步」、处理冲突、存档列表和「设为当前」。游戏还不在游戏库里时，按「加入 Ludonimbus」就加进来，选「同步」的话以后启动前先取回最新的存档、退出后上传（Steam 商店的游戏在退出后改成同步）；已经在库里的，按「启动前也同步」。都不用关 Steam。玩的时候那个按钮是「立即备份」，不用退出游戏。

需要你处理时会弹出一个对话框：两边都有新的进度（可以直接选一份），或者玩完一会儿了还没传上去。正在玩的时候不打断，只在右下角弹一条 Steam 通知，点一下打开面板，比如别的设备上有更新的进度（跟着设置里的「云端有更新时通知」）。一切正常时不打扰。

在新手引导的「设置这台设备」，或者「设置 → 大屏幕与 Switch」（大屏幕模式：设置 › Steam）里，点「Decky 插件」那一行的「安装」：Decky Loader 自己把插件装好，不用终端，也不用密码。在游戏模式里装的，面板马上出现；在桌面模式里装的，切到游戏模式后出现。

还没装 Decky Loader 时，「安装」会打开终端，先用它的官方安装器装上（选 Release），这一步要输入你的密码（sudo）；还没给 Deck 设过密码时，先在终端里运行 `passwd` 设一个。也可以先按 [decky.xyz](https://decky.xyz/) 的说明装好 Decky Loader，再回来一键安装插件。

不想用终端：点「保存 ZIP」，插件存到「下载」文件夹；在游戏模式里打开 Decky 的设置 → 开发者，选「从 ZIP 文件安装插件」，选这个文件。

面板显示「Ludonimbus 没有运行」时：按「启动 Ludonimbus」。还是不行，就看一下设置里「后台服务」那一行是不是「运行中」，或者在桌面模式里打开一次 Ludonimbus。

#### 先装了插件，还没有 Ludonimbus {#decky-first}

插件只是面板，同步存档的是 Ludonimbus 应用。从插件目录（例如第三方的 DeckyHub）或者用发布页上的 `Ludonimbus-decky.zip` 装了插件、这台设备上还没有应用时，或者应用被删掉以后，面板会告诉你：

1. 按「下载并安装」。它从 GitHub 下载最新的 AppImage（约 110 MB）、核对签名、装进主目录并开启后台服务，和自己下载打开装出来的一样；在 DroidDeck 里，下载好以后由 DroidDeck 导入，出现在它的应用列表里。可以先关掉菜单，装好后会告诉你；网断了会接着下，没装上时按「重试」。
2. 按「打开 Ludonimbus」。它加进你的 Steam 游戏库，在游戏模式里打开，[新手引导](./handheld.md#第一次打开)用手柄连接云盘、添加游戏。

这需要 1.2.0 或更新的版本。

#### 在 DroidDeck 里 {#decky-droiddeck}

DroidDeck 自己管 Decky，不用终端，也不用密码：

1. 在 DroidDeck 里点 **Stop session**，打开 **More → Decky**，Release channel 选 **Stable**，装上 Decky Loader，再打开 **Enable**。
2. 在 Ludonimbus 里点「Decky 插件」那一行的「安装」：插件直接装进 DroidDeck 的 Decky。
3. 在 DroidDeck 里点 **Stop session**，再打开 Steam：快捷菜单 → Decky 里就有 Ludonimbus。

DroidDeck 没有 systemd，后台服务由 Decky 插件自己运行：Steam 打开时启动，Steam 关闭时停下，不用先打开 Ludonimbus。在 DroidDeck 里另外导入一个版本的 AppImage 以后，从 DroidDeck 打开一次 Ludonimbus（Steam 关着时），Steam 游戏库里的 Ludonimbus 就会用新的。「保存 ZIP」在 DroidDeck 里存到安卓的 Download 文件夹，也可以用 **More → Decky → From ZIP** 导入。

## 和 Windows 版的差别

- [在 Steam 里显示云存档状态](../steam/status-in-steam.md)的插件只用于 Windows 上的桌面版 Steam；游戏模式里用 Decky 插件。
- Xbox 应用（Game Pass）的版本只在 Windows 上有。
- Flatpak 版不能在应用里更新，也不能打开终端：Decky 插件用「保存 ZIP」安装，后台服务用仓库里的 [`install-linux.sh`](https://github.com/Shupian0510/Ludonimbus/blob/main/scripts/install-linux.sh) 加 `--flatpak` 运行。
