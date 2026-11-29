# UI Implementation Spec / 界面实现规范（Nimbus Vault · 1.0）

> 面向开发者与 AI 代理的可执行 UI 规范。每条规则都对应真实的 CSS 变量、公共组件、页面或验证方法；修改公共组件或交互约定时，必须在同一次改动中同步更新本文件。

---

## 1. 品牌与图标（Brand & Icons）

- **品牌视觉**：「Nimbus Vault」（深炭黑曜石表面 + 天青蓝 `#38bdf8` 主强调 + 琥珀金 `#f59e0b` 锚点 / 注意态 + 翡翠绿 `#34d399` 安全态）。
- **双尺寸 Logo 策略**：
  - 大尺寸（48–512 px，应用图标、引导页欢迎图）：[`app/public/app-icon.svg`](../app/public/app-icon.svg) — 深黑曜石圆角底块 + 天青云盾 + 菱形星标与琥珀核心。
  - 小尺寸（16 / 24 / 32 px，侧栏品牌、托盘、标签页、掌机顶栏）：[`app/public/app-icon-small.svg`](../app/public/app-icon-small.svg) — 去掉外框、加粗轮廓并保留高对比深色描边，在 Windows 深色与浅色任务栏均可辨认。
- **桌面图标资源**：
  - `app/src-tauri/icons/icon.ico`（16/24/32 使用简化版，48/64/128/256 使用完整版）、`icon.icns`、`32x32.png`、`64x64.png`、`128x128.png`、`128x128@2x.png`、`icon.png`、`Square*.png`。
  - 系统托盘专用：`app/src-tauri/icons/tray.png`（由 [`app/src-tauri/src/main.rs`](../app/src-tauri/src/main.rs) 通过 `tauri::include_image!("icons/tray.png")` 编译期嵌入）。
- **UI 图标与程序图标**：
  - 通用 UI 图标统一走 [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) 的 `<Icon name="..." />`（基于 `lucide-react`，统一 `strokeWidth={1.75}`）；设备外形（`dev-handheld` / `dev-deck` / `dev-switch`）与 `steam` 为定制矢量。
  - 游戏平台与模拟器标志由后端读取本机程序真实图标（`crates/core/src/logos.rs`），通过 `<PlatformMark />` 渲染；无图标时仅显示名称，不手绘伪造商店标志。

---

## 2. 颜色与文字层级（Colors & Typography）

所有核心变量定义在 [`app/src/theme.css`](../app/src/theme.css) 的 `:root`（覆盖并收口 [`app/src/styles.css`](../app/src/styles.css) 的旧变量）。禁止在组件 CSS 中新增硬编码蓝灰十六进制颜色。

| 角色 | CSS 变量 | 值 / 用途 |
|---|---|---|
| 画布 / 侧栏 / 凹槽 | `--bg`, `--rail`, `--surface-inset` | `#0c0e13` / `#10131b` / `#0e1118`（中性黑曜石底，衬托游戏封面） |
| 卡片 / 交互层 / 浮层 | `--surface` (`--panel`), `--surface-2`, `--surface-3` | `#141822` / `#1b202d` / `#232a3b` |
| 边框 | `--line-subtle`, `--line`, `--line-strong` | 半透明白色细线（5% / 8.5% / 15%），替代厚重实体边 |
| 文字主 / 次 / 弱 | `--text`, `--text-2`, `--muted` | `#eef2f7` / `#a5b2c5` / `#707f96` |
| 品牌主强调 | `--accent`, `--accent-2`, `--accent-soft`, `--accent-text` | `#38bdf8` / `#0ea5e9`；亮底主按钮与激活分段必须配深色字 `#06131d` |
| 安全 / 已同步 | `--ok`, `--ok-soft`, `--ok-text` | `#34d399` / `#6ee7b7`（进度安全、当前存档、多玩时长） |
| 同步 / 云端较新 | `--info`, `--info-soft`, `--info-text` | `#38bdf8` / `#7dd3fc`（待上传、云端较新、本机设备） |
| 冲突 / 需决策 | `--warn`, `--warn-soft`, `--warn-text` | `#f59e0b` / `#fcd34d`（存档冲突、待处理、版本过期） |
| 错误 / 危险操作 | `--bad`, `--bad-soft`, `--bad-text` | `#f87171` / `#fca5a5`（同步出错、删除、断开云盘） |

- **字体栈**：自托管离线可变字体 `@fontsource-variable/inter`（在 [`app/src/main.tsx`](../app/src/main.tsx) 引入，符合 Tauri `font-src 'self' data:` CSP）+ `"Segoe UI Variable", "Microsoft YaHei UI", "PingFang SC", system-ui`。
- **字号阶梯**：`--fs-caption` 11.5px · `--fs-small` 12.5px · `--fs-body` 14px · `--fs-title` 16px · `--fs-big` 23px（存档对比主时间）· `--fs-page` 26px（页面标题）。
- **数字对齐**：时间、文件大小、时长、计数一律启用 `font-variant-numeric: tabular-nums`。

