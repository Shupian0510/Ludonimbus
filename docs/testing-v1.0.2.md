# 1.0.2 实测清单

> 这份清单在真实设备上做一遍（候选版 `1.0.2-rc.N`，[release-process.md](release-process.md)）。
> 自动测试覆盖了逻辑；这里测的是自动测试碰不到的东西：真实的 Steam、真实的界面。出了问题时要发的东西和 [1.0 的清单](testing-v1.0.md#开始之前)一样；标了 **〔核实〕** 的步骤，结果不管是哪种都告诉我。

## T1：存档在「保存的游戏」里的 Steam 游戏

自动测试：`autocloud.rs`（读 Steam 的 `remotecache.vdf`、按文件类型取文件夹、Steam 改了位置的文件夹不算）、`steam_cloud.rs` 的 `by_steams_notes`（数据库不认识 / 记的是别的版本 / 记对了三种情况）、`add_games.rs` 的 `folders_steam_auto_cloud_syncs_come_first_whatever_their_names`。2026-12-02 在开发机上对装着的 90 个 Steam 游戏比过：有 Ludusavi 数据库时 85 个和以前一样，Doloc Town、D1AL-ogue、Wallpaper Engine 变好；没有数据库时能加的从 0 个变成 56 个，每个都找到了存档。

用户反馈的是《闪之轨迹 III》（存档在 `保存的游戏\FALCOM\ed8_psv3`）。开发机上同类的游戏：Sora no Kiseki the 1st（`保存的游戏\CLE\…`）、Cairn、If On A Winter's Night, Four Travelers。

1. Steam 游戏列表里把 Sora no Kiseki the 1st 设成「备份」：**应该**直接加上，不提示「请先指定存档位置」；游戏页「文件」列出 `保存的游戏\CLE\Sora_no_Kiseki_the_1st\savedata` 里的存档（Ludusavi 数据库记对了这个游戏，所以还是按数据库找的）。
2. 立即备份：云端多一个版本，文件和第 1 步一样。
3. 这个游戏「设置」里的「查找存档…」，或者手动添加一个 Steam 游戏时打开找存档向导：第一个**应该**是「Steam 云在同步这里的存档（应用 …）」，标着「很可能」，文件数是存档的个数。
4. 〔核实〕 有《闪之轨迹 III》的话（或者请反馈的用户）：在 Steam 游戏列表里设成「备份」，游戏页的文件**应该**是 `ed8_psv3` 里的存档；把 `%APPDATA%\Ludonimbus\logs\steamcloud.log` 最后几行发我（看它按 Ludusavi 还是按 Steam 的记录找的）。
5. 〔核实〕 用户以前已经加过、一直没找到存档的：游戏页「设置」→「不再管理」，再在 Steam 游戏列表里设成「备份」，**应该**找到存档。

## T2：Steam Deck / DroidDeck 上添加游戏

自动测试：`gamefolder.rs`（哪个文件夹是游戏、它可能叫什么）、`add_games.rs` 的 `games_of_a_folder_are_found_and_recognised`、`ludusavi_is_found_and_asked_on_linux`（只在 Linux）、`windows_games_on_linux_save_in_their_proton_prefix`、`ludusavi.rs` 的 `finds_the_bundled_program`、`spec.rs` 的 `windows_folders_of_a_game_not_in_steam_yet`。2026-12-02 在 WSL 里用真实的 AppImage（rc.35）和里面的 Ludusavi 0.31.0 跑过：包装器旁边有 `ludusavi`，五个样例游戏认出四个（带版本号、中文名 + Steam 应用 ID、`x64` 子文件夹），Proton 前缀里的存档能备份、删掉、取回；大屏幕（虚拟屏幕 + 键盘）从选 .exe 到加入 Steam 走通。没有真的 Steam、Proton 和手柄。以上都是 x86-64 包；aarch64 包（DroidDeck 用的）在 CI 的 ARM 机器上只检查包装器和 Ludusavi 能放好、能运行。

用户反馈：DroidDeck 里「扫描文件夹」看不到 .exe，选游戏的文件夹也加不了。

1. DroidDeck，大屏幕：设置 → 关于（或桌面界面的设置）里 Ludusavi **应该**有版本号，不是「未找到」。〔核实〕 只从 Steam 打开过 Ludonimbus，`~/.config/Ludonimbus/bin` 里也**应该**有 `ludonimbus-run` 和 `ludusavi`，时间是更新之后的。
2. 添加游戏 → 扫描文件夹…：上面一排**应该**有「安卓存储」；高亮**应该**在第一个文件夹上（不在「取消」上，多开几次看看）；打开游戏所在的文件夹，**应该**能看到 .exe。
3. 在游戏自己的文件夹按 X：Ludusavi 认识的游戏**应该**排在最前并勾上，Y 加入；不认识的**应该**直接打开「存档在哪里」，很可能的位置已经勾上（没玩过的写「还没有存档」）。
4. 在 .exe 上按 A：和第 3 步一样的结果。选放很多游戏的文件夹：一个游戏一行，没识别的在「需要指定存档位置」里。
5. 加完**应该**问要不要加入 Steam；加入后从 Steam 启动，存一次档退出，游戏页**应该**有存档、能同步。〔核实〕 存档是不是在 `steamapps/compatdata/<编号>/pfx/drive_c/users/steamuser` 下面；同一个游戏在电脑上加过的，两边能互相取回。
6. 没加入 Steam 就按「取回」：**应该**提示先加入 Steam，什么也没有写入。
7. 〔核实〕 「玩一下再找」：DroidDeck / 游戏模式里按了以后切到 Steam 打开游戏，存档后退出，回来按「完成」，**应该**列出刚写入的文件夹。已经在 Steam 里的游戏**应该**自己启动。
8. Deck 的桌面模式：「添加游戏 → 其他游戏」的「选择程序或游戏文件…」**应该**能看到 .exe。
9. 〔核实〕 DroidDeck 上「正在用 Ludusavi 查找…」大约要多久（用 DroidDeck 默认的 aarch64 包；x86-64 包走 FEX，会慢一些），期间界面能不能正常操作。

## T3：DroidDeck 从 Steam 打开、Decky 面板

自动测试：`paths.rs` 的 `an_unpacked_appimage_is_opened_by_its_opener`、`the_opener_finds_ludonimbus_where_it_is_now`、`handheld.rs` 的 `the_own_shortcut_uses_the_opener_where_appimages_are_unpacked`。2026-12-02 在 WSL 里按 DroidDeck 的方式（解开的 AppImage、AppRun、没有 `APPIMAGE`）跑过：旧快捷方式打开一次就改好，换一个导入目录后还能打开，Decky 后端没有 systemd 时带起后台服务、退出或被杀后它也停。

用户反馈（rc.37）：从 Steam 大屏幕启动不了 Ludonimbus（快捷方式指着以前导入的 `/opt/appimages/user/ludonimbus-1-0-0-dev-241-amd64`；而且那里的程序不经过 AppRun，WebKit 起不来）；Decky 面板说后台服务没有安装。

1. 在 DroidDeck 里 Stop session，导入候选版，从 DroidDeck 打开一次 Ludonimbus（Steam 关着），再关掉。再打开 Steam：Ludonimbus 的图标、封面和背景图**应该**都在（rc.39 修快捷方式时丢过）。
2. 打开 Steam，从游戏库打开 Ludonimbus：**应该**能打开。〔核实〕 打不开时看 DroidDeck 的会话日志里 `ludonimbus-open` 那几行。
3. Ludonimbus 设置 › Steam 里「Decky 插件」**应该**是「有新版本」（从 rc.40 起候选版的插件带候选版的版本号），点「更新」，Stop session 后再打开 Steam。
4. 不打开 Ludonimbus，直接开快捷菜单 › Decky › Ludonimbus：**应该**列出游戏，不显示「Ludonimbus 没有运行」。〔核实〕 还是没有运行的话：按钮下面的「插件 x.y.z」是不是这个候选版；点「启动 Ludonimbus」，Steam 会弹出原因，把它和 `~/homebrew/logs/Ludonimbus` 里的日志（插件的、`background-service.log`）发我。
5. 从 Steam 启动一个在 Ludonimbus 里的游戏：面板**应该**显示它的云存档，「立即同步」能用。
6. Stop session：〔核实〕 DroidDeck 能正常结束会话，没有卡住。
7. 再导入一个别的版本、删掉旧的：从 Steam **应该**还能打开 Ludonimbus。

## T4：游戏库的页头和全屏宽度

已在浏览器预览里量过：980–2194 宽、中文和英文，「所有存档安全」出现前后按钮的位置不变。

1. 默认大小的窗口打开 Ludonimbus，看着它检查完：「所有存档安全」出现时，右边的搜索和按钮**应该**一动不动，不换行。
2. 最大化：封面**应该**一直铺到右边，`添加游戏` 和最右一列对齐。列表视图也一样。打开一个游戏：各页签的内容**应该**和操作栏右边的状态对齐。
3. 缩到最小的窗口：按钮**应该**仍在标题右边一行，胶囊只剩盾牌，悬停显示全文。
