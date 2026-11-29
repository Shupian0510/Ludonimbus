# UI Implementation Spec / 界面实现规范（Nimbus Vault · 1.0）

> 面向开发者与 AI 代理的可执行 UI 规范。每条规则都对应真实的 CSS 变量、公共组件、页面或验证方法；修改公共组件、视觉变量或交互约定时，必须在同一次改动中同步更新本文件。
>
> 核心代码分布：基础控件与浮层引擎在 [`app/src/components/ui.tsx`](../app/src/components/ui.tsx)，事实与存档组件在 [`app/src/components/kit.tsx`](../app/src/components/kit.tsx)，布局样式在 [`app/src/styles.css`](../app/src/styles.css)，浮层与动效在 [`app/src/overlays.css`](../app/src/overlays.css)，Nimbus Vault 黑曜石视觉变量与主题收口在 [`app/src/theme.css`](../app/src/theme.css)，窗口可见性与后台省电钩子在 [`app/src/useWindowVisible.ts`](../app/src/useWindowVisible.ts)。

---

## 核心原则

| 原则 | 做法 |
|---|---|
| **展示，不讲述（Show, Not Tell）** | 一件事实（哪个平台、哪台设备、什么时候、新了多少、多玩了多久、多大）是一个独立组件，放在固定位置。不用 `·` 把几件事实连成一句话 |
| **少字** | 页面上不放解释性段落；「这是做什么的」放进标题旁的 `<Hint />`（`?`） |
| **关键操作才弹窗** | 只有覆盖本机存档、删除、换云盘和几步流程才用 `Modal`；意外但无害的操作在按钮旁用 `Popconfirm`；其余直接做，结果用可撤销 `Toast` 或页面内 `Alert`（见 §4.2） |
| **不会误关** | 正在进行的流程、要写存档、要做决定的对话框，点旁边不会关（`dismiss="normal"`）；它在忙时（`busy` 或异步按钮运行中）`Esc` 和 `✕` 也不管用 |
| **一行一个主操作** | 每行只有一个带字的按钮，其余是图标按钮（悬停显示名字）或收进「更多」。每页最多一个蓝色主按钮 |
| **动效有意义且省电** | 动效解释来源、层级与反馈（淡入、滑入、弹出、抬起、按压回缩），只动 `transform` 和 `opacity`，遵守 `prefers-reduced-motion: reduce`；窗口隐藏到托盘后自动停止一切动画与前端轮询（见 §7） |
| **真实图标** | 游戏平台与模拟器标志读自本机程序本身（`<PlatformMark />`），没有时只写名字；设备外形使用通用几何图标；UI 图标统一走 `lucide-react` |
| **封面干净** | 封面上绝不叠加文字、角标或按钮；缺失封面使用确定性档案封套 |

---

## 1. 品牌与图标（Brand & Icons）

- **品牌视觉**：「Nimbus Vault」（深炭黑曜石表面 + 天青蓝 `#38bdf8` 主强调 + 琥珀金 `#f59e0b` 锚点 / 需决策态 + 翡翠绿 `#34d399` 安全态）。
- **双尺寸 Logo 策略**：
  - 大尺寸（48–512 px，应用图标、引导页欢迎图）：[`app/public/app-icon.svg`](../app/public/app-icon.svg) — 深黑曜石圆角底块 + 天青云盾 + 菱形星标与琥珀核心。
  - 小尺寸（16 / 24 / 32 px，侧栏品牌、托盘、标签页、掌机顶栏）：[`app/public/app-icon-small.svg`](../app/public/app-icon-small.svg) — 去掉外框、加粗轮廓并保留高对比深色描边，在深色与浅色任务栏均可辨认。
- **桌面图标资源**：
  - `app/src-tauri/icons/icon.ico`（16/24/32 使用简化版，48/64/128/256 使用完整版）、`icon.icns`、`32x32.png`、`64x64.png`、`128x128.png`、`128x128@2x.png`、`icon.png`、`Square*.png`。
  - 系统托盘专用：`app/src-tauri/icons/tray.png`（由 [`app/src-tauri/src/main.rs`](../app/src-tauri/src/main.rs) 通过 `tauri::include_image!("icons/tray.png")` 编译期嵌入）。
