# 存档迁移：同一个游戏的不同版本之间搬存档（2026-11-28）

> **来源**：rc16 反馈。电车炫客（Denshattack!）的 Steam 版和 Xbox 版关联成一个游戏后，在 Xbox 版上点「取回」，弹出的却是「把『Steam 版』的存档发到…」，列着「0 个文件，其中 0 个和目标里已有的文件同名」「4 个文件在目标里没有对应的位置」，「发过去」一直点不了，关掉 Xbox 应用和游戏也没用；「换一个游戏」按钮很怪。

## 1. 为什么「发过去」一直灰着

不是进程检查：旧对话框里「写入前关掉游戏和 Xbox 应用」只是一行提示，没有检查任何进程。按钮灰是因为**一个文件都没对上**（`plan.items` 为空）：

- Steam 版每个存档位一个文件：`DA_Main_RELEASE.sav`、`DA_Screenshots.sav`、`DA_Settings_RELEASE.sav`（加上 Steam 云自己的 `steam_autocloud.vdf`）。
- Xbox 版每个存档位一个容器，名字另起：`DA_MS7`、`DA_Screenshots`、`DA_Settings_PD_1`，每个里面一个叫 `Data` 的文件。
- 旧逻辑只按文件名对：`DA_Screenshots.sav` 和 `DA_Screenshots` 差一个扩展名都对不上，另外两个名字完全不同。

六个文件都是 Unreal Engine 的 GVAS 存档，文件头里的 **SaveGameClassName 两边一一对应**（`…Densha_SaveGame_C` ↔ `DA_MS7`，`…Densha_SaveSettings_C` ↔ `DA_Settings_PD_1`）。所以新的匹配加了「同类存档」：按存档类配对。这条规则对所有 Unreal 游戏通用（Steam/Epic/GOG 每个存档位一个 `.sav`，Xbox 每个存档位一个容器），两个方向都适用。

## 2. 引擎（`crates/core/src/transfer.rs`）

一个接口：**来源**（任意版本在云端的某个存档，或者某个版本在本机现在的存档）+ **目标版本** → 计划 → 执行 → 报告。

- `plan(request, probe)`：每个文件去哪、**为什么**（`by`：原样 / 规则 / 同名 / 同类存档 / 你选的 / 新增）；哪些文件不迁移、为什么（目标没有这个存档位 / 存档位已被占 / 同名但是另一种存档 / 不是存档 / 商店自己的文件 / 你选了不迁移）；目标的存档位列表（给用户改）；**拦住它的原因**；写入前保留什么。
- 匹配顺序：用户的选择 → 同名（Xbox 存档位不带扩展名也算同名；两边都有存档类且不同就不算）→ 同一个存档类（`slots.rs`）。同一类有好几个时看名字：数字相同的优先（`Slot1` ↔ `Save_1`），再看字母的相似度；还分不出来就交给用户选（`open`），没选完不能执行。
- 拦住的原因（`Blocker`）：目标版本在运行（写出进程名）、从本机读的来源版本在运行、写 Xbox 容器时 Xbox 应用在运行（`XboxPcApp.exe`）、正在同步、目标在本机还没有存档、Xbox 版还没有存档位（先开一次游戏存一次档）、还有文件要选存档位、两边格式不同又没有规则、没有可迁移的文件。前三个是「活的」：迁移界面每 2.5 秒和窗口回到前台时重新检查（`blockers`，只看进程，不读存档），关掉以后按钮自己变亮。
- `run`：执行前用同样的检查再算一次计划。目标现在的存档先保留到云端（`PreRestore`），写完成为新版本，可以撤销（`sync::undo`）。普通文件一个个写，中途失败就把已经写的放回去，报告里写清楚卡在哪个文件、目标有没有被改；Xbox 容器按 Xbox 应用的方式写，读回不一致就整体还原（`wgs::replace`）。
- 进程检查抽象成 `Probe`（测试里用假的），应用里是本机进程列表 + 启动包装器 + 本应用的同步。
- Xbox 容器**只替换已有的存档位**：新建容器需要 Xbox 云发的 etag，我们不编造（XgpSaveTools 也一样只替换）。目标没有某个存档位时，那个文件不迁移，原因写「Xbox 版里没有这个存档位」；一个都没有时提示先开一次游戏存一次档。

## 3. 界面（`app/src/components/Migrate.tsx`）

所有在版本之间搬存档的地方都用这一个界面：游戏页卡片上的「取回」（另一个版本有更新的进度）、「存档」页签里其他来源的「取回到这里」和「更多 → 发到…」、只在云端的游戏页的「发到…」。

