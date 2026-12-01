# 游戏时间

Ludonimbus 记录每台电脑玩每个游戏的时间，同步到云盘后把所有电脑加在一起。换电脑、在笔记本和掌机之间来回玩，看到的都是总时间。

## 怎么记录

- **从 Steam 启动**（开了 [Steam 自动同步](../steam/auto-sync.md)）：记从游戏启动到退出的时间，启动前和退出后同步存档的时间不算。
- **不经过 Steam、直接打开游戏**：Ludonimbus 在托盘里时也会记，从发现游戏在运行到它退出。
- **平台和模拟器自己记的时间**：Steam、Ryujinx（Ryubing）、Cemu、Eden 等 yuzu 系模拟器、PPSSPP（1.17 起）和 Dolphin（2503 起）自己记的时间（包括用 Ludonimbus 之前玩的）也算进去，同一段时间只算一次。在「设置 → 账号」登录 Xbox 后，Xbox 应用版的游戏也算上 Xbox 记的时间（包括在主机上玩的）；登录 Epic Games 后，Epic 装的游戏也算上 Epic 记的时间。
- 不到 10 秒的启动（比如启动失败）不算。

## 在哪里看

- **游戏库**：网格视图的封面下方，列表视图的「游戏时间」一列。
- **游戏详情页**：顶部的「游戏时间」，鼠标悬停按来源（Steam、Ryujinx、Eden……）和按电脑列出各玩了多久。
- **Steam 游戏页**：装了 [Steam 插件](../steam/status-in-steam.md) 后，Steam 自己的「游戏时间」显示的就是所有电脑的总时间，Steam 游戏库里鼠标悬停、按游戏时间排序也一样。

::: info 只改 Steam 的显示
Steam 照常自己计时，Ludonimbus 不写 Steam 的文件。如果 Steam 记的比 Ludonimbus 多（比如某一局 Ludonimbus 没看到），显示较大的那个。退出 Ludonimbus 后重启 Steam，就又是 Steam 自己记的这台电脑的时间。
:::

## 同步

不需要任何设置：每台电脑只写自己的记录，跟着存档一起同步，所以多台电脑同时玩也不会互相覆盖。离线时照常记录，联网后补传。

云盘里的位置是 `Ludonimbus/games/<游戏>/playtime/<设备>.json`。
