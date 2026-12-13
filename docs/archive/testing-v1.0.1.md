# 1.0.1 实测清单

> 这份清单在真实设备上做一遍（候选版 `1.0.1-rc.N` 或发布后的 1.0.1，[release-process.md](../release-process.md)）。
> 自动测试覆盖了逻辑；这里测的是自动测试碰不到的东西：真实的 Steam、真实的 Steam Deck / DroidDeck、真实的界面。出了问题时要发的东西和 [1.0 的清单](testing-v1.0.md#开始之前)一样；标了 **〔核实〕** 的步骤，结果不管是哪种都告诉我。

## T1：DroidDeck 的 Decky 插件

自动测试：`decky.rs`（`installs_straight_into_a_decky_this_user_may_write`、`the_zip_goes_to_androids_download_when_droiddeck_has_one`、`reads_the_bundled_and_the_installed_plugin`）。

DroidDeck 0.7.11 或更新，用 aarch64 的 AppImage。

1. DroidDeck 里还没装 Decky Loader：Ludonimbus 的「Decky 插件」那一行**应该**是「没有 Decky Loader」，并提示先在 More → Decky 里装好、打开 Enable；没有「安装」按钮。
2. 在 DroidDeck 里点 Stop session，打开 More → Decky，Release channel 选 Stable，装上 Decky Loader，打开 Enable。再打开 Ludonimbus：那一行**应该**是「未安装」，有「安装」；大屏幕新手引导的「设置这台设备」里，高亮**应该**落在这个「安装」上（已经在 Steam 里时）。
3. 点「安装」：**应该**马上提示装好了，那一行变成「已安装」；不开终端，不问密码。
4. 在 DroidDeck 里点 Stop session，再打开 Steam：快捷菜单 → Decky 里**应该**有 Ludonimbus，DroidDeck 的 More → Decky → Installed 里也有。从 Steam 打开 Ludonimbus，再回到 Steam（不退出它）：面板列出游戏，「立即同步」能用。
5. 退出 Ludonimbus：面板显示「Ludonimbus 没有运行」。**〔核实〕** 这时点「启动 Ludonimbus」说的是什么（DroidDeck 没有 systemd，应该是没装服务的那一句）。
6. 换成更新的候选版以后：那一行是「有新版本」，点「更新」换成新版，重启 Steam 后面板是新的。
7. 「保存 ZIP」：提示的路径**应该**在 `~/Storage/Download`（安卓的 Download 文件夹）；DroidDeck 的 More → Decky → From ZIP 里在 Download 下能选到它，导入成功。
8. DroidDeck 里 AppImage **不**复制自己：`~/.local/share/ludonimbus` 里没有 `Ludonimbus.AppImage`，DroidDeck 列表里的那个照常打开。

## T2：Steam Deck 上 AppImage 自己安装

自动测试：`selfinstall.rs`（`what_a_start_does`、`installs_by_renaming_a_full_copy_into_place`、`versions_compare_by_semver`、`the_menu_entry_quotes_the_program`）、`handheld.rs`（`the_own_shortcut_follows_the_installed_appimage`）。

桌面模式。先把以前装的删掉（或者用一台没装过的）。

1. 浏览器下载 `Ludonimbus-1.0.1-x86_64.AppImage` 到「下载」；右键 → 属性 → 权限 → 勾「可执行」，双击。**应该**打开 Ludonimbus，右下角一条「已安装到这台设备」的提示。
2. `~/.local/share/ludonimbus/` 里**应该**有 `Ludonimbus.AppImage` 和 `version`（内容 `1.0.1`）；应用菜单（游戏 / 工具）里有「Ludonimbus」，图标是像素云；`systemctl --user status ludonimbus-agent` 是 active，`ExecStart` 指向 `~/.local/share/ludonimbus/Ludonimbus.AppImage --agent`。
3. `ps aux | grep -i ludonimbus`：运行的是 `~/.local/share/ludonimbus/Ludonimbus.AppImage`，不是「下载」里那个。
4. 关掉 Ludonimbus（托盘 → 退出），再双击「下载」里那个文件：**应该**直接打开装好的那一个，不再提示已安装，`~/.local/share/ludonimbus` 里还是一份。
5. 从应用菜单打开：照常打开，没有提示。
6. 〔核实〕 Dolphin 里双击一个没勾「可执行」的 AppImage 时 SteamOS 怎么说（有没有「设为可执行并运行」）：文档按勾选写的。
7. 卸载：Konsole 里运行 `~/.local/share/ludonimbus/Ludonimbus.AppImage --uninstall`，它**应该**一行行说移除了什么（Steam 开着时说 Steam 里的 Ludonimbus 要自己移除）；菜单项、`~/.local/share/ludonimbus`、`~/.config/Ludonimbus/bin`、后台服务都没了，`~/.config/Ludonimbus/config.json` 还在。
8. 以前用 `install-linux.sh` 装过 1.0.0 的 Deck：打开 1.0.1 的 AppImage，**应该**替换 `~/.local/share/ludonimbus/Ludonimbus.AppImage`，后台服务照常。

## T3：Steam Deck 上一键装 Decky 插件

自动测试：`deckyapi.rs`（WebSocket 和应答）；2026-12-02 在 WSL 里对 Decky Loader 的真实后端（GitHub 源码）测过安装、更新和前端占着连接的情况。

1. 装好 Decky Loader（[decky.xyz](https://decky.xyz/)），桌面模式里打开 Ludonimbus，「设置 → 大屏幕与 Switch」→ Decky 插件「安装」：**应该**一两秒后提示「已装进 Decky」，不开终端、不问密码，那一行变成「已安装」。
2. 切到游戏模式：快捷菜单 → Decky 里**应该**有 Ludonimbus，面板能用。
3. 游戏模式里从 Steam 打开 Ludonimbus（大屏幕），设置 › Steam › Decky 插件：装一个旧版本的候选版后再点「更新」（或者先在 Decky 里卸载插件再装）：**应该**提示装好，回到 Steam 后十秒内快捷菜单里出现新的面板。〔核实〕 Decky 自己的其他插件在这几秒里有没有异常（它的界面会断开 5 秒再连上）。
4. 没装 Decky Loader 的 Deck：「安装」**应该**照旧打开终端，先装 Decky Loader（要密码）。
5. `~/.config/Ludonimbus/logs/` 里能看到 `Decky Loader installed Ludonimbus …` 和 `asked Decky's frontend in Steam to load …` 两行。

## T4：新手引导把 Ludonimbus 加到 Steam

1. Windows（Steam 开着、没装 Steam 插件）：设置 → 关于 → 重新打开新手引导，走到最后：完成之前**应该**有「设置这台设备」，「从 Steam 游戏库打开 Ludonimbus」写「还不在 Steam 游戏库里」，蓝色按钮「加到 Steam 并继续」。点它：先问关闭 Steam，同意后 Steam 关掉再打开，Ludonimbus 出现在 Steam 游戏库里（有自己的封面），引导到了完成页。从 Steam 大屏幕打开它：进大屏幕模式。
2. 装了 Steam 插件时：不关 Steam 就加进去。
3. Steam Deck 桌面模式：同一步还有 Decky 插件和后台服务两行，按钮能用。
4. 1.0.0 时把「下载」里的 AppImage 加到 Steam 过的 Deck：装好 1.0.1 后，「设置 → 大屏幕与 Switch」的 Steam 那一行**应该**是黄色「需要重新添加」；点「重新添加」后 Steam 里的 Ludonimbus 打开的是装好的那个。Steam 关着时打开 Ludonimbus 一次，也**应该**自己改好。
5. 「跳过这一步」：直接到完成页，什么都不改。

## T5：大屏幕的一键更新和 Discord

1. 装一个旧的候选版，从 Steam 游戏模式打开大屏幕：6 秒左右**应该**提示「新版本 1.0.1 可用：在 设置 › 关于 里一键更新」。
2. 设置 › 关于：第一行是「更新到 1.0.1」，右边写为什么；按 A：值变成下载进度，装好后 Ludonimbus 自己重新打开，版本是新的。
3. 「Discord 社区」：对话框里是二维码，手机扫码打开的是 discord.gg/Y6vJfBtfeF；「在浏览器里打开」打开同一个链接（桌面模式里）。
4. 桌面界面「设置 → 关于」的链接里有 Discord。

## T6：发布页和 Discord 帖子

1. Release 页面的说明末尾有「下载 / Downloads」表：Windows、两个 AppImage、Decky 插件、Switch，每行的下载链接能下，安装说明链接打开对应的章节（中文和英文）。
2. Release 里没有 `.tar.gz` 了，两个 AppImage、`Ludonimbus-decky.zip`、安装包、`latest.json` 都在。
3. Discord 的 #updates 和 #更新：帖子末尾有各平台的下载链接和「安装说明」。
