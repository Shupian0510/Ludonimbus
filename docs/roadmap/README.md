# 路线图

[开发约定](../../AGENTS.md) · [现行架构](../architecture.md) · [开发看板](https://github.com/users/Shupian0510/projects/1/views/1) · [Product Backlog](https://github.com/users/Shupian0510/projects/1/views/2)

1.x 先把同步和基础功能打磨好，2.0 再改名 Ludocloud 并加入新功能，见[版本规划](#版本规划)。

眼下先让用户在电脑上关掉备份后，换到掌机也能放心点「全部同步」。同时缩短开发者等测试、等安装包的时间。后续逐步让其他操作在不同设备上表现一致，减少更新界面或插件时意外破坏旧功能的机会。

**怎样安排先后**　编号方便查找，不代表先后。先看表中的「需要先做」，再核对工单列出的依赖。P0 优先，P1 等相关功能稳定后再做，P2 按实测问题选做。同为 P0 时优先防止存档误传、覆盖或丢失。当前进度看[开发看板](https://github.com/users/Shupian0510/projects/1/views/1)，具体做法和验收条件见每行的链接。

## 版本规划

维护者 2026-12-21 给出的方向是先在 1.x 把同步和基础功能打磨好，再开发 2.0。

- **1.2.0，之后可能再发一个 1.3.0**　不做特别大的改动，把同步做到非常好用。各平台共用一套同步逻辑，规则和同步逻辑分开，可以持续加新规则，多个平台都支持得好。架构和开发流程也在这个阶段打磨好。
- **2.0**　改名 **Ludocloud**，统一各平台的界面，加入状态显示和联机存档两块新功能。内容和动工前要先定的事见 [2.0 规划](ludocloud.md)。

本页下面的任务都属于 1.x 阶段，其中哪些要在 2.0 之前做完还没有定。1.x 期间产品、安装包和文档继续叫 Ludonimbus，界面仍按现行的 [UI 实现规范](../ui-design.md)做。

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

[数据可靠性 #300](https://github.com/Shupian0510/Ludonimbus/issues/300) 下的各项独立验收。C1、C2 为存档位置表提供证据，B2 的接口稳定后再推进 C3。

- **[C1 防止后台覆盖刚保存的设置 #301](https://github.com/Shupian0510/Ludonimbus/issues/301)（P0）**　从[配置](../../crates/core/src/config.rs)和[状态](../../crates/core/src/state.rs)已有的文件锁与原子更新出发。用两个进程并发编辑、两次写入间中断并重启的反例验证。用户设置不能被旧值覆盖，唯一待传副本可找回，重试不重复提交。出现缺口再决定是否增加存储接口。
- **[C2 升级后保留设置，遇到不支持的格式时保护存档 #302](https://github.com/Shupian0510/Ludonimbus/issues/302)（P1）**　复用 [0.6 样本](../../crates/core/tests/fixtures/cloud-0.6/)、[清单往返测试](../../crates/core/src/cloud/v2.rs)和[升级测试](../../crates/core/tests/v2_upgrade.rs)。优先验证真实恢复和上传路径。未知版本特性被拒后本机不变，未知全局特性被拒后云盘不变，迁移保留已知用户设置和队列身份。
- **[C3 在插件发布前发现它和主程序之间的通信问题 #303](https://github.com/Shupian0510/Ludonimbus/issues/303)（P1，依赖 B2）**　先检查主程序给插件的一种常用回复，涵盖成功和出错两种情况。类型变化能被插件检查发现，旧 JSON、缺字段和混装客户端仍有明确行为。按实际重复程度决定是否共享更多代码。
- **[C4 断网、文件被占用或中途退出时，自动检查会不会弄错存档 #356](https://github.com/Shupian0510/Ludonimbus/issues/356)（P1，依赖 B2 和 [#344](https://github.com/Shupian0510/Ludonimbus/issues/344)）**　把审查时临时写的测试留在项目里一直跑，Windows 和 Linux 都跑。每次只制造一处故障。不问用户就换掉还没上传的进度、存档找不回来、没传却显示「已上传」、故障消失后恢复不了，出现任何一种就算失败。建议排在 I1 前面或同时做，当它的安全网。
- **[C5 试一试用本机数据库保存同步记录 #360](https://github.com/Shupian0510/Ludonimbus/issues/360)（P2）**　设置、同步位置和待传清单现在分在几个文件里，程序中途退出就可能对不上。先在各平台试验能不能一次写完、会不会变慢、坏了怎么找回，写成一页结论，不改产品。C1 留下的「要不要换存储」由它回答。
- **[C6 把设置、同步位置和待传清单放进一个数据库 #361](https://github.com/Shupian0510/Ludonimbus/issues/361)（P2，依赖 C5，待维护者决定）**　C5 的结论支持，维护者也决定要换，才开始做。建议放在 1.3.0 最后，来不及就排在 2.0 的新功能前面。升级时先留好原来的文件，出错能退回。

## 按瓶颈选做

E4 只有在 E1 测出具体耗时原因且范围已确认时才启动。优先解决等待最久的环节，避免一次引入多种工具。E5、E6 能省的时间太少，维护者 2026-12-20 决定不做。

| 编号 | 评估方向 | 启动依据 | 工单 |
|---|---|---|---|
| E4 | [让第一个可试用的安装包早点生成](engineering-efficiency.md#e4) | 首个可用安装包主要在等待前置任务 | [#290](https://github.com/Shupian0510/Ludonimbus/issues/290) |
| E5 | [新开开发目录时复用已经编译过的依赖](engineering-efficiency.md#e5) | 不做。新工作树第一次全套检查最多省约 3 分钟 | [#291](https://github.com/Shupian0510/Ludonimbus/issues/291) |
| E6 | [改一处代码时，减少需要重新编译的部分](engineering-efficiency.md#e6) | 不做。重新编译只占完整回归约一成 | [#292](https://github.com/Shupian0510/Ludonimbus/issues/292) |

## 长期重构

每个方向先解决一个能复现的问题。父工单只汇总，实施前再拆成能单独验收的小任务。具体的存档风险发现后立即单独跟进，例如[重新加入游戏后旧进度覆盖新进度的风险 #321](https://github.com/Shupian0510/Ludonimbus/issues/321)和[断电后上传不完整存档的风险 #322](https://github.com/Shupian0510/Ludonimbus/issues/322)。两者的证据和优先级分别看工单。

| 方向 | 希望改善什么 | 何时安排下一项 |
|---|---|---|
| [F 统一跨端操作 #305](https://github.com/Shupian0510/Ludonimbus/issues/305) | 从桌面、插件或后台操作同一份存档，用户的选择都应得到尊重。候选包括冲突选择、手动备份、保护与恢复、备份开关、游戏启动和退出时的自动同步、离线待传，以及按钮能否操作和原因提示。 | B1～B4 验收后，对照同一份存档，选出一个有实际差异、风险最高的场景。保留有意的平台差异。 |
| [G 让界面错误更早暴露 #323](https://github.com/Shupian0510/Ludonimbus/issues/323) | 改动代码后，能自动发现进度算错、按钮状态有误或手柄焦点丢失。 | 从 [G1 导入进度测试 #324](https://github.com/Shupian0510/Ludonimbus/issues/324) 开始，可独立验证。再根据实际问题扩展到双语显示、样式检查和复杂页面整理。 |
| [H 保护插件兼容性 #325](https://github.com/Shupian0510/Ludonimbus/issues/325) | 主程序和 Steam 插件分开升级后，仍能正确显示结果。 | C3 验收后再选下一条消息。对比 Decky 和 Millennium 的重复处理，验证旧版能否继续使用，再决定是否共用类型和代码。 |
| [I 理清核心代码的职责 #326](https://github.com/Shupian0510/Ludonimbus/issues/326) | 修改一条规则时能查清谁在调用，避免某个入口漏掉检查。 | 先做 [I1～I3](#理清核心代码的职责)，不拆 Rust 工程。能否独立测试、是否减少遗漏，单独评价。编译速度另看 E6。 |

**让检查跟着实际问题走。** 例如某个入口曾经绕过备份开关，就用同一组存档从多个入口重现错误，把保护用户选择的测试保留下来。 纯数据和判断规则应能脱离平台、云盘和界面验证。平台探测、云盘读写、同步执行与各端共用的操作入口逐步明确职责。先用类型、模块可见性或自动测试守住已验证的规则。重要取舍在责任模块或现行规范中留下理由、反例和回退办法。需要拆分 Rust 工程时另行评估。

### 理清核心代码的职责

I1、I2（P1）决定存档能不能上传、归谁同步，属于高风险，要过[两道审查](../pm.md#开发与审查)。I3（P2）不改变程序的行为。

| 编号 | 要解决的问题 | 需要先做 | 工单 |
|---|---|---|---|
| I1 | 每次上传或覆盖存档前，都按用户最新的设置再核对一次。现在漏掉一个入口，存档就可能传错 | B2、[#344](https://github.com/Shupian0510/Ludonimbus/issues/344) 和 [#347](https://github.com/Shupian0510/Ludonimbus/issues/347)，#347 是它的第一步。不放进 1.2.0，建议先有 C4，并排在 B4 前面 | [#357](https://github.com/Shupian0510/Ludonimbus/issues/357) |
| I2 | 直接记下每款 Steam 游戏归谁同步，不再靠多项设置去猜。猜错时，可能没人同步，也可能两边互相覆盖 | [#344](https://github.com/Shupian0510/Ludonimbus/issues/344)。写代码前先请维护者看设计，建议排在 I1 后面 | [#358](https://github.com/Shupian0510/Ludonimbus/issues/358) |
| I3 | 给核心代码分层，自动拦住底层反过来依赖上层的写法。以后改一条规则，更容易查清会影响哪里 | 无。建议等 B2 和 [#344](https://github.com/Shupian0510/Ludonimbus/issues/344) 合入后，分小步做 | [#359](https://github.com/Shupian0510/Ludonimbus/issues/359) |

## P0.6

**让不同开发会话接得上彼此的工作。**

[P0 工程约定](https://github.com/Shupian0510/Ludonimbus/pull/282)、[P0.5 跨工具交接](https://github.com/Shupian0510/Ludonimbus/pull/283)和 [P0.6.1～6 工单与看板](https://github.com/Shupian0510/Ludonimbus/pull/297)已交付。**P0.6.7** 只在重复操作值得自动化时考虑工程单入板、PR 关联和合并后更新状态。认领、验收、关单和发布决定由负责人控制。

**让涉及存档的修复少来回几轮。** [#355](https://github.com/Shupian0510/Ludonimbus/issues/355) 已在分工与交接里写明[哪些问题必须先修](../pm.md#哪些问题必须先修)、两道审查同时做、同一类原因再次被拦就改设计。接下来三个这样的改动记下审查次数和等待时间，没有变好就调整。

## 发布节奏

攒到一组值得发的改动，就从 `dev` 拉 release 分支测试；已发布版本出了严重问题，单独发补丁。规则见[分支与发版](../pm.md#分支与发版)。大约每 2～4 周看一次该不该发，不再等整条路线图做完。

1.2.0 是第一个用 release 分支发的版本，包含 `dev` 上已经完成的改动，以及正在审查的 B2（[#294](https://github.com/Shupian0510/Ludonimbus/issues/294)）和 Steam 云同步被关掉后没人同步的修复（[#344](https://github.com/Shupian0510/Ludonimbus/issues/344)、[#327](https://github.com/Shupian0510/Ludonimbus/issues/327)）。它们合入后拉 `release/1.2`，`dev` 升到 1.3.0。

分几步交付的方向，例如 B3、B4、F 和 D1～D4，在工单里写明每一步怎样保持可发布，做法见[让 dev 随时能发](../pm.md#让-dev-随时能发)。

## 交接方式

小改动直接提 PR。跨会话工作复用已有反馈或[工程工单](../../.github/ISSUE_TEMPLATE/engineering.md)。看板用 `Source` 区分用户需求、产品缺陷、工程改进、架构演进，用 `Kind` 区分汇总目标（Epic）、用户可验收的结果（Story）、技术工作或决策（Task）、缺陷修复（Bug）。Epic 只汇总，能独立交付的 Story 无需再拆。

[分工与交接](../pm.md)说明 PM 怎样派单、委托本机 GitHub Operations 查证或代办，并核对 [PR 上的审查记录](../pm.md#在-pr-记录审查结论)。[开发队列](https://github.com/users/Shupian0510/projects/1/views/3)只列可执行与开发中的具体工单，[独立审查](https://github.com/users/Shupian0510/projects/1/views/4)跟踪待验收项。进度看 GitHub，路线图只随方向、依赖和长期边界变化。

## 提案评审

**[D0 讨论如何记录和更新存档位置 #304](https://github.com/Shupian0510/Ludonimbus/issues/304)（P1）**　例如，规则更新后发现一个新目录，是自动加入还是先问用户？这一步只记录决策与未决项。实施依赖 C1、C2 和单独批准。先讨论[提案](../proposals/save-model.md)第 12 节的产品选择，并补齐以下设计证据。

- 降级再升级时如何识别旧字段和新表分别被改、双方都改或指纹丢失。保留用户编辑。
- 外接盘重挂载和文件系统标识不稳定时如何降级。不得凭目录身份变化推断删除。
- 多个来源指向同一目录但过滤条件不同，如何保留用户禁用和处理冲突。
- 对照测试如何区分必须一致的结果与已确认修复的差异。未解释差异阻止相应游戏切换。
- 如何复用同一次 Ludusavi 输出，把对照放在测试或后台，避免增加游戏启动等待。
- 配置、状态和写入清单如何在并发与崩溃后安全恢复。和 C5 的结论对齐，避免各定一套。

### 存档位置模型的候选步骤

D1～D4 对应[提案第 11 节](../proposals/save-model.md)的第 0～3 步。暂不建实施工单，也不承诺发版时间。C1、C2 验收且 D0 的相关选择明确后，每步单独确认授权、验收和回退办法。可以停在任何一步。

| 步骤 | 用户会看到什么 | 继续或停止的依据 |
|---|---|---|
| D1 只读展示 | 看清每款游戏备份哪些目录、恢复前会写到哪里。 | 用现有算法的结果展示，核对清单和实际操作一致。关闭展示不改变同步行为。 |
| D2 新旧方法对照 | 日常同步仍用原来的方法，游戏启动不多等一次扫描。 | 在测试或后台复用同一次扫描结果。区分已确认的修复与无法解释的差异，后者阻止对应游戏切换。停用对照后原方法仍可用。 |
| D3 逐款游戏切换 | 只让通过验证的游戏使用新表。其他游戏继续沿用旧方法。 | 验证人为修改、降级再升级和中断恢复。保留旧路径，异常时按游戏退回，不能覆盖用户设置或唯一副本。 |
| D4 移除旧实现 | 原有存档仍能找到并恢复。 | 先确认没有游戏依赖旧方法，验证历史样本、旧版兼容和回退方案，再删除旧代码。证据不足就保留。 |
