# 验证与真机回归

从[影响表](feature-matrix.md)选相关入口。只跑过静态检查、共用代码或模拟测试时，按实际范围汇报。每个版本在[当期清单](testing-v1.2.0.md)增列变化、旧版本升级与特定设备限制。发布后提炼可复用案例，再归档版本清单。旧版记录不代表当前已通过。

## 自动检查

可复用的命令集中在这里，按风险选用，不必每次全跑。先按[开发说明](development.md)准备依赖，从能看到反例的那条跑起，改好后再逐级扩大。提交、环境、输入和命令都相同的结果可以共用，不重复安排完整构建。只为反复出错的组合加脚本，失败时须返回非零状态。

耗时是改一处核心代码后在开发机上重跑的参考值，测法与样本见[耗时基线](roadmap/engineering-efficiency.md#e1)。第一次换用某条命令会另编一份依赖，多等 15～50 秒。

```powershell
# 核心能否编译，约 4 秒
cargo check -p ludonimbus-core
# 一个模块的单元测试，约 9 秒。末尾换成要查的模块
cargo test -p ludonimbus-core --lib sync::
# 专项，约 17 秒。能看到反例的测试程序，从影响表和实际调用方里选
cargo test -p ludonimbus-core --test local_api --test sync_policy
# 从 Steam 启动时问用户的那一段，约 40 秒，只在 Linux 和 macOS 上跑：真的启动包装器，假的游戏、窗口和云盘。玩到一半设备睡眠的那条平时不跑，末尾加 -- --ignored，再要 40 秒
cargo test -p ludonimbus-runner --test launch
# 相邻入口，约 2 分 40 秒，另加几台设备一起走的检查约一分半。同步改动用这一组，其他改动跑影响表相关行的全部测试程序
cargo test -p ludonimbus-core --test "sync_*" --test local_api --test saves_missing --test files_not_here --test cloud_import
# 界面的类型和构建，约 9 秒。只看样子用 npm --prefix app run dev 预览模拟数据
npm --prefix app run build
# 界面的自动测试，约 1 秒：电脑窗口自动上传时挑哪些游戏、什么时候再试；同时从云端导入几款游戏时，结束了几款、总进度多少
npm --prefix app test
# 界面与 Rust 之间的类型，约 20 秒。去掉 export_bindings 就是桌面应用的全部测试
cargo test -p ludonimbus-app export_bindings
# 规范、导航和影响提示，约 13 秒
node scripts/check-engineering.mjs origin/dev
node --test scripts/check-engineering.test.mjs
```

| 什么时候 | 跑到哪里 |
|---|---|
| 每改一处 | 专项。先看反例失败，再看它通过。Cargo 默认停在第一个失败的程序，加 `--no-fail-fast` 才能看全 |
| 反例修好，改的是多个入口共用的规则 | 相邻入口。[影响表](feature-matrix.md)只是线索，[E1 的三个反例](roadmap/engineering-efficiency.md#e1)当时有两个照表选会漏掉 |
| 代码改动提 PR 前 | [AGENTS.md](../AGENTS.md#验证) 的完整回归，约 6 分钟。CI 再查 Linux、生成的类型和文档站 |
| 改动涉及安装、更新、随应用分发的程序、启动包装器、打包脚本或平台集成 | 对应的安装包。合入 dev 后自动构建，未合并的分支按[发布流程](release-process.md)手动构建。只改核心逻辑时不需要 |
| 发布 | [发布流程](release-process.md)和当期清单。前面都通过也不能省略 |

- 完整回归想少等几分钟，可以让几个测试一起跑。在 Windows 上先执行一次 `./scripts/install-nextest.ps1`，以后用 `cargo nextest run --no-fail-fast --workspace --exclude ludonimbus-app` 代替 AGENTS.md 里的 `cargo test`。跑的测试相同，只少文档测试。开发机上执行从 4 分 10 秒降到 1 分 17 秒。PR 的 Windows 检查也这样跑，其他检查仍用原命令，原因见 [E2](roadmap/engineering-efficiency.md#e2)。
- 界面按 [UI 验证清单](ui-design.md)检查中英文、窄窗、键盘和隐藏窗口。手柄专测高亮、返回、屏幕键盘、弹窗和焦点恢复。
- 在 plugin-decky 目录执行 `npm ci`、`npm run check`、`npm test`、`npm run build` 和 `python3 -m unittest test_main`。收藏夹测试覆盖两个插件。在 plugin-millennium 目录执行 `npm ci`、`npm run check`、`npm run build`，或在 Windows 按开发说明打包。
- 自动测试使用临时数据目录、假的 Steam、临时游戏和内存或临时文件夹云盘。测试会同时运行，文件只写进自己的临时目录，端口绑定 0 让系统分配，模拟的服务器先读完请求再回答。设置 LUDONIMBUS_HOME 的用例共享进程环境，需隔离或串行并还原，核心的单元测试用 `paths::TestEnv`。偶发失败要找到原因，不能靠重跑通过。构建通过不能证明按钮提交的意图正确。

## 几台设备一起走的同步检查

[sync_checks](../crates/core/tests/sync_checks/main.rs) 让几台假设备共用一个假云盘，照着一段过程玩、同步、断网、拔存储卡，每走一步都核对存档、云端和页面。单看每一步都对、几步凑在一起才出错的问题，靠它来找。改了同步、存档读写、哪几台设备共用存档，或者和 Steam 云的交接，就跑它。设备和 Steam 都是临时文件夹里的假数据，云盘在内存里。

```powershell
# 全部，4 核的 Linux 上约一分半，Windows 上只跑一部分，约 1 分钟。自动检查的 Linux 机器快慢不一，最多约 2 分 45 秒
cargo test -p ludonimbus-core --test sync_checks
# 随机多走一些，4000 种在 Linux 上约一分半。最后列出走到了哪些已知问题，各几次
$env:SYNC_STORIES = "4000"; cargo test -p ludonimbus-core --test sync_checks stories -- --nocapture
# 只走第 936 种，写出每一步之后的样子。同一个编号永远是同一段过程
$env:SYNC_STORIES = "936..937"; cargo test -p ludonimbus-core --test sync_checks stories -- --nocapture
# 一种操作做到一半的每个时刻都试一遍，每个时刻轮流试一件事，约 1 分钟
cargo test -p ludonimbus-core --test sync_checks at_any_moment -- --nocapture
# 每个时刻把每件事都试一遍，约 6 分半。再设 $env:SYNC_SCENE = "全部同步" 或 "pauses auto-sync"，就只试标题或中途发生的事里有这几个字的
$env:SYNC_MOMENTS = "all"; cargo test -p ludonimbus-core --test sync_checks at_any_moment -- --nocapture
# 同样都试一遍，把哪里会碰上已知问题重新写进 ways.txt。设了 SYNC_SCENE 就只写标题里有这几个字的操作
$env:SYNC_MOMENTS = "write"; cargo test -p ludonimbus-core --test sync_checks at_any_moment -- --nocapture
# 走自己写在文件里的过程，看每一步发生了什么。再设 $env:SYNC_MOMENTS = "1"，就列出每一步经过的时刻
$env:SYNC_STORY = "D:\story.txt"; cargo test -p ludonimbus-core --test sync_checks tell -- --ignored --nocapture
```

| 测试 | 过程从哪里来 | 什么时候失败 |
|---|---|---|
| `the_known_problems_are_still_there` | [known.txt](../crates/core/tests/sync_checks/known.txt)：还没修好的存档问题，各有工单编号和最短的过程 | 有一个不再出错，换了一种错法，或者写着的那个时刻已经没有了。修好的问题留在清单里也算失败，所以清单不会越积越旧 |
| `what_has_to_go_right_does` | [right.txt](../crates/core/tests/sync_checks/right.txt)：以前的检查漏掉过的情形，已经修好的问题，和光靠随机很少走到的 | 出了任何错，或者写着的那个时刻已经没有了 |
| `stories_drawn_by_chance` | 按编号随机生成 800 种：一到四台设备玩十几步，有些步骤做到一半会断网、请求失败、程序被结束，或者别人正好也在传。Windows 上读写小文件慢，只走前 200 种，过程和 Linux 上一样 | 出了 known.txt 解释不了的错，或者走了 800 种以上，一种必须走到的情形却一次也没走到 |
| `nothing_goes_wrong_at_any_moment` | [scenes.txt](../crates/core/tests/sync_checks/scenes.txt)：启动前、玩完、「立即同步」、「全部同步」、恢复旧存档等三十多种操作，各有一步标出来。那一步的每个时刻都试：失败一次、断网、云盘拒绝、文件一直被别的程序占着、程序被结束，或者有人正好做了别的事，比如别的设备刚传完，用户暂停了自动同步 | 出了 known.txt 解释不了的错，或者和 [ways.txt](../crates/core/tests/sync_checks/ways.txt) 记的不一样：多了一处、少了一处、错法变了。Windows 上不跑 |
| `nothing_goes_past_the_moments` | 同步要经过的代码 | 有一处读写文件没有经过 [moment.rs](../crates/core/src/moment.rs)：那里断开的情形就试不到。改成调用 moment.rs 里同名的函数 |
| `contents_are_compared_only_where_somebody_said_why` | 判断谁新谁旧、要不要问的代码，和[清单](../crates/core/tests/sync_checks/contents.txt)：每个比存档内容的函数，比几处，为什么可以 | 代码里多了一处、少了一处，或者没有写理由 |

### 怎么看结果

失败时先写坏了哪一条，再写缩到最短的过程，最后是每一步之后的样子。比如 #375：

```text
GoneOver: a2 was gone over by a1, which doesn't go on from it

Ann: Pc sky
  Ann plays a1
  Ann takes the card out
  Ann plays a2
  Ann exits
  Ann puts the card back
  Ann launches

...
Ann exits: uploads a2
    sky/main: a2*
Ann puts the card back
Ann launches: uploads a1
    sky/main: a2 a1*
```

- `Ann`、`Bob` 是设备，后面写着游戏装在哪里（Switch、Eden、Ryujinx、Pc、Snes9x、Steam）和它在这台设备上的编号。`a1` 是 Ann 玩出来的存档，数字越大越新。
- 缩进的那行是云端：`sky/main` 是一条存档线，`*` 是程序当成最新的一份，括号里的是放在旁边的副本。`waits on Ann: a1` 是还在 Ann 本机等上传的。
- `Cat plays c5=a3` 是 Cat 玩出来一份 c5，内容恰好和 a3 一模一样。检查照两份算：云端有 a3，只说明这份内容丢不了，不说明 Cat 接着 a3 玩过。所以不问就把它换成更新的一样算错。页面和选择时的话按内容说，那里写的是 a3。
- 步骤后面的 `; at put index: offline` 说的是做到哪个时刻出了什么事，这里是上传索引之前断了网。同名的时刻不止一个时写成 `put index #2`。`fails` 是这一次失败，`held` 是这个文件被别的程序占着，这一步做完之前都读写不了。
- `Bob brings a2 by hand` 是用户不经过 Ludonimbus，把 a2 的文件放进这台的存档文件夹：用 U 盘从别的设备拷来，或者从以前的备份里放回去。
- `Bob sleeps` 是玩到一半让设备睡着，醒来接着玩。归 Steam 管的游戏，Steam 趁这时把更新的那份放进来，也不会说。
- 一共十五条规则，逐条写在 [rules.rs](../crates/core/tests/sync_checks/rules.rs) 开头。哪一份接着哪一份，由检查自己按玩过和选过的来记，不采信程序的记录。
- 归 Steam 管的游戏，Steam 会在两场之间换掉存档，也不会说。没有人从头看到尾的那一场，接着哪一份就没有人知道。中途睡过的，开始时手上那份要是用户不要了别人的新进度留下来的，也一样（`Model::may_have_come_asleep`）。这时允许多问一次，不允许不问就换。别的游戏只有一种情形可以多问：云端最新的那份和这台上次同步的存档一样，编号却不同。这时下面几样都有，就不许问：这一场有人从头看到尾；两份里有一份写着另一份在里面，或者来的那份写着自己是有人看着玩出来的；来的那份，还有同时来的、内容一样的几份，都不是哪台的存档自己退回去的，也没有哪份和起点并列着、说不出自己从哪来（`Model::one_came_beside`）；从这台手上没有新进度、又看过云端的最后一刻起，云端和旁边都没有多出过内容不同的存档。那一刻每次同步、打开页面、后台看都要记，归 Steam 的游戏启动前也要，漏记了会多问，检查报得出来。哪些情形算，写在 rules.rs 的 `Model::unseen` 和 `Model::may_be_given_up`。
- 反过来，用户放弃过的进度，过后不问就又排成最新，一定算错，程序说自己看不出来也一样。只有谁也看不出来的不算（`Model::hidden`、`Model::fell_back`）：在 Steam 自己的窗口里选的，或者用手拷来拷去、没有程序看到过，那台的存档看上去也没有退回去，这以后又没有别的存档传上来。云端最新那份自己盖住的、原来那台没有听说过的，一律算后来传上来的（`Model::went_over_unheard`）。原来那台接着玩的那份还没有传过的，云端第一份有这些内容的就算是它：它是有程序看着玩出来的，见过什么就不算；是拷过去或者 Steam 带过去的，照样算（`Model::may_be_put_there`）。用手放回去的一份盖住了云端别的几份，而原来那台不知道那几份比它旧，也算有人退回去过。开着游戏放的也一样，除非程序只能把它当成玩出来的（`Model::was_put_back`、`Model::is_taken_for_played`）：别的设备传过一样的一份，写着是有人看着玩出来的，或者里面有这台开始时没有的，就看得出不是在这台玩的（`Model::is_anothers`）。开始时有什么，只看那份存档是从哪些玩出来的；用户选它的时候不要了的那几份不算有（`Model::known_before`）。用手把一份换成另一份，只说明这台上要哪一份：换掉的那份就算和别的设备传的一样，这台的 Ludonimbus 没有认出来过，用户就没有对别的设备那份说过不要，不问就盖过去算错（`Model::is_said_of`）。反过来，不问就换掉这台手上的，要云端那份写着手上这份在它里面。这台记得停在哪一份的，写着那一份就够。没有记过的，历史里每一份内容一样的，加上这台自己留着的（等着上传的、放在旁边的），都要写着（`Model::those_here`）。在这台玩出来、还没有传过的，别的设备上就算有一样的，也不是这一份：不能不问就换，问也不算多问（`Model::is_known_there`）。有程序看着开始的一场玩出来的，或者选了从头玩以后玩出来的，不管这台停在哪一份，也是这样：历史里或者最新的哪一份内容一样，都不算它，要问到有人选过为止，除非那一份就是这台传的（`Model::is_own`）。停在别的一份上、玩回和它一样的也算（`Model::nothing_new`）。归 Steam 管、中途睡过的不算在内。来的那份传上来时，手上这份还在哪台设备上等着上传，来的那份就要写明手上这份的编号在它里面，才算接着它（`Model::can_say`）。
- 要选的时候说的话也查：说两边都改过，就真的都改过；说这台没有新的进度，就真的没有：在这台玩出来、还没有人选过的，别的设备上有一样的也算新的。

### 比内容的地方

两份存档内容一样，只说明这份内容丢不了，不说明一份接着另一份玩过，也不说明有人选过。不问就换掉新进度的错，好几次都是又多了一处把内容一样当成同一份（#378）。所以每个比内容的地方都要在 [contents.txt](../crates/core/tests/sync_checks/contents.txt) 里写明为什么可以。

要新加一处，先看能不能用编号，或者用 [own.rs](../crates/core/src/sync/own.rs) 已有的判断。只能比内容的，再写进清单。检查按几个词找，写在 [contents.rs](../crates/core/tests/sync_checks/contents.rs) 开头，换个写法就找不到，审查时还要自己看。

### 查出清单以外的错

先在改动之前的提交上走同一段过程，看是不是这次改动带来的。

- **这次带来的**　修好它，再把这段过程写进 right.txt。
- **原来就有的**　开工单，把过程写进 known.txt。
- **检查自己弄错了**　改 rules.rs，并在注释里写明这种情况为什么不算错。

known.txt 里一个问题占一段，段与段之间空一行：

```text
#380 没有新进度时断网点了「备份」，联网以后被当成另一份新进度
breaks: Question
Ann: Pc sky
Bob: Pc sky
  Ann plays a1
  Ann exits
  Ann goes offline
* Ann keeps its saves
  Bob launches
  Bob plays b2
  Bob exits
  Ann comes online
  Ann launches
```

第一行是工单编号和标题，第二行是坏了哪一条，下面是过程。至少要有一行标出原因：行首是 `*` 的，去掉它就不出错。这一步里写了 `; at …` 的，只去掉那件事。行首是 `+` 的平时不走，换成它就不出错。检查靠这些标记认出随机走到的错是不是同一个原因，所以要标原因本身，不要标恰好能绕开它的步骤。做到一半时出的事如果也是原因，要有一段把它写出来，别的段解释不了它。原因是读不出时，读不出的要是同一个文件，「同步记录读不出」解释不了「设置文件读不出」。`#?` 表示同名的时刻里由检查自己试出是哪一个，只在 known.txt 里能用。

问题修好以后，把那一段移到 right.txt，去掉第二行、标记和 `+` 的行，编号写进标题。

加了一种新的操作，或者一种操作里加了要读写文件、要问云盘的步骤，就在 scenes.txt 加一段。要试的那一步行首写 `>`，中途会有人做的事各写一行，行首写 `~`。标出来的那一步后面再接几步，看断开以后还能不能接着玩。加完重新写一遍 ways.txt。

### 已知问题在哪些时刻会碰上

[ways.txt](../crates/core/tests/sync_checks/ways.txt) 记着每种操作做到哪里、出了什么事，会碰上哪个已知问题：

```text
启动前：别的设备有更新的存档，取回来
  #377 Torn at swap a.sav: held
  #382 Replaced at read b.sav > read state.json .. swap a.sav.lnold: Bob plays b8
```

一行是工单编号、坏了哪一条、哪些时刻、那时出了什么事。`a .. b` 是从 a 到 b，`a > b` 是 a 之后的第一个 b。上面第二行说的是：读完存档、开始换文件之前，Bob 又玩了一次，这次玩的会被换掉。末尾是 `when nothing happens` 的一行，是中途什么都没发生也会碰上的。

这份清单由测试自己写，不要手改。和它不一样时测试会失败，列出哪里不一样，并把其中一种过程走给你看。逐条看过，确认都是想要的，再运行上面带 `write` 的命令，用 `git diff` 看差别，和改动一起提交。

- **多了几处**　多半是新的错。它像某个已知问题也一样，先查清楚。
- **少了几处**　说得出为什么对了，才算修好。故意弄坏程序的时候，已知问题也会不见。修好一个问题，它的编号应该从清单里全部消失。还剩几行，就是还有几处没修到。

### 没有覆盖的

- 新旧版本混用。每台假设备都是现在的代码，1.1.1 传的存档由 [v2_decide](../crates/core/tests/v2_decide.rs)、[v2_saves](../crates/core/tests/v2_saves.rs) 和核心里 `cloud` 的单元测试照它的写法做出来。
- 真实的 Steam、云盘、Switch、掌机和游戏，断电时没写完的文件，以及 Windows 上别的程序占着文件时，能读却不能改名这一类。只能让读写失败，不能证明真机没问题。
- 只有一款游戏，存档都很小。没有走存档格式转换、Xbox 容器、Switch 局域网传入、分享导入、撤销、移除后不加回来、换云盘、在游戏页单独关掉这台设备的「同步」、旧布局升级，以及 16 MB 以上的存档几个版本共用内容包，由各自的测试负责。
- 随机走的过程里，新的错和 known.txt 里某一段很近时，会被当成那个已知问题：坏的是同一条规则，去掉同样的原因就不出错。所以那一项通过，还不等于没有新问题。每个时刻那一项有 ways.txt，不会这样放过。
- 一步里只出一件事。上传断了，接着放进待传清单也失败，这样两件凑在一起的走不到。
- 几台设备的时钟不一样。同一台设备上两个程序真的同时在跑：这里只在一个停下来的那一刻，让另一个把一件事做完。
- 只在调试版里起作用，不能加 `--release`。正式版里没有这些时刻。
- 自动清理只走到旧版本这一步，它们的内容包要再过几天才删，走不到。
- 存档格式转换、新建文件夹、问一个文件在不在，以及各家云盘自己收发文件，没有时刻，在那里断开的情形走不到。
- 所有组合的判断表、真的 1.1.1 当其中一台、故意弄坏规则来考检查自己，还没有加进来，进度见 [#356](https://github.com/Shupian0510/Ludonimbus/issues/356)。

## 全部同步的验收目标

用独立临时云盘分别验证桌面全库和本机 API 的两个宿主。Decky 对应 POST /v1/sync-all。异步启动成功后要等批次结束，空批次不能等不存在的单项回调。对比存档树、云端写调用与快照数、队列、状态和待办。[sync_all](../crates/core/tests/sync_all.rs) 已覆盖前三行里的关闭备份、混合库、空批次和批次中途的变化，也覆盖上传途中存档又有改动，以及准备云端时请求失败再重试，用的是模拟数据。其余是待验证的预期行为，真机都还没有验收。

| 场景 | 核对重点 |
|---|---|
| Steam 初始关闭备份；备份一次后关闭并改档 | 版本数分别保持 0 和 1，没有新上传或排队，历史可查看，本机文件不变 |
| 混合库、分组、多选、重复键和空集合 | 授权的对照游戏继续上传，空集合不得变成全库。普通游戏关闭自动同步仍可手动；Steam 只备份不得自动拉取 |
| 批次中途禁用下一项、移除游戏、切换云盘 | 通过测试同步点控制顺序。开始写入前使用最新有效配置；不可读或已删除时不能回退到陈旧资格 |
| 暂停、游戏中、忙碌、双宿主、重复请求 | 请求开始前已暂停或批次重复返回 409，中途暂停不再启动新项。释放保护后可重试 |
| 云端较新、冲突、文件夹全部或部分不可见 | 批量阶段不写游戏目录，缺失不传播为删除。用户明确选择后才能进入对应写入路径 |
| 离线、单项失败、上传后复查失败、历史队列 | 记录真实结果，排队与成功分开。离线入队后禁用，重启并联网仍冻结，重新开启先复核版本和云盘 |
| 实例首次启动前、唯一目录和多候选目录 | 沿用安装实例的规则，不能自行造目录或用别人的账号路径。窗口恢复和旧插件检查状态刷新 |

## 真机准备和反馈

用可丢弃的测试游戏、账号与独立云盘目录。涉及覆盖、升级或换盘时先另存可恢复副本，使用独立配置并确认目标。A、B 是使用同一测试云盘的独立设备或用户环境。记录提交、应用及插件版本、系统架构、宿主、触发方式、步骤、预期与实际、仍未测的组合。未经授权不操作真实用户数据。

Windows 日志位于 `%APPDATA%\Ludonimbus\logs\`，Deck 常用 `~/.config/Ludonimbus/logs/`。按需核对 runner、watcher、agent、steamplugin、sync、join、steamcloud、screenshots。只分享必要片段并先去掉个人路径、账号和令牌。标为“核实”的结果无论是否符合预期都要记录。

## 按风险选择真机场景

- **旧版与多设备**　用旧布局测试副本升级，核对旧历史可读。A、B 分别离线改档再上线，验证冲突、比较过程中另一端更新、撤销和重启。丢失测试配置后从云端恢复，检查还原到正确的本机位置。
- **平台与路径**　验证 Windows 的 Saved Games、模拟器安装版与便携版、Ryujinx / Eden 间恢复、云端导入匹配本机模拟器、Xbox 目标无存档位与重编译实例目录。拔下测试盘再挂回，检查其他设备进度未被删。
- **Steam 与掌机**　从首次引导加入 Steam，验证 Millennium 和 Decky 首装、升级、移除、切换账号及无窗口运行。对比启动前同步、退出、强制停止、休眠前上传、恢复后再次退出，时间只记一次。A 截图后 B 下载，再次同步不重复；删掉的截图不应自动回来。检查版本列表、通知和隐去收藏夹时的旧插件兼容。
- **安装与网络**　覆盖 AppImage 自安装、DroidDeck 解包、老 ARM 版与新版清单、游戏模式读取凭据、代理系统证书、InfiniCloud 新目录。实际升级前先看当期清单中的不支持组合。Google Drive、WebDAV、S3、夸克与百度 OpenList 按变更选择，换云盘复制后核对源端未丢失；解除 Switch 配对不影响其他设备的授权。
- **规则与专题**　纯规则更新用独立测试数据验证新旧客户端能读、未知规则保留内置版本。参见[成就](testing-achievements.md)、[游戏本体备份与恢复](testing-game-backup.md)，特别验证仅复用云端已有文件和换设备恢复。
