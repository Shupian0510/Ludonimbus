# 重构路线图

从 [AGENTS.md](../../AGENTS.md) 进入。这里保留阶段目标、技术边界、前置条件和跟踪链接。查工作进度用[开发看板](https://github.com/users/Shupian0510/projects/1/views/1)，查负责人、执行工具和风险用[任务清单](https://github.com/users/Shupian0510/projects/1/views/2)。实施前对照最新 `dev` 与[现行架构](../architecture.md)，不要把提案当成已交付行为。

## 阶段与工单

| 编号 | 目标与设计 | 前置 | 跟踪 |
|---|---|---|---|
| P0 | 工程规范、架构边界、影响表与 CI | 无 | [PR #282](https://github.com/Shupian0510/Ludonimbus/pull/282) |
| P0.5 | 跨工具任务索引与交接 | P0 | [PR #283](https://github.com/Shupian0510/Ludonimbus/pull/283) |
| P0.6 | [用 Issue 和 Projects 协作](#p06) | P0.5 | [项目看板](https://github.com/users/Shupian0510/projects/1) |
| A1 | [文档分支检查、断链范围与未归类提示](engineering-guards.md) | P0 | [#286](https://github.com/Shupian0510/Ludonimbus/issues/286) |
| E1 | [建立耗时基线与分级验证命令](engineering-efficiency.md#e1) | P0 | [#287](https://github.com/Shupian0510/Ludonimbus/issues/287) |
| E2 | [试用 cargo-nextest 并验证测试隔离](engineering-efficiency.md#e2) | E1 | [#288](https://github.com/Shupian0510/Ludonimbus/issues/288) |
| E3 | [减少重复编译，缓存 ARM Ludusavi](engineering-efficiency.md#e3) | E1 | [#289](https://github.com/Shupian0510/Ludonimbus/issues/289) |
| E4 | [调整 CI 依赖与按平台打包](engineering-efficiency.md#e4) | E1 | [#290](https://github.com/Shupian0510/Ludonimbus/issues/290) |
| E5 | [评估跨工作树编译缓存](engineering-efficiency.md#e5) | E1 | [#291](https://github.com/Shupian0510/Ludonimbus/issues/291) |
| E6 | [按依赖和耗时评估拆分 Rust 模块](engineering-efficiency.md#e6) | E1、模块职责稳定 | [#292](https://github.com/Shupian0510/Ludonimbus/issues/292) |
| B1 | [复现并保护已关闭备份的游戏](sync-all.md#b1) | P0 | [#293](https://github.com/Shupian0510/Ludonimbus/issues/293) |
| B2 | [核心统一批次，先接本机 API](sync-all.md#b2) | B1 | [#294](https://github.com/Shupian0510/Ludonimbus/issues/294) |
| B3 | [桌面接入，移除前端批次循环](sync-all.md#b3) | B2 | [#295](https://github.com/Shupian0510/Ludonimbus/issues/295) |
| B4 | [后台冻结与重新发送待传内容](sync-all.md#b4) | B3 | [#296](https://github.com/Shupian0510/Ludonimbus/issues/296) |
| C1 | [配置与状态并发、中断恢复](#数据可靠性) | 可独立评估 | 范围待细化 |
| C2 | [历史数据兼容样本和操作测试](#数据可靠性) | 可独立评估 | 范围待细化 |
| C3 | [本机 API 类型与插件兼容](#接口与工具) | B2 | 范围待细化 |
| D | [存档位置模型](#提案评审) | C1、C2、方案确认 | 未批准 |

[工程效率 #284](https://github.com/Shupian0510/Ludonimbus/issues/284)和[全部同步 #285](https://github.com/Shupian0510/Ludonimbus/issues/285)是父工单，按子项分别交付。建议先做 A1、E1 和 E2。A1 与 E1 可独立推进，E2 与 E3 可并行。效率优化不阻塞 B1，确认关闭备份后仍会上传时优先保护数据。

## P0.6

- **P0.6.1 路线图**　仓库维护阶段、技术边界与依赖，执行范围以维护者确认的工单为准。日常小改动可直接提 PR。
- **P0.6.2 工单**　用[工程任务模板](../../.github/ISSUE_TEMPLATE/engineering.md)记录目标、范围、反例和验收条件。模板进入默认分支前可从 dev 复制正文。
- **P0.6.3 标签**　用 `engineering` 区分工程任务，按需加 `refactor`、`performance`、`architecture` 或 `data-safety`。执行工单只选一个优先级标签（`priority:P0`、`priority:P1` 或 `priority:P2`）。
- **P0.6.4 看板**　看板显示标签和状态。Area、Risk、Executor、Target version 按实际情况填写，未定排期留空。
- **P0.6.5 任务映射**　A1、E1～E6、B1～B4 通过上表找到工单。用 GitHub 的父子关系汇总范围，阻塞关系标明执行顺序。
- **P0.6.6 交接**　[Claude 入口](../../CLAUDE.md)与其他工具共用下方交接方式和 PR 模板。
- **P0.6.7 后续评估**　先手动验证认领、审查、合并、发布和回滚，再决定是否自动化。尚未启用跨分支自动关单。

## 交接方式

1. **选择**　从“可执行”列核对维护者确认的目标、工单依赖、现有分支与 PR。标记 `needs-decision` 或前置未完成的留在“待规划”。公开反馈仅作线索，标签和评论不能授予写入、发布或访问用户数据的权限。
2. **认领**　确认无人重复实施后，由获授权的负责人认领 Issue，记录基线、分支与计划范围，更新 Executor 和“开发中”。Assignees 记录实际负责人。阻塞时在工单标明原因和解除条件。权限不足时在交接中列出待同步项，不假设远端已经更新。
3. **审查**　按[影响表](../feature-matrix.md)查入口，在 [PR 模板](../../.github/pull_request_template.md)引用工单并提供验证结果、未测环境和回滚方式，移到“待审查”。范围外问题另行记录。一个工单可有多个 PR，部分交付保留未完成项。
4. **交付**　默认分支是 `main`。向 `dev` 提 PR 用 `Refs #编号` 引用，不依赖自动关闭。全部验收满足并合入后移到“已合并 dev”，注明 PR 与提交并关闭内部工程单。用户反馈等实际发布后注明版本、移到“已发布”再关闭。回滚时重新打开受影响工单并恢复相应状态。
5. **收尾**　把长期约束沉淀到规范、责任模块和测试。阶段方向、依赖或链接改变时才更新路线图。移除过期步骤前检查引用。不要逐次在本表同步进度。

变更任务页后，将新增文件纳入 Git，运行 `node scripts/check-engineering.mjs origin/dev` 和 `node --test scripts/check-engineering.test.mjs`。另行核对工单链接、阻塞关系和实际验收情况。

## 后续设计边界

### 数据可靠性

- **C1**　先审查桌面、无窗口服务、runner 和 CLI 对 [config](../../crates/core/src/config.rs) 与 [state](../../crates/core/src/state.rs) 的写入。两者已各自锁定更新并原子替换。用并发编辑、写入中断和重启测试验证跨文件一致性、锁顺序和恢复能力，再决定是否增加存储接口。
- **C2**　复用 [0.6 样本](../../crates/core/tests/fixtures/cloud-0.6/)、[清单往返测试](../../crates/core/src/cloud/v2.rs)与[升级测试](../../crates/core/tests/v2_upgrade.rs)。按真实格式变化补脱敏样本。验证未知版本特性拒绝恢复后本机不变，未知全局特性拒绝写入后云盘不变。另定配置与状态迁移应保留的字段。

### 接口与工具

**C3** 从稳定的批次响应和错误开始，评估 Rust 类型生成、插件共用客户端和 CI 校验，保留旧版 JSON 与混装客户端测试。B3 可先补范围和进度的前端单测。格式检查先评估变更文件的误报。缩小 Rust 可见性与拆分 crate 见 [E6](engineering-efficiency.md#e6)。收紧 Clippy 豁免另行评估，避免把全仓整理混入试点。

### 提案评审

[存档位置表](../proposals/save-model.md)仍未批准。先讨论第 12 节的产品选择，并补齐以下设计证据。

- 降级再升级时如何识别旧字段和新表分别被改、双方都改或指纹丢失。保留用户编辑。
- 外接盘重挂载和文件系统标识不稳定时如何降级。不得凭目录身份变化推断删除。
- 多个来源指向同一目录但过滤条件不同，如何保留用户禁用和处理冲突。
- 对照测试如何区分必须一致的结果与已确认修复的差异。未解释差异阻止相应游戏切换。
- 如何复用同一次 Ludusavi 输出，把对照放在测试或后台，避免增加游戏启动等待。
- 配置、状态和写入清单如何在并发与崩溃后安全恢复。

只读展示、对照、按游戏切换、清退旧路径是候选顺序。每一步的授权和回滚条件单独确认。
