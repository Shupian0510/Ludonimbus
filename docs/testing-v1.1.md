# 1.1 实测清单

> 这份清单在真实设备上做一遍（候选版 `1.1.0-rc.N`，[release-process.md](release-process.md)）。
> 自动测试覆盖了逻辑；这里测的是自动测试碰不到的东西：真实的 Steam、真实的界面。出了问题时要发的东西和 [1.0 的清单](testing-v1.0.md#开始之前)一样；标了 **〔核实〕** 的步骤，结果不管是哪种都告诉我。

## T1：存档在「保存的游戏」里的 Steam 游戏

自动测试：`autocloud.rs`（读 Steam 的 `remotecache.vdf`、按文件类型取文件夹、Steam 改了位置的文件夹不算）、`steam_cloud.rs` 的 `by_steams_notes`（数据库不认识 / 记的是别的版本 / 记对了三种情况）、`add_games.rs` 的 `folders_steam_auto_cloud_syncs_come_first_whatever_their_names`。2026-12-02 在开发机上对装着的 90 个 Steam 游戏比过：有 Ludusavi 数据库时 85 个和以前一样，Doloc Town、D1AL-ogue、Wallpaper Engine 变好；没有数据库时能加的从 0 个变成 56 个，每个都找到了存档。

用户反馈的是《闪之轨迹 III》（存档在 `保存的游戏\FALCOM\ed8_psv3`）。开发机上同类的游戏：Sora no Kiseki the 1st（`保存的游戏\CLE\…`）、Cairn、If On A Winter's Night, Four Travelers。

1. Steam 游戏列表里把 Sora no Kiseki the 1st 设成「备份」：**应该**直接加上，不提示「请先指定存档位置」；游戏页「文件」列出 `保存的游戏\CLE\Sora_no_Kiseki_the_1st\savedata` 里的存档（Ludusavi 数据库记对了这个游戏，所以还是按数据库找的）。
2. 立即备份：云端多一个版本，文件和第 1 步一样。
3. 这个游戏「设置」里的「查找存档…」，或者手动添加一个 Steam 游戏时打开找存档向导：第一个**应该**是「Steam 云在同步这里的存档（应用 …）」，标着「很可能」，文件数是存档的个数。
4. 〔核实〕 有《闪之轨迹 III》的话（或者请反馈的用户）：在 Steam 游戏列表里设成「备份」，游戏页的文件**应该**是 `ed8_psv3` 里的存档；把 `%APPDATA%\Ludonimbus\logs\steamcloud.log` 最后几行发我（看它按 Ludusavi 还是按 Steam 的记录找的）。
5. 〔核实〕 用户以前已经加过、一直没找到存档的：游戏页「设置」→「不再管理」，再在 Steam 游戏列表里设成「备份」，**应该**找到存档。
