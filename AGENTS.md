# Ludonimbus — Agent & Contributor Guide

This repository contains the **Ludonimbus** desktop save-sync application (`app/`), Rust sync engine (`crates/`), Steam/Decky plugins (`plugin-millennium/`, `plugin-decky/`), save rules (`adapters/`, `rules/`), and documentation site (`website/`).

## Authoritative References

- **UI Implementation Spec (MUST read before touching `app/src/` or icons)**: [docs/ui-design.md](docs/ui-design.md)
  - Covers brand & dual-size icons, Nimbus Vault obsidian tokens (`app/src/theme.css`), overlay/motion architecture (`app/src/overlays.css`), shared controls & overlay primitives + Lucide icons (`app/src/components/ui.tsx`), single-source-of-truth status/save components (`app/src/components/kit.tsx`), keyboard focus & dialog dismiss/busy rules, and hidden-window performance rules (`app/src/useWindowVisible.ts`).
  - Whenever a shared component, visual token, or interaction convention changes, update [docs/ui-design.md](docs/ui-design.md) in the same PR.
- **Contribution & PR workflow**: [CONTRIBUTING.md](CONTRIBUTING.md)
- **Build, test, and TypeScript binding generation (`ts-rs`)**: [docs/development.md](docs/development.md)
- **Bilingual copy (`zh-CN` & `en`)**: [docs/i18n.md](docs/i18n.md)

## Quick Verification Commands

```powershell
npm --prefix app run build
cargo fmt --all -- --check
cargo test --workspace --exclude ludonimbus-app
cargo clippy --workspace --all-targets -- -D warnings
```

If Rust IPC/event structs change, also run `cargo test -p ludonimbus-app export_bindings` and commit updates in `app/src/bindings/`.

## Disk Space

Build output grows by gigabytes per worktree and cargo never deletes any of it. Rules (details: [docs/development.md](docs/development.md), 磁盘空间):

- One worktree per piece of work, next to the repository: `git worktree add ../Ludonimbus-wt/<name> -b <branch> origin/dev`. Never copy the repository into a scratch or temp folder and build it there.
- When its pull request is merged and you are done with the worktree, run from the main checkout `./scripts/clean-workspace.ps1 -Done ../Ludonimbus-wt/<name>` (report only), read what it would remove, then the same with `-Apply`. It removes that worktree, other finished ones, idle or oversized build folders and WSL leftovers; it keeps anything uncommitted, unmerged, open or recently used. If you go on in the same worktree, run it without `-Done` whenever the report shows its `target` over the limit.
- In WSL build into `~/target/ludonimbus`; name throwaway test folders `~/ludo-<topic>/<name>-<unix time>` so the cleanup recognizes them.
- Don't run `cargo clean` in the main checkout: `target/` also holds packages put there for testing.