- **UI 图标与程序图标**：
  - 通用 UI 图标统一走 [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) 的 `<Icon name="..." />`（基于 `lucide-react`，统一 `strokeWidth={1.75}`）；设备外形（`dev-handheld` / `dev-deck` / `dev-switch`）与 `steam` 为定制矢量。
  - 游戏平台与模拟器标志由后端读取本机程序真实图标（`crates/core/src/logos.rs`），通过 `<PlatformMark />` 渲染；无图标时仅显示名称，不手绘伪造商店标志。

---

## 2. 颜色、表面、文字与动效变量（Tokens）

所有核心视觉变量在 [`app/src/theme.css`](../app/src/theme.css) 的 `:root` 统一定义并覆盖 [`app/src/styles.css`](../app/src/styles.css) 的基础值。禁止在组件 CSS 中新增硬编码蓝灰十六进制颜色。

### 2.1 色彩与表面

| 角色 | CSS 变量 | 值 / 用途 |
|---|---|---|
| 画布 / 侧栏 / 凹槽 | `--bg`, `--bg-2`, `--rail`, `--surface-inset` | `#0d1016` / `#11151d` / `#0b0e14`（纯平深黑曜石底，衬托游戏封面） |
| 扁平表面层 | `--panel` (`--surface-1`), `--panel-2` (`--surface-2`), `--surface-overlay`, `--surface-hover` | `#151a24` / `#1c2230` / `#171c27` / `#242c3d`（全纯色扁平填充，不加光泽渐变与顶部高光倒角 `--edge: none`） |
| 边框 | `--line-subtle`, `--line`, `--line-strong` | 半透明白色细线（6% / 9.5% / 16%），以清晰边线与明度层级区分界面 |
| 文字主 / 次 / 弱 | `--text`, `--text-2`, `--muted` | `#eef2f7` / `#a5b2c5` / `#707f96` |
| 主操作蓝与品牌强调 | `--primary`, `--primary-hover`, `--accent`, `--accent-soft`, `--accent-text`, `--newer` | 主按钮与激活蓝分段使用扁平纯色 `--primary`（`#1874d8` / 悬停 `#2584eb`）配**纯白文字 `#ffffff`**（WCAG AA ≥ 4.7:1）；文字/图标/状态强调使用天青 `--accent`（`#38bdf8`） |
| 安全 / 已同步 | `--ok`, `--ok-soft`, `--ok-text` | `#34d399` / `#6ee7b7`（进度安全、当前存档、多玩时长） |
| 同步 / 云端较新 | `--info`, `--info-soft`, `--info-text` | `#38bdf8` / `#7dd3fc`（待上传、云端较新、本机设备） |
| 冲突 / 需决策 | `--warn`, `--warn-soft`, `--warn-text` | `#f59e0b` / `#fcd34d`（存档冲突、待处理、版本过期） |
| 错误 / 危险操作 | `--bad`, `--bad-soft`, `--bad-text` | `#f87171` / `#fca5a5`（同步出错、删除、断开云盘） |
| 键盘焦点 | `--focus`, `--focus-ring` | 全局高对比双层焦点环（`0 0 0 2px var(--bg), 0 0 0 4px var(--focus)`），掌机模式使用 `data-current` 高亮 |
| 阴影四档 | `--shadow-1` … `--shadow-4` | 静止面板与按钮无阴影（`--shadow-1: none`）；仅悬停卡片、浮层与对话框使用克制投影 |

### 2.2 字体、间距、圆角与层级

