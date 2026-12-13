# 1.1.1 实测清单

> 这份清单在真实设备上做一遍（候选版 `1.1.1-rc.N`，[release-process.md](../release-process.md)）。
> 自动测试覆盖了逻辑；这里测的是自动测试碰不到的东西：真实的 Steam Deck 和游戏模式、真实网络里的证书、真实的 InfiniCloud 账号。出了问题时要发的东西和 [1.0 的清单](testing-v1.0.md#开始之前)一样；标了 **〔核实〕** 的步骤，结果不管是哪种都告诉我。

## T1：游戏模式里读得到保存的密码

用户报告（坚果云）：Steam Deck 游戏模式的 Decky 面板写着「离线」和「找不到保存的 WebDAV 密码，请在设置里重新连接」，重新输入密码，同步一两次又是这样。原因：桌面模式里有 KWallet，密码存进了 KWallet，`credentials.json` 里的那一份随即删掉；游戏模式里没有 KWallet，也没有别的 Secret Service（SteamOS 3.8 没有能按需启动 `org.freedesktop.secrets` 的服务文件），后台服务和启动包装器读不到。Google Drive、S3、Xbox、Epic 的登录也一样。现在有游戏模式的系统（SteamOS、Bazzite、ChimeraOS 等）都存进 `~/.config/Ludonimbus/credentials.json`（权限 0600，只有自己能读），KWallet 里旧版本存的，在 KWallet 开着时第一次读到就搬过去。Windows 和普通 Linux 桌面不变。

自动测试：`credstore.rs`（`a_password_saved_on_the_desktop_is_there_in_game_mode`、`what_kwallet_kept_from_older_versions_moves_into_the_file`、`a_new_password_leaves_no_old_one_in_kwallet`、`a_desktop_keeps_its_secrets_in_the_secret_service`、`forgetting_takes_both_copies_away`、`systems_with_game_mode`）。2026-12-04 在 SteamOS 3.8.14 虚拟机里用命令行版和本地 WebDAV 服务器试过：开着 KWallet（`ksecretd`）连接，再关掉它读，改之前就是用户看到的那句，改之后读得到；1.1.0 存进 KWallet 的，新版在 KWallet 开着时读一次，之后没有 KWallet 也读得到。虚拟机进不了真的游戏模式，没有在 Deck 上试过。

1. 先确认能重现：1.1.0 的 Deck，桌面模式里连好坚果云（或任意 WebDAV），切到游戏模式。Decky 面板**应该**像用户的截图一样，提示找不到保存的 WebDAV 密码。
2. 回桌面模式更新到 1.1.1，打开一次 Ludonimbus。Konsole 里 `ls -l ~/.config/Ludonimbus/credentials.json`：**应该**是 `-rw-------`，里面有 `Ludonimbus/webdav:…` 一项。
3. 切到游戏模式：面板**不应该**再提示密码，「立即同步」能用；玩一个游戏再退出，**应该**上传。睡眠、唤醒以后再同步一次，还是好的。
4. 桌面模式里断开坚果云再连上：`secret-tool search --all service Ludonimbus` **不应该**再列出这个账号（或者在「KDE 钱包管理器」里看），游戏模式照常。
5. Google Drive（如果用）：在桌面模式里登录的，游戏模式里**不应该**说登录已失效。
6. 〔核实〕 只在游戏模式里更新的：1.1.0 在桌面模式里连好，在游戏模式的大屏幕里更新到 1.1.1，一直不进桌面模式。**应该**还会提示一次找不到密码，重新连接一次以后就不再提示。

## T2：开着 GitHub 加速器也取得到 Millennium

用户报告（#245）：「无法获取 Millennium 的最新版本：… invalid peer certificate: UnknownIssuer」。那台电脑上有程序（Watt Toolkit 之类的 GitHub 加速器，或会扫描 HTTPS 的杀毒软件）把 GitHub 的证书换成自己根证书签的，根证书装在 Windows 的证书库里；浏览器认这个库，Ludonimbus 的请求只认编译进去的 Mozilla 根证书。现在所有请求两样都认；谁都不担保的证书照旧拒绝，Millennium 和 OpenList 的下载会用看得懂的话说出来。

自动测试：`crates/core/tests/system_certificates.rs`（用自己根证书的服务器：根证书在库里能连，不在库里拒绝，运行中装进库里下一次就能连）。Windows 上用真实的证书库取过、下载并校验过 Millennium；badssl 的不受信任根证书、自签名、过期的主机都拒绝。没有在装了真加速器的电脑上试过。

1. 平常的电脑和 Deck：云同步、封面、规则更新照常，**不应该**出现证书错误（T1 的同步也算）。
2. 〔核实〕 有 GitHub 加速器的电脑，开着加速 GitHub：设置里「安装 Millennium 和 Ludonimbus 插件」点「下载并安装」（或 Millennium 需要更新时更新），**应该**下载并装好，不再报 UnknownIssuer。

## T3：InfiniCloud 同步得了

用户报告（#248）：InfiniCloud（原 TeraCLOUD）连接测试通过，同步时却报「WebDAV 服务器拒绝了操作（403），请检查账号是否有这个文件夹的读写权限」。往还没有的文件夹里放文件，InfiniCloud 回答 403（标准是 409，别的服务器回 404 或 409），被当成了没有权限。现在 403 时先看文件夹在不在：不在就建好再传一次，在就照旧报 403。

自动测试：`crates/core/tests/store_http.rs`（像 InfiniCloud 那样回答的替身服务器；改之前报的正是用户看到的那句）。没有用真的 InfiniCloud 账号试过。

1. 〔核实〕 有 InfiniCloud 账号的话：用 WebDAV 连上（连接测试通过），同步一个游戏：**应该**上传成功，InfiniCloud 的网页里**应该**看得到这个游戏的文件夹。
2. 坚果云（T1 在用）照常同步。
