# 验证与真机回归

从[影响表](feature-matrix.md)选相关入口。只跑过静态检查、共用代码或模拟测试时，按实际范围汇报。每个版本在[当期清单](testing-v1.2.0.md)增列变化、旧版本升级与特定设备限制。发布后提炼可复用案例，再归档版本清单。旧版记录不代表当前已通过。

## 自动检查

可复用的命令集中在这里，按风险选用，不必每次全跑。先按[开发说明](development.md)准备依赖，从能看到反例的那条跑起，改好后再逐级扩大。提交、环境、输入和命令都相同的结果可以共用，不重复安排完整构建。只为反复出错的组合加脚本，失败时须返回非零状态。

耗时是改一处核心代码后在开发机上重跑的参考值，测法与样本见[耗时基线](roadmap/engineering-efficiency.md#e1)。第一次换用某条命令会另编一份依赖，多等 15～50 秒。

```powershell
# 核心能否编译，约 4 秒
cargo check -p ludonimbus-core
# 一个模块的单元测试，约 9 秒。末尾换成要查的模块
cargo test -p ludonimbus-core --lib sync::
# 专项，约 17 秒。能看到反例的测试程序，从影响表和实际调用方里选
cargo test -p ludonimbus-core --test local_api --test sync_policy
# 相邻入口，约 2 分 40 秒。同步改动用这一组，其他改动跑影响表相关行的全部测试程序
cargo test -p ludonimbus-core --test "sync_*" --test local_api --test saves_missing --test files_not_here --test cloud_import
# 界面的类型和构建，约 9 秒。只看样子用 npm --prefix app run dev 预览模拟数据
npm --prefix app run build
# 界面的自动测试，约 1 秒：电脑窗口自动上传时挑哪些游戏、什么时候再试；同时从云端导入几款游戏时，结束了几款、总进度多少；Steam 装的游戏每个选项做什么、页面怎么说
npm --prefix app test
# 界面与 Rust 之间的类型，约 20 秒。去掉 export_bindings 就是桌面应用的全部测试
cargo test -p ludonimbus-app export_bindings
# 规范、导航和影响提示，约 13 秒
node scripts/check-engineering.mjs origin/dev
node --test scripts/check-engineering.test.mjs
```

| 什么时候 | 跑到哪里 |
|---|---|
| 每改一处 | 专项。先看反例失败，再看它通过。Cargo 默认停在第一个失败的程序，加 `--no-fail-fast` 才能看全 |
| 反例修好，改的是多个入口共用的规则 | 相邻入口。[影响表](feature-matrix.md)只是线索，[E1 的三个反例](roadmap/engineering-efficiency.md#e1)当时有两个照表选会漏掉 |
| 代码改动提 PR 前 | [AGENTS.md](../AGENTS.md#验证) 的完整回归，约 6 分钟。CI 再查 Linux、生成的类型和文档站 |
| 改动涉及安装、更新、随应用分发的程序、启动包装器、打包脚本或平台集成 | 对应的安装包。合入 dev 后自动构建，未合并的分支按[发布流程](release-process.md)手动构建。只改核心逻辑时不需要 |
| 发布 | [发布流程](release-process.md)和当期清单。前面都通过也不能省略 |

- 完整回归想少等几分钟，可以让几个测试一起跑。在 Windows 上先执行一次 `./scripts/install-nextest.ps1`，以后用 `cargo nextest run --no-fail-fast --workspace --exclude ludonimbus-app` 代替 AGENTS.md 里的 `cargo test`。跑的测试相同，只少文档测试。开发机上执行从 4 分 10 秒降到 1 分 17 秒。PR 的 Windows 检查也这样跑，其他检查仍用原命令，原因见 [E2](roadmap/engineering-efficiency.md#e2)。
- Steam 装的游戏能处在哪些状态，列在 [steam_choices.json](../crates/core/tests/fixtures/steam_choices.json)：有没有插件、Steam 有没有在这台设备上同步过它、Steam 云开没开、选的是哪一项，每种一行，写着页面和列表显示什么、实际由谁同步、每个选项通向哪一行、不再管理会怎样。核心的 `cargo test -p ludonimbus-core --test steam_cloud steam_choices` 用假的 Steam 把游戏带到每一行，照着切换一遍，每次都让另一台设备上传新存档，看这台拿不拿得到。界面的测试按同一张表核对选项做什么，页面、确认框和提示说的是不是实际情况。表里没列的输入组合（插件说过什么、文件新旧、条目里的记号，含旧版本留下的）由核心的单元测试 `whatever_is_known_the_rules_agree` 全部走一遍，核对各条规则互不矛盾。加状态或改规则时先改这张表。
- 告诉用户的话要和发生的一致。核心的 `steam_choices/said.rs` 把同一张表的每一行照启动器和后台的做法各走一遍（每种从 Steam 启动的方式，联网自动同步开着和关着，还有暂停同步时），看新存档到没到，再和通知、启动前的提示说的比。游戏开着时另一台又上传的，这边存了档再退出和没存就退出各走一次。`cargo test -p ludonimbus-runner --test steam_cloud`（只在 Linux 上）真的运行启动器，核对它启动前后弹的话。界面的由 `app/test_steam_cloud_back.mjs` 核对。
- 上面几个只管已有的句子。新加一句说由谁同步、什么时候取回、Steam 会不会问的，`npm test` 里的 `app/test_steam_words.mjs` 会失败：在里面写明哪段代码按核心的答案挑选这一句（`PICKED`），或者为什么它总是对的（`HOLDS`）。它按中文的说法找句子，换一种没见过的说法可能漏掉。
- 一次操作做到一半，判断谁在同步的依据可能变，也可能读不出来。`steam_choices/between.rs` 在操作每次读依据、拿锁、访问云盘之前插入一个变化（接管、交还、用户开关 Steam 云、某个文件一时读不出来），最后的存档、云端、设置和说的话要和「先变化再操作」或者「先操作再变化」一样，不能落在中间。平时只跑其中一部分。改了 `steamcloud::recheck`、同步前的判断或者读这些依据的代码，把全部跑一遍：`cargo test -p ludonimbus-core --test steam_cloud every_moment -- --ignored`。一共约 48 万次，要一个处理器核心算 95 分钟左右；分成四份同时跑，设 `PARTS=4`，`PART` 依次取 0 到 3。新写的代码要读这类依据或拿锁时，先调用 `moment::before`，不然变化插不进去。`steam_choices/unread.rs` 管依据一直读不出来时：后台不写存档，页面写明原因，用户自己选用存档、上传、恢复、停止同步照样能做。
- 走遍所有状态的几个测试各拆成四份，名字以 `part_1` 到 `part_4` 结尾，用 nextest 时并排跑。再加这样的测试，用 `steam_choices/mod.rs` 里的 `in_parts!`。
- 界面按 [UI 验证清单](ui-design.md)检查中英文、窄窗、键盘和隐藏窗口。手柄专测高亮、返回、屏幕键盘、弹窗和焦点恢复。
- 在 plugin-decky 目录执行 `npm ci`、`npm run check`、`npm test`、`npm run build` 和 `python3 -m unittest test_main`。收藏夹测试覆盖两个插件。在 plugin-millennium 目录执行 `npm ci`、`npm run check`、`npm run build`，或在 Windows 按开发说明打包。
- 自动测试使用临时数据目录、假的 Steam、临时游戏和内存或临时文件夹云盘。测试会同时运行，文件只写进自己的临时目录，端口绑定 0 让系统分配，模拟的服务器先读完请求再回答。设置 LUDONIMBUS_HOME 的用例共享进程环境，需隔离或串行并还原，核心的单元测试用 `paths::TestEnv`。偶发失败要找到原因，不能靠重跑通过。构建通过不能证明按钮提交的意图正确。

## 全部同步的验收目标

用独立临时云盘分别验证桌面全库和本机 API 的两个宿主。Decky 对应 POST /v1/sync-all。异步启动成功后要等批次结束，空批次不能等不存在的单项回调。对比存档树、云端写调用与快照数、队列、状态和待办。[sync_all](../crates/core/tests/sync_all.rs) 已覆盖前三行里的关闭备份、混合库、空批次和批次中途的变化，也覆盖上传途中存档又有改动，以及准备云端时请求失败再重试，用的是模拟数据。其余是待验证的预期行为，真机都还没有验收。

| 场景 | 核对重点 |
|---|---|
| Steam 初始关闭备份；备份一次后关闭并改档 | 版本数分别保持 0 和 1，没有新上传或排队，历史可查看，本机文件不变 |
| 混合库、分组、多选、重复键和空集合 | 授权的对照游戏继续上传，空集合不得变成全库。普通游戏关闭自动同步仍可手动；Steam 只备份不得自动拉取 |
| 批次中途禁用下一项、移除游戏、切换云盘 | 通过测试同步点控制顺序。开始写入前使用最新有效配置；不可读或已删除时不能回退到陈旧资格 |
| 暂停、游戏中、忙碌、双宿主、重复请求 | 请求开始前已暂停或批次重复返回 409，中途暂停不再启动新项。释放保护后可重试 |
| 云端较新、冲突、文件夹全部或部分不可见 | 批量阶段不写游戏目录，缺失不传播为删除。用户明确选择后才能进入对应写入路径 |
| 离线、单项失败、上传后复查失败、历史队列 | 记录真实结果，排队与成功分开。离线入队后禁用，重启并联网仍冻结，重新开启先复核版本和云盘 |
| 实例首次启动前、唯一目录和多候选目录 | 沿用安装实例的规则，不能自行造目录或用别人的账号路径。窗口恢复和旧插件检查状态刷新 |

## 真机准备和反馈

用可丢弃的测试游戏、账号与独立云盘目录。涉及覆盖、升级或换盘时先另存可恢复副本，使用独立配置并确认目标。A、B 是使用同一测试云盘的独立设备或用户环境。记录提交、应用及插件版本、系统架构、宿主、触发方式、步骤、预期与实际、仍未测的组合。未经授权不操作真实用户数据。

Windows 日志位于 `%APPDATA%\Ludonimbus\logs\`，Deck 常用 `~/.config/Ludonimbus/logs/`。按需核对 runner、watcher、agent、steamplugin、sync、join、steamcloud、screenshots。只分享必要片段并先去掉个人路径、账号和令牌。标为“核实”的结果无论是否符合预期都要记录。

## 按风险选择真机场景

- **旧版与多设备**　用旧布局测试副本升级，核对旧历史可读。A、B 分别离线改档再上线，验证冲突、比较过程中另一端更新、撤销和重启。丢失测试配置后从云端恢复，检查还原到正确的本机位置。
- **平台与路径**　验证 Windows 的 Saved Games、模拟器安装版与便携版、Ryujinx / Eden 间恢复、云端导入匹配本机模拟器、Xbox 目标无存档位与重编译实例目录。拔下测试盘再挂回，检查其他设备进度未被删。
- **Steam 与掌机**　从首次引导加入 Steam，验证 Millennium 和 Decky 首装、升级、移除、切换账号及无窗口运行。对比启动前同步、退出、强制停止、休眠前上传、恢复后再次退出，时间只记一次。A 截图后 B 下载，再次同步不重复；删掉的截图不应自动回来。检查版本列表、通知和隐去收藏夹时的旧插件兼容。
- **安装与网络**　覆盖 AppImage 自安装、DroidDeck 解包、老 ARM 版与新版清单、游戏模式读取凭据、代理系统证书、InfiniCloud 新目录。实际升级前先看当期清单中的不支持组合。Google Drive、WebDAV、S3、夸克与百度 OpenList 按变更选择，换云盘复制后核对源端未丢失；解除 Switch 配对不影响其他设备的授权。
- **规则与专题**　纯规则更新用独立测试数据验证新旧客户端能读、未知规则保留内置版本。参见[成就](testing-achievements.md)、[游戏本体备份与恢复](testing-game-backup.md)，特别验证仅复用云端已有文件和换设备恢复。
