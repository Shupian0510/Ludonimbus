# 游戏本体备份（历史索引）

本体数据块与存档快照分开。组件选择、共用块的引用和恢复目标都影响清理安全。核对复用源内容，避免按文件名认定相同。

现行依据见 [格式](../../crates/core/src/gamebackup/format.rs) · [恢复保护](../../crates/core/tests/game_backup_guard.rs) · [实测](../testing-game-backup.md)。

旧注释中的章节号对应[原稿](https://github.com/Shupian0510/Ludonimbus/blob/232035373e90f3b584a0ec8c4978edc38277ab3f/docs/archive/plan-game-backup.md)。原计划已退役，不能作为开发要求。