- 两张存档卡：来源 → 目标，各有「更换」：来源可以换成其他版本的存档（云端的、本机现在的），目标可以换成其他版本、本机装了还没加入的版本（先加入），或者「关联其他版本…」（原来「换一个游戏」能发到不相关的游戏，现在先关联再发；版本栏的「关联其他版本…」照旧）。
- 标题和按钮跟着方向走：写到当前页的游戏是「取回存档 / 取回到这里」，写到别的版本是「发送存档 / 发到『X 版』」。
- 映射是紧凑的行：来源文件 → 目标存档位 + 匹配方式的标签（悬停看原因，比如存档类名）；按存档类配的和你选的可以改存档位；要你选的标黄；不迁移的文件收在「n 个文件不迁移」里，带原因，也可以改发到某个存档位。
- 拦住的原因合成一行黄色提示，带它的操作（重新检查 / 选择存档文件夹）；「关掉后这里会自己更新」。
- 一行带盾牌的小字说写入前保留什么。
- 结果页：迁移了哪些（打勾）、哪些没迁移和原因、撤销 / 完成；失败时写原因、出错的文件、目标有没有被改，按钮「重试」。

## 4. 开源项目调研（2026-11-28）

| 项目 | 许可 | 做什么 | 我们怎么用 |
|---|---|---|---|
| [Z1ni/XGP-save-extractor](https://github.com/Z1ni/XGP-save-extractor) | MIT | Xbox 容器 → Steam 文件名，每个游戏一条规则 | 已移植（`adapters/xbox-saves.yaml`、`xboxsaves.rs`，带许可声明） |
| [brodrigz/XgpSaveTools](https://github.com/brodrigz/XgpSaveTools) | MIT | .NET 版，读取并**替换已有**容器项，`games.json` 规则更多 | 这次补了 19 个游戏的规则（用现有 1c1f / 1cnf / 1cnf-folder / coral-island 处理方式的），带许可声明；它自己的特殊处理方式（Balatro、Silksong 等）没移植 |
| [Fr33dan/GPSaveConverter](https://github.com/Fr33dan/GPSaveConverter) | GPL-3.0 | Xbox ↔ 其他商店双向转换 | 许可不兼容，不看代码、不用数据 |
| AbioticEditor Game Pass 格式说明（[ChristopherVR/AbioticEditor](https://github.com/ChristopherVR/AbioticEditor)） | Apache-2.0 | 怎样像 Xbox 应用一样写容器 | `wgs.rs` 的写法参考它 |
| [localcc/gvas](https://github.com/localcc/gvas)、[trumank/uesave-rs](https://github.com/trumank/uesave-rs) | MIT | Rust 的完整 GVAS 读写 | 只需要文件头里的存档类名，自己写了 ~60 行的头部读取（`gvas.rs`），不引入整个解析器 |
| [cheahjs/palworld-save-tools](https://github.com/cheahjs/palworld-save-tools) | MIT | Palworld 压缩 GVAS ↔ JSON | 幻兽帕鲁的 Xbox ↔ Steam 已由 XGP 规则覆盖，暂不需要 |
| [mtkennerly/ludusavi-manifest](https://github.com/mtkennerly/ludusavi-manifest) | MIT | PC 游戏存档位置数据库 | 已在用（找存档） |
| [J-D-K/JKSV](https://github.com/J-D-K/JKSV)、[BernardoGiordano/Checkpoint](https://github.com/BernardoGiordano/Checkpoint) | GPL-3.0 | Switch 上导出/导入存档 | 不用；我们的 Switch 客户端自己导出 |
| Switch ↔ PC 同一种存档文件（星露谷等） | — | 没找到通用的开源规则库 | 自己的 `rules/games/`（已有） |
| Ryujinx ↔ yuzu 存档目录 | Ryujinx 是 MIT | 只是目录结构不同，同一份存档数据 | 已在 `adapters/emulators.yaml` + `switch.rs` |
| [euan-forrester/save-file-converter](https://github.com/euan-forrester/save-file-converter) | GPL-3.0 | 复古主机存档格式互转（.srm/.sav、MiSTer、NSO） | 许可不兼容；大多数模拟器电池存档本来就是同一种原始数据 |
| [ShendoXT/memcardrex](https://github.com/ShendoXT/memcardrex)、[mymcplus](https://github.com/thestr4ng3r/mymcplus) | GPL-3.0 | PS1 / PS2 记忆卡 | 不用 |
| [ps2dev/mymc](https://github.com/ps2dev/mymc) | 公有领域 | PS2 记忆卡镜像 | 以后要做 PS2 记忆卡里单个存档的搬运时可以参考 |

结论：Xbox ↔ PC 的「按游戏写规则」部分用了两个 MIT 项目的规则数据；通用的「按 Unreal 存档类配对」没有现成项目，自己写（只读文件头）。

## 5. 没做的

- 新建 Xbox 容器（目标缺存档位时）：要编造 etag，有被 Xbox 云覆盖或冲突的风险，等有可靠做法再说。
- 压缩或加密的 Unreal 存档（文件头不是 `GVAS`）：只能按名字对，对不上的交给用户选存档位。
- 存档内容本身的转换（不同平台存档格式真的不同）：没有规则就说「格式不同，没有规则」，不硬写。
