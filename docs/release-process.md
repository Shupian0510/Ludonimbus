# 发布管线 / Release pipeline

[English summary](#english-summary)

一个改动从分支到用户手里要经过的全部步骤。怎么提改动见 [CONTRIBUTING.md](../CONTRIBUTING.md)。

## 总览

```text
feat/x ──PR──▶ dev ──拉出──▶ release/x.y ──发版 PR──▶ main ──标签 vX.Y.Z──▶ Release
                ▲             │                        │ ▲
                │             ├ 修复、打候选版         │ └── hotfix/x.y.z、docs/x、rules/x（PR）
                └─── 合回 ◀───┴────────────────────────┘
```

- **`main` 是已发布的版本。** 项目首页（README）、文档站、下载页都跟着它，所以它们描述的永远是用户现在能下载到的东西。
- **`dev` 是下一个版本。** 所有新改动先进 `dev`；`dev` 上的版本号就是它要进的版本，`CHANGELOG.md` 里那一节随着改动一点点写满。每次合并后 CI 打一个开发版安装包。
- **`release/x.y` 是正在测试的版本。** 维护者确认范围后从 `dev` 拉出，只收测试中发现的问题的修复、更新日志和文档。候选版从这里打，测完合进 `main` 发布。
- **`hotfix/x.y.z` 是已发布版本的补丁。** 从 `main` 拉，只修等不到下一个版本的严重问题。什么问题值得发、谁决定、要审到什么程度，见[分支与发版](pm.md#分支与发版)。
- 这四种分支都只通过 PR 修改，CI 的 `ok` 检查通过才能合并。分支规则强制这一点（见[仓库设置](#仓库设置)）。

## 三种构建

| | 什么时候 | 版本号 | 在哪里拿 | 自动更新 |
|---|---|---|---|---|
| **开发版** | 每次有改动合并进 `dev`（或 `main`），测试通过后 | `1.0.0-dev.57` | Actions → CI → 那次运行 → Artifacts（`Ludonimbus-dev.57-windows`、`-linux`），保留 30 天 | 不会推送给任何人 |
| **候选版** | 在 release 或 hotfix 分支上手动运行 Release 工作流 | `1.0.0-rc.3` | Actions → Release → 那次运行 → Artifacts（`release-windows`、`release-linux`），保留 14 天 | 不会推送给任何人 |
| **正式版** | 在 `main` 上推送 `v1.0.0` 标签 | `1.0.0` | [Releases](https://github.com/Shupian0510/Ludonimbus/releases) | 推送给所有用户 |

- 开发版和候选版的版本号由 [`scripts/set-build-version.ps1`](../scripts/set-build-version.ps1) 在构建时加上后缀，不提交进仓库。按语义化版本，`1.0.0-dev.57` 和 `1.0.0-rc.3` 都比 `1.0.0` 旧：装了它们的人会在 1.0.0 发布后收到更新，也不会被「更新」回更旧的正式版。
- 候选版走的是和正式版完全相同的工作流（[`release.yml`](../.github/workflows/release.yml)），只是不请求 SignPath 签名、不创建 Release。发版前要测的就是它。
- 想给某个还没合并的分支打安装包：Actions → CI → Run workflow，选那个分支，勾上 build。

## 发一个版本

维护者先确认这个版本包含哪些改动（见[分支与发版](pm.md#分支与发版)）。下面以 1.2.0 为例。

```powershell
# 1. 从 dev 拉 release 分支
git fetch origin
git push origin origin/dev:refs/heads/release/1.2

# 2. 马上把 dev 升到下一个次版本。这个 PR 合入前 dev 不合别的 PR，免得更新日志写进 1.2.0 那一节
git switch -c ci/next-version origin/dev
./scripts/bump-version.ps1 -Version 1.3.0     # 在 CHANGELOG.md 顶部加一个双语小节，删掉里面空的「- 」行（CI 不接受）
#    提 PR 到 dev

# 3. 测试和修补：修复从 release/1.2 拉分支，PR 回 release/1.2（Squash and merge）
gh workflow run release.yml --ref release/1.2   # 候选版，产物在这次运行的 Artifacts 里

# 4. 把 release 分支的修复合回 dev，可以攒几个一起合
git switch -c ci/merge-release-1.2 origin/dev
git merge origin/release/1.2                    # 冲突时保留 dev 的版本号
#    提 PR 到 dev，合并方式选 Create a merge commit

# 5. 在 release/1.2 上把 CHANGELOG.md 的 1.2.0 一节整理成发布说明（中英文），然后提发版 PR：release/1.2 → main。
#    脚本会检查分支名和版本号是否对得上、更新日志和测试
git switch release/1.2; git pull
./scripts/release.ps1
#    维护者批准后合并，方式选 Create a merge commit（不要 squash，否则 dev 和 main 的历史会分叉）。合并后 release 分支自动删除

# 6. 先更新 winget 的 fork，见下面的「winget」一节。
#    然后在 main 上打标签并推送，GitHub Actions 接手编译、签名和发布
git switch main; git pull
./scripts/release.ps1 -Tag

# 7. 把 main 合回 dev
git switch -c ci/merge-1.2.0 origin/dev
git merge origin/main                           # 保留 dev 的版本号；更新日志两边的小节都留下，按版本从新到旧排
#    提 PR 到 dev，合并方式选 Create a merge commit
```

合回都从目标分支新开一个临时分支做合并再提 PR：仓库开着「合并后自动删除分支」，直接拿 release 分支提 PR 会把它删掉。

第一个 release 分支发完之前，CI 和 `./scripts/release.ps1` 仍接受旧做法：在 `dev` 上打候选版，从 `dev` 直接提发版 PR，发布后把 `main` 合回 `dev` 再升版本号。之后去掉。

配置了 SignPath 代码签名后，第 6 步的 Actions 中途会停下两次，等你在 SignPath 里批准签名请求（先是程序，再是安装包），见 [code-signing.md](code-signing.md#3-每次发版)。

发布后大约 15–20 分钟（加上等你批准签名的时间），[Releases](https://github.com/Shupian0510/Ludonimbus/releases) 页面会出现新版本，包含：

- `Ludonimbus_X.Y.Z_x64-setup.exe`：Windows 安装包（附带 Steam 插件 `millennium/ludonimbus.star`），配置了 SignPath 时带 Authenticode 签名
- `Ludonimbus_X.Y.Z_x64-setup.exe.sig`：更新签名
- `latest.json`：自动更新读取的版本信息，说明文字来自 CHANGELOG.md。Linux 的条目由 [`scripts/updater-linux.mjs`](../scripts/updater-linux.mjs) 写进去；ARM 有两个，`linux-aarch64-v2` 是 AppImage，`linux-aarch64` 是下面的 `.in-app-update`
- `Ludonimbus-X.Y.Z-x86_64.AppImage`、`Ludonimbus-X.Y.Z-aarch64.AppImage`：Linux / Steam Deck / DroidDeck，各一个文件，打开就自己安装（`core::selfinstall`）；更新签名写进 `latest.json`。Decky 面板的「下载并安装」也从这里取（`plugin-decky/main.py`）：文件名、`latest.json` 的格式、更新公钥要改时，装在外面的旧插件还按旧的来
- `Ludonimbus-X.Y.Z-aarch64.in-app-update`：ARM 上 1.1.1 和更早的版本在应用里更新时下载的文件，不用手动下载（见 [development.md](development.md) 的「旧版在 ARM 上更新」）。还有人用那些版本时，每次发布都要有它
- `Ludonimbus-decky.zip`：Decky 插件（应用里一键安装；这个文件给手动安装用）

Release 的说明是 CHANGELOG.md 的那一节，后面在 `---` 之后附上每个平台的下载链接和对应的安装说明（[`scripts/release-downloads.mjs`](../scripts/release-downloads.mjs)，Discord 的帖子用同一份）；改了发布的文件名或安装文档的标题时一起改它。Linux 的 tar 包（启动包装器、后台服务、安装脚本）只留在 CI 产物里，Flatpak 任务要用。

## 修已发布的版本

用户手里的版本出了严重问题、等不到下一个版本时发补丁。什么问题值得发、谁决定、审查要求见[分支与发版](pm.md#分支与发版)。下面以 1.2.1 为例。只改文档站的外观或配置不走这里的版本号和标签步骤，见[文档站](#文档站)。

1. 从 `main` 拉 `hotfix/1.2.1`（补丁号加一）：`git push origin origin/main:refs/heads/hotfix/1.2.1`。
2. 第一个 PR 提到 hotfix 分支：`./scripts/bump-version.ps1 -Version 1.2.1` 升补丁号，删掉空的「- 」行，写好中英文更新日志。
3. 修复从 hotfix 分支拉分支，只修这一个问题，PR 回 hotfix 分支（Squash and merge）。`dev` 上已经修好的，用 `git cherry-pick -x <提交>` 搬过来，搬不动再写最小的修复。
4. `gh workflow run release.yml --ref hotfix/1.2.1` 打候选版，在真机上验证受影响的场景。
5. 在 `hotfix/1.2.1` 上运行 `./scripts/release.ps1`，提 `hotfix/1.2.1 → main` 的 PR。维护者批准后 Squash and merge。先更新 winget 的 fork，见 [winget](#winget)，然后在 `main` 上 `./scripts/release.ps1 -Tag`。
6. 把 `main` 合回 `dev`，有正在测试的 release 分支也合进去，让修复进后面的版本。各开一个临时分支做合并，PR 用 Create a merge commit。目标分支的版本号保持不变，更新日志两边的小节都留下，按版本从新到旧排。

## 只发规则（不发版）

游戏的规则是数据，加一条不用等下一个版本：

- `adapters/*.yaml`：程序和模拟器的规则、Xbox 存档、按 Steam 应用 ID 的存档位置（`steam-games.yaml`）；
- `adapters/achievements/*.json`：存档成就；
- `rules/games/*.yaml`：跨平台共用和转换。

CI 对进 main 的 `rules/*` 同时检查分支名与合并结果相对基线的完整路径。仅允许上面三类普通规则文件，以及 `rules/games/<id>/<平台>/<样例文件>`（含子目录），样例需对应同名 YAML。现有样例允许无扩展名，或 bin、dat、fla、jpg、meta、sav、save、screenshot、tmb、xml。新增样例类型先在 dev 更新 [检查与用例](../scripts/check-engineering.test.mjs)。删除检查旧路径，改名检查两端。不得混入程序、脚本、工作流、链接或可执行文件。需改程序的规则随 dev 交付。

步骤：

1. 从 `main` 拉 `rules/…`，加或改规则（同样要过 CI：格式、样例存档）。
2. PR 到 `main`，Squash and merge。合并就是发布：[`rules.yml`](../.github/workflows/rules.yml) 把 `main` 上的规则打成一个文件，用更新签名私钥签名，推到 `rules` 分支。
3. 把 `main` 合回 `dev` 和正在测试的 release 分支（PR，Create a merge commit）。

装好的 Ludonimbus（1.1.0 起）每天下载一次（`rulepack`，设置 › 关于里可以关掉或马上检查），签名不对、不比自己内置的新都不用。它一条一条地用：键相同的盖过内置的；自己读不懂的（用了新版本才有的字段、格式）跳过，内置的照旧。**要改代码的不能这样发**：新的存档格式（`convert` 里的编解码器）、规则里的新字段、新的 Xbox 处理方式。已经发出去的规则错了，再发一次改好的；规则不能撤回，只能被更新的盖过。

发版时 release 分支带进 `main` 的规则改动也会触发一次，旧版本的用户也能拿到其中读得懂的部分。

## 文档站

`website/` 在推送到 `main` 时由 [`docs.yml`](../.github/workflows/docs.yml) 部署。

- 新功能的文档和功能放在同一个 PR 里进 `dev`，发版时随 release 分支合进 `main` 一起上线。
- 已发布版本的文档有错：从 `main` 拉 `docs/…`，PR 到 `main`，合并后几分钟上线；之后和补丁一样合回 `dev`。

CI 对进 main 的 `docs/*` 也检查合并结果相对基线的完整路径，改名检查两端。只接受这些普通文件：

- `README.md`、`README.zh-CN.md`、`CHANGELOG.md`、`CONTRIBUTING.md`、`rules/README.md`；
- `docs/` 和 `website/` 里的 `.md`；
- `website/public/screenshots/` 和 `website/public/showcase/` 里的 `.png`、`.webp`。

以点开头的文件和文件夹、链接、可执行文件和空差异都不接受。站点的配置、主题、脚本、依赖和图标是代码，随 `dev` 或 `hotfix/*` 交付，新增页面要改侧栏时也一样。

只改 `website/` 的外观、配置、脚本或依赖时，不升版本号、不打标签，也不给用户发新版应用。平时提到 `dev`，随下一次发版上线。等不到下次发版的，从 `main` 拉 `hotfix/site-…`（写改了什么，不用版本号），审查后 PR 到 `main`（这条分支推上去以后只能通过 PR 改，要补改就另开分支，PR 到它），维护者批准后 Squash and merge，几分钟后上线，再把 `main` 合回 `dev` 和正在测试的 release 分支。这条分支只能带 `website/` 里的改动，不运行 `bump-version.ps1` 和 `release.ps1`。应用本身的修复仍按「修已发布的版本」发补丁。

`AGENTS.md`、`CLAUDE.md` 和 `LICENSE` 走 `dev`。新增素材类型先在 dev 更新[检查](../scripts/check-engineering.mjs)和[用例](../scripts/check-engineering.test.mjs)。检查只看路径、类型和模式，页面里的 `<script>` 和 Vue 代码由评审把关。

## winget

用户可以用 `winget install Shupian0510.Ludonimbus` 安装、`winget upgrade` 更新，清单在 [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs/tree/master/manifests/s/Shupian0510/Ludonimbus)。

- Release 发布后，`release.yml` 的 `winget` 任务用 [Komac](https://github.com/russellbanks/Komac) 从 fork `Shupian0510/winget-pkgs` 给 winget-pkgs 提一个更新 PR。微软的自动检查和审核通过后才会合并，通常要一两天，之后 `winget upgrade` 才能看到新版本。
- 需要 `WINGET_TOKEN`（见下面的 Secrets）；没有配置时这个任务直接跳过。
- 推标签之前，先把 fork `Shupian0510/winget-pkgs` 的默认分支更新到最新：在它的页面点 Sync fork，或者运行 `gh repo sync Shupian0510/winget-pkgs`。fork 落后太多时 Komac 建不了分支（`WINGET_TOKEN` 只有 `public_repo` 权限），`winget` 任务会失败。Release 本身不受影响，更新以后在 Actions 里重新运行这个任务。
- 第一次向 winget-pkgs 提 PR 时，微软的 CLA 机器人会要求签贡献者协议，按它的提示在 PR 里回复一次，之后的 PR 不用再签。
- 微软的检查没通过时（比如安装包被误报），PR 会被打上标签并等待处理，需要去 PR 里看一下。
- Komac 的版本固定在 `release.yml` 的 `KOMAC_VERSION` / `KOMAC_SHA256`；升级时两个一起改，哈希取自该版本 Release 里的 `SHA256SUMS`。

## Discord

Release 发布后，`release.yml` 的 `discord` 任务把这个版本的更新说明发到 Discord：英文发到 `#updates`，中文发到 `#更新`（`scripts/discord-release.mjs`）。成员进服时在新成员引导里选语言，只看得到自己选的语言的频道（两种都选就两个都看得到）。每种语言一条普通消息：大标题、列表里冒号前的小标题加粗、末尾是每个平台的下载链接和安装说明；超过 Discord 一条消息的 2000 字符时，在换行处截断并附上完整说明的链接。

- 需要 `DISCORD_RELEASE_WEBHOOK`（英文）和 `DISCORD_RELEASE_WEBHOOK_ZH`（中文，见下面的 Secrets）；少一个就只发另一种语言，两个都没有时这个任务直接跳过。
- 发出去之前想看看样子：`gh release view v1.0.0 --json name,tagName,body,url > release.json`，然后 `node scripts/discord-release.mjs release.json --dry-run`。
- 发失败时 Release 本身不受影响；修好以后在 Actions 里重新运行这个任务即可。
- 不要再在仓库的 Settings → Webhooks 里给 Discord 加 GitHub webhook：它只发版本号和链接，和这个任务一起会推两条。

## 版本号和更新日志

- 版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)：修 bug 升补丁号，加功能升次版本号。1.0 之后，不兼容的改动（包括云端文件布局）升主版本号。
- `CHANGELOG.md` 每个版本一节，中英文都要有，CI 每次都检查（`scripts/changelog-section.ps1`）。当前版本那一节在开发期间就存在：每个用户看得见的改动，在自己的 PR 里中英文各加一行。
- 每个分支的版本号：`dev` 是它要进的版本，拉出 `release/x.y` 后马上升到下一个次版本；`release/x.y` 一直是 x.y.0；`hotfix/x.y.z` 在自己的第一个 PR 里升补丁号。普通开发 PR 不改版本号。
- 合回时保留目标分支自己的版本号，更新日志两边的小节都留下，按版本从新到旧排。拉 release 分支前已经开着的 PR，合进 `dev` 前要把更新日志那一行挪到新版本的小节，检查发现不了写错小节。

```markdown
## 1.0.0

### 中文

- 新增：……
- 修复：……

### English

- New: ...
- Fixed: ...
```

发版时这一节会原样作为 GitHub Release 的说明，也会显示在应用内的更新提示里。

## 自动化检查

| 时机 | 检查内容 | 位置 |
|---|---|---|
| 每个 PR、每次推送到 `dev` / `main` | 各处版本号一致、当前版本有双语更新日志、进 `main` 的 PR 来自允许的分支且只带该分支可带的文件、规范的链接和影响表有效、留用的 ARM Ludusavi 有变化或损坏时不会被用上、文档站能构建（`meta`）；Windows 和 Linux 上的 Rust 测试、前端构建、桌面应用能编译并通过它自己的测试，Linux 上还检查并构建 Decky 插件（`test`、`linux`，只改文档时跳过）；汇总成 `ok` | [`ci.yml`](../.github/workflows/ci.yml) |
| 推送到 `dev` / `main`，`ok` 通过后 | 开发版：Windows 安装包、Linux 下载包、Decky 插件 | `ci.yml` 的 `windows-build`、`linux-build` |
| 手动运行 Release | 候选版：和正式版一样构建，不签名、不发布 | [`release.yml`](../.github/workflows/release.yml) |
| 推送 `v*` 标签 | 标签与版本号一致、更新日志双语齐全，然后编译、代码签名（配置了 SignPath 时）、生成更新签名、发布 Release 和 `latest.json` | `release.yml` |
| Release 发布后 | 给 winget-pkgs 提更新 PR（需要 `WINGET_TOKEN`） | `release.yml` 的 `winget` |
| Release 发布后 | 把更新说明发到 Discord 的 `#updates`（英文）和 `#更新`（中文）（需要 `DISCORD_RELEASE_WEBHOOK` / `DISCORD_RELEASE_WEBHOOK_ZH`） | `release.yml` 的 `discord` |
| 推送到 `main` 且改了 `website/` | 部署文档站 | [`docs.yml`](../.github/workflows/docs.yml) |

`meta` 和 `ok` 每次都运行。改动的路径全部确定不进程序和安装包时，才跳过 `test`、`linux` 和开发版构建：根目录、`docs/` 和 `.github/` 里的 `.md`，`rules/README.md`，以及 `website/`（`meta` 每次都构建它）。改名看两端。PR 与它合并到的提交比较，推送与推送前的提交比较。没有可比的提交时（新分支、手动运行）照常构建。读不出差异时 `changes` 报错，测试照跑，`ok` 不通过。清单是[检查脚本](../scripts/check-engineering.mjs)里的 `needsBuild`，和[用例](../scripts/check-engineering.test.mjs)一起改。

推送到 `release/*`、`hotfix/*` 不触发 CI，也不出开发版：合入前每个 PR 都已完整检查，要安装包就手动打候选版。

PR 运行的是合并结果里的工作流和脚本。在 `dev` 上改的检查，要等 release 分支合进 `main` 之后，才对 `hotfix/*`、`docs/*`、`rules/*` 这些进 `main` 的 PR 生效；发版 PR 用的是 release 分支自己带来的检查。

Linux 下载包只有一份构建定义（[`linux-package.yml`](../.github/workflows/linux-package.yml)），开发版和正式版都调用它。只有 ARM 的 Ludusavi 不同：开发版可以用上次编好的，正式版和候选版每次从源码编（[开发说明](development.md#linuxwsl2)）。

## 仓库设置

**分支规则**（Settings → Rules → Rulesets，三条：`dev`、`main`，还有 `release/*` 和 `hotfix/*` 合用的一条）：

- 必须通过 PR 修改；必须通过状态检查 `ok`；禁止强制推送；`dev` 和 `main` 还禁止删除分支。
- 需要的审批数是 0。有第二个维护者后改成 1，并加上 `CODEOWNERS`。
- 没有绕过名单，仓库所有者也要走 PR。真有紧急情况，管理员可以在设置里临时停用规则，用完再打开。
- `release/*` 和 `hotfix/*` 可以直接推一个新分支上去，之后只能通过 PR 修改。不禁止删除，发版合并后会自动删分支。

**谁能做什么**：

| | 现在 | 有更多维护者之后 |
|---|---|---|
| 提 PR | 任何人（fork） | 一样 |
| 合并进 `dev`、`release/*`、`hotfix/*` | 仓库所有者 | 有写权限的维护者，至少一人审过 |
| 确定一个版本包含什么（拉 release 分支前） | 仓库所有者 | 仓库所有者或指定的发布负责人 |
| 发版（合并进 `main`、推标签、批准签名） | 仓库所有者 | 仓库所有者或指定的发布负责人 |

**Secrets**：

| 名称 | 用途 |
|---|---|
| `LUDONIMBUS_GOOGLE_CLIENT_ID` / `LUDONIMBUS_GOOGLE_CLIENT_SECRET` | 内置的 Google OAuth 客户端（见 [google-oauth-setup.md](google-oauth-setup.md)） |
| `LUDONIMBUS_BAIDU_APP_KEY` / `LUDONIMBUS_BAIDU_SECRET_KEY` / `LUDONIMBUS_BAIDU_APP_NAME` | 内置的百度网盘应用。没有设置：官方构建不内置（见 [baidu-netdisk-setup.md](baidu-netdisk-setup.md)） |
| `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 更新签名私钥。**私钥丢失后无法再给已安装的用户推送更新**，本地备份在 `%USERPROFILE%\.tauri\ludonimbus.key` |
| `WINGET_TOKEN` | 给 winget-pkgs 提 PR 用的 GitHub token：classic token，只勾 `public_repo`（Komac 不支持 fine-grained token）。它能写你所有的公开仓库，建议设过期时间，到期后换新的 |
| `DISCORD_RELEASE_WEBHOOK` / `DISCORD_RELEASE_WEBHOOK_ZH` | Discord `#updates`（英文）和 `#更新`（中文）频道的 webhook 地址（频道设置 → Integrations → Webhooks → New Webhook → Copy Webhook URL，原样粘贴，不要加 `/github`）。拿到它的人都能往这个频道发消息，泄露了就在 Discord 里删掉这个 webhook、新建一个再填 |
| `SIGNPATH_API_TOKEN` | SignPath 代码签名的 API token，和 Variables 里的 `SIGNPATH_ORGANIZATION_ID`（以及可选的 `SIGNPATH_PROJECT_SLUG`、`SIGNPATH_SIGNING_POLICY_SLUG`）一起配置，见 [code-signing.md](code-signing.md#2-通过后配置)；没配置时安装包不签名 |

来自 fork 的 PR 读不到这些 Secrets。测试不需要它们；开发版和正式版只在本仓库的分支和标签上构建。

## 以后：公开的测试版通道

现在的开发版和候选版要登录 GitHub 才能从 Actions 下载，适合维护者和愿意帮忙测试的人。需要让普通用户也能选择接收测试版时再加：

- 用 `vX.Y.Z-beta.N` 标签发 GitHub 预发布版（预发布版不会被正式通道的 `releases/latest` 选中）。
- 应用设置里加「接收测试版」开关，打开后改为检查测试版的 `latest.json`。

---

## English summary

- **Branches.** `main` is the released version: the README, the documentation site and the downloads follow it. `dev` is the next version: all new work lands there by pull request, and its version number is the release it goes into. `release/x.y` is the version under test, cut from `dev` once the maintainer agrees on its scope; it only takes fixes for what testing finds, changelog and documentation. `hotfix/x.y.z` is a patch of the released version, cut from `main`. All four change only by pull request with the `ok` check, and rulesets enforce this. When to ship a patch, who decides and how changes are reviewed: [branches and releases](pm.md#分支与发版).
- **Three kinds of builds.** A *development build* (`1.0.0-dev.N`) for every merge into `dev`, as a 30-day workflow artifact of the CI run. A *release candidate* (`1.0.0-rc.N`) when the Release workflow is run by hand on a release or hotfix branch: the same workflow as a release, without SignPath and without publishing, kept 14 days. A *release* (`1.0.0`) when a `v1.0.0` tag is pushed on `main`. Only releases are on the Releases page and offered by the auto-updater. `scripts/set-build-version.ps1` adds the suffix at build time; it is never committed.
- **Releasing.** Push `release/x.y` from `dev` and raise `dev` to the next minor version right away (`./scripts/bump-version.ps1`, then remove its empty `- ` lines; no other pull request into `dev` until that one is in) → fixes go into `release/x.y` by pull request (squash) and are merged back into `dev` from time to time → `gh workflow run release.yml --ref release/x.y` for candidates → tidy the changelog section, then `./scripts/release.ps1` on `release/x.y` checks that the branch name and the version agree and opens the pull request `release/x.y → main`, merged with **Create a merge commit** once the maintainer approves → sync the fork `Shupian0510/winget-pkgs` before pushing the tag, or the `winget` job can't create its branch → on `main`, `./scripts/release.ps1 -Tag` → merge `main` back into `dev`. Merges back always go through a temporary branch made from the target, because merging a pull request deletes its branch. Until the first release branch has shipped, CI and `release.ps1` still accept a release straight from `dev`, the way it was done before.
- **Rules only.** Branch `rules/*` from `main` and target `main`. CI checks both paths of a rename, additions and deletions. Only ordinary rule files in `adapters/*.yaml`, `adapters/achievements/*.json`, `rules/games/*.yaml` and matching game fixtures are eligible. See the [file policy](../scripts/check-engineering.mjs) for fixture formats. Merging publishes the rules. Merge main back into dev and into a release branch under test. Changes requiring program support go through dev.
- **Hotfix.** Push `hotfix/x.y.z` from `main`; its first pull request bumps the patch version and writes the changelog; fixes go in by pull request, cherry-picked from `dev` where they exist; test a candidate built from the branch; `./scripts/release.ps1` on it opens the pull request into `main`, squashed once the maintainer approves; sync the fork `Shupian0510/winget-pkgs` before pushing the tag, or the `winget` job can't create its branch; tag, then merge `main` back into `dev` and into a release branch under test, keeping each target's own version.
- **Documentation site.** Deployed from `main`. Documentation of new features goes into `dev` with the feature and goes live with the release; corrections for the released version go through `docs/*` into `main`. CI lets such a pull request carry only `README.md`, `README.zh-CN.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `rules/README.md`, Markdown in `docs/` and `website/`, and `.png` or `.webp` pictures in `website/public/screenshots/` and `website/public/showcase/`. The site's configuration, theme, scripts, packages and icons go through `dev` or `hotfix/*`. A change of only the site's look, configuration, scripts or packages needs no new app version: no version bump, no tag. It normally goes through `dev` and goes live with the next release. If it can't wait, branch `hotfix/site-…` from `main` with nothing but `website/`, open a reviewed pull request into `main` (once pushed, the branch itself changes only through pull requests into it), squash it once the maintainer approves, and merge `main` back into `dev` and into a release branch under test. Fixes of the app itself still ship as a patch.
- **Checks.** `meta` and `ok` run for every change. The tests and builds are skipped only when none of the changed paths can end up in a program or package (`needsBuild` in the [checks](../scripts/check-engineering.mjs)). A pull request is compared with the commit it is merged onto, a push with the commit before it; with neither, everything runs. A pull request uses the workflow and scripts of its merge result, so a check changed on `dev` applies to the release pull request at once and to other pull requests into `main` after that release. Pushes to `release/*` and `hotfix/*` run no CI; every pull request into them was checked in full.
- **Release contents.** Windows installer, its updater signature and `latest.json` (for ARM with two entries: `linux-aarch64-v2` is the AppImage, `linux-aarch64` what 1.1.1 and older update with, see `scripts/updater-linux.mjs`); one AppImage per architecture (x86_64, aarch64), which installs itself; `Ludonimbus-X.Y.Z-aarch64.in-app-update`, which nobody downloads by hand: 1.1.1 and older can't put an AppImage in place in DroidDeck, so on ARM they download this and it does (`core::old_update`); `Ludonimbus-decky.zip`. The release text is the CHANGELOG section followed, after a `---`, by each platform's download link and install guide (`scripts/release-downloads.mjs`, also used for the Discord posts). The Linux tarball stays a CI artifact (the Flatpak job uses it). Code signing through SignPath pauses the release twice for approval (see [code-signing.md](code-signing.md)).
- **winget.** The package is `Shupian0510.Ludonimbus`. After each release, the `winget` job runs Komac (pinned version and SHA-256) to open an update pull request on microsoft/winget-pkgs. It needs the `WINGET_TOKEN` secret and is skipped without it. Sync the fork `Shupian0510/winget-pkgs` before pushing the tag (Sync fork on its page, or `gh repo sync Shupian0510/winget-pkgs`), or the job can't create its branch; the release itself isn't affected, and the job can be run again after syncing.
- **Discord.** After each release, the `discord` job posts the version's notes with `scripts/discord-release.mjs`: English to `#updates`, Chinese to `#更新` (members see the channel of the language they picked in the server's onboarding). Each is one wide message with Discord formatting, cut with a link to the full notes past Discord's 2000 characters. It needs the `DISCORD_RELEASE_WEBHOOK` and `DISCORD_RELEASE_WEBHOOK_ZH` secrets (those channels' webhook URLs); a language without one is skipped, and the job without both. Preview a message with `node scripts/discord-release.mjs release.json --dry-run`. Don't also add a GitHub webhook for Discord in the repository settings, or every release is posted twice.
- **Repository settings.** Three rulesets: `main`, `dev`, and one shared by `release/*` and `hotfix/*` (pull request, `ok` check, no force push, no bypass list; 0 approvals until there is a second maintainer). `main` and `dev` can't be deleted either. A new `release/*` or `hotfix/*` branch can be pushed directly and changes only by pull request after that; deletion is allowed, so merged branches are removed automatically. Secrets are not available to pull requests from forks; tests don't need them.
