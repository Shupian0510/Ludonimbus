# 1.1.1 实测清单

> 这份清单在真实设备上做一遍（候选版 `1.1.1-rc.N`，[release-process.md](release-process.md)）。
> 自动测试覆盖了逻辑；这里测的是自动测试碰不到的东西：真实的 Steam Deck 和游戏模式。出了问题时要发的东西和 [1.0 的清单](testing-v1.0.md#开始之前)一样；标了 **〔核实〕** 的步骤，结果不管是哪种都告诉我。

## T1：游戏模式里读得到保存的密码

用户报告（坚果云）：Steam Deck 游戏模式的 Decky 面板写着「离线」和「找不到保存的 WebDAV 密码，请在设置里重新连接」，重新输入密码，同步一两次又是这样。原因：桌面模式里有 KWallet，密码存进了 KWallet，`credentials.json` 里的那一份随即删掉；游戏模式里没有 KWallet，也没有别的 Secret Service（SteamOS 3.8 没有能按需启动 `org.freedesktop.secrets` 的服务文件），后台服务和启动包装器读不到。Google Drive、S3、Xbox、Epic 的登录也一样。现在有游戏模式的系统（SteamOS、Bazzite、ChimeraOS 等）都存进 `~/.config/Ludonimbus/credentials.json`（权限 0600，只有自己能读），KWallet 里旧版本存的，在 KWallet 开着时第一次读到就搬过去。Windows 和普通 Linux 桌面不变。

自动测试：`credstore.rs`（`a_password_saved_on_the_desktop_is_there_in_game_mode`、`what_kwallet_kept_from_older_versions_moves_into_the_file`、`a_new_password_leaves_no_old_one_in_kwallet`、`a_desktop_keeps_its_secrets_in_the_secret_service`、`forgetting_takes_both_copies_away`、`systems_with_game_mode`）。2026-12-04 在 SteamOS 3.8.14 虚拟机里用命令行版和本地 WebDAV 服务器试过：开着 KWallet（`ksecretd`）连接，再关掉它读，改之前就是用户看到的那句，改之后读得到；1.1.0 存进 KWallet 的，新版在 KWallet 开着时读一次，之后没有 KWallet 也读得到。虚拟机进不了真的游戏模式，没有在 Deck 上试过。

1. 先确认能重现：1.1.0 的 Deck，桌面模式里连好坚果云（或任意 WebDAV），切到游戏模式。Decky 面板**应该**像用户的截图一样，提示找不到保存的 WebDAV 密码。
2. 回桌面模式更新到 1.1.1，打开一次 Ludonimbus。Konsole 里 `ls -l ~/.config/Ludonimbus/credentials.json`：**应该**是 `-rw-------`，里面有 `Ludonimbus/webdav:…` 一项。
3. 切到游戏模式：面板**不应该**再提示密码，「立即同步」能用；玩一个游戏再退出，**应该**上传。睡眠、唤醒以后再同步一次，还是好的。
4. 桌面模式里断开坚果云再连上：`secret-tool search --all service Ludonimbus` **不应该**再列出这个账号（或者在「KDE 钱包管理器」里看），游戏模式照常。
5. Google Drive（如果用）：在桌面模式里登录的，游戏模式里**不应该**说登录已失效。
6. 〔核实〕 只在游戏模式里更新的：1.1.0 在桌面模式里连好，在游戏模式的大屏幕里更新到 1.1.1，一直不进桌面模式。**应该**还会提示一次找不到密码，重新连接一次以后就不再提示。