- **字体栈**：自托管离线可变字体 `@fontsource-variable/inter`（在 [`app/src/main.tsx`](../app/src/main.tsx) 引入，符合 Tauri `font-src 'self' data:` CSP）+ `"Segoe UI Variable Text", "Segoe UI Variable", "Microsoft YaHei UI", "PingFang SC", system-ui`。
- **字号阶梯**：`--fs-caption` 11.5px · `--fs-small` 12.5px · `--fs-body` 14px · `--fs-title` 16px · `--fs-big` 22px（存档对比主时间）· `--fs-page` 26px（页面标题）。
- **数字对齐**：时间、文件大小、时长、计数一律启用 `font-variant-numeric: tabular-nums`。
- **间距**：4px 步进（`--sp-1: 4px` … `--sp-6: 32px`）；页面内边距 `26px 32px 52px`，窄窗（`≤ 1060px`，最小支持窗口 `980×620`）自动收敛为 `20px 22px 40px`，侧栏从 `232px` 收窄至 `204px`。
- **圆角**：`--radius-sm` 6px · `--radius` 10px · `--radius-lg` 14px · `--radius-xl` 18px。状态标记与徽章为胶囊形。
- **层级（z-index）**：`--z-sticky` 5（游戏页操作栏）· `--z-drawer` 45 · `--z-modal` 50 · `--z-popover` 60（菜单、小确认）· `--z-toast` 80 · `--z-tooltip` 90。

### 2.3 动效变量

| 变量 | 值 | 用途 |
|---|---|---|
| `--dur-1` | `120ms` | 悬停、按下、颜色变化、提示出现 |
| `--dur-2` | `170ms` | 菜单、小确认、提示弹出；所有浮层离开 |
| `--dur-3` | `240ms` | 对话框、页面淡入、页签内容、开关滑块 |
| `--dur-4` | `360ms` | 抽屉滑入、封面淡入、条形图长出来 |
| `--ease-out` | `cubic-bezier(0.22, 1, 0.36, 1)` | 进入和移动（默认） |
| `--ease-in` | `cubic-bezier(0.4, 0, 1, 1)` | 离开（且比进入短） |
| `--ease-spring` | `cubic-bezier(0.34, 1.4, 0.64, 1)` | Toast 升起、开关滑块、侧栏当前页竖条 |

只动 `transform` 和 `opacity`（进度条填充使用 `scaleX`），禁止对 `width` / `height` / `top` 等触发布局重排的属性做动画。`prefers-reduced-motion: reduce` 时所有动画和过渡立刻完成，仅保留表示正在工作的转圈。

---

## 3. 布局与页面规范（Layout）

- **封面规范**：
  - 真实封面保持 2:3 干净展示，**绝不在封面上叠加文字、状态角标或按钮**。
  - 缺失封面由 [`Cover`](../app/src/components/Library.tsx) 与 [`posterTone`](../app/src/components/kit.tsx) 生成确定性扁平档案封套（`.cover-fallback.tone-0..5`，纯色哑光底 + 首字标识 + 左脊色条）。
  - 网格卡片底部状态与多版本标记不得挤压碰撞；显示可执行文字状态且无程序图标时折叠为紧凑版本数（如 `×3`，完整列表在悬停提示中）。
- **应用壳与可收起侧栏（RecompLauncher 风格）**：
  - 顶部 4 个核心主导航：`游戏库`（内含 `待处理` / 平台来源 / `已通关` / `已归档` 筛选与排序）、`同步中心`（含待处理角标，聚合冲突/云端待取回/待上传队列、跨版本迁移与 `.lnsave` 导入、跨游戏 30 天最近删除回收站）、`设备`（设备管理与 Git 风格存档分支图谱）、`成就与截图`（跨游戏成就墙与云截图画廊）。
  - 底部工具坞：云盘/本机状态卡、分隔线、一键`掌机模式`（如可用）、`设置`与`收起侧栏 / 展开侧栏`切换（`232px ↔ 68px`，状态持久化至 `ln.sidebarCollapsed`）。
- **游戏库**：
  - 顶部全部安全时展示 `.vault-safe` 安心条；有待取回/差异时展示差异条或「查看待取回 N」。
  - 筛选与排序条（`.lib-bar`）：左侧为高对比扁平筛选芯片（`待处理` + 平台来源 + `已通关` / `已归档` 书架），右侧为扁平排序选择（`按名称` / `按时长` / `待处理优先`，持久化至 `ln.sort`）。
  - 卡片显示所有版本里最急的状态（冲突 → 本机存档不见了 → 出错 → 云端较新 → 待上传）；列表视图每行等高（56px）、不换行；窗口窄（`≤ 1180px`）隐藏本机和时长两列。网格封面大小（小 / 中 / 大）与「只看已安装」持久化记住。
  - 检测到掌机而未按掌机设置时，顶部给一行可关闭的提示条（首次引导不再问）。
