# 1.0.2 实测清单

> 这份清单在真实设备上做一遍（候选版 `1.0.2-rc.N`，[release-process.md](../release-process.md)）。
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

## T5：从 Steam 下载的游戏、从 Decky 加入

自动测试：`local_api.rs` 的 `endpoints`（加入 Steam 装的游戏和快捷方式、认不出存档、Steam 的工具和商店客户端不能加）、`steam_shortcuts.rs`（哪些是工具、同一个游戏在两个库里）、`stores/droiddeck.rs`、`paths.rs` 的 `drives_of_linux_and_steamos`、`headless.rs` 的 `follows_games_played_without_the_wrapper`。DroidDeck 的路径按它的源码和 2026-12-02 的会话日志核对：Steam 在 `/root/.local/share/Steam`（当时一个库、35 个应用），另加的库在 `/mnt/droiddeck-lib/<编号>`，存储卡 `/mnt/droiddeck-sd`，商店的游戏在 `/root/Games/Stores` 和 `/mnt/droiddeck-stores`，x86-64 的 Steam 在 `/root/.droiddeck-x64`。

用户反馈（rc.40）：「添加游戏」里没有从 Steam 下载的游戏；Decky 面板对不在库里的游戏只会说去桌面模式加。

1. 大屏幕「添加游戏」：**应该**有「Steam 安装的游戏」，列出装着的游戏，没有 Proton、Steam Linux Runtime、Steamworks Common Redistributables、FEX；**不应该**有「Epic Games Launcher」。〔核实〕 数目和 Steam 里「已安装」的对不对。
2. 勾几个（或按 X 全选）按 Y：**应该**加入游戏库；认不出存档的留在「需要指定存档位置」里，按 A 能找。
3. 游戏库里打开其中一个玩过的：**应该**有存档文件，「立即备份」能用。
4. Decky 面板：启动一个不在库里的 Steam 游戏，**应该**有「加入 Ludonimbus」；按了以后**应该**变成它的云存档状态。〔核实〕 没有启动游戏、只打开它在 Steam 里的页面时，面板是不是这个游戏（不是的话也告诉我）。
5. 接着玩一会儿、存一次档再退出，等半分钟：面板**应该**显示「已备份」，云端多一个版本，来自这台设备。〔核实〕 从头到尾没有打开过 Ludonimbus。
6. 玩到一半直接 Stop session，再打开 Steam：几分钟内**应该**补上那一次备份。
7. 非 Steam 的快捷方式（DroidDeck 加的游戏）同样试一次第 4、5 步。
8. 设置 › Steam 打开「新装的 Steam 游戏自动备份」，在 Steam 里装一个小游戏：十分钟左右**应该**自己出现在游戏库里。
9. 从启动器打开的游戏，或者程序名和游戏不一样的：退出后**应该**照样备份，退出后几秒面板就不再显示「正在玩」。〔核实〕 `~/.config/Ludonimbus/logs/steamplugin.log` 里启动和退出时有 `Steam runs [编号]`；没有的话把这个文件发我。

## T6：安装版模拟器的程序和游戏文件

自动测试：`emulator_locate.rs`（装在一起的 32 位和 64 位程序取 64 位、扫描带上游戏文件、只有存档的游戏补上程序和游戏文件、游戏文件移动后找回且保留其他启动参数、存档不在那里的模拟器不算），`emugames.rs` 的 `playstation_and_retroarch`（`ppsspp.ini` 里的文件夹，整个盘和用户文件夹不搜）。开发机上用真实的 PPSSPP（`C:\Program Files\PPSSPP`）和复制出来的库跑过：找到 `PPSSPPWindows64.exe` 和 Peace Walker 的 ISO，存档仍是 54 个文件。

用户反馈（1.0.1）：PPSSPP 的 Peace Walker 只认到存档，「自动查找」找不到游戏。

1. 打开已经在库里的 METAL GEAR SOLID PEACE WALKER，点「自动查找」：确认框**应该**列出 `PPSSPPWindows64.exe` 和那个 ISO；点「使用这个位置」后**应该**没有「还没有设置游戏位置」，「加入 Steam…」能点。
2. 加入 Steam，从 Steam 启动：**应该**直接进游戏，退出后上传存档。
3. 「本机文件」**应该**还是 `文档\PPSSPP\PSP\SAVEDATA` 里原来那些。
4. 把 ISO 换个文件夹（PPSSPP 里打开一次），回到游戏页点「自动查找」：**应该**说找到了游戏文件，用了以后能启动。
5. 「添加游戏 › 模拟器」：**应该**有带图标的 PPSSPP，不用选程序。

