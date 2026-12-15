# 架构与存档安全

从[功能影响表](feature-matrix.md)找到入口、责任模块和测试。这里记录会改变实现选择的约束。新增规则时写清适用条件、原因、例外和能证明它的测试。设计提案与[归档](archive/README.md)不定义现行行为。

## 规则归属

| 责任 | 入口与边界 |
|---|---|
| 用户意图 | 桌面与大屏幕通过 [Tauri 命令](../app/src-tauri/src/commands/mod.rs)，插件通过[本机 API](../crates/core/src/localapi/routes.rs)，[CLI](../crates/cli/src/main.rs) 和 [启动包装器](../crates/runner/src/main.rs) 直接调用核心。宿主提供运行状态、忙碌保护和通知。拒绝原因来自共享用例，界面负责本地化和选择方式 |
| 版本关系 | 游戏卡片聚合不同安装，存档线决定哪些版本共享进度。一条线可有多个并发最新版本。[判定表](../crates/core/src/cloud/decide.rs)按版本向量和内容哈希判断，设备时间不能裁决冲突。见 [v2_decide](../crates/core/tests/v2_decide.rs) |
| 执行 | [sync](../crates/core/src/sync/mod.rs) 管扫描、队列、锁、写入和恢复。[run](../crates/core/src/sync/run.rs) 在判定上叠加来源与设备限制。新增入口复用同一用例，不能把按钮的可见性当作后端授权 |
| 平台适配 | [设备映射](../crates/core/src/placement.rs)、[安装与存档线](../crates/core/src/join.rs)、[云盘接口](../crates/core/src/cloud/store.rs)吸收路径和传输差异。系统、插件宿主和存档格式是三个维度，不能根据一个平台名推断全部能力 |

## 写入前要证明的事

1. **来源和目标明确。** 同一游戏不保证格式一致。自动加入须有规则或已有选择，格式转换按[转换流程](../crates/core/src/transfer.rs)复核来源、目标、运行状态和歧义。实例首次运行才产生的目录不能凭别人的账号路径猜测。只上传不能触发启动前建目录。
2. **缺失与删除分开。** 每台设备决定自己保留的位置。其他平台专有、本机主动略过、扫描暂时不可见的文件按 [carry](../crates/core/src/sync/carry.rs)分别处理。拔下 SD 卡不能把另一台设备的文件删掉。用户明确放弃缺失文件须展示后果。见 [files_not_here](../crates/core/tests/files_not_here.rs)、[restore_paths](../crates/core/tests/restore_paths.rs)。
3. **选择仍然有效。** 现代客户端明确选一侧时带 Seen（云端版本 ID 和本机哈希），比较已变就重新展示。旧 API 及 CLI 的兼容例外不能当作新入口的默认。自动、手动、启动前、退出后各有边界。共享状态的 UI 简写不能改变执行规则。
4. **能找回被替换的内容。** 覆盖前保护、手动备份和 Switch 上传不能把已知缺包的同哈希版本当作可恢复副本。验证真正能恢复的内容和撤销结果。失败和中断时保留可恢复副本。
5. **排队不等于云端已收到。** 离线版本可能是唯一副本，核心可先按已入队版本继续构建进度。不要凭界面“完成”断言云端已有数据。检查清单、内容包及本机 pending，不能通过清空队列修复重试问题。
6. **几份数据不会一起写完。** 设置、本机状态、待传文件夹和 Steam 分开写。[文件锁](../crates/core/src/lockfile.rs)加整份替换只保证单个文件完整，并让两个程序轮流修改。反例见 [two_programs](../crates/core/tests/two_programs.rs) 和 [steam_cloud](../crates/core/tests/steam_cloud.rs)。
   - **只改刚读到的那一份。** 在 [config::update](../crates/core/src/config.rs) 和 [state::update_game](../crates/core/src/state.rs) 里改，不能写回早先读到的副本。读云端、打包大存档这类耗时步骤之后，写设置和每一份上传之前都再核对一次，以用户最后的选择为准，例如[接管 Steam 存档](../crates/core/src/steamcloud.rs)。只核对设置不够：传上去的撤不回来。失败后再试一次也要重新核对，所以这类上传的新版本[先放在一边](../crates/core/src/sync/session.rs)，传到云端才记下。失败、取消或程序中途退出，它都不进待传文件夹，不会被下一次顺手发出去。只有清单可能已到云端，或大存档已传了一部分而用户仍要同步时，才放进待传文件夹续传。用户自己点的手动备份照做。
   - **做新版本时，先写能找回内容的文件，最后记到状态里。** 程序中途退出后，由下一个拿到游戏锁的程序按[待传文件夹](../crates/core/src/sync/queue.rs)补记。只补能确认的，分不清是不是接着玩的仍让用户选。
   - **换存档线、换存档文件夹时反过来，先忘掉上次同步到哪一版，再改设置。** 统一走 [start_over_at](../crates/core/src/sync/savelines.rs)，移除游戏也按这个顺序。停在中间最多多问一次。先改设置的话，会拿旧线的记录去比新线，不问就换掉存档。
   - **本机给自己的版本编的计数不清零。** 重复的计数会让新版本看起来像旧版本。

## 云端格式与升级

[布局 2](../crates/core/src/cloud/mod.rs) 用游戏记录、每线清单和内容包。读取再写回时按 [v2 类型](../crates/core/src/cloud/v2.rs)保留未知字段。清单外层 v、id、line、vv、side、deviceId、createdAt 和 requires 的含义必须稳定，旁支版本不竞争主线。未知的清单特性应阻止恢复对应版本。未知的全局特性须防止写入整个云盘。新增数据优先按设备隔离或不可变，传输和保留策略不编码进布局。

[旧布局升级](../crates/core/src/cloud/upgrade.rs)保留 0.6 原文件，最后写格式标记。它和换云盘复制不同。修改前跑 [旧数据升级](../crates/core/tests/v2_upgrade.rs)与[真实布局样本](../crates/core/tests/cloud_sample.rs)。[Switch 协议](nx-protocol.md)的直连收发箱由电脑处理存档线，不能要求独立客户端同步升级。

## 当前缺口和已定目标

**全部同步尚未统一。** 桌面与本机 API 分别选游戏，后端尚缺一致的“不备份”保护。下一阶段先在当前基线复现，再迁移至共用资格与执行检查。普通游戏关闭自动同步仍允许用户手动上传。Steam 选“不备份”后批量不得新增上传、排队或发送旧队列，已有云端历史继续可查。

**待传策略已定，尚未实施。** 关闭备份后保留旧待传内容，冻结自动发送，重新开启时复核云盘归属与最新版本。单独验证托盘和无窗口服务的发送路径。已提交的网络写入不能承诺撤回。验收见[回归指南](testing.md)。实施后同步更新本节及影响表。