---

## 3. 间距、布局与封面规范（Spacing & Layout）

- **间距步进**：4px 基准（`--sp-1: 4px` … `--sp-6: 32px`）；桌面页面内边距 `26px 32px 52px`，窄窗（`≤ 1060px`，最小支持窗口 `980×620`）自动收敛为 `20px 22px 40px`，侧栏从 `232px` 收窄至 `204px`，对比卡片自动折行竖排。
- **游戏封面**：
  - 真实封面保持 2:3 干净展示，**绝不在封面上叠加文字、状态角标或按钮**。
  - 缺失封面由 [`Cover`](../app/src/components/Library.tsx) 与 [`posterTone`](../app/src/components/kit.tsx) 生成确定性档案封套（`.cover-fallback.tone-0..5`，含细微网格纹理、首字标识与左脊色条）。
  - 卡片底部状态与多版本标记不得挤压碰撞；当卡片显示可执行文字状态且无程序图标时，折叠为紧凑版本数（如 `×3`，完整版本列表在悬停提示中）。
- **展示，不讲述（Show, Not Tell）**：
  - 每件事实（平台、设备、时间、差值、大小）使用固定位置的独立组件，不用 `·` 拼接长句。
  - 解释性说明放进标题旁的 `<Hint text="..." />`（`?` 提示）；覆盖/替换类操作在按钮下配盾牌小字承诺（`本机现在的存档会先保留，可以撤销`）。
  - 游戏库顶部在全部安全时展示 `.vault-safe` 安心条；侧栏底部 `.vault-card` 始终显示云盘连接状态与本机设备。

---

## 4. 公共组件（Shared Components）

| 组件 | 代码位置 | 职责与强制约定 |
|---|---|---|
| `Modal` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 基于 `@radix-ui/react-dialog`：统一实现 `role="dialog"`、`aria-modal`、焦点陷阱、仅关闭最顶层弹窗的 Escape 行为、关闭后自动恢复焦点到触发控件。所有弹窗必须复用它（`Onboarding` 直接使用同款 Radix Dialog）。 |
| `Menu` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 基于 `@radix-ui/react-dropdown-menu`：Portal 渲染、边缘碰撞自动翻转、方向键/Escape 导航与焦点恢复。 |
| `Hint` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 基于 `@radix-ui/react-tooltip`：悬停与键盘聚焦均可触发，窄窗不裁切。 |
| `Button` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 同步 `ref` 锁防止异步操作重复提交，自动展示行内 spinner 与 `busyText`，禁用态设 `aria-busy`。每页仅一个 `kind="primary"` 主按钮。 |
| `StatusPill` / `Pill` / `statusVisual` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | **同步状态的唯一数据源**：状态色、语义图标与文案由 `statusVisual(status)`（结合 [`format.ts`](../app/src/format.ts)）统一决定。 |
| `SaveCard` / `SaveCompare` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | 存档对比与冲突决策舞台：带 `role="cloud" \| "local"` 来源标识、大号等宽时间、设备、时长差、文件大小、方向连接器（单向取回用蓝色箭头 `flow`，双向冲突用琥珀分歧标 `diverge`）及盾牌安全承诺。 |
| `DeviceChip` / `PlatformMark` / `When` / `Delta` / `PlayDelta` / `Stat` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | 全端与掌机模式共用的原子事实组件。 |
| `SteamUseControl` | [`app/src/components/SteamGames.tsx`](../app/src/components/SteamGames.tsx) | Steam 游戏三段选择（`不备份 \| 备份 \| 同步`），三态分色区分（中性灰 / 翡翠绿 / 天青蓝），在添加游戏、设置与游戏页复用。 |

---

## 5. 状态反馈、冲突决策与异步安全（Feedback & Flows）

- **冲突页与批量差异弹窗**：
  - 游戏页冲突（[`Progress.tsx`](../app/src/components/Progress.tsx)）与启动前冲突窗（[`Prompt.tsx`](../app/src/handheld/Prompt.tsx)）使用等权双卡对比，两端均为次级按钮并标明来源/目标方向与保护说明；冲突时顶部「立即同步」降级为次级禁用态，避免喧宾夺主。
  - 批量差异弹窗（[`SyncPolicy.tsx`](../app/src/components/SyncPolicy.tsx) `DifferDialog`）区分单向「云端较新」（主按钮一键「取回」）与双向「两边都改过」（中性「查看对比」跳转双卡页，避免盲目覆盖；快速操作收在「更多」菜单）。
  - 所有覆盖写入均携带 `seenOf(check)` 快照绑定，若云端或本机中途变动，后端拒绝写入并重新比较。
