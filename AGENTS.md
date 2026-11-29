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
