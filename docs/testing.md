# 验证与真机回归

从[影响表](feature-matrix.md)选相关入口。只跑过静态检查、共用代码或模拟测试时，按实际范围汇报。每个版本在[当期清单](testing-v1.2.0.md)增列变化、旧版本升级与特定设备限制。发布后提炼可复用案例，再归档版本清单。旧版记录不代表当前已通过。

## 自动检查

先按[开发说明](development.md)准备依赖。静态规范检查和核心测试用例可分别执行。

```powershell
node scripts/check-engineering.mjs
node --test scripts/check-engineering.test.mjs
cargo test -p ludonimbus-core --test local_api --test sync_policy --test sync_choice
cargo test -p ludonimbus-core --test saves_missing --test files_not_here --test cloud_import
```

- Rust、Tauri、前端按 [AGENTS.md](../AGENTS.md) 执行对应构建和检查。界面按 [UI 验证清单](ui-design.md)检查中英文、窄窗、键盘和隐藏窗口。手柄专测高亮、返回、屏幕键盘、弹窗和焦点恢复。
- 在 plugin-decky 目录执行 `npm ci`、`npm run check`、`npm test`、`npm run build` 和 `python3 -m unittest test_main`。收藏夹测试覆盖两个插件。在 plugin-millennium 目录执行 `npm ci`、`npm run check`、`npm run build`，或在 Windows 按开发说明打包。
- 自动测试使用临时数据目录、假的 Steam、临时游戏和内存或临时文件夹云盘。设置 LUDONIMBUS_HOME 的用例共享进程环境，需隔离或串行并还原。构建通过不能证明按钮提交的意图正确。

## 全部同步的验收目标（尚待实施）

用独立临时云盘分别验证桌面全库和本机 API 的两个宿主。Decky 对应 POST /v1/sync-all。异步启动成功后要等批次结束，空批次不能等不存在的单项回调。对比存档树、云端写调用与快照数、队列、状态和待办。下面列出待验证的预期行为。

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