- **同步中心（[`SyncCenter.tsx`](../app/src/components/SyncCenter.tsx)）**：顶部提供自动同步暂停/恢复、全局刷新与全部上传，以及 4 项关键计数卡片；下方分「待处理」「跨版本迁移与导入」「最近删除」3 个页签集中闭环处理所有跨游戏同步事务。
- **设备（[`Devices.tsx`](../app/src/components/Devices.tsx)）**：顶部为单行紧凑设备栏（含 Switch 状态与快捷 `⋯` 菜单支持在线改名 `rename_device` 与移除退役设备 `delete_device`）；默认展示以玩家语言呈现的**可视化同步关系图**（云端共用进度中心节点 → 连线到各同步设备及「已是最新 / 落后于云端 / 冲突 / 未上传」状态，下方虚线区展示独立进度与其他平台版本，支持一键切回共用、改为独立、跟随设备、取回或迁移）；点击顶部任意设备即切入该设备的游戏进度清单。
- **成就与截图（[`MediaHub.tsx`](../app/src/components/MediaHub.tsx)）**：顶部汇总总时长、游戏数与成就完成度；下方分「成就墙」与「截图画廊（支持按游戏筛选与灯箱预览）」两页签。
- **设置页（双栏分页）**：采用左导航右内容的双栏布局（`.set-wrap`：左侧固定 212px 分类栏 `.set-nav`，右侧聚焦内容区 `.set-body`），分为 6 个独立分页：`云盘与网络`、`常规与同步`、`Steam`、`掌机与 Switch`、`封面与成就`、`关于`。窄窗（`≤ 860px`）自动收敛为顶部横向可滚分类条。所有 `?scene=settings-*` 预览参数自动路由到对应分页。
- **游戏页（进度在最前）**：
  - 矮头图（184px / 无图 132px），左下标志或名称，右下说明**自动同步规则**（来自 `syncRule.ts`），细节在 `?`。
  - 操作栏：一个主按钮说明动作（取回 / 上传 / 立即同步；冲突时降级为次级禁用态避免喧宾夺主），备份与打开文件夹为图标按钮，再是「更多」；右侧为状态胶囊（`Pill`、上次同步时间与设备、本机大小、总时长）。
  - 下方依次为问题 `Alert`（如有）→ **进度**（[`Progress.tsx`](../app/src/components/Progress.tsx)）→ 版本条与撤销行 → 页签（存档、截图、成就、本机文件、设置）。
  - 「设置」页签顶部放 Steam 自动同步、游戏位置、游戏本体，有问题时页签旁带黄点；最底部「从 Ludonimbus 移除」使用 `Popconfirm`。
- **存档行**：固定列顺序：`平台 | 时间（保留存档为名字+标记）| 设备 | 比较（新旧、多玩时长）| 大小 | 主操作 · 保留 · 更多`。
- **添加游戏**：四页签（游戏平台、扫描文件夹、手动添加、云端已有）。Steam 列表一行一个，有 Steam 云排在前，复用三段 `SteamUseControl`；模拟器游戏先选模拟器再多选有存档的游戏；PC 找存档支持在 PCGamingWiki 查存档位置。
- **首次引导**：欢迎 → 连接云盘 → 选游戏并确认存档 → 第一份备份 / 取回。流程型界面，点旁边不关，按 `Esc` 仅在无上层浮层时关闭，关闭后恢复焦点。
- **启动前提示（`--prompt`）**：桌面端为居中独立窗（约 `940×480`），掌机/大屏幕自动全屏，复用同一套双卡对比组件。
- **掌机界面（`.hh`）**：复用同一套 `kit.tsx` 组件并放大字号（16–19px，卡片时间 32px），由 [`app/src/handheld/nav.tsx`](../app/src/handheld/nav.tsx) 提供空间导航（`data-nav`、`data-current`）和 Xbox / PlayStation / Nintendo 键标自适应。

