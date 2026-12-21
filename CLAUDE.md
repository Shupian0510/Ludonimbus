# Ludonimbus

@AGENTS.md

若工具没有自动载入，请先读根目录的 [AGENTS.md](AGENTS.md)。开发、验证和交接约定以该文件为准。

Claude Code Project 的协调器负责规划、派单和跟进。先核对最新 `origin/dev` 的[分工与交接](docs/pm.md)与[路线图](docs/roadmap/README.md)。普通开发从最新 `origin/dev` 建分支，PR 目标为 `dev`。派单指定修 `release/*` 或 `hotfix/*` 时，从该分支建分支，PR 提回该分支，见[分支与发版](docs/pm.md#分支与发版)。若初始检出落在默认分支 `main`，先读取 `dev` 上的规范。发布相关例外见[贡献流程](CONTRIBUTING.md)。

从[开发队列](https://github.com/users/Shupian0510/projects/1/views/3)核对授权、依赖和重复工作。需要本机 `gh` 时由 PM 复用 [GitHub Operations](docs/pm.md#github-operations)，默认只读，按授权代办。独立审查由未参与开发的线程执行。将[审查结论记在 PR](docs/pm.md#在-pr-记录审查结论)，交给 PM 所审提交号和记录链接。不能发布时交摘要并标明待记录。

开发进度和审查结论都按[沟通约定](AGENTS.md#如何说清一项工作)写。交给 PM 时附一段可直接转述给维护者的中文摘要，说明实际影响和仍待验证的部分。另附工单、实际分支和提交、已测与未测范围及证据链接。
