# 开发说明 / Development

## 从源码构建

需要：Rust（stable，MSVC）、Node.js 20+、Visual Studio C++ 生成工具、WebView2（Windows 10/11 自带）。

```powershell
# 1. 准备随应用分发的文件：启动包装器、Ludusavi 官方发布版、Steam 插件
./scripts/prepare-sidecars.ps1

# 2. 开发模式运行
cd app
npm install
npm run tauri dev

# 3. 打包安装程序（NSIS）。Google OAuth 客户端从 secrets.local.env 或环境变量读取
cd ..
./scripts/build-release.ps1
```

只调界面时可以在 `app/` 里 `npm run dev`，直接在浏览器里打开，会使用模拟数据（`app/src/mock.ts`）。

**品牌文件**：Logo（16 × 16 像素云）和所有图标、托盘图、网站的 favicon、Steam 里 Ludonimbus 自己的封面 / 背景 / Logo 都由 `node scripts/brand-assets.mjs` 生成，不需要别的依赖；改 Logo 只改这个脚本再运行一次，生成的文件一起提交。

只改 Steam 插件时运行 `./scripts/build-plugin.ps1`。插件源码在 `plugin-millennium/`，用 Millennium 官方的 starlight 工具打包成 `.star`，说明见 [steam-plugin.md](steam-plugin.md)。

### 界面和 Rust 之间的类型

