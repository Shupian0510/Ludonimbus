# 1.1 实测清单

> 这份清单在候选版（`1.1.0-rc.N`，[release-process.md](release-process.md)）上做一遍，全部通过再发布。
> 自动测试覆盖了逻辑；这里测的是自动测试碰不到的东西：真实的 Steam、真实的云盘、真实的设备和界面。出了问题时要发的东西和 [1.0 的清单](testing-v1.0.md#开始之前)一样；标了 **〔核实〕** 的步骤，结果不管是哪种都告诉我。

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
8. Steam Deck：「安装」照旧打开终端、输一次密码（DroidDeck 的改动不影响 Deck）。
