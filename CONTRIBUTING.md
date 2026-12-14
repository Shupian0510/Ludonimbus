# 参与开发 / Contributing

[English](#english)

怎么搭环境、跑测试见 [docs/development.md](docs/development.md)，怎么发版见 [docs/release-process.md](docs/release-process.md)。这一页讲一个改动怎么进到项目里。不管是人还是 AI agent，规则相同。

## 分支

| 分支 | 是什么 | 怎么改 |
|---|---|---|
| `main` | 已经发布的版本。项目首页、文档站、下载页都以它为准 | 只接受四种 PR：发版（来自 `dev`）、修已发布版本的 bug（`hotfix/*`）、改已发布版本的文档（`docs/*`，只带说明、页面和截图）、只加或改规则及配套样例（`rules/*`，合并后直接发给用户，见 [docs/release-process.md](docs/release-process.md)） |
| `dev` | 下一个版本。所有新改动都先进这里 | PR，检查通过后合并。涉及存档或用户数据的要先审查 |
| `feat/*` `fix/*` `ci/*` `docs/*` `hotfix/*` | 一件事一个分支 | 从 `dev` 拉；`hotfix/*`、`rules/*` 和改已发布文档的 `docs/*` 从 `main` 拉 |

两个长期分支都不能直接推送，也不能强制推送。

## 一个改动怎么进来

1. 从 `dev` 拉分支：`git switch -c feat/save-shelf origin/dev`。
2. 改代码时，提交前在本地跑一遍：
   ```powershell
   cargo fmt --all
   cargo test --workspace --exclude ludonimbus-app
   npm --prefix app run build
   cargo clippy --workspace --all-targets -- -D warnings
   ```
   格式按根目录的 `rustfmt.toml`（一行最多 160 个字符），CI 会检查；clippy 的警告在 CI 里算错误。clippy 要先有桌面应用的 sidecar（`./scripts/prepare-sidecars.ps1`）。

   改了界面和 Rust 之间传递的类型（命令的参数和返回值、事件的内容）时，再运行 `cargo test -p ludonimbus-app export_bindings`，把 `app/src/bindings/` 的变化一起提交。这些 TypeScript 类型是从 Rust 生成的，CI 会重新生成，和提交的不一样就失败（见 [docs/development.md](docs/development.md)）。
3. 向 `dev` 提 PR。标题用一句英文说清做了什么（合并后它就是 `dev` 上的提交信息）。
4. 按[风险分级](docs/pm.md#先合并还是先审查)核对审查要求。涉及存档或用户数据须先通过独立审查，高风险还要通过 Codex 交叉审查。将[结论与所审提交号记在 PR](docs/pm.md#在-pr-记录审查结论)。确认所需记录覆盖最新提交且 CI 的 `ok` 通过后，用 **Squash and merge** 合并，删掉分支。
5. 合并后 CI 会用 `dev` 打一个开发版安装包（Actions 的构建产物，不是正式发布），要试的人从那里下载。
6. 清理本机：`./scripts/clean-workspace.ps1` 看会删什么，`-Apply` 删掉合并完的 worktree 和过大、闲置的编译输出（见 [docs/development.md](docs/development.md) 的「磁盘空间」）。

## 对 PR 的要求

- **一个 PR 只做一件事。** 大的改动拆成几个能单独合并的 PR，有先后的在描述里写「依赖 #N」。
- **带测试。** 改了同步、存储、路径这类核心逻辑，要有覆盖它的测试。测试只用临时目录，不碰真实的存档文件夹、真实的 Steam 配置、真实的云盘。
- **用户看得见的改动**（界面文字、新功能、行为变化）在同一个 PR 里：
  - `CHANGELOG.md` 当前版本一节，中文和英文各加一行；
  - 界面文字两种语言都写（`app/src/i18n/`，规则见 [docs/i18n.md](docs/i18n.md)）；
  - 文档站 `website/` 的中英文页面。
- **改行为**先看[架构](docs/architecture.md)和[影响表](docs/feature-matrix.md)，核对端别、兼容性与验证证据。新增入口或改变共享语义时更新对应行。按[测试指南](docs/testing.md)核对真实副作用。规范与流程变更运行 `node scripts/check-engineering.mjs` 和 `node --test scripts/check-engineering.test.mjs`。
- **界面**遵循 [UI 规范](docs/ui-design.md)。共享组件、视觉变量或交互约定变化时同批更新。
- **云端格式**按[兼容约束](docs/architecture.md)和 [v2 类型](crates/core/src/cloud/v2.rs)核对旧数据与新字段。
- **普通开发 PR 不改版本号。** `dev` 上的版本号是下一个要发布的版本，只在发版后改一次。
- 不要提交密钥、令牌、个人路径和账号名。

## 很多人同时做的时候

- 开始前先开一个 issue 或 draft PR 说在做什么，避免两个人改同一块。
- 分支尽量短，几天内合并。时间长的分支经常 `git merge origin/dev`。
- 最容易冲突的是往同一个列表里加行的文件：`CHANGELOG.md`、`app/src/i18n/*.ts`、`crates/core/src/lib.rs` 的模块列表。冲突时两边的行都保留。
- 有依赖关系的改动，先合下层（数据结构、存储），再合上层（界面）。

## 提交信息

英文，第一行一句话说明做了什么（`Add …`、`Fix …`），不超过 72 个字符。需要解释原因时空一行再写。

## 安全问题

不要开公开的 issue，用 GitHub 的[私密漏洞报告](https://github.com/Shupian0510/Ludonimbus/security/advisories/new)。

---

## English

How to build and test: [docs/development.md](docs/development.md). How releases are made: [docs/release-process.md](docs/release-process.md). This page is about how a change gets in. The rules are the same for people and for AI agents.

**Branches**

- `main` is the released version. The project page, the documentation site and the downloads follow it. It only takes four kinds of pull requests: a release (from `dev`), a fix of the released version (`hotfix/*`), a correction of its documentation (`docs/*`: guides, pages and pictures only), a change of rules and their fixtures only (`rules/*`: merging publishes them to the installed programs, see [docs/release-process.md](docs/release-process.md)).
- `dev` is the next version. All new work goes here first.
- One branch per piece of work: `feat/*`, `fix/*`, `ci/*`, `docs/*` from `dev`; `hotfix/*`, `rules/*` and documentation corrections from `main`.

Neither long-lived branch takes direct or forced pushes.

**A change, step by step**

1. Branch from `dev`.
2. For code changes, before you push, run `cargo fmt --all`, `cargo test --workspace --exclude ludonimbus-app`, `npm --prefix app run build` and `cargo clippy --workspace --all-targets -- -D warnings`. CI checks the formatting (`rustfmt.toml`, lines up to 160 characters) and treats clippy warnings as errors; clippy needs the desktop app's sidecars (`./scripts/prepare-sidecars.ps1`). When you change a type the web UI and Rust send each other (a command's arguments or result, an event's payload), also run `cargo test -p ludonimbus-app export_bindings` and commit what it changes in `app/src/bindings/`: those TypeScript types are generated from Rust, and CI fails when generating them again gives something else (see [docs/development.md](docs/development.md)).
3. Open a pull request into `dev`. The title says in one sentence what it does; it becomes the commit message on `dev`.
4. Follow the [review policy](docs/pm.md#先合并还是先审查). Changes to saves or user data must pass independent review. High-risk changes also need a Codex cross-review. [Record the outcome and reviewed commit on the PR](docs/pm.md#在-pr-记录审查结论). Once all required reviews cover the latest commit and the `ok` check passes, use **Squash and merge** and delete the branch.
5. CI then builds a development installer from `dev` (a workflow artifact, not a release).
6. Clean up your PC: `./scripts/clean-workspace.ps1` shows what it would remove, `-Apply` removes merged worktrees and oversized or idle build output (see 磁盘空间 in [docs/development.md](docs/development.md)).

**What a pull request needs**

- One thing per pull request. Split large work into parts that can be merged on their own, and write "depends on #N" where the order matters.
- Tests for changes to core logic (sync, storage, paths). Tests use temporary folders only: never real save folders, the real Steam configuration or a real cloud drive.
- For anything users can see, in the same pull request: a line in both languages under the current version in `CHANGELOG.md`, interface texts in both languages (`app/src/i18n/`, see [docs/i18n.md](docs/i18n.md)), and the pages of the documentation site in `website/`.
- Before changing behavior, check the [architecture](docs/architecture.md), [affected surfaces](docs/feature-matrix.md) and [test guide](docs/testing.md). Update the relevant row for new entry points or shared behavior. For guidance and workflow edits, run `node scripts/check-engineering.mjs` and `node --test scripts/check-engineering.test.mjs`.
- Follow the [UI specification](docs/ui-design.md). Update it alongside shared controls, tokens or interaction conventions.
- Check [compatibility](docs/architecture.md) and the [v2 types](crates/core/src/cloud/v2.rs) before changing the cloud format.
- Keep the version unchanged in regular development PRs. The version on `dev` is the next release and changes once, right after a release.
- No keys, tokens, personal paths or account names.

**When many people work at once**

- Open an issue or a draft pull request first to say what you are doing.
- Keep branches short-lived; merge `origin/dev` into long ones often.
- The files that conflict most are lists everyone adds to: `CHANGELOG.md`, `app/src/i18n/*.ts`, the module list in `crates/core/src/lib.rs`. Keep both sides' lines.
- Land the lower layer (data structures, storage) before what is built on it (interface).

**Commit messages**: English, one sentence in the first line saying what was done (`Add …`, `Fix …`), at most 72 characters; the reason after an empty line when it needs one.

**Security problems**: not in a public issue. Use GitHub's [private vulnerability reporting](https://github.com/Shupian0510/Ludonimbus/security/advisories/new).
