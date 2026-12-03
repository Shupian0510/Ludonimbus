# 首次使用引导

第一次打开 Ludonimbus 时（还没有连接云盘、也没有添加游戏），会弹出一个引导：连接云盘，然后马上做成一件事。第一台设备是给一个游戏做第一份备份；云盘里已经有存档的设备，是把进度恢复到这里。

每一步都可以跳过，右上角可以直接关掉；以后在「设置 → 关于 → 重新打开新手引导」里可以再打开。

## 1. 欢迎

介绍 Ludonimbus 做什么。下面可以切换界面语言（简体中文 / English），以后也可以在[设置](../reference/settings.md#language)里改。

![首次使用引导：欢迎](/screenshots/zh-CN/guide-welcome.png)

## 2. 连接云盘

存档放在你自己的云盘里。连接方式和设置页完全一样，见[怎么选云盘](../clouds/index.md)；常用的几种排在前面，其他的在「更多云盘…」里。

别的设备上已经用过 Ludonimbus 时，这里要连接**同一个**云盘，见[多台设备](../sync/devices.md)。连好后引导会看一眼云盘里有什么，接下来的步骤就不一样。

![首次使用引导：连接云盘](/screenshots/zh-CN/guide-cloud.png)

## 第一台设备 {#first-device}

云盘是空的时候，引导带你做第一份备份。

### 3. 选一个游戏

列出在本机找到的游戏，选一个。其余的以后在游戏库的「添加游戏」里加。

列表下面的「Steam 游戏的存档也备份一份」默认不勾。勾上时，Steam 装的游戏都会加进来另存一份历史，Steam 云照常同步，以后新装的也一样，见 [Steam 装的游戏](../steam/steam-cloud.md)；不勾的话，以后在「添加游戏」里按需要选。

![首次使用引导：选一个游戏](/screenshots/zh-CN/guide-pick.png)

没有找到能直接备份的游戏时，引导会给出「添加游戏」的入口，在那里[手动添加](../games/manual.md)。

### 4. 看看找到的存档

显示这个游戏在本机的存档文件。这一步只读取，不改动本机的存档。点「备份到云盘」，把它们传上去，作为第一份备份，一直保留。

![首次使用引导：找到的存档](/screenshots/zh-CN/guide-saves.png)

### 5. 第一份备份完成

显示刚传上去的那一份，以及这个游戏以后怎么同步。点「添加游戏」接着加别的游戏，或者「进入游戏库」。

![首次使用引导：第一份备份完成](/screenshots/zh-CN/guide-first.png)

## 云盘里已经有存档的设备 {#joining}

云盘里已经有别的设备传上来的游戏时，引导带你把它们接到这台设备上。

### 3. 云盘里已有的游戏

勾上要在这台设备上玩的。本机找到的游戏用本机的程序；本机没找到的只加存档，以后可以在游戏页选游戏程序。

![首次使用引导：云盘里已有的游戏](/screenshots/zh-CN/guide-games.png)

### 4. 从云端恢复进度

勾好的游戏马上加进游戏库，几个一起从云盘取回存档，每个写着走到哪一步、下载了多少。这里还没有的、比云盘里旧的存档，换成云盘里的；被换掉的会先保留，可以撤销。这里另有进度的游戏不动，写着「本机也有进度」：之后在游戏页里[选用哪一份](../sync/conflicts.md)。不用等它走完：点「在后台继续」到下一步。

![首次使用引导：从云端恢复进度](/screenshots/zh-CN/guide-take.png)

### 5. 这台设备接上了

显示恢复了几个游戏的进度。

![首次使用引导：这台设备接上了](/screenshots/zh-CN/guide-joined.png)

## 设置这台设备 {#device}

找到 Steam 的电脑和 Linux 设备，在最后一页之前还有一步：

- **从 Steam 游戏库打开 Ludonimbus**：点「加到 Steam 并继续」，Ludonimbus 就在 Steam 游戏库里了，在 Steam 大屏幕和 Steam Deck 的游戏模式里从游戏库打开，直接进[大屏幕模式](../platforms/handheld.md)。Steam 开着时，装了 Steam 插件就直接加进去；没装的话先问一句，再关闭并重新打开 Steam。
- **Decky 插件**（Linux）：点「安装」，Decky Loader 自己装好，不用终端和密码，见 [Decky 插件](../platforms/linux.md#decky)。
- **后台服务**（Linux）：游戏模式里替桌面版同步。AppImage 自己安装时已经开好；没开的话点「开启」。

这一步也可以跳过，以后都在「设置 → 大屏幕与 Switch」里。

## 引导里没有的

封面（SteamGridDB）在游戏页的「更换封面」里，见[封面与 SteamGridDB](../steam/artwork.md)；Steam 插件和掌机在「设置」里，见[在 Steam 里显示云存档状态](../steam/status-in-steam.md)和[掌机和手柄界面](../platforms/handheld.md)。

如果 Ludonimbus 对你有帮助，欢迎在最后一页点「在 GitHub 上点 Star」支持这个项目。

## 接下来

照着[快速上手](./quick-start.md)的第 2 到 4 步，把其他游戏加进来并开启 Steam 自动同步。