## T7：Steam 开着时打开启动前同步

自动测试：`steam.rs` 的 `a_shortcut_goes_through_the_wrapper_while_steam_runs`、`steam_cloud.rs` 的 `chosen_inside_steam`、`steam_plugin.rs`（`steam-sync`、别的程序经接口问插件）。2026-12-02 在 WSL 里用真实的后台服务和模拟的插件跑过：快捷方式在玩的时候加入并打开同步，启动选项里原来的 `MANGOHUD=1` 还在，关掉后恢复原样；Steam 游戏在玩的时候选同步，退出后等 Steam 云同步完才关掉 Steam 云、写启动选项。没有真的 Steam。

1. Decky 面板，启动一个不在库里的**非 Steam** 游戏（DroidDeck 加的就行）：按「加入 Ludonimbus」**应该**问「同步」还是「只备份」，选「同步」。〔核实〕 Steam 里这个游戏的属性 › 启动选项**应该**变成 `"…/ludonimbus-run" --game … -- %command%`，原来有的选项还在。
2. 退出，再从 Steam 启动：**应该**能正常启动，启动前有 Ludonimbus 的同步（在电脑上先玩一下同一个游戏，这里**应该**取到新的进度）；退出后上传。
3. Stop session 再打开 Steam：启动选项**应该**还在（DroidDeck 会话开始时会重写它加的快捷方式）。
4. 启动一个有 Steam 云的 **Steam** 游戏：加入时选「同步」，面板**应该**显示「退出游戏后改成同步」；退出后一分钟左右**应该**变成已同步，〔核实〕 Steam 里这个游戏的 Steam 云关了、启动选项走 Ludonimbus，再启动正常。
5. 已经在库里、没打开同步的非 Steam 游戏：面板**应该**有「启动前也同步」，按一下**应该**成功，不关 Steam。
6. 从 Steam 打开 Ludonimbus 大屏幕，游戏页 X › 「Steam 自动同步」关、再开；添加一个游戏并加入 Steam：**应该**都不提示关闭 Steam。〔核实〕 新加的快捷方式能启动（Windows 游戏要有 Proton）。

## T8：移除 Switch 不再让其他设备退出 Google

自动测试：`nxlan.rs` 的 `a_switchs_google_sign_in_is_forgotten_here`（关掉直连、移除 Switch 时只删这台电脑上那一份）。用户反馈（1.0.1）：Google Drive 总是被挤掉。原因是移除 Switch 或关掉直连时找 Google 撤销了它的令牌，Google 会连带撤销所有设备的。

