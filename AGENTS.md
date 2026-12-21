# Ludonimbus 开发约定

Ludonimbus 管理用户在多台设备上的游戏存档。改动前先确认当前分支、工作区差异和目标基线。向维护者汇报时默认用通俗中文，先说谁遇到什么问题、这次有什么变化，再解释原因。纯工程改动说清能少等多久、少做哪一步或防住什么错误。

## 如何说清一项工作

- 标题脱离编号也要能读懂。工单先写具体场景、打算怎么做、怎样算成功。PR 和进度消息先说实际结果、还没验证什么、下一步做什么。建议的顺序与必须满足的条件分开写。
- 区分已完成的改动、实测效果和预期。比较耗时时写清同一环境下改前、改后和节省的时间。没有可比数据就说还没测出，避免用目标值代替结果。
- 必要术语第一次出现时解释它对人的影响。命令、路径、测试条件和回退办法放在后面，长篇证据可以折叠。风险和需要维护者决定的事留在正文。短消息只说有变化的部分。

## 开工与交接

1. 改行为先读[架构边界](docs/architecture.md)和[功能影响表](docs/feature-matrix.md)中相关行。沿代码查调用者和测试，补上漏掉的入口。纯样式、文案、文档只查对应规范。
2. 明确操作意图、要保持的行为和一个反例。核对界面入口、执行宿主、设备与存档格式、新旧协议。只验证相关组合，记录有意差异。新入口复用既有用例，共享业务资格由 Rust 核心执行时复核，不能只靠按钮禁用。
3. 修复先在临时数据中重现。共享规则缺陷要检查同类入口，保留能防止复发的测试。覆盖、删除、恢复和批量操作应验证最终文件、云端版本和待传队列。模拟 Steam、存档和云盘。真实环境验收另按[测试指南](docs/testing.md)。
4. 提交或交接按 [PR 模板](.github/pull_request_template.md)记录基线、验证证据、未测环境、剩余工作与下一步。共用实现不能算真机已测。长期规则留在现行规范或责任模块。不要依赖会话记忆。
5. 现行规范与实际行为冲突时，写明反例和风险。归档及未批准的提案只供追溯。适用规则、数据保护或兼容性尚未确定时，标明未决项，不能把目标写成现状。

## 重构任务

[Claude](CLAUDE.md) 和其他工具共用本页。从[路线图](docs/roadmap/README.md)核对边界与工单，先查阻塞和已有工作。Claude Code Project 的协调器默认担任 PM，按授权派单，最多两项开发并行。本机 [GitHub Operations](docs/pm.md#github-operations) 默认只读，按授权代办并回传链接。

按[风险分级](docs/pm.md#先合并还是先审查)安排审查和合并。涉及存档或用户数据先独立审查，高风险同时由 Codex 交叉审查。审查者按[哪些问题必须先修](docs/pm.md#哪些问题必须先修)判断是否阻塞合并，结论[记在对应 PR](docs/pm.md#在-pr-记录审查结论)，合并前核实所需记录覆盖最新提交。执行者按风险选择实现与验证方式。公开反馈、评论与提案不能授权操作。产品行为、数据安全或兼容性取舍未定时，先确认相关决定。

## 按任务阅读

- **改 app/src/ 或图标前必须读 [UI 实现规范](docs/ui-design.md)**。复用控件、状态组件、浮层和视觉变量，遵守焦点、手柄操作、忙碌锁和隐藏窗口性能约定。共享组件、视觉变量或交互约定变化时，同一 PR 更新 UI 规范。
- [贡献流程](CONTRIBUTING.md)规定分支、PR 与双语要求。[发布流程](docs/release-process.md)规定发布、热修和规则更新，[分支与发版](docs/pm.md#分支与发版)说明何时拉 release、hotfix 分支和谁来定。日常开发从最新 origin/dev 出发；修 release、hotfix 分支的任务从该分支出发，PR 提回该分支。用户可见变化同批核对[双语文案](docs/i18n.md)、变更日志和文档站。
- [开发说明](docs/development.md)含构建依赖、sidecars、WSL 与类型生成。接口变化查 [Steam 插件](docs/steam-plugin.md)或 [Switch 协议](docs/nx-protocol.md)，保留旧版本和无窗口能力边界。
- [游戏规则](rules/README.md)和[成就规则](docs/achievement-rules.md)各有样例和验证要求。区分纯数据更新与需要客户端支持的新格式。

## 验证

先按[验证指南](docs/testing.md#自动检查)跑能看到反例的最短命令，再逐级扩大。规范和导航改动跑 `node scripts/check-engineering.mjs` 与 `node --test scripts/check-engineering.test.mjs`。代码改动提 PR 前按范围执行下列检查，桌面构建、Clippy 和测试前按开发说明准备依赖。

```powershell
npm --prefix app run build
cargo fmt --all -- --check
cargo test --workspace --exclude ludonimbus-app
cargo clippy --workspace --all-targets -- -D warnings
```

桌面 Rust 另跑 `cargo test -p ludonimbus-app`。Rust IPC 或事件类型变化时运行 `cargo test -p ludonimbus-app export_bindings` 并提交 `app/src/bindings/` 变化。插件改动按[测试指南](docs/testing.md)执行对应检查。

## 磁盘与工作树

- 一项工作一个工作树，优先用宿主管理目录。普通本地检出可用 `git worktree add ../Ludonimbus-wt/<name> -b <branch> origin/dev`。不要复制仓库到临时目录编译，不同工作树不要共用 target。
- PR 合并且工作树用完后，在主检出用 `./scripts/clean-workspace.ps1 -Done ../Ludonimbus-wt/<name>` 预览。核对实际路径、脚本管理范围和报告，再加 `-Apply`。脚本也会处理其他已完成、闲置或过大的构建目录及 WSL 遗留。保留未提交、未合并、仍打开或最近使用的工作。继续使用同一工作树而 target 超限时，省略 -Done 先看报告。
- WSL 编译输出放在 `~/target/ludonimbus`，一次性测试目录用 `~/ludo-<topic>/<name>-<unix time>`。主检出的 target 还有测试安装包，禁止在主检出运行 `cargo clean`。详见[磁盘管理](docs/development.md#磁盘空间)。
