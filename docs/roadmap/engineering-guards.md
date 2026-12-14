# A1 工程检查补强

[进度与依赖](README.md) · [贡献流程](../../CONTRIBUTING.md) · [发布流程](../release-process.md)

目标是让文档分支权限、构建范围和影响提示都能由测试验证。本任务不改应用行为、插件、存档格式或远端设置。

## 先复现

记录 `origin/dev` 和 `origin/main` 的提交，分别检查两侧实际使用的工作流。评审时 `dev 0044cbf` 的 [checkMain](../../scripts/check-engineering.mjs) 只按分支名放行 `docs/*`，`main 8976f84` 尚无该脚本。在 dev 修好后，报告何时会对 main 生效。

在[脚本测试](../../scripts/check-engineering.test.mjs)中先证明两个反例。模拟文档分支修改 `crates/core/src/snapshot.rs`，再模拟同一 PR 同时改动已命中和未命中的模块。文件模式和改名用临时 Git 仓库验证。不要向 main 发送测试 PR。

## 工作与验收

| 检查 | 需要证明的结果 |
|---|---|
| 提向 main 的文档分支 | 先盘点已发布文档及静态素材，列出允许的路径与文件类型。合法页面和截图通过。混入 Rust、TS、脚本、工作流、依赖文件、站点构建配置或主题代码均拒绝。不能把整个 website 视作纯文档 |
| 差异边界 | 复用现有差异读取和普通文件模式检查。覆盖新增、删除、修改、改名两端、特殊文件名、空差异、权限变化和符号链接。保留 dev、hotfix 和纯规则分支的发布约束 |
| 构建条件 | 单独核对 [CI](../../.github/workflows/ci.yml) 的构建跳过逻辑。无法确认范围时保留构建，检查读取失败时报告错误。纯文档 PR 仍执行 meta 和 ok |
| 文档入口 | 将 [README](../../README.md)、[中文首页](../../README.zh-CN.md)、[规则说明](../../rules/README.md)和 [Claude 入口](../../CLAUDE.md)纳入默认扫描。验证真实链接通过，错误路径和标题失败 |
| 能力匹配 | 只维护一份[影响表](../feature-matrix.md)。按职责补齐下列路径，优先复用目录前缀。关联实际测试，缺口明确写出 |
| 未归类提示 | 逐文件提示未命中的核心、Tauri、手写前端和插件代码。测试全未命中、部分命中、目录匹配和生成绑定单独汇总。限制摘要长度，对文件名安全转义。提示不要求每端都改 |

首批核对 [快照](../../crates/core/src/snapshot.rs)、[云端库](../../crates/core/src/cloud/library.rs)、[本体备份](../../crates/core/src/gamebackup/)、[成就](../../crates/core/src/achievements/)、[时长](../../crates/core/src/playtime.rs)、[时长命令](../../app/src-tauri/src/commands/playtime.rs)、[美术同步](../../crates/core/src/artsync.rs)和[存档库](../../app/src/components/SaveLibrary.tsx)。直接路径命中数不能说明测试覆盖率。

## 完成与回滚

运行[交接检查](README.md#交接方式)与 `git diff --check`，提交前对照实际输出确认正反例、混合路径摘要、旧规则回归和 CI 汇总。报告本地验证与远端实际生效范围。若需拆分，先交付分支与链接检查，余项留在 A1。回滚时仅撤回有问题的检查或提示，不放宽已有规则分支约束。
