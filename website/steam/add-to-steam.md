# 一键加入 Steam

不在 Steam 里的游戏（Epic、GOG、Xbox 应用的游戏，解压即玩的游戏，模拟器游戏……）可以一键加进 Steam。加进去的快捷方式从第一次启动起就会自动同步存档，还能用 Steam 的游戏时长、截图和手柄设置。

## 加入

可以单个加，也可以一次加好几个：

- **单个**：在游戏页操作栏下面的 Steam 卡片里点「加入 Steam…」，或者在游戏库卡片的右键菜单里点。需要先设置好游戏程序。
- **一个游戏有几个版本**（比如 Steam 商店版和模拟器版）：加入的是游戏页进度里亮着的那张版本卡片，按钮写成「把 X 版加入 Steam…」；卡片菜单里每个能加的版本一行。Steam 商店的版本本来就在 Steam 里，没有这一项。加进去的快捷方式名字带上版本，比如「塞尔达传说 旷野之息 (Ryujinx)」，在 Steam 里分得清；游戏页的 Steam 卡片写着 Steam 里是哪个版本，带它的图标。
- **批量**：在「添加游戏」里添加游戏后，上方会提示「刚添加的 N 个游戏还不在 Steam 里」，点「加入 Steam…」。

在弹出的窗口里：

1. 选择 **Steam 账号**（有多个账号时）。
2. 打开或关闭**自动配封面**：从 SteamGridDB 选评分最高的封面、背景、Logo 和图标，需要先在设置里填写 SteamGridDB API Key，见[封面与 SteamGridDB](./artwork.md)。
3. 点「加入 Steam」。Steam 正在运行时会暂时关闭，完成后自动重新打开。

![加入 Steam](/screenshots/zh-CN/add-to-steam.png)

有个别游戏没能加入时，会提示「有 N 个没能加入，其他的已经加好了」，并在游戏名后显示原因，可以点「重试」。

## Xbox 应用（PC Game Pass）的游戏 {#xbox}

Xbox 游戏自己的程序受系统保护，其他程序不能直接启动。Ludonimbus 会用游戏文件夹里的 `gamelaunchhelper.exe` 启动它，并等游戏本身退出后再上传存档。

如果详情页提示「这是 Xbox 应用安装的游戏，它自己的程序受保护」，点「改用 gamelaunchhelper.exe」。

Xbox 游戏一般自带 Xbox 云存档；Ludusavi 数据库里有存档位置的，Ludonimbus 也会再同步一份并保留版本历史。

## 改名、修复

Steam 里的名字只是给人看的，跟着 Ludonimbus 里的游戏名走：在游戏的「设置」或 Steam 卡片的「改名」里改，Steam 里也跟着改（Steam 开着时经 Steam 插件直接改，没有插件时问一次要不要关 Steam）。找存档、配封面、认出它的其他版本仍按它原来的名字，改名不影响这些。Steam 里的名字被别处改过时，Steam 卡片会写出来，点「改过来」。

快捷方式不对劲（不经 Ludonimbus 启动了、换了编号、被删了）时点 Steam 卡片的「修复快捷方式」：重新经 Ludonimbus 启动，Ludonimbus 建的快捷方式没了就重新建一个。Steam 少记了时长时，卡片上有「恢复时长」。

## 移除

Ludonimbus 建的快捷方式，可以在游戏详情页点「从 Steam 移除快捷方式」。会删除这个快捷方式和它的封面；游戏、存档和 Ludonimbus 里的记录都不受影响，以后可以再加入。

对一个游戏点「不再管理」时，Ludonimbus 建的 Steam 快捷方式也会一起删除。
