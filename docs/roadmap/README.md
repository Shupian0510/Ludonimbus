# 重构路线图

[开发约定](../../AGENTS.md) · [现行架构](../architecture.md) · [开发看板](https://github.com/users/Shupian0510/projects/1/views/1) · [任务清单](https://github.com/users/Shupian0510/projects/1/views/2)

路线图说明方向和依赖，工单给出可验证的结果，执行者自行选择实现、工具和测试组合。阶段编号表示工作范围，执行顺序看依赖与 Issue 优先级。P0 优先交付，P1 在相应边界稳定后推进，P2 按瓶颈选做。同为 P0 时优先防止存档误传、覆盖或丢失。

## 优先交付

- **A1 与[工程效率 #284](https://github.com/Shupian0510/Ludonimbus/issues/284)**　补明确的检查缺口，缩短反馈时间。E1 给出可比较的基线，E2 和 E3 可并行。相同覆盖下没有稳定收益的方案可以放弃，留下证据即可。
- **[全部同步 #285](https://github.com/Shupian0510/Ludonimbus/issues/285)**　B1 不等效率优化。先保护已关闭备份的游戏，再沿 B2 → B3 → B4 收敛执行入口、验证跨端结果和后台队列。后续重构回滚也要保留 B1 保护。

| 编号 | 目标与技术边界 | 前置 | 工单 |
|---|---|---|---|
| A1 | [文档分支检查、断链范围与未归类提示](engineering-guards.md) | P0 | [#286](https://github.com/Shupian0510/Ludonimbus/issues/286) |
| E1 | [建立耗时基线，复用常用验证命令](engineering-efficiency.md#e1) | P0 | [#287](https://github.com/Shupian0510/Ludonimbus/issues/287) |
| E2 | [试用 cargo-nextest 并验证测试隔离](engineering-efficiency.md#e2) | E1 | [#288](https://github.com/Shupian0510/Ludonimbus/issues/288) |
| E3 | [减少重复编译，缓存 ARM Ludusavi](engineering-efficiency.md#e3) | E1 | [#289](https://github.com/Shupian0510/Ludonimbus/issues/289) |
| B1 | [复现并保护已关闭备份的游戏](sync-all.md#b1) | P0 | [#293](https://github.com/Shupian0510/Ludonimbus/issues/293) |
| B2 | [Rust 统一批次与写入资格，先接本机 API](sync-all.md#b2) | B1 | [#294](https://github.com/Shupian0510/Ludonimbus/issues/294) |
| B3 | [桌面接入，建立跨端契约测试](sync-all.md#b3) | B2 | [#295](https://github.com/Shupian0510/Ludonimbus/issues/295) |
| B4 | [后台冻结与重新发送待传内容](sync-all.md#b4) | B3 | [#296](https://github.com/Shupian0510/Ludonimbus/issues/296) |

## 数据可靠性

- **C1 并发与中断恢复（P0）**　从[配置](../../crates/core/src/config.rs)和[状态](../../crates/core/src/state.rs)已有的文件锁与原子更新出发。用两个进程并发编辑、两次写入间中断并重启的反例验证。用户设置不能被旧值覆盖，唯一待传副本可找回，重试不重复提交。出现缺口再决定是否增加存储接口。
- **C2 历史兼容（P1）**　复用 [0.6 样本](../../crates/core/tests/fixtures/cloud-0.6/)、[清单往返测试](../../crates/core/src/cloud/v2.rs)和[升级测试](../../crates/core/tests/v2_upgrade.rs)。优先验证真实恢复和上传路径。未知版本特性被拒后本机不变，未知全局特性被拒后云盘不变，迁移保留已知用户设置和队列身份。
- **C3 接口类型（P1，依赖 B2）**　先验证一个稳定的本机 API 响应和错误。类型变化能被插件检查发现，旧 JSON、缺字段和混装客户端仍有明确行为。按实际重复程度决定是否共享更多代码。

## 按瓶颈选做

以下 P2 任务只有在 E1 指向具体瓶颈且范围已确认时才启动。优先解决用户等待最久的环节，避免一次引入多种工具。

| 编号 | 评估方向 | 启动依据 | 工单 |
|---|---|---|---|
| E4 | [开发包调度](engineering-efficiency.md#e4) | 首个可用安装包主要在等待前置任务 | [#290](https://github.com/Shupian0510/Ludonimbus/issues/290) |
| E5 | [跨工作树缓存](engineering-efficiency.md#e5) | 独立工作树频繁重复编译相同依赖 | [#291](https://github.com/Shupian0510/Ludonimbus/issues/291) |
| E6 | [Rust 模块边界](engineering-efficiency.md#e6) | 职责稳定，仍有可复现的大范围重编译 | [#292](https://github.com/Shupian0510/Ludonimbus/issues/292) |

## P0.6

[P0 工程约定](https://github.com/Shupian0510/Ludonimbus/pull/282)、[P0.5 跨工具交接](https://github.com/Shupian0510/Ludonimbus/pull/283)和 [P0.6.1～6 工单与看板](https://github.com/Shupian0510/Ludonimbus/pull/297)已交付。**P0.6.7** 只在重复操作值得自动化时考虑工程单入板、PR 关联和合并后更新状态。认领、验收、关单和发布决定由负责人控制。

## 交接方式

- 小改动直接提 PR。需要跨会话协作时用[工程工单](../../.github/ISSUE_TEMPLATE/engineering.md)写清范围与可观察结果，开工前确认依赖和已有工作。进度变化时更新看板，阻塞或剩余工作留在工单，验证证据放在 PR，不确定的排期和执行者留空。
- [PR](../../.github/pull_request_template.md) 用 `Refs #编号` 引用工单，给出实际验证与未测风险。共享规则修复要检查其他调用者。涉及存档写入、迁移或兼容性的高风险改动重点独立复核反例和回滚办法。
- 默认分支是 `main`。内部工单合入 `dev` 且验收满足后关闭，部分交付保留剩余项。用户反馈跟到实际发布。回滚时恢复相应状态。路线图只随方向、依赖和长期边界变化。

## 提案评审

**D 存档位置表**　依赖 C1、C2 和单独批准。先讨论[提案](../proposals/save-model.md)第 12 节的产品选择，并补齐以下设计证据。

- 降级再升级时如何识别旧字段和新表分别被改、双方都改或指纹丢失。保留用户编辑。
- 外接盘重挂载和文件系统标识不稳定时如何降级。不得凭目录身份变化推断删除。
- 多个来源指向同一目录但过滤条件不同，如何保留用户禁用和处理冲突。
- 对照测试如何区分必须一致的结果与已确认修复的差异。未解释差异阻止相应游戏切换。
- 如何复用同一次 Ludusavi 输出，把对照放在测试或后台，避免增加游戏启动等待。
- 配置、状态和写入清单如何在并发与崩溃后安全恢复。

只读展示、对照、按游戏切换、清退旧路径是候选顺序。每一步的授权和回滚条件单独确认。
