# 重构路线图

[开发约定](../../AGENTS.md) · [现行架构](../architecture.md) · [开发看板](https://github.com/users/Shupian0510/projects/1/views/1) · [Product Backlog](https://github.com/users/Shupian0510/projects/1/views/2)

这轮改动解决两个问题。用户在电脑上关掉备份后，换到掌机也应该能放心点「全部同步」。开发者改完代码后，应该能更早知道有没有出错、更早拿到可试用的安装包。

**怎样安排先后**　编号方便查找，不代表先后。先看表中的「需要先做」，再核对工单列出的依赖。P0 优先，P1 等相关功能稳定后再做，P2 按实测问题选做。同为 P0 时优先防止存档误传、覆盖或丢失。当前进度看[开发看板](https://github.com/users/Shupian0510/projects/1/views/1)，具体做法和验收条件见每行的链接。

## 优先交付

### 让检查和打包少花时间

[工程效率 #284](https://github.com/Shupian0510/Ludonimbus/issues/284) 先测时间花在哪里。E2 和 E3 可以用同一组测量结果并行试验。只有检查范围和稳定性都能保持、又能持续节省时间，才换用新方案。没有收益也记录结果，避免重复试验。

| 编号 | 要解决的问题 | 需要先做 | 工单 |
|---|---|---|---|
| A1 | [防止代码被当作文档而跳过测试，提示失效链接和容易漏查的功能](engineering-guards.md) | 无 | [#286](https://github.com/Shupian0510/Ludonimbus/issues/286) |
| E1 | [找出等待最久的步骤，说明改一处代码后先跑哪些检查](engineering-efficiency.md#e1) | 无 | [#287](https://github.com/Shupian0510/Ludonimbus/issues/287) |
| E2 | [试着同时运行多项测试，看能省多久、会不会互相干扰](engineering-efficiency.md#e2) | E1（耗时对照） | [#288](https://github.com/Shupian0510/Ludonimbus/issues/288) |
| E3 | [制作 Linux 安装包时，试着只生成一次相同的程序](engineering-efficiency.md#e3) | E1（耗时对照） | [#289](https://github.com/Shupian0510/Ludonimbus/issues/289) |

### 让「全部同步」尊重用户的备份选择

[全部同步 #285](https://github.com/Shupian0510/Ludonimbus/issues/285) 先防止误传，再让桌面和掌机使用同一套判断。B1 可以独立开始，即使后续改动要撤回，也要保留这项保护。

| 编号 | 用户应该能看到什么 | 需要先做 | 工单 |
|---|---|---|---|
| B1 | [已关闭备份的 Steam 游戏不会被「全部同步」上传](sync-all.md#b1) | 无 | [#293](https://github.com/Shupian0510/Ludonimbus/issues/293) |
| B2 | [同步途中改了设置，轮到下一款游戏时按新设置决定能否上传](sync-all.md#b2) | B1 | [#294](https://github.com/Shupian0510/Ludonimbus/issues/294) |
| B3 | [从桌面或 Decky 同步同一组选中的游戏，得到相同结果](sync-all.md#b3) | B2 | [#295](https://github.com/Shupian0510/Ludonimbus/issues/295) |
| B4 | [离线时关闭备份，重新联网后保留待传副本且不擅自发送](sync-all.md#b4) | B3 | [#296](https://github.com/Shupian0510/Ludonimbus/issues/296) |

## 数据可靠性

[数据可靠性 #300](https://github.com/Shupian0510/Ludonimbus/issues/300) 下的三项独立验收。C1、C2 为存档位置表提供证据，B2 的接口稳定后再推进 C3。

- **[C1 防止后台覆盖刚保存的设置 #301](https://github.com/Shupian0510/Ludonimbus/issues/301)（P0）**　从[配置](../../crates/core/src/config.rs)和[状态](../../crates/core/src/state.rs)已有的文件锁与原子更新出发。用两个进程并发编辑、两次写入间中断并重启的反例验证。用户设置不能被旧值覆盖，唯一待传副本可找回，重试不重复提交。出现缺口再决定是否增加存储接口。
- **[C2 升级后保留设置，遇到不支持的格式时保护存档 #302](https://github.com/Shupian0510/Ludonimbus/issues/302)（P1）**　复用 [0.6 样本](../../crates/core/tests/fixtures/cloud-0.6/)、[清单往返测试](../../crates/core/src/cloud/v2.rs)和[升级测试](../../crates/core/tests/v2_upgrade.rs)。优先验证真实恢复和上传路径。未知版本特性被拒后本机不变，未知全局特性被拒后云盘不变，迁移保留已知用户设置和队列身份。
- **[C3 在插件发布前发现它和主程序之间的通信问题 #303](https://github.com/Shupian0510/Ludonimbus/issues/303)（P1，依赖 B2）**　先检查主程序给插件的一种常用回复，涵盖成功和出错两种情况。类型变化能被插件检查发现，旧 JSON、缺字段和混装客户端仍有明确行为。按实际重复程度决定是否共享更多代码。

## 按瓶颈选做

E4～E6 只有在 E1 测出具体耗时原因且范围已确认时才启动。优先解决等待最久的环节，避免一次引入多种工具。

| 编号 | 评估方向 | 启动依据 | 工单 |
|---|---|---|---|
| E4 | [让第一个可试用的安装包早点生成](engineering-efficiency.md#e4) | 首个可用安装包主要在等待前置任务 | [#290](https://github.com/Shupian0510/Ludonimbus/issues/290) |
| E5 | [新开开发目录时复用已经编译过的依赖](engineering-efficiency.md#e5) | 独立工作树频繁重复编译相同依赖 | [#291](https://github.com/Shupian0510/Ludonimbus/issues/291) |
| E6 | [改一处代码时，减少需要重新编译的部分](engineering-efficiency.md#e6) | 职责稳定，仍有可复现的大范围重编译 | [#292](https://github.com/Shupian0510/Ludonimbus/issues/292) |

**[F 找出下一处桌面和插件行为不一致的问题 #305](https://github.com/Shupian0510/Ludonimbus/issues/305)（P2）**　B1～B4 验收后，再从冲突选择、手动备份与恢复、界面资格判断等候选中选一项。先证明同一场景在不同入口产生了不应有的差异，再决定是否复用试点方案。

## P0.6

**让不同开发会话接得上彼此的工作。**

[P0 工程约定](https://github.com/Shupian0510/Ludonimbus/pull/282)、[P0.5 跨工具交接](https://github.com/Shupian0510/Ludonimbus/pull/283)和 [P0.6.1～6 工单与看板](https://github.com/Shupian0510/Ludonimbus/pull/297)已交付。**P0.6.7** 只在重复操作值得自动化时考虑工程单入板、PR 关联和合并后更新状态。认领、验收、关单和发布决定由负责人控制。

## 交接方式

小改动直接提 PR。跨会话工作复用已有反馈或[工程工单](../../.github/ISSUE_TEMPLATE/engineering.md)。看板用 `Source` 区分用户需求、产品缺陷、工程改进、架构演进，用 `Kind` 区分汇总目标（Epic）、用户可验收的结果（Story）、技术工作或决策（Task）、缺陷修复（Bug）。Epic 只汇总，能独立交付的 Story 无需再拆。

[分工与交接](../pm.md)说明 PM 如何维护待办、委托本机查询和安排独立审查。[开发队列](https://github.com/users/Shupian0510/projects/1/views/3)只列可执行与开发中的具体工单，[独立审查](https://github.com/users/Shupian0510/projects/1/views/4)跟踪待验收项。进度看 GitHub，路线图只随方向、依赖和长期边界变化。

## 提案评审

**[D0 讨论如何记录和更新存档位置 #304](https://github.com/Shupian0510/Ludonimbus/issues/304)（P1）**　例如，规则更新后发现一个新目录，是自动加入还是先问用户？这一步只记录决策与未决项。实施依赖 C1、C2 和单独批准。先讨论[提案](../proposals/save-model.md)第 12 节的产品选择，并补齐以下设计证据。

- 降级再升级时如何识别旧字段和新表分别被改、双方都改或指纹丢失。保留用户编辑。
- 外接盘重挂载和文件系统标识不稳定时如何降级。不得凭目录身份变化推断删除。
- 多个来源指向同一目录但过滤条件不同，如何保留用户禁用和处理冲突。
- 对照测试如何区分必须一致的结果与已确认修复的差异。未解释差异阻止相应游戏切换。
- 如何复用同一次 Ludusavi 输出，把对照放在测试或后台，避免增加游戏启动等待。
- 配置、状态和写入清单如何在并发与崩溃后安全恢复。

只读展示、对照、按游戏切换、清退旧路径是候选顺序。每一步的授权和回滚条件单独确认。
