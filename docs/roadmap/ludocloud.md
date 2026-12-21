# 2.0 规划：Ludocloud

[路线图](README.md) · [现行架构](../architecture.md) · [UI 实现规范](../ui-design.md)

2.0 给 Ludonimbus 换新名字和新界面，再加入状态显示、联机存档两块新功能。现在只有方向，还没有设计和工单。等 [1.x](README.md#版本规划) 把架构、开发流程和同步逻辑打磨好，再开始开发。

## 方向

维护者 2026-12-21 给出，具体做法到时再设计。

### 名字和界面

- **改名 Ludocloud**　写成一个词，只有首字母大写。比现在的名字好记。
- **统一界面**　参考现成的界面规范，例如 WinUI 或 Material Design，把各平台的界面和交互统一起来。Switch 例外，继续用 Switch 自己的设计语言。

### 状态显示

Ludonimbus 一直在后台运行，可以顺便帮用户设置好友看到的状态。

- **自定义 Steam 状态**　写一句话或颜文字，例如「我在喵喵叫」「我在睡觉」。常用的可以存下来，随时切换。
- **实时状态**　显示电脑上正在用的软件。通过 [NXAPI](https://github.com/samuelthomas2774/nxapi) 还能显示 Switch 上正在玩的游戏。
- **Discord**　读取和同步 Discord 的状态。
- **可以单独装，也可以装进 Ludocloud**　只想要状态功能的人，下载单独的软件就够了。已经在用 Ludocloud 的人可以在里面安装，随时打开或关闭。

### 联机存档

联机游戏的存档常常只在房主的电脑上，房主没空时其他人就玩不了。

- **快速发送**　把存档发给某个人，直接导入到对方的电脑。
- **组队**　玩家组成小组，每个人的电脑上都有一份存档，房主不在时别人也能接着开。
- **附加功能**　以后还可以考虑 P2P 联机，让朋友直接连在一起玩。

## 动工前要先定的事

下面是整理规划时列出的问题，维护者还没有确认，都不是已定的做法。外部服务的情况查于 2026-12-21。

**什么时候开始**　1.x 的哪些任务做完，就可以开始 2.0？

### 改名和换界面

- **名字能不能用**　有没有和别的软件、游戏或商标重名，还没有查。
- **老用户怎么过渡**　现在的名字不只显示在界面上。[数据文件夹和 Steam 启动选项](../../crates/core/src/paths.rs)、[云盘里的默认文件夹](../../crates/core/src/config.rs)、[系统保存的密码](../../crates/core/src/cloud/secrets.rs)、[Decky 插件](../../crates/core/src/decky.rs)和[安装包](../../app/src-tauri/tauri.conf.json)也在用。只换显示的名字，还是连这些一起迁移？老用户的设置和云端存档怎样还能找到，没升级的设备和 Switch 怎样继续同步？
- **界面规范选哪套**　选定以后，大屏幕模式和 Steam 里的插件要不要一起换？

### 状态能显示到哪一步

要先确认每一家允许做什么，会不会连累用户的账号。

- **Steam**　没有查到官方的自定义状态文字。玩家现在的办法是把一个程序添加成非 Steam 游戏，改成想显示的文字再运行，见[社区讨论](https://steamcommunity.com/discussions/forum/0/5241649843388921874/)。
- **Discord**　显示「正在玩什么」有[官方办法](https://docs.discord.com/developers/discord-social-sdk/development-guides/setting-rich-presence)。读取就有限制，这套官方工具只能读到[在线、离线这类状态和自家应用的活动](https://discord.com/developers/docs/social-sdk/classdiscordpp_1_1UserHandle.html)，想读更完整的状态，要用[申请过权限的机器人](https://docs.discord.com/developers/events/gateway-events)，而且只限它所在的服务器。用程序代替用户操作普通账号是[明确禁止的](https://support.discord.com/hc/en-us/articles/115002192352-Automated-User-Accounts-Self-Bots)，可能被封号。
- **NXAPI**　它是第三方开源项目，不是任天堂官方的。按[项目说明](https://github.com/samuelthomas2774/nxapi#readme)，要用另一个任天堂账号加主账号为好友，再读主账号的状态，登录时要把任天堂的登录凭据发给第三方服务。作者认为被封号的可能性极低，但任天堂在 2023 年禁止过少数用户使用 SplatNet 3。

### 联机存档怎样不丢进度

这一块直接关系到存档安全，建议最先设计。

- **以谁的为准**　两个人各自玩出不同进度时用哪一份，另一份怎样保证不丢？
- **怎么传给别人**　现在向用户[承诺](../../README.zh-CN.md#隐私与安全)存档只在自己的设备和自己的云盘之间传输，开发者没有存档服务器。发给朋友时走谁的云盘、直接连接还是别的办法，还没有定。