- **异步防重与失败恢复**：
  - 异步按钮统一走 `<Button>` 自动防双击；失败时保留用户输入与勾选状态，通过 `ui.toast(..., "bad")` 给出明确错误及可执行重试/下一步。
  - 可撤销操作（设为当前、取消关联、取回别处存档）在 toast 提供「撤销」按钮，并在游戏页保留 24 小时 `UndoRow`。

---

## 6. 键盘焦点与掌机输入（Focus & Handheld）

- **全局焦点环**：[`app/src/theme.css`](../app/src/theme.css) 通过 `:where(button, a, input, select, textarea, summary, [tabindex]):focus-visible` 统一施加高对比双层焦点环 `--focus-ring`（`0 0 0 2px var(--bg), 0 0 0 4px var(--accent)`）。
- **弹窗焦点规则**：打开 `Modal` 时优先聚焦带 `[autofocus]` 的输入框，否则聚焦对话框本身（不给右上角关闭按钮误加聚焦环）；Tab 循环限制在弹窗内；关闭后焦点自动回到打开它的触发按钮。
- **掌机与手柄路径**：[`app/src/handheld/nav.tsx`](../app/src/handheld/nav.tsx) 保持完整的方向键/摇杆空间导航（`data-nav`、`data-current`、`A/B/X/Y/LB/RB` 与 Xbox/PlayStation/Nintendo 键标自适应），在 `.hh` 样式下沿用同一套 `kit.tsx` 组件并放大字号。

---

## 7. 动效与窗口隐藏后的性能行为（Motion & Hidden-Window Perf）

- **动效边界**：仅用于解释层级与反馈（悬停微抬、弹窗/菜单/提示淡入、加载转圈），时长 `120ms–170ms`，缓动 `--ease: cubic-bezier(0.2, 0, 0, 1)`。严格遵守 `@media (prefers-reduced-motion: reduce)`。
- **窗口隐藏到托盘后的行为**：
  - Rust 主进程（[`app/src-tauri/src/main.rs`](../app/src-tauri/src/main.rs)）在窗口隐藏（关闭到托盘、最小化）与重新显示（`show_main`）时发射 `"window-visibility"` 事件，并提供 `window_visible` 查询命令。
  - 前端 [`app/src/useWindowVisible.ts`](../app/src/useWindowVisible.ts) 聚合 Tauri 事件与 Page Visibility API，在隐藏时：
    1. 给 `<html>` 添加 `.window-hidden` 类，CSS 立即暂停全部动画与过渡（`animation-play-state: paused !important; transition: none !important`）。
    2. [`App.tsx`](../app/src/App.tsx) 暂停 30 秒 `reload`、10 分钟全库 `recheck` 与更新检查定时器；隐藏期间收到的 `library-changed` / `game-stopped` / `sync-finished` 事件仅记录脏标记，待窗口重新显示后一次性合并刷新。
    3. [`NxPanel.tsx`](../app/src/components/NxPanel.tsx)（2 秒 Switch 配对轮询）、[`SteamCloud.tsx`](../app/src/components/SteamCloud.tsx)（2 秒 Steam 云状态轮询）与 [`handheld/nav.tsx`](../app/src/handheld/nav.tsx)（60fps `requestAnimationFrame` 手柄轮询）均在隐藏时完全停机，重开窗口后自动恢复。
  - Rust 后台同步线程（`watcher.rs`、`agent.rs`、`achievements.rs`、`nx.rs`）继续按既有策略独立运行，不受界面隐藏影响。

---

## 8. 改动与验证清单（Verification）

修改界面或公共组件后，按以下方式验证：

1. **静态构建与 Rust 检查**：`npm --prefix app run build`、`cargo fmt --all -- --check`、`cargo test --workspace --exclude ludonimbus-app`、`cargo clippy --workspace --all-targets -- -D warnings`。
2. **多场景与双语截图检查**：运行 `./scripts/docs-screenshots.ps1`（覆盖 `library-grid`、`library-list`、`game-detail-conflict`、`library-differ`、`add-game-platforms`、`settings`、`guide-welcome`、`prompt-conflict`、`handheld-game` 等场景，并检查 `?lang=en` 与 `980×620` 窄窗）。
3. **键盘与焦点检查**：确认 Tab 可遍历侧栏、筛选条、卡片与弹窗，弹窗打开后焦点被限制在内，Escape 关闭后焦点回到原触发按钮。
4. **隐藏/重开性能复测**：使用相同隔离数据集与 release 构建比较窗口打开空闲、隐藏到托盘稳定后、重新打开窗口三个阶段的桌面进程与 WebView2 内存/空闲 CPU 及重开耗时。