1. 电脑和另一台设备（掌机或另一台电脑）都用同一个 Google 账号连好，给 Switch 打开「直连云盘」，在浏览器里登录，Switch 连一次电脑。
2. 在电脑上关掉这台 Switch 的「直连云盘」，**等一个多小时**（手里的访问令牌一小时内照样能用），或者退出两台设备上的 Ludonimbus 再打开：两台**都应该**还能同步，没有「Google 登录已失效」。
3. Switch 连一次电脑（「同步方式」是「自动」）：Switch 的设置里「直连云盘」**应该**是关着的。
4. 要比 0.3.0 新的 Switch 客户端（[Ludonimbus-NX#9](https://github.com/Shupian0510/Ludonimbus-NX/pull/9)）：再打开直连（浏览器会再登录一次），Switch 连上一次，「同步方式」选「只用直连云盘」。退出电脑上的 Ludonimbus，Switch 选「重新连接」：**应该**照样直连云盘，多等不到两秒。打开电脑上的 Ludonimbus，关掉这台 Switch 的直连，Switch 再选「重新连接」：**应该**连不上云盘，提示先在电脑上打开直连。
5. 再打开直连（浏览器会再登录一次），然后移除这台 Switch，重新打开两台设备上的 Ludonimbus：**应该**都还能同步。

## T9：玩的时候上传、睡眠前上传

自动测试：`sync_playing.rs`（两台设备：玩的时候上传、只读只加、断网不排队、云端更新时不动、一局只留最后一份、Steam 云的游戏、0.6 的云盘等退出）、`checkpoints.rs` 和 `sync/playing.rs`（什么时候传）、`v2_retention.rs`、`local_api.rs`（`checkpoint`、`sleep`）、`handheld_catchup.rs` 和 `played.rs`（睡眠不算游戏时间）。2026-12-02 在 WSL 里用真实的后台服务和包装器跑过：游戏开着 88 秒后自己上传了一份；「立即备份」和睡眠前各一份；退出后只剩最后一份；把后台服务、包装器和游戏一起冻住 45 秒（DroidDeck 睡眠就是这样），游戏时间少记了这 41 秒。没有真的睡眠，也没有真的 Steam。

1. 玩一个在库里的游戏，存一次档，等两分钟左右：Decky 面板的「上次同步」**应该**变成刚才；电脑上这个游戏的「存档」里**应该**多一份来源是「玩的时候」的。
2. 玩的时候面板上**应该**是「立即备份」，存档后按一下**应该**提示「已上传现在的存档」，马上再按**应该**提示「存档没有新的改动」。游戏不受影响。
3. 存档后马上按电源键睡眠（DroidDeck：锁屏），〔核实〕 几秒后电脑上看到这一份（DroidDeck 没有睡眠前那一次，等平时的上传）。在电脑上启动同一个游戏**应该**先取到它。
4. 电脑上没玩：唤醒后退出游戏，**应该**正常同步，来源「玩的时候」的只剩最后一份或没有了。
5. 电脑上玩过并存了档：唤醒后在 Deck 上接着玩、存档、退出，**应该**出现冲突让你选，两份都在。
6. 游戏开着睡眠 10 分钟以上，唤醒后退出：这一局的游戏时间**应该**不含睡眠的时间。
7. 大屏幕 设置 ›「玩的时候也备份」关掉：之后**不应该**再有「玩的时候」的存档，「立即备份」照样能用。

## T10：设置丢了以后找回游戏库

自动测试：`config_lost.rs`（设置不见、坏了、被清空时恢复；测试程序不碰真实的数据文件夹）、`cloud_import.rs`（一起导入、一步步报进度、本机另有进度的不动、一个没完成不影响别的；走 Ludonimbus 的快捷方式按原来的游戏加回来；Switch 的卡接到 Ryujinx 上；不占别的平台那个版本的 key）、`wrapped.rs`、`ranprograms.rs`、`discover.rs` 和 `logos.rs` 的单元测试。2026-12-02 用开发机上真实数据的只读副本跑过扫描和匹配（游戏库清空）：云端 23 个游戏里，装在这台电脑上的 15 个全部对上（时之笛、Ryujinx 的怪物猎人 GU 和旷野之息、Cemu 的旷野之息都在），两个同名的 Denshattack! 分别对到 Steam 版和 Xbox 版；其余 8 个只在 Switch 上玩过。没有真的导入。

用户反馈（1.0.1）：Google 账号像是退出了，重新登录后游戏库空了。恢复时没找到时之笛和 Ryujinx 的游戏，没有进度，模拟器没有图标。原因：开发时的测试程序把真实的 `config.json` 换成了默认的一份（#218 修好）。

1. 在恢复过的那台电脑上装 1.0.2 打开：游戏库顶部**应该**提示还有云端已有存档的游戏，点「导入…」：**应该**有时之笛、怪物猎人 GU（Ryujinx）、旷野之息（Ryujinx）、旷野之息（Cemu）、DAVE THE DIVER。〔核实〕 有没有不该出现的。
2. 点「导入 N 个」：它们**应该**马上出现在游戏库里，对话框里每个写着走到哪一步、下载了多少。点「在后台继续」：顶部那一行和侧栏**应该**显示 n / N，「查看」能再打开；做完**应该**有一条提示。
3. 从 Steam 原来的快捷方式启动时之笛、怪物猎人 GU：**应该**直接进游戏，退出后上传。游戏页的「Steam 自动同步」**应该**是开着的，Steam 里**不应该**多出第二个快捷方式。
4. 旷野之息（Ryujinx）：存档**应该**接着 Switch 那张卡；Switch 上再玩一次，电脑**应该**能取到。
5. 上次恢复过的火焰纹章、Doom Eternal、Alan Wake 2、Gears of War、Bloodborne：游戏页**应该**显示已加入 Steam，关掉再打开「Steam 自动同步」，从 Steam 启动正常。
6. 「添加游戏 › 模拟器游戏」：Eden、PPSSPP、Ryujinx、Cemu、Dolphin、shadPS4 **应该**有自己的图标和程序，没有「没找到程序」；Eden 里的 Stardew Valley **应该**就叫这个名字，游戏文件是本体（`…8000` 的 `.nsp`），不是 `[UPD]`。
7. 游戏时间：火焰纹章、Denshattack!、怪物猎人 GU 的总时间**应该**和设置丢掉以前差不多，不是两倍；点时间看明细，**不应该**同时有「PC」和「DESKTOP-…」两份。
8. 退出 Ludonimbus，把 `%APPDATA%\Ludonimbus\config.json` 改名（别删），再打开：**应该**和原来一样，不用重新登录，游戏都在。试完删掉改名的那一份就行。
9. 换一台电脑（或另一个 Windows 账户）第一次连上云盘：引导里勾好游戏，「从云端恢复进度」**应该**马上开始、每个有进度，「在后台继续」能到下一步。

## T11：在 Steam 里提示

自动测试：`news.rs`（两台设备：开着的游戏只看不写、不自己取的只检查、联网自动同步取回、冲突、Steam 云的游戏不说、断网再试）、`notices.rs`（冲突说一次、没传上去、没有网络不说）、`local_api.rs`（随 `poll` 取走）。2026-12-02 在 WSL 里用真实的后台服务和模拟的插件跑过：游戏开着时另一台设备上传，一分钟内有提示；后台服务和游戏冻住 41 秒、另一台又上传，醒来 10 秒后有提示，同一份不再说；两边都存了档，退出后说一次要选；云盘连不上时玩一局，退出后约 5 分钟说还没传上去，带原因。插件自己的部分（每条只显示一次、新旧两种睡眠接口）用 Node 跑过。没有真的 Steam 通知。

1. 在 Deck 上开着一个游戏，电脑上取到它的最新存档、玩一下再退出：几分钟内 Deck 上**应该**弹一条 Steam 通知，说电脑上有更新的进度；点一下**应该**打开快捷菜单的 Decky 页。
2. 再来一次，这次先让 Deck 睡眠再在电脑上玩：唤醒后一分钟左右**应该**有通知。照它说的退出再启动，**应该**取到电脑上的进度。
3. 两边都玩过、都存了档：在 Deck 上退出后**应该**有一条（包装器的全屏提示，或者 Steam 通知），不会两条都弹；同一个冲突重新打开 Steam **不应该**再说。
4. 云盘连不上时（例如 WebDAV 服务器关掉、Deck 有网络）玩一局：退出 4 分钟后**应该**有一条说还没传上去；连上以后自动传，**不应该**再说。
5. 平时正常玩、上传：**不应该**有任何通知。
6. 大屏幕 设置 ›「云端有更新时通知」关掉：1、2 **不应该**再弹，3、4 照旧。
7. 一个打开了「联网自动同步」的游戏：电脑上玩过以后，在游戏模式里等几分钟（游戏没开着），Deck 的存档**应该**已经是新的，没有通知。

## T12：认错版本（Denshattack!）

自动测试：`other_version.rs`（一张卡上的 Steam 版和 Xbox 版：各是哪个平台的、一个程序一个条目、连错的条目不上传不写入、1.0 误传的那一份不算数、Steam 版下一次上传盖过它、第三台电脑各拿各的）、`otherversion.rs` 和 `discover.rs` 的单元测试。匹配用开发机真实数据的只读副本跑过：有每条线的平台时，设备名单是错的也能对上；什么都没有时不配，15 个照旧。

原因（1.0.1）：两个版本合成一张卡以后，这台电脑只知道「这张卡有 Steam 的和 Xbox 的」，不知道哪个是哪个；匹配只看名字，扫描里 Steam 装的游戏又不列，两个都配成了 Xbox 版；同步只和上次那一份比，不看是哪个平台的，Xbox 的存档就传到了 Steam 版的线上。

1. 装 1.0.2 打开，等一次检查：两个「Denshattack!」里连错的那个（`denshattack-2`）**应该**是「出错」，游戏页上面说云端是 Steam 版的、这里是 Xbox 版的。点「同步」**应该**被拒绝，云端不多一份。
2. 对它「不再管理」，再从游戏库顶部（或灰色卡片）导入：**应该**是 Steam 版，不是 Xbox 版。
3. Steam 版的「存档」里 12 月 2 日 18:13 那一份（Xbox）还在；状态**应该**是已同步，不提示云端有更新。对它点「恢复」**应该**被拒绝，说是 Xbox 版的存档。
4. 从 Steam 玩一次再退出：**应该**多一份 Steam 的，排在最新。Xbox 版的存档、游戏时间**不应该**变。
5. 在 Steam 版的设置里把程序换成 Xbox 版的：**应该**被拒绝，说哪个游戏在用。
6. 另一台装着 Xbox 版和 Steam 版的电脑（没有就跳过）第一次导入：**应该**各配各的。