命令的参数和返回值、事件的内容，在 TypeScript 里的类型是用 [ts-rs](https://github.com/Aleph-Alpha/ts-rs) 从 Rust 的类型生成的：`app/src/bindings/`，一个类型一个文件，加一个汇总的 `index.ts`，都提交进仓库。`app/src/api.ts`、`achievementsApi.ts`、`gameBackupApi.ts` 从这里导入并按界面用惯的名字导出，模拟数据（`mock.ts` 等）也按这些类型检查；不要再手写一份。

```powershell
cargo test -p ludonimbus-app export_bindings   # 重新生成；和其他桌面应用测试一样，要先有 sidecar 和 app/dist
```

- 改了这些 Rust 类型（加字段、改名、改 serde 属性）之后运行一次，把 `app/src/bindings/` 的变化一起提交。CI（Windows 的 `test`）会重新生成，有差别或多出文件就失败。
- 新命令用到新的类型时：在类型上加 `#[derive(TS)]`（和 `Serialize` 并列；它里面用到的类型也要加），再在 [`app/src-tauri/src/bindings.rs`](../app/src-tauri/src/bindings.rs) 的 `roots` 里加一行。里面的类型会自动带上。
- 名字：默认和 Rust 一样。重名（两个 `Candidate`）或界面一直用另一个名字时，用 `#[ts(rename = "…")]`；两个类型生成到同一个文件时，这个测试会失败。
- 对应规则跟着 serde：`rename_all`、`tag`、`flatten`、`skip` 照搬；`u64` / `i64` 是 `number`（JSON 里本来就是 JavaScript 的数），`DateTime` 和 `PathBuf` 是 `string`。
- `skip_serializing_if` 的字段只有同时有 `#[serde(default)]` 时才自动成为可选（`name?:`）；没有的话，`Option` 加 `#[ts(optional)]`，`Vec` / `String` 等加 `#[ts(as = "Option<_>", optional)]`。只当参数用、缺了就不改的结构（`GamePatch` 等）在结构上加 `#[ts(optional_fields)]`。
- Rust 里不精确的地方写明：`serde_json::Value` 用 `#[ts(type = "unknown")]` 或 `#[ts(as = "…")]`（存成 JSON 的 `StatusReport`），只有几个固定值的 `&'static str` / `String` 用 `#[ts(type = r#""a" | "b""#)]`。
- 用 `json!` 拼的事件内容（`openlist-progress`、`game-backup-progress`）没有 Rust 类型，类型写在监听它的组件里。
- 构建 core 时 ts-rs 会提示 `failed to parse serde attribute`：`other`（`Trigger` 的 `#[serde(other)]`）和 `deserialize_with`（`SnapshotMeta::scanned`）只管读取，可以不管。

### Linux（WSL2）

Steam Deck 版的基础（[plan-phase5.md](archive/plan-phase5.md)）。在 WSL2 的 Ubuntu 24.04 里直接用 Windows 这边的源码文件夹，编译输出放在 Linux 自己的磁盘上（快得多，也不和 Windows 的 `target/` 混在一起）：

```bash
# 一次性：编译工具和桌面应用要的系统库（sudo 要密码时，可以在 Windows 里用 wsl -u root 运行这一行）
sudo apt-get install -y build-essential pkg-config file rustup libssl-dev libdbus-1-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libsoup-3.0-dev
rustup default stable

cd /mnt/c/Users/<你>/…/Ludonimbus
export CARGO_TARGET_DIR=$HOME/target/ludonimbus
cargo test --workspace --exclude ludonimbus-app
scripts/prepare-sidecars.sh            # 启动包装器 + Ludusavi 官方 Linux 版（校验 SHA-256）；只想编译时加 --stand-ins
cargo build -p ludonimbus-app          # 前端用 Windows 这边 npm run build 生成的 app/dist
```

CI 的 `linux` 任务（ubuntu-24.04）跑同样的测试，并检查桌面应用能编译。`linux-build`（每次合并进 dev）用 [`linux-package.yml`](../.github/workflows/linux-package.yml) 打出 AppImage 和 Decky 插件，做法和下面相同：

```bash
scripts/build-decky.sh                              # Decky 插件 → app/src-tauri/plugin/Ludonimbus-decky.zip（应用带着它）
scripts/prepare-sidecars.sh --release
cargo build --release -p ludonimbus-agent          # Flatpak 用的后台服务
(cd app && npx tauri build --bundles appimage)      # 要 libfuse2；容器里设 APPIMAGE_EXTRACT_AND_RUN=1
# 发布的只有 AppImage（打开就自己安装，见下面）；CI 产物另有 tar 包 = AppImage + ludonimbus-run + ludonimbus-agent + scripts/install-linux.sh，给 Flatpak 任务用
```

`linux-package.yml` 的 `arch` 输入选 x86_64 或 aarch64：aarch64 在 GitHub 的 ARM 机器（`ubuntu-22.04-arm`）上编，Ludusavi 没有 ARM 版，在那里用 `cargo install` 从源码编（版本同 `prepare-sidecars.sh` 的 `LUDUSAVI_VERSION`），再用 `--ludusavi` 交给 `prepare-sidecars.sh`。CI 每次合并进 dev 两种都打（`linux-build`、`linux-build-arm`），发布时 `release.yml` 把两个 AppImage 单独放进 Release，有更新签名私钥时签好，并写进 `latest.json` 的 `linux-x86_64` / `linux-aarch64-v2`，Linux 版因此能在应用里更新；ARM 另有一个给旧版更新用的文件（见下面「旧版在 ARM 上更新」）。Linux 版的资源比 Windows 多一个 Decky 插件（`tauri.linux.conf.json`）；`prepare-sidecars.sh --stand-ins` 给编译检查放一个空文件，应用认出它是空的就不显示「Decky 插件」那一行。

**AppImage 自己安装**（[`core::selfinstall`](../crates/core/src/selfinstall.rs)）：桌面应用和大屏幕一启动（启动包装器的提问、`--agent` 不算），在别处打开的 AppImage 把自己复制到 `~/.local/share/ludonimbus/Ludonimbus.AppImage`（和 `install-linux.sh` 同一个位置，先复制到旁边再改名），在旁边的 `version` 里记下版本，从那里重新启动自己（带 `LUDONIMBUS_JUST_INSTALLED`，新的那个开启后台服务并提示已安装），然后退出；那里已经有同样新或更新的版本时直接启动它。从装好的位置启动时写应用菜单项和图标（`~/.local/share/applications/ludonimbus.desktop`，内容一样就不写）。DroidDeck（它自己管导入的 AppImage）、Flatpak 不做。被另一份启动的（`LUDONIMBUS_HANDED_OVER`）不会再转手，两份不会互相启动。Ludonimbus 自己的 Steam 快捷方式还指向下载的那个文件时，Steam 关着的时候改指向装好的这一个（`handheld::own_shortcut_stale`），设置和引导里显示「需要重新添加」。`<AppImage> --uninstall` 移除后台服务、菜单项、图标、`<data>/bin`、开机启动、程序本身（Steam 关着时也移除 Steam 里的 Ludonimbus），设置和同步记录留着。

`<AppImage> --install` 不开窗口做同样的事（`selfinstall::install_without_window`），Decky 面板的「下载并安装」用它：复制自己，再由装好的那一个写应用菜单项、放好启动包装器、装上并启动后台服务（有 systemd 时）。`--lang zh-CN` / `--lang en` 是还没用过的设备的界面语言，面板传的是 Steam 的语言（SteamOS 自己一直是英文）；已经用过的设备不改。退出码 0 是装好了，否则 stderr 的最后一行是原因。

**在应用里更新**（[`updater.rs`](../app/src-tauri/src/updater.rs)）：Windows 运行安装包；Linux 替换装好的 AppImage，重启后台服务。换之前把旧版本号写进 `<data>/updating`，新版本第一次启动时读了就删（`updated_from`，给界面的是 `LaunchInfo.updated`）：窗口照常打开（就算是开机启动的也不缩在托盘里），说更新到哪一版，Decky 不用终端就能收插件时把带着的插件也装进去（[`updates.ts`](../app/src/components/updates.ts) 的 `afterUpdate`）。自己更新不了的（Flatpak）由 `UpdateInfo.byHand` 写怎么办。

DroidDeck 里没有 AppImage 文件可换：它导入时把 AppImage 解开放在 `/opt/appimages/user/<id>/app`，从那里的 `AppRun` 启动，没有 FUSE，也不设 `APPIMAGE`。安卓不许在应用的数据文件夹里建硬链接，所以 AppImage 里不能有硬链接的文件（打包时检查，`linux-package.yml`）。[`core::droiddeck`](../crates/core/src/droiddeck.rs) 照 DroidDeck 自己的列表那样换：验过签名的 AppImage 在旁边的 `.ludonimbus-update` 里解开，再和 `app` 换名字（没解完、空间不够时旧的原样留着），并改好它的列表记着的版本（`github-tag`、`github-asset`）。然后应用在**同一个进程**里 `exec` 新的 `AppRun`（`RunEvent::Exit` 里的 `go_on`）：它一结束，DroidDeck 就结束会话，Steam 就当它退出了。Decky 插件运行的后台服务发现自己的程序被换掉以后（`droiddeck::Own`，从 DroidDeck 的列表更新的也算），没在做事时同样 `exec` 新的。

从 Steam 打开的，退出一秒后还要结束 DroidDeck 的启动脚本 `droiddeck-appimage-run`（`droiddeck::end_starter`）：它收拾完以后等到应用的文件夹里没有程序在运行才结束，而后台服务和 Steam 一起一直开着，Steam 就会一直显示 Ludonimbus 正在运行，脚本也每两秒把所有进程看一遍。从 DroidDeck 的列表打开的不用管：那时没有后台服务，脚本自己会结束。

DroidDeck 0.8 起不用 proot：Linux 里的程序直接跑在安卓的内核上，它预先加载的库在程序调用 C 库时翻译路径。C 库自己内部走的路它翻译不到，Rust 的 `Command` 设了 `current_dir` 就是这样（`posix_spawn` 一次做完换文件夹和启动），会说 `No such file or directory`。所以在某个文件夹里启动程序一律用 `paths::start_in`，clippy 不许直接用 `current_dir`（写在 `crates/clippy.toml` 和 `app/src-tauri/clippy.toml` 里，clippy 只读离得最近的那一份）。

Go 程序不经过 C 库，自己直接找内核，那个库一个路径也翻译不到。OpenList（夸克和百度网盘要用）就是：对它来说没有 `/root`，只有启动它时所在的文件夹。所以 [`core::openlist`](../crates/core/src/openlist.rs) 在自己的文件夹里启动它，给它的路径全是相对的：`--data`，还有它 `config.json` 里的那几个；1.1.1 和更早的版本写进去的完整路径，每次启动前改过来。域名和证书不用管：DroidDeck 给每个程序设好了 `GODEBUG=netdns=cgo` 和 `SSL_CERT_FILE`。测试是 `crates/core/tests/openlist_local.rs`（要下载 OpenList，平时不跑）。在电脑上模拟 DroidDeck 时，程序外面也要换成安卓那样的根目录，不然 Go 程序会用到电脑自己的 `/etc`、`/root`，看起来能用。

**游戏什么时候算结束**：Linux 上，启动包装器等到游戏留下的所有进程都结束（`PR_SET_CHILD_SUBREAPER`，游戏的启动器常常先退出）。包装器自己启动、会一直开着的程序也在这些进程里，不能等：启动后马上用 `process::not_the_games` 记下来，OpenList 就是这样。漏了的话游戏退出以后包装器不结束，Steam 一直显示它在运行，存档也不上传。

**登录窗口里没有音视频**：Linux 的 AppImage 不带 GStreamer 的插件，WebKitGTK 要靠它们放音视频。没有插件时，网页里的 `<video>` 一有内容要放，显示网页的那个进程就会结束，窗口一片空白，日志里是 `GStreamer element autoaudiosink not found`（2026-12-13 夸克的登录页就是这样）。所以别人的网页一律从 [`sign_in_window.rs`](../app/src-tauri/src/sign_in_window.rs) 打开：它在 Linux 上关掉音视频，再补上几个什么也不做的播放函数。开发机上一般装着这些插件，看不出问题；用 `GST_PLUGIN_SYSTEM_PATH_1_0=/nonexistent GST_PLUGIN_PATH_1_0=/nonexistent GST_REGISTRY=/tmp/none` 启动应用，就和 AppImage 里一样。

**旧版在 ARM 上更新**（[`core::old_update`](../crates/core/src/old_update.rs)，程序是 [`crates/old-update`](../crates/old-update/)）：1.1.1 和更早的版本（还有 1.2.0-rc.51 和更早的候选版）不知道上面这些，更新时把下载的文件整个写到正在运行的程序上，从那里重新启动，自己退出。在 DroidDeck 里那是 `app/usr/bin/ludonimbus-app`，写上去的是 AppImage 的话，以后打开只说 `Cannot mount AppImage`（2026-12-12 用 1.1.1 的代码在虚拟机里试出来的）。旧版已经改不了了，能换的是它下载的东西：它读的 `linux-aarch64` 指向 `Ludonimbus-X.Y.Z-aarch64.in-app-update`，一个小程序后面接着整个 AppImage。旧版照样验签、写好、启动它，它看自己在哪里，把 AppImage 放到该在的地方，再启动新版本：

- 在 DroidDeck 的文件夹里：像上面那样解开，换掉 `app` 里的东西，改好列表记着的版本。旧版退出以后，DroidDeck 的启动脚本发现没有程序从 `app` 里运行就结束会话；它先列出所有进程，再一个一个看，在手机上要几秒，中途才来接替的进程不在它的名单里（2026-12-12 在 ARM 机器上碰到过）。所以从旧版启动它到新版本退出，在那里的一直是这同一个进程：它先 `exec` 成放在 `app` 里的一份自己（`.ludonimbus-hold-<进程号>`，换的时候留着不动），新版本是它的子进程，退出以后它才删掉那一份、跟着退出。旧版的后台服务不会发现程序换了，由它结束，Decky 插件会启动新的；启动脚本给旧版开的 D-Bus 总线随旧版一起结束了，它给新版另开一个。解开要几秒，这时有一个小窗口写着正在更新。
- 自己就是那个 AppImage 文件（ARM64 电脑）：AppImage 先写到旁边，再改名盖掉它。

空间不够时，先删掉旧版的 `app/usr/lib` 再试一次（旧版的程序已经没了，留着也打不开）；还是不行就用窗口说明原因，下次打开再试。窗口用 kdialog 或 zenity；DroidDeck 没装桌面时两个都没有，用它自带的 Python 和 GTK。

只要还有人用 1.1.1 或更早的版本，每个版本都要带着这个文件。`linux-package.yml` 在 ARM 那一份里用 `ludonimbus-old-update --pack <AppImage> <文件>` 拼出来，照旧版会写的两个地方各启动一次，再签名；[`scripts/updater-linux.mjs`](../scripts/updater-linux.mjs) 写进 `latest.json`。1.2.0 起的应用（`updater::entry`）和 Decky 面板（`main.py` 的 `ENTRIES`）读 `linux-aarch64-v2`，那才是 AppImage。x86-64 的旧版分不出是在 DroidDeck 里还是在 PC 或 Deck 上，给的还是 AppImage，在 DroidDeck 里仍然会更新坏，要重新导入。自动测试是 `crates/old-update/tests/takes_its_place.rs`，试过的情况见 [testing-v1.2.0.md](testing-v1.2.0.md) 的 T6。

**Decky 插件**（`plugin-decky/`，游戏模式的快捷菜单）：`npm ci && npm run build` 生成 `dist/index.js`；装到 Deck 时把 `dist/`、`main.py`、`plugin.json`、`package.json` 放进 `~/homebrew/plugins/Ludonimbus/`（`scripts/build-decky.sh` 打成 ZIP）。`package.json` 里的 `repository` 不能少：[DeckyHub](https://github.com/mazillka/deckyhub-registry/blob/main/PLUGIN_AUTHORS.md)（第三方的 Decky 插件目录）按它认出装好的插件，再从 GitHub Release 更新。插件因此可能比应用新，应用把这当作不用更新（`decky::up_to_date`）。应用里的「安装」先看 Decky Loader 在不在运行（`127.0.0.1:1337/auth/token` 有回应）：在的话交给它装（[`core::deckyapi`](../crates/core/src/deckyapi.rs)，和它自己「从 ZIP 文件安装插件」走同一条路：WebSocket 上 `utilities/install_plugin` 一个 `file://` ZIP，收到确认请求的事件后 `utilities/confirm_plugin_install`；ZIP 先复制到 `~/.cache/ludonimbus`，因为 root 读不了 AppImage 的挂载），然后看插件文件夹里的版本对不对。Decky 3 一次只接一个 WebSocket，连上时它前端的连接会断开、5 秒后自己重连，错过「插件已加载」的事件，所以 Steam 开着时 7 秒后经 `/methods/execute_in_tab` 让前端 `loader/reload_plugin`。2026-12-02 用 Decky Loader 的真实后端（GitHub 源码，WSL 里跑，也模拟了占着连接的前端）测过安装和更新。Decky Loader 不在或拒绝时，（[`core::decky`](../crates/core/src/decky.rs)）把带着的 ZIP 解到临时文件夹，打开终端（Konsole 优先，Flatpak 和 DroidDeck 里不开）运行一个脚本：没装 Decky Loader 时先 `curl -L …/install_release.sh | sh`（Decky 官方的命令行安装器），再 `sudo` 复制到 `~/homebrew/plugins/Ludonimbus`、重启 `plugin_loader`；从 AppImage 打开终端时去掉 AppImage 给自己 GTK 设的环境变量（`paths::host_command`）。「保存 ZIP」复制到「下载」文件夹。后端读 `~/.config/Ludonimbus/agent.json` 转发请求；反过来，先装了插件、没有应用时，由它下载、验签、安装应用，见 [steam-plugin.md](steam-plugin.md) 的「从面板安装 Ludonimbus」，测试在 `plugin-decky/` 里跑 `python3 -m unittest test_main`（Linux）。收藏夹和 Steam 同步的测试是 `npm test`（`test_collections.mjs`，哪里都能跑，不用 Steam：对着假的 Steam 把两个插件的 `collections.ts` 各跑一遍；两份除了缩进和引号是一样的，改一份就要改另一份）。本机接口只有一份实现，在 core 的 [`localapi`](../crates/core/src/localapi/mod.rs)，桌面应用和后台服务共用，说明见 [steam-plugin.md](steam-plugin.md)；测试是 `crates/core/tests/local_api.rs`（临时端口、假的宿主和临时数据文件夹）。

**后台服务**（[`core::headless`](../crates/core/src/headless.rs)）：`ludonimbus-agent` 和带 `--agent` 的应用跑的是同一份代码。`install-linux.sh` 和应用（只下载了 AppImage 时，「设置 → 大屏幕与 Switch」或安装 Decky 插件之前，[`core::service`](../crates/core/src/service.rs)）写同一个用户服务，运行 AppImage 加 `--agent`，所以应用内更新也会更新后台服务（更新后 `try-restart`）。应用启动时，用户服务运行的是别处的 AppImage 或旧版装的单独 `ludonimbus-agent` 时，改成现在这个 AppImage（`service::follow_appimage`）。`ludonimbus-agent --once` 只补做一次「被强制结束的包装器」然后退出，排查时有用；正常由 `systemd --user` 一直运行，日志和应用写在同一个文件夹。用户服务以较低的 CPU 和磁盘优先级运行（`Nice=10`、`IOSchedulingClass=best-effort`、`IOSchedulingPriority=7`），并尝试为当前用户打开 lingering（`loginctl enable-linger`），让它在切换游戏模式 / 桌面模式（会注销）后继续运行；要密码时脚本会打印那一条 `sudo loginctl enable-linger <用户>`。Decky 面板连不上 Ludonimbus 时，「启动 Ludonimbus」经插件的 Python 后端运行 `systemctl --user start ludonimbus-agent.service`。

**Linux 的其他硬盘**：扫描（游戏文件夹、模拟器程序）和存档查找器（Heroic / Lutris 的前缀）也看 `/run/media/<用户>/*`、`/run/media/mmcblk0p1` 这类直接挂在 `/run/media` 下的盘、`/var/mnt/*`、`/mnt/*`（`core::paths::extra_drives`，最多 32 个）：Steam 库（SteamOS 把 SD 卡的库放在卡的根目录）、GOG / Heroic、`Games` 文件夹，`Applications`、`Emulators`、EmuDeck 的 `Emulation/tools` 里的模拟器。

### Flatpak

桌面应用另有一个 Flatpak 包（[`packaging/flatpak/`](../packaging/flatpak/io.github.shupian0510.ludonimbus.yml)，应用 id `io.github.shupian0510.ludonimbus`，不上 Flathub）。CI 的 `linux-flatpak`（合并进 dev 后跟在 `linux-build` 后面，或者手动运行 CI 时勾上 build）用 Linux 下载包里的 `.deb` 和后台服务打出 `Ludonimbus.flatpak`，放进 workflow artifact，并在沙箱里用 `ldd` 检查每个库都找得到。手动打包时照 [`ci.yml`](../.github/workflows/ci.yml) 里这个任务的步骤：装 `flatpak-builder` 和 `org.gnome.Platform//49` + `org.gnome.Sdk//49`，把 Flathub 的 shared-modules 克隆到 `packaging/flatpak/shared-modules`，把 `.deb` 里的 `usr/bin/{ludonimbus-app,ludonimbus-run,ludusavi}`、`usr/lib/Ludonimbus/`、后台服务和图标放进 `packaging/flatpak/stage/`，再 `flatpak-builder --user --repo=repo build io.github.shupian0510.ludonimbus.yml` 和 `flatpak build-bundle repo Ludonimbus.flatpak io.github.shupian0510.ludonimbus`。安装：`flatpak install --user Ludonimbus.flatpak`。

**权限**（manifest 的 `finish-args`）：网络、Wayland / X11、GPU；家目录（存档到处都是）；`/run/media`、`/mnt`、`/var/mnt`（SD 卡、U 盘、其他硬盘）；Steam 的 Flatpak（`~/.var/app/com.valvesoftware.Steam`）、规则认得的模拟器的 Flatpak、Heroic / Lutris / Bottles 的 Flatpak 文件夹（家目录权限不包括别的应用的 `~/.var/app`）；通知（`org.freedesktop.Notifications`）、密码（Secret Service，`org.freedesktop.secrets`：KWallet、GNOME 钥匙串）、托盘（`org.kde.StatusNotifierWatcher`；托盘要的 libayatana-appindicator 用 shared-modules 编进包里，Tauri 启动时加载它，没有就退出）。

**数据文件夹**：沙箱里的 XDG 文件夹指向 `~/.var/app/<id>`；应用和后台服务一启动就把它们改回用户自己的（`core::paths::use_host_folders`），所以数据仍在 `~/.config/Ludonimbus`，模拟器和 Steam 的文件夹也照常找得到：Steam 启动的包装器、Decky 插件都在沙箱外面，要读同一份数据。沙箱内外的进程号不一样，所以 `agent.json` 里记着 `flatpak: true`，另一边判断写它的程序还在不在时看端口有没有回应（`localapi::live_owner`）。

**在沙箱里做不到的**（应用直接说明原因，不会做一半）：

- **Steam 的文件**：沙箱里看不到 Steam 在不在运行，也不能关闭或启动它，所以不改 Steam 的文件：加到 Steam、修复快捷方式、写文件改启动选项、装 Millennium 都会提示改用 AppImage（`steam::outside_sandbox`）。Steam 插件连着时，启动选项和 Steam 云开关经插件由 Steam 自己改，照常可用。
- **沙箱外的进程**：不经包装器启动的游戏（直接打开、在模拟器里开）看不到，玩完后不会自动同步；经 Steam 启动（包装器）照常。包装器的运行标记一律当作「在运行」，被强制结束的会话由沙箱外的后台服务补做。
- **后台服务**：不能在沙箱里安装或启动 systemd 用户服务。游戏模式要后台服务时，在桌面模式的终端里运行仓库里的 `scripts/install-linux.sh --flatpak`（CI 产物的 tar 包里也有）：写一个用 `flatpak run --command=ludonimbus-agent io.github.shupian0510.ludonimbus` 运行后台服务的用户服务（同样的优先级和 lingering）。它在沙箱里运行，限制同上；也可以直接装 Linux 下载包的后台服务（`./install-linux.sh`），两者用同一个数据文件夹。
- **托盘**：托盘图标要桌面有 StatusNotifier 宿主（Deck 的桌面模式 KDE 有）；做不出托盘图标时，关闭窗口就退出，不再藏到托盘里（再打开 Ludonimbus 时窗口照常出来）。
- **更新**：应用里的「更新」不管 Flatpak；用新的 `Ludonimbus.flatpak` 覆盖安装。

**Switch 客户端**（单独的仓库 [Ludonimbus-NX](https://github.com/Shupian0510/Ludonimbus-NX)，本地放在本仓库旁边）：0.3.0 起是 CMake 加 [borealis](https://github.com/xfangfang/borealis) 子模块（仿 Switch 系统菜单的界面库）。devkitpro.org 拒绝这台电脑的下载，在 WSL2 里用 Docker Hub 的官方镜像 `devkitpro/devkita64` 编译：

```bash
cd /mnt/c/…/Ludonimbus-NX && git submodule update --init library/borealis
docker run --rm -v "$PWD":/src -v nx-build:/build -w /build devkitpro/devkita64:latest \
  sh -c 'cmake -S /src -B /build -DPLATFORM_SWITCH=ON && cmake --build /build --target ludonimbus.nro'
cd tests/host && make && ./unit_test /tmp/unit   # 共用部分的 Linux 版（要 libmbedtls-dev libjansson-dev zlib1g-dev）
```

界面可以在 Linux 上用假数据看：`-DPLATFORM_DESKTOP=ON -DUSE_SDL2=ON -DUSE_SYSTEM_SDL2=ON` 编出 `ludonimbus_preview`，见那边的 README。

**Switch 局域网接口**：协议见 [nx-protocol.md](nx-protocol.md)；`crates/core/tests/nx_lan.rs` 按 Switch 的角色走一遍，不用 TLS。要试真正的 HTTPS，在设置里打开「允许 Switch 连接」，然后 `curl -k https://127.0.0.1:47716/nx/v1/hello`。

**测试不碰真实数据**：调试版里，名字不是 `ludonimbus`、`ludonimbus-app`、`ludonimbus-run`、`ludonimbus-agent` 的程序（测试、example、它们的副本）没设 `LUDONIMBUS_HOME` 时用 `%TEMP%\ludonimbus-test-<进程号>`，账号凭据也放在那里，不进系统的凭据管理器（`paths::is_test_program`）；Steam 只有测试在配置里写的那一个（`steam.root`），不去找用户自己的。测试仍然要自己设 `LUDONIMBUS_HOME`（core 的单元测试用 `paths::TestEnv`），否则几个测试会共用一个文件夹。以前没有这一层：2026-12-02 循环跑单元测试时，一份空配置写到了开发机真实的 `config.json` 上。

写测试时注意：Linux 上 `\` 不是路径分隔符，`tmp.join(r"a\b")` 会建出一个名字里带反斜杠的文件。测试里的路径用 `/`（Windows 也认）；需要绝对路径的 Windows 例子用 `util::test_path(r"D:\Emu")`，在 Linux 上会变成 `/d/Emu`。代码里比较、拼接路径用 `util::same_path` / `util::native_sep` / `std::path::MAIN_SEPARATOR`，不要写死 `\`。

## 测试与排查

```powershell
cargo test --workspace --exclude ludonimbus-app
```

命令行工具能完成大部分操作，方便排查问题：

```powershell
cargo run -p ludonimbus-cli -- status
cargo run -p ludonimbus-cli -- steam shortcuts
cargo run -p ludonimbus-cli -- snapshots fe-fortunes-weave
cargo run -p ludonimbus-cli -- discover --ludusavi --folder D:\Games   # 扫描本机能添加的游戏
cargo run -p ludonimbus-cli -- speedtest --mb 200 --threads 4           # 当前云盘的上传 / 下载速度（测完删除）
cargo run -p ludonimbus-cli -- game-backup list zelda64recomp           # 游戏本体备份的版本
cargo run -p ludonimbus-cli -- game-backup backup botw --dry-run        # 会备份哪些部分、多大
```

`./scripts/cloud-speedtest.ps1 -Threads 2,4,8` 用你的真实设置测当前云盘，报告写到 `%LOCALAPPDATA%\Ludonimbus-speedtest\`。`./scripts/cloud-sources-e1.ps1 -Quark|-Baidu …` 检查夸克 / 百度能否使用网盘里已有的游戏文件（plan-game-backup.md 10.9）。

日志在 `%APPDATA%\Ludonimbus\logs\`：`runner.log`（从 Steam 启动时）、`sync.log`、`watcher.log`（托盘后台监视）、`agent.log`（本机接口）、`steam-plugin.log`（安装 / 更新插件）、`gamebackup.log`（游戏本体的备份、恢复、删除）。

联网请求一律从 `ludonimbus_core::web::builder()` 开始，不用 `ureq` 自己的（clippy 会拦）：它除了内置的 Mozilla 根证书，也信任系统证书库，开着 GitHub 加速器、会扫描 HTTPS 的杀毒软件或公司代理的电脑才连得上（#245）。

手动测试清单：[testing-v0.1.md](archive/testing-v0.1.md)、[testing-v0.2.md](archive/testing-v0.2.md)、[testing-v0.3.md](archive/testing-v0.3.md)、[testing-v0.4.md](archive/testing-v0.4.md)。

### 磁盘空间

编译输出是磁盘占用的大头，而且只增不减：

- `crates/core/tests` 里每个文件都是一个单独的程序，各带一份 core 和调试信息。`.cargo/config.toml` 因此只留行号（出错时的调用栈仍有文件名和行号），依赖不带调试信息；要用调试器时设 `CARGO_PROFILE_DEV_DEBUG=full`。
- cargo 从不删旧的输出。版本号、依赖、功能组合一变就是一套新文件；`test`、`clippy`、桌面应用又各是一套。
- 每个 worktree 有自己的 `target/`（不能共用：不同 worktree 的 core 同名，会链接错）。
- WSL 的虚拟磁盘只会变大：里面删了文件，Windows 这边的 `ext4.vhdx` 不会跟着变小。

`clean-workspace.ps1`（需要 PowerShell 7）管这些：

```powershell
./scripts/clean-workspace.ps1                   # 只列出会删什么，不动任何东西
./scripts/clean-workspace.ps1 -Apply            # 清理
./scripts/clean-workspace.ps1 -Apply -Done ../Ludonimbus-wt/<名字>  # 这个 worktree 用完了：不等它闲置（在主检出里运行）
./scripts/clean-workspace.ps1 -CompactWsl       # 管理员终端：关闭 WSL，把里面空出来的空间还给 Windows
```

| 清理什么 | 条件 |
|---|---|
| worktree（分支留着） | PR 已合并，而且 HEAD 就是合并的那个提交；没有未提交的改动；12 小时没用（`-Done` 指定的不用等）；被忽略的文件只有能重新生成的 |
| 编译输出（`target/debug`、`target/release` 等） | 超过 10 GB 且 30 分钟没用，或 3 天没用；没有 cargo 在编译 |
| 临时文件夹里的仓库副本的编译输出 | 同上 |
| WSL 里的 `~/target/ludonimbus*` | 同上（`clean-workspace.sh`，在 Linux 上可以直接运行） |
| WSL 里的测试文件夹 `~/ludo-<主题>/<名字>-<Unix 时间>` | 3 天前的 |
| `%TEMP%\wsl-crashes` 里的崩溃转储（一个约 1.3 GB） | 1 天前的 |

不删的：主检出、当前的 worktree、上锁的 worktree、`target/` 里别的东西（给人测试的安装包）、有程序打开着的文件夹。删除前先取下目录联接（junction），不会顺着 `node_modules` 删到主检出。主检出里不要用 `cargo clean`，它会连 `target/` 里的安装包一起删。

## 文档站

用户文档在 `website/`（VitePress，中文在根目录，英文在 `en/`，文件名一一对应），推送到 main 后由 `.github/workflows/docs.yml` 构建并发布到 <https://shupian0510.github.io/Ludonimbus/>。本地预览：

```powershell
cd website
npm ci
npm run dev       # http://localhost:5173/Ludonimbus/，改了页面自动刷新
npm run build     # 和 CI 一样构建，死链会报错
npm run preview   # 预览构建结果
```

- 更新日志页由 `scripts/gen-changelog.mjs` 在构建时从根目录的 `CHANGELOG.md` 生成（`### 中文` / `### English` 两段分到两种语言），不要手改 `website/reference/changelog.md`。
- `privacy.html` 必须保持原地址（Google OAuth 同意屏幕填了这个链接），内容在 `website/parts/`。
- 计划要放截图的位置用 `<!-- screenshot: 场景名 -->` 标出，清单在 `website/SCREENSHOTS.md`。
- 「使用场景」页（`non-steam-cloud-saves/`、`emulator-cloud-saves/`、`recompiled-game-saves/`、`steam-integration/`、`google-drive-save-sync/`、`supported-games/`、`comparison/`，中英各一份）是面向搜索的产品页，每页都写了 `title` 和 `description` frontmatter。改功能时记得一起更新，`comparison/` 里其他工具的信息要注明核对时间。

### 搜索引擎

构建时自动生成，不用手动维护：

- `sitemap.xml`（带 `<lastmod>`，取自每页最后一次提交的时间，所以 `docs.yml` 用完整历史检出）。
- 每页的 canonical、中英文 hreflang（`x-default` 指向英文）、Open Graph；两个首页带 `SoftwareApplication` 结构化数据，版本号读自 `app/src-tauri/tauri.conf.json`。逻辑在 `website/.vitepress/config.mts` 的 `transformPageData`。
- IndexNow：部署后 `docs.yml` 的 `indexnow` 任务运行 `website/scripts/indexnow.mjs`，把这次推送改动的页面提交给 Bing 等搜索引擎（Google 不支持 IndexNow）。密钥文件是 `website/public/682015ff8ef9063735475f3d73379694.txt`，换密钥时脚本里的 `key` 一起改。

需要手动做一次：

1. [Google Search Console](https://search.google.com/search-console)：添加「网址前缀」资源 `https://shupian0510.github.io/Ludonimbus/`，验证方式选「HTML 标记」，把 `content="…"` 里的值填进 `config.mts` 的 `googleSiteVerification`，推送部署后点验证；然后在「站点地图」里提交 `sitemap.xml`。
2. [Bing Webmaster Tools](https://www.bing.com/webmasters)：可以直接从 Google Search Console 导入；单独验证的话，把值填进 `bingSiteVerification`。

`website/public/robots.txt` 在 `github.io/Ludonimbus/` 下不起作用：搜索引擎只读域名根目录的 robots.txt，而 `shupian0510.github.io` 根目录没有，等于全部允许抓取。站点换到独立域名后它才生效。

用户能看到的改动（界面文字、新功能、行为变化），在同一个 PR 里更新文档站的中英文页面。文档站从 `main` 部署，所以这些页面会在发版时和功能一起上线。

## 协作和发布

- 改动怎么进来（分支、PR、检查）：[CONTRIBUTING.md](../CONTRIBUTING.md)。
- 从 PR 到用户手里的整条管线（开发版、候选版、正式版，发版步骤）：[release-process.md](release-process.md)。

简单说：从 `dev` 拉分支，向 `dev` 提 PR，CI 的 `ok` 通过后合并；每次合并 CI 都会打一个开发版安装包（Actions 构建产物，保留 30 天）。`main` 只在发版时更新。

## 内置存档规则

`adapters/` 里的三个文件编译进程序，按顺序读，同一个程序匹配到多条规则时选最具体的（路径层数多、带 `sibling`（程序旁边有这个文件或文件夹）/ `args` 条件的优先），一样具体时先读到的优先：

| 文件 | 内容 | 维护方式 |
|---|---|---|
| `builtin.yaml` | 重编译 / 移植游戏 | 手写，存档位置要按源码或 PCGamingWiki 核对 |
| `emulators.yaml` | 模拟器（`kind: emulator`） | 手写；按游戏同步的写 `gameId` + `gameSaves`，识别游戏 ID 的代码在 [`emulators.rs`](../crates/core/src/emulators.rs) |
| `recomplauncher.yaml` | RecompLauncher 目录里的重编译游戏 | 生成，不要手改；要修正某个游戏就在 `builtin.yaml` 写同 key 的规则 |

更新 `recomplauncher.yaml`（需要 Python 3.9+，只用标准库）：

```powershell
python scripts/import-recomplauncher.py                    # 下载 https://recomplauncher.com/pc-catalog.json
python scripts/import-recomplauncher.py pc-catalog.json    # 或用已下载的文件
cargo test -p ludonimbus-core adapters                     # 检查规则能解析、根目录都认识
```

脚本只取目录里开发者在 recomplauncher.json 声明的存档位置，以及 N64Recomp 游戏（`<应用文件夹>/saves`），丢掉 macOS / Linux 路径、整个游戏目录和带 `..` 的路径；生成的规则带 `skipJunk`，扫描时会排除程序、光盘镜像、日志和缓存。RecompLauncher 的 `{install}` 是发布包根目录，exe 在子文件夹里时 `match` 写相对路径，Ludonimbus 据此把 `{install}` 设成发布包根目录。

`roots` 可以用 `|` 列几个候选位置（第一个存在的；都不存在时用最后一个），用来同时支持便携版和安装版。模拟器自己的设置和数据决定的位置在 `emulators::config_roots` 里每台电脑单独读取：Cemu 的 `<mlc_path>`，以及 Ryujinx 每个游戏的存档。

**跨平台的游戏规则**（`rules/games/<id>.yaml`，一个游戏一个文件，[`crosssaves.rs`](../crates/core/src/crosssaves.rs)）：游戏在几个平台上存的是同样的文件时写在这里，`crates/core/build.rs` 在构建时把文件夹里的 `*.yaml` 编译进去。每个文件旁边放各平台的样例存档（`rules/games/<id>/<平台>/`），`ludonimbus rules check <文件>` 检查字段和样例，CI 里由 `crates/core/tests/game_rules.rs` 对每个文件跑同样的检查。写法见 [rules/README.md](../rules/README.md)。

**Ryujinx 按游戏**（[`switch.rs`](../crates/core/src/switch.rs)）：存档在 `bis/user/save/<编号>`，编号按创建顺序在每台电脑上分配，记在存档索引 `bis/system/save/8000000000000000/0/imkvdb.arc`（`IMKV` 头 + `IMEN` 条目，键是 0x40 字节的存档属性：程序 ID、用户 ID 高位 / 低位、类型，值的前 8 字节是编号）。规则里用两个动态根目录：`{nxsave-<标题 ID>}` 是当前用户档案（`system/Profiles.json` 的 `last_opened`）的这个游戏的存档，`{nxdevice-<标题 ID>}` 是设备存档，都指向编号文件夹里的 `0`（已提交的那份）。这台电脑没有时先指向一个不存在的 `ludonimbus-new-…` 文件夹（扫描什么也找不到）；恢复前 `emulators::prepare_restore` 按 Ryujinx 的方式新建：索引加一条、`lastPublishedId` 加一、写 `ExtraData0/1`（属性、所有者、大小照这台电脑上同一游戏的其他存档，没有就 1 GB），索引的 `0` 和 `1` 两份都改，旧索引先复制到 `local-backups/ryujinx-save-index`。Ryujinx 运行时会把索引留在内存里，所以要新建存档时如果它开着就报错。恢复后 `finish_restore` 把 `0` 复制到 `1`（工作副本），不管 Ryujinx 打开存档时从哪份同步都能看到恢复的文件。

标题 ID：文件名里的 16 位十六进制；NSP 里的 `.cnmt.xml` 或票据（`.tik`）文件名；最后用 `prod.keys` 里的 `header_key` 解密 NSP / XCI 里 NCA 头（AES-128-XTS，扇区号大端作 tweak）读程序 ID。更新和 DLC 的 ID 归到本体（低 13 位清零）。

**模拟器数据目录扫描**（[`emugames.rs`](../crates/core/src/emugames.rs)，`discover::emulator_games`）：在 Steam 快捷方式和库里的模拟器、扫描到的文件夹里的模拟器，以及每个模拟器的默认数据目录里，逐个列出有存档的游戏，`saves` 用规则的 `gameSaves` 填好，和带游戏文件的快捷方式得到的完全一样（所以能按规则 + 存档模板判断是否已添加）。名称来自存档或模拟器（GCI 注释、Wii `banner.bin`、Cemu 游戏列表 / `meta.xml`、PARAM.SFO、Ryujinx `games/<ID>/gui/metadata.json`）；Ryujinx `Config.json` 的 `game_dirs`、Dolphin `Dolphin.ini` 的 `ISOPath*`、Cemu 游戏列表能找到游戏文件时填上启动参数。同一个模拟器的库条目不能重复同步同一批文件：整体同步（`saves` 为空）和逐个游戏二选一，同一个游戏只能一个条目（`games::check_emulator_overlap`）。

## Google Drive / 百度网盘

发布者需要在 Google Cloud 创建一次「桌面应用」类型的 OAuth 客户端，并在构建时注入 Client ID，见 [google-oauth-setup.md](google-oauth-setup.md)。普通用户只需要登录。

大屏幕模式（掌机、Steam 游戏模式里常常弹不出浏览器）用登录码连接 Google Drive（`oauth::authorize_device`，设备码流程）：在**同一个** Google Cloud 项目里再建一个「电视和有限输入设备」（TVs and Limited Input devices）类型的 OAuth 客户端（同一个项目，`drive.file` 才看得到桌面版建的 Ludonimbus 文件夹），把它的 Client ID 和 Client secret 存进 GitHub 的 **Secrets** `LUDONIMBUS_GOOGLE_TV_CLIENT_ID`、`LUDONIMBUS_GOOGLE_TV_CLIENT_SECRET`（三个工作流都读）。没有它的构建里，大屏幕的 Google Drive 照样打开浏览器登录。用登录码连上的设备，Client ID 记的是 TV 客户端；在桌面界面「重新连接」会换回桌面客户端（`cloud_connect_google`），给 Switch 单独登录 Google Drive 前要先这样做一次。

百度网盘没有内置的应用（没有做百度开放平台的上线审核），发布版的设置页不显示百度网盘这一项；代码还在，开发版里可以填自己在百度网盘开放平台创建的应用来连接，见 [baidu-netdisk-setup.md](baidu-netdisk-setup.md)。

## Xbox 登录（Microsoft 应用）

「设置 → 账号 → Xbox」用发布者注册的一个 Microsoft 应用登录（设备码，[`xboxlive.rs`](../crates/core/src/xboxlive.rs)）。没有注入 `LUDONIMBUS_MSA_CLIENT_ID` 的构建不显示 Xbox 这一项。注册一次：

1. 用个人 Microsoft 账号登录 [Azure 门户](https://portal.azure.com) →「Microsoft Entra ID」→「应用注册」→「新注册」。个人账号不能再在目录（租户）之外注册应用：门户说不能注册、或者你落在「Microsoft Services」租户里时，先用同一个账号开一个[免费 Azure 账户](https://azure.microsoft.com/free/)（要验证手机和信用卡，注册应用不收费），它会给你建一个自己的目录，再回来做这一步。
2. 名称填 `Ludonimbus`；「支持的帐户类型」选**仅个人 Microsoft 帐户**（Personal Microsoft accounts only）；重定向 URI 留空。注册。
3. 打开**允许公共客户端流**（Allow public client flows）并保存：设备码登录要它，不需要客户端密码，也不用加重定向 URI。新版门户的菜单叫 **Authentication (Preview)**，开关在它的「设置」（Settings）页签里；旧版在「身份验证」页底部的「高级设置」。找不到开关时，在「清单」（Manifest）里把 `"isFallbackPublicClient"` 改成 `true` 再保存，效果一样。
4. 「概述」里的**应用程序(客户端) ID** 就是要的值：在 GitHub 仓库的 Settings → Secrets and variables → Actions → **Variables** 里新建 `LUDONIMBUS_MSA_CLIENT_ID`（它不是密码，放 Secrets 也行）。本地构建写进 `secrets.local.env`。
5. 用这个构建登录一次，在「设置 → 账号」里看到玩家代号和「玩过 N 个游戏」就对了。读不到游戏或成就时，日志里 `xbox` 一行写着 Xbox 回的错误。

只请求 `XboxLive.signin offline_access`；刷新令牌只存在用户这台设备的凭据管理器里。

## 反馈报告的转发服务（report relay）

报告对话框（[`ReportDialog.tsx`](../app/src/components/ReportDialog.tsx)，内容由 [`report.rs`](../crates/core/src/report.rs) 写好并去掉用户名、邮箱、令牌）的「发给开发者」把报告 POST 到构建时注入的 `LUDONIMBUS_REPORT_URL`（必须是 `https://`）。没有注入的构建只有「在 GitHub 提交」：打开带模板的 issue 页（[`.github/ISSUE_TEMPLATE`](../.github/ISSUE_TEMPLATE)），正文放进剪贴板。

转发服务在 [`services/report-relay`](../services/report-relay/src/main.rs)：一个 Rust 程序，用 fine-grained token 建 issue（标签 `report` 和报告类型），附上的存档存在服务器的 `/data/<报告 id>/`，90 天后自动删除；每个地址每小时最多 5 份、全天合计最多 200 份（`.env` 里可改）；不记录 IP。它不在 Cargo workspace 里（在服务器上单独构建），CI 的 Linux 任务单独跑它的 fmt、clippy 和测试：

```powershell
cargo test --manifest-path services/report-relay/Cargo.toml
```

部署一次（任意装了 Docker 的 VPS，自带 Caddy 申请 HTTPS 证书）：

1. **DNS**：加一条记录，比如 `report.<你的域名>` 指向 VPS；防火墙放行 80 和 443。
2. **Token**：GitHub → Settings → Developer settings → Personal access tokens → **Fine-grained tokens** → Generate new token。Repository access 选 **Only select repositories** → 本仓库；Repository permissions 里只给 **Issues: Read and write**。有效期到了换一个新的（改 `.env` 后 `docker compose up -d`）。
3. **标签**（一次）：issue 模板和转发服务用的标签要先存在，GitHub 不会自己建：

   ```powershell
   foreach ($l in "report", "misdetected", "missing-rule", "conversion", "save-not-found", "feedback") { gh label create $l --repo Shupian0510/Ludonimbus --force }
   ```

4. **在 VPS 上**：

   ```bash
   git clone https://github.com/Shupian0510/Ludonimbus.git
   cd Ludonimbus/services/report-relay
   cp .env.example .env        # 填 RELAY_HOST 和 GITHUB_TOKEN
   docker compose up -d --build
   curl https://report.<你的域名>/health    # {"ok":true}
   ```

   VPS 上已经有 nginx 占着 80 和 443 时（本项目的 VPS 就是这样，文件在 `/opt/ludonimbus-report-relay`），不用 compose 里的 Caddy：

   ```bash
   docker build -t ludonimbus-report-relay:1 services/report-relay
   docker run -d --name ludonimbus-report-relay --restart unless-stopped --env-file .env \
     -p 127.0.0.1:8790:8080 -v ludonimbus-relay-data:/data ludonimbus-report-relay:1
   ```

   nginx 加一个 `report.<你的域名>` 站点，反向代理到 `127.0.0.1:8790` 并带上 `X-Forwarded-For`（`TRUST_PROXY` 默认就按它限流），再 `certbot --nginx -d report.<你的域名> --redirect` 申请证书（certbot 的定时任务自动续期）。改了 `.env` 以后要**重建**容器：`docker restart` 用的还是创建时的环境变量，不会重新读 `.env`（换了 token 还报 `401 Bad credentials` 就是这个原因）。`docker rm -f ludonimbus-report-relay` 后再跑一遍上面的 `docker run`。

5. **构建变量**：GitHub 仓库 Settings → Secrets and variables → Actions → **Variables** 里新建 `LUDONIMBUS_REPORT_URL` = `https://report.<你的域名>/report`。之后的开发版、候选版和正式版都能「发给开发者」。
6. **试一次**：用新的开发版在「设置 → 关于 → 反馈问题」里发一份：应用里显示「已经发给开发者」，仓库里多一个带 `report` 标签的 issue。

附件：issue 末尾写着报告 id，`docker compose exec relay ls /data/<报告 id>` 列出文件，`docker compose cp relay:/data/<报告 id> .` 拷出来（`report.json` 里是每个文件在游戏存档文件夹里的名字）。更新服务：`git pull` 后再 `docker compose up -d --build`。日志：`docker compose logs relay`（只有报告 id、类型和 issue 地址）。

## 项目结构

```text
crates/core          同步引擎：存档扫描、快照、云盘、Steam 快捷方式、同步判定、Millennium 安装、给 Steam 插件用的本机接口（localapi）
crates/cli           ludonimbus 命令行
crates/runner        ludonimbus-run，Steam 快捷方式实际启动的程序
crates/agent         ludonimbus-agent，不带界面的后台服务（Steam Deck 游戏模式）
crates/old-update    1.1.1 和更早的版本在 ARM 上更新时下载的程序，后面接着新的 AppImage
app/                 桌面应用（Tauri 2 + React + TypeScript），含手柄界面（app/src/handheld）；托盘运行时提供本机接口
plugin-millennium/   Steam 插件（Millennium：Lua 后端 + TypeScript 前端）
plugin-decky/        游戏模式插件（Decky Loader：Python 后端 + TypeScript 前端）
adapters/            内置存档规则（游戏、模拟器、从 RecompLauncher 目录生成的规则）
rules/               跨平台的游戏规则，一个游戏一个文件，带样例存档
services/report-relay/  反馈报告的转发服务（在开发者的服务器上运行，不随应用分发）
website/             文档站（VitePress），发布到 GitHub Pages
docs/                设计文档、测试清单（不发布到文档站）
scripts/             构建与发布脚本
```

## 设计文档

- [plan-phase1.md](archive/plan-phase1.md)：整体设计、阶段划分、路线图
- [plan-phase2.md](archive/plan-phase2.md)：下一阶段（更多云盘、添加游戏、截图与游戏时间、一键加入 Steam）
- [steam-plugin.md](steam-plugin.md)：Steam 插件、本机接口和一键安装
- [plan-game-backup.md](archive/plan-game-backup.md)：游戏本体备份（切块、去重、云端布局、恢复）和云盘测速
- [plan-v2.md](archive/plan-v2.md)：存储 v2（游戏、存档线、快照；绑定和编解码；版本向量；接管 Steam 云存档）和到 1.0 的路线图
- [plan-save-model.md](plan-save-model.md)：存档位置表，让同步看得懂（草案，还没有定）
- [plan-playtime.md](archive/plan-playtime.md)：各平台的游戏时间（Steam、模拟器自己的计时，以后的 Xbox）怎么读、怎么加起来不重复
- 同步判定规则：[`crates/core/src/cloud/decide.rs`](../crates/core/src/cloud/decide.rs) 顶部的表格；本机按判定做什么（队列、替换存档、不等云盘）在 [`crates/core/src/sync/`](../crates/core/src/sync/mod.rs)，`mod.rs` 顶部写着各部分在哪个文件

云端目录结构：

```text
Ludonimbus/devices/<设备>.json
Ludonimbus/presence/<设备>.json                         这台设备有哪些游戏（游戏库里的、装了没加入的；没有路径，见 presence.rs）
Ludonimbus/collections.json                             收藏夹的选择：显示在哪里、以前叫什么（哪些游戏在里面是卡片上的标签，见 collections.rs）
Ludonimbus/games/<游戏>/game.json
Ludonimbus/games/<游戏>/snapshots/<版本>.zip
Ludonimbus/gamebackup/chunks/<blake3>                  游戏本体备份的数据块，所有游戏共用（见 plan-game-backup.md）
Ludonimbus/gamebackup/games/<游戏>/versions/<版本>.manifest  + <版本>.json
```

每个版本是一个只追加、不可修改的 zip 快照，带父版本指针和设备信息；最新的主线版本就是「云端当前版本」。