---

## 4. 公共组件与浮层体系（Shared Components & Overlays）

### 4.1 事实组件与基础控件

| 组件 | 代码位置 | 职责与强制约定 |
|---|---|---|
| `StatusPill` / `Pill` / `statusVisual` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | **同步状态的唯一数据源**：状态色、语义图标与文案由 `statusVisual(status)`（结合 [`format.ts`](../app/src/format.ts)）统一决定 |
| `SaveCard` / `SaveCompare` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | 存档对比与冲突决策舞台：带 `role="cloud" \| "local"` 来源标识、大号等宽时间、设备、时长差、文件大小、方向连接器（单向取回用蓝箭头，双向冲突用琥珀分歧标）与盾牌承诺小字；冲突时两卡等权、均不为蓝色主按钮 |
| `PlatformMark` / `DeviceChip` / `When` / `Delta` / `PlayDelta` / `Stat` / `ConvertChip` / `SourceHead` / `Bars` / `Meter` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | 全端与掌机模式共用的原子事实组件；`DeviceChip` 根据硬件 `kind` 显示对应设备图标，本机用强调色 |
| `SteamUseControl` | [`app/src/components/SteamGames.tsx`](../app/src/components/SteamGames.tsx) | Steam 游戏三段选择（`不备份 \| 备份 \| 同步`），三态分色区分（中性灰 / 翡翠绿 / 天青蓝），在添加游戏、设置与游戏页复用 |
| `Button` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 同步 `busyRef` 锁防止异步操作重复提交，自动展示行内 spinner 与 `busyText`，禁用态设 `aria-busy`，自动通知所在 `Modal`/`Drawer` 锁定关闭 |
| `Icon` / `Toggle` / `Badge` / `Spinner` / `Skeleton` / `ProgressBar` / `Empty` / `PathField` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 基础控件；列表加载优先用 `Skeleton`（`row`/`card`/`line`，微光扫几次即停，不常驻耗电） |

### 4.2 浮层分类（何时用哪一种）

所有浮层共享 `useLayer` 层叠栈（[`app/src/components/ui.tsx`](../app/src/components/ui.tsx) + [`app/src/overlays.css`](../app/src/overlays.css)）：`Esc` 和点外部仅作用于最顶层（例如对话框里打开菜单，`Esc` 先关菜单）。禁止手写私有弹出层。

| 种类 | 适用场景 | 关闭方式 | 典型例子 |
|---|---|---|---|
| **Toast**（`ui.toast`） | 刚完成操作的结果反馈，可撤销的带「撤销」按钮，不阻断操作 | 自动消失（4.5s / 错误 9s / 带撤销 10s），底部进度细线悬停暂停；`✕`；最多 4 条 | 「已同步」「换成了… + 撤销」、后台同步失败 |
| **Tooltip / Hint**（`title=` / `<Tooltip>` / `<Hint>`） | 图标按钮名称、截断文字全文、事实解释、标题旁 `?` 说明 | 移开、`Esc`、点击、滚动 | 操作栏图标按钮、列表截断标题、`?` 说明 |
| **Popconfirm**（`<Popconfirm>` / `ui.confirm({ anchor: focusAnchor() })`） | 意外但无害、可重做的操作，在触发按钮旁轻量确认；**不用于覆盖存档与删除** | 取消、`Esc`、点旁边；危险操作默认聚焦「取消」 | 从 Ludonimbus 移除游戏、移除 Steam 快捷方式、改回备份、取消关联成就 |
| **Modal**（`<Modal dismiss busy>`） | 覆盖本机存档、删除、换云盘、断开云盘等决策及多步流程 | 见下方关闭规则 | 设为当前、删除存档、存档迁移、由 Ludonimbus 同步、添加游戏、和云端不一样 |
| **Alert**（`<Alert tone icon hint action onClose>`） | 继续之前要知道的页面内一行提示（`info`/`ok`/`warn`/`bad`），带图标、文字、`?` 与最多一个按钮；不用于展示刚完成的操作结果 | 不关或 `✕` | 写入前关闭游戏/Xbox 应用、Steam 快捷方式需修复、本机找不到游戏 |
| **Drawer**（`<Drawer width>`） | 次要细节与即时生效的选择器，选择时需保持左侧主页面可见 | `✕`、`Esc`、点旁边（`light`） | 更换封面（`ArtPicker`） |
| **Menu**（`<Menu>`） | 行或操作栏的次级操作菜单，Portal 浮于窗口上不被容器裁切 | `Esc`、点旁边、方向键导航 | 游戏页「更多」、存档行「更多」、版本条菜单 |

**`Modal` / `Drawer` 关闭与焦点规则**：
- `dismiss="normal"`（默认）：`✕` 与 `Esc` 可关，**点旁边不关**。保护进行中的流程与决策不被误触关闭。
- `dismiss="light"`：点旁边也可关（仅用于只看不改或即时生效的预览/抽屉）。
- `dismiss="locked"`：只能通过内部按钮响应（必答问题）。
- **`busy` 锁**：底部异步 `Button` 运行中或显式传入 `busy` 时，`✕` 变灰、`Esc` 与点旁边均失效，防止 Steam 配置改一半或存档写入一半被中断。
- **焦点管理**：打开时焦点进入对话框（优先 `[autofocus]`，不误聚焦关闭按钮），`Tab` 循环限制在内；关闭时自动恢复焦点到打开它的触发按钮（`opener`）。

### 4.3 动效清单

- 页面与页签：淡入并轻微上浮；侧栏当前页竖条从中间略回弹展开；页签下划线从中间展开。
- 卡片与行：游戏卡悬停抬起 4px 并加强阴影与微亮边；按钮按下轻缩（`scale(0.97)`）；图片加载完再淡入。
- 浮层：菜单 / `Popconfirm` / `Tooltip` 从锚点方向缩放弹出；`Modal` 背景轻微模糊并从下方 14px 缩放出现；`Drawer` 从右侧滑入；`Toast` 从右下角带回弹升起并平滑重排。

---

## 5. 冲突决策与异步安全（Feedback & Flows）

- **冲突页与批量差异弹窗**：
  - 游戏页冲突（[`Progress.tsx`](../app/src/components/Progress.tsx)）与启动前冲突窗（[`Prompt.tsx`](../app/src/handheld/Prompt.tsx)）使用等权双卡对比，两端均为次级按钮并标明来源/目标方向与盾牌保护说明。
  - 批量差异弹窗（[`SyncPolicy.tsx`](../app/src/components/SyncPolicy.tsx) `DifferDialog`）区分单向「云端较新」（主按钮一键「取回」）与双向「两边都改过」（中性「查看对比」跳转双卡页，避免盲目覆盖；快速操作收在「更多」菜单）。
  - 所有覆盖写入均携带 `seenOf(check)` 快照绑定；若云端或本机中途变动，后端拒绝写入并重新比较。
- **存档迁移（[`Migrate.tsx`](../app/src/components/Migrate.tsx) + [`migrate.css`](../app/src/migrate.css)）**：
  - 复用同一套 `SaveCard` 双卡与 Nimbus Vault 变量，清晰列出每个文件去向、匹配依据、阻塞进程（游戏 / Xbox 应用运行中时实时检测）及写入前自动留档承诺。
- **异步防重与失败恢复**：
  - 异步按钮统一走 `<Button>` 自动防双击；失败时保留用户输入与勾选状态，通过 `ui.toast(..., "bad")` 给出明确错误与可执行下一步。
  - 可撤销操作在 Toast 提供「撤销」按钮，并在游戏页保留 24 小时 `UndoRow`。

---

## 6. 正反例对照（Do / Don't）

| 场景 | 不要这样做 | 应该这样做 |
|---|---|---|
| 游戏页状态 | `已同步 上次同步 35 分钟前 · DESKTOP-MAIN · 本地 14 个文件，1.2 MB` | `● 已同步` `☁ 35 分钟前 🖥 DESKTOP-MAIN` `🗎 1.2 MB` `⏱ 20.7 小时`，文件数放悬停 |
| 冲突对比 | 一段文字说明 + 云端大蓝主按钮 vs 本机小字按钮 | 「两边都改过 ?」+ 等权双 `SaveCard`（同规格事实、均为次级按钮、下方盾牌保护承诺） |
| 存档页签 | 第一列写「新 30 分钟」 | 第一列永远是 `<PlatformMark />`；比较单独成列：`↑ 30 分钟` `⏱ +1 小时` |
| 移除游戏 | 弹出整屏重型 Modal | 按钮旁 `Popconfirm`，默认焦点停在「取消」 |
| 由 Ludonimbus 同步 | 点背景误关，或修改 Steam 时允许关闭 | `dismiss="normal"` + `busy` 锁定，改完前不可关闭 |
| 警告行里的 `?` | 被 Flex 拉伸变形 | 使用 `<Alert hint="..." />`，`?` 紧跟文字后始终为 16px 圆形 |

---

## 7. 窗口隐藏后的性能行为（Hidden-Window Perf）

- Rust 主进程（[`app/src-tauri/src/main.rs`](../app/src-tauri/src/main.rs)）在窗口隐藏（关闭到托盘、最小化）与重新显示（`show_main`）时发射 `"window-visibility"` 事件，并提供 `window_visible` 查询命令。
- 前端 [`app/src/useWindowVisible.ts`](../app/src/useWindowVisible.ts) 聚合 Tauri 事件与 Page Visibility API，在隐藏时：
  1. 给 `<html>` 添加 `.window-hidden` 类，[`app/src/theme.css`](../app/src/theme.css) 立即暂停全部动画与过渡（`animation-play-state: paused !important; transition: none !important`）。
  2. [`App.tsx`](../app/src/App.tsx) 暂停 30 秒 `reload`、10 分钟全库 `recheck` 与更新检查定时器；隐藏期间收到的 `library-changed` / `game-stopped` / `sync-finished` 事件仅记录脏标记，待窗口重新显示后一次性合并刷新。
  3. [`NxPanel.tsx`](../app/src/components/NxPanel.tsx)（2 秒 Switch 配对轮询）、[`SteamCloud.tsx`](../app/src/components/SteamCloud.tsx)（2 秒 Steam 云状态轮询）与 [`handheld/nav.tsx`](../app/src/handheld/nav.tsx)（60fps `requestAnimationFrame` 手柄轮询）均在隐藏时完全停机，重开窗口后自动恢复。
- Rust 后台同步线程（`watcher.rs`、`agent.rs`、`achievements.rs`、`nx.rs`）继续按既有策略独立运行，不受界面隐藏影响。

---

## 8. 改动与验证清单（Verification）

修改界面、浮层或公共组件后，按以下清单验证：

1. **静态构建与 Rust 检查**：`npm --prefix app run build`、`cargo fmt --all -- --check`、`cargo test --workspace --exclude ludonimbus-app`、`cargo clippy --workspace --all-targets -- -D warnings`。
2. **多场景与双语截图检查**：运行 `./scripts/docs-screenshots.ps1`（覆盖 `library-grid`、`library-list`、`game-detail-conflict`、`library-differ`、`migrate`、`art-picker`、`add-game-platforms`、`settings`、`guide-welcome`、`prompt-conflict`、`handheld-game` 等场景，并检查 `?lang=en`、`980×620` 窄窗与系统「减少动态效果」）。
3. **键盘、浮层与焦点检查**：确认 `Tab` 可遍历侧栏、筛选条、卡片与弹窗；弹窗打开后焦点被限制在内、`dismiss` 与 `busy` 锁定符合预期、`Esc` 仅关最顶层浮层且关闭后焦点回到触发按钮。
4. **隐藏/重开性能复测**：使用相同隔离数据集与 release 构建比较窗口打开空闲、隐藏到托盘稳定后、重新打开窗口三个阶段的桌面进程与 WebView2 内存/空闲 CPU 及重开耗时。
