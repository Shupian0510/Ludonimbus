# UI Implementation Spec / 界面实现规范（Nimbus Vault · 1.0）

> 面向开发者与 AI 代理的可执行 UI 规范。每条规则都对应真实的 CSS 变量、公共组件、页面或验证方法；修改公共组件、视觉变量或交互约定时，必须在同一次改动中同步更新本文件。
>
先查 [ui.tsx](../app/src/components/ui.tsx) 的控件与浮层、[kit.tsx](../app/src/components/kit.tsx) 的状态与存档组件、[主题](../app/src/theme.css)和[动效](../app/src/overlays.css)。跨端行为从[影响表](feature-matrix.md)查实际入口。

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
| **库里 = 在管理** | 「游戏库」只有一个：彩色卡片 = 交给 Ludonimbus 管理存档的游戏；灰色卡片（最下面「云端已有」一节）= 云端有存档、这台电脑还没导入的游戏。本机装没装游戏不决定颜色。词汇固定，见 §4.5 |
| **三种表面** | 静止的（页面、面板、行、按钮）是扁平纯色；浮在页面上的（菜单、小弹层、Toast、吸顶操作栏）是玻璃；正在进行的（检查、上传、同步、恢复）是流动的彩色。见 §2.4 |
| **待处理只放要你决定的事** | 本机有新存档会自己上传，不进待处理、不要按钮；待处理只有冲突、别的设备有更新、本机存档不见了（全部或一部分）、设置有问题 |

---

## 1. 品牌与图标（Brand & Icons）

- **品牌视觉**：「Nimbus Vault」（深炭黑曜石表面 + 天青蓝 `#38bdf8` 主强调 + 琥珀金 `#f59e0b` 锚点 / 需决策态 + 翡翠绿 `#34d399` 安全态）。
- **Logo：像素云（1.0 起）**：16 × 16 的像素云，三团云朵、深色描边、右上角一颗琥珀色四角星。全部品牌文件由 [`scripts/brand-assets.mjs`](../scripts/brand-assets.mjs) 从同一份网格生成（`node scripts/brand-assets.mjs`），PNG / ICO / ICNS 在脚本里按面积覆盖直接画出，不缩放，每个尺寸都清晰；改 Logo 只改这个脚本。
- **双尺寸 Logo 策略**：
  - 大尺寸（48–512 px，应用图标、引导页欢迎图）：[`app/public/app-icon.svg`](../app/public/app-icon.svg) — 深黑曜石圆角底块（天青到琥珀的细边）+ 像素云（每格 24/512）。
  - 小尺寸（16 / 24 / 32 px，侧栏品牌、托盘、标签页、掌机顶栏）：[`app/public/app-icon-small.svg`](../app/public/app-icon-small.svg) — 只有像素云，占满方格；云自带深色描边，在深色与浅色任务栏都看得清。
- **文字标识：像素字「Ludonimbus」**：和 Steam 图上同一套 5 × 7 像素字（`brand-assets.mjs` 的 `FONT`），脚本另外生成 [`app/src/brand/wordmark.ts`](../app/src/brand/wordmark.ts)（一格一个单位的 SVG 路径）。界面里由 [`Wordmark.tsx`](../app/src/components/Wordmark.tsx) 画：浅色字 `#e0f2fe` + 右下错开三分之一格的深蓝影子 `#0b2f4e`，和设计稿一致；`cell` 是一格几个 CSS 像素（侧栏 2，大屏幕顶栏 3），所以字边清楚，不用字体文件。网站顶栏是 `website/public/logo-dark.svg` / `logo-light.svg`（小图标 + 像素字，浅色主题用深色字），`siteTitle: false`。
- **Steam 里 Ludonimbus 自己的图**（`app/src-tauri/steam-art/`，随应用打包）：竖版封面 600×900、横版 920×430（夜空 + 像素云 + 像素字「Ludonimbus」）、背景大图 1920×620（夜空和两朵淡云，不放字，Steam 把 Logo 叠在上面）、Logo（像素云 + 像素字，透明底）、图标 256。「加到 Steam」时写进 Steam 的 grid 文件夹并设好快捷方式图标；旧版本加的快捷方式在启动时补上（图标要等 Steam 关着）。
- **桌面图标资源**：
  - `app/src-tauri/icons/icon.ico`（16/24/32 使用小尺寸，48/64/128/256 使用大尺寸）、`icon.icns`、`32x32.png`（小尺寸）、`64x64.png`、`128x128.png`、`128x128@2x.png`、`icon.png`、`Square*.png`；网站的 `favicon.ico`（16/32 小尺寸，48 大尺寸）和 `app-icon.svg`。
  - 系统托盘专用：`app/src-tauri/icons/tray.png`（由 [`app/src-tauri/src/main.rs`](../app/src-tauri/src/main.rs) 通过 `tauri::include_image!("icons/tray.png")` 编译期嵌入）。
- **UI 图标与程序图标**：
  - 通用 UI 图标统一走 [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) 的 `<Icon name="..." />`（基于 `lucide-react`，统一 `strokeWidth={1.75}`）；设备外形（`dev-handheld` / `dev-deck` / `dev-switch`）与 `steam` 为定制矢量。`eye` / `eye-off` 用于列表里的隐藏与取消隐藏（模拟器面板），`chat` 是社区（Discord）。
  - 游戏平台与模拟器标志由后端读取本机程序真实图标（`crates/core/src/logos.rs`），通过 `<PlatformMark />` 渲染；无图标时仅显示名称，不手绘伪造商店标志。游戏自己的程序没有标志时用装它的平台的启动器图标（Epic、GOG Galaxy、EA app…，`stores::logo`，十分钟内不重读注册表）；Switch 主机自己的存档经 Ludonimbus for Switch 来，用应用自己的小图标 `/app-icon-small.svg`（`overview.rs` 的 `fallback_logo`）。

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

- **字体栈**：自托管离线可变字体 `@fontsource-variable/inter`（在 [`app/src/main.tsx`](../app/src/main.tsx) 引入，符合 Tauri `font-src 'self' data:` CSP）+ `"Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", "PingFang SC", var(--font-cjk-linux), system-ui`。`--font-cjk-linux`（[`styles.css`](../app/src/styles.css)：Noto Sans CJK SC、思源黑体、文泉驿）一定排在 `system-ui` / `sans-serif` 前面：Noto Sans CJK 没有 600 字重，SteamOS 会给系统字体挑 Noto Serif 的 SemiBold（中文变成衬线、日文字形）。等宽的列表里它排在 `monospace` 后面，不换掉英文等宽字。新写 `font-family` 时照这两种顺序带上它。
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

### 2.4 玻璃与流动（Glass & Flow）

在扁平主题之上的一层，全部在 [`app/src/flow.css`](../app/src/flow.css)。只给两类东西用，别的地方保持扁平。

| 变量 | 值 / 用途 |
|---|---|
| `--glass`, `--glass-deep` | 浮层的半透明底（`rgba(22,27,38,.72)` / 吸顶栏 `rgba(13,16,22,.7)`） |
| `--glass-blur` | `blur(22px) saturate(1.6)`，写在 `backdrop-filter` 上 |
| `--glass-line`, `--glass-edge` | 玻璃的边线（14% 白）和顶部一像素高光 |
| `--flow-1` … `--flow-4`, `--flow` | 进行中的颜色：天青 → 长春花蓝 → 翡翠 → 琥珀 → 天青（首尾同色，循环无接缝） |
| `--flow-speed` | `2.6s`，流动一圈 |
| `--z-activity` | `95`，顶部进度条，永远不挡点击（`pointer-events: none`） |

- **玻璃**用在：`Menu`（含右键菜单）、`.popover`、`Toast`、游戏页吸顶操作栏 `.actionbar`、一次选多个时的操作栏 `.bulk-bar`、侧栏状态卡 `.vault-card`（只有高光，不模糊）。
- **不用玻璃**：`Modal`（要读字、做决定，保持实心；它在带模糊的遮罩里，嵌套的 `backdrop-filter` 也取不到页面）、`Tooltip` 与 `Popconfirm`（带箭头，实心更清楚）、所有静止面板。
- **画布微光**：`.main` 顶部两团静态径向渐变、侧栏顶部一抹天青，让玻璃后面有东西可透。只画一次，不做动画。
- **流动**只表示「正在做」：一个两倍宽、平铺渐变的子元素做 `translateX(-50% → 0)` 循环（`@keyframes flow-x`），不改 `background-position`。减少动态效果时颜色还在、不流动，进度照常填充；窗口隐藏时停（§7）。

---

### 大屏幕模式

- [Frame](../app/src/handheld/Frame.tsx) 保持分区顺序与桌面一致。LB/RB 切分区，LT/RT 切页签，B 逐层返回。触控提示和手柄触发同一动作，触控按钮不抢导航焦点。窄屏先收缩可选内容，确保长英文不遮挡当前分区、返回和确认。
- [手柄导航](../app/src/handheld/nav.tsx)要能独立完成引导、选目录、登录、命名和确认。焦点用 `data-nav`、`data-current`，长说明支持右摇杆滚动。消息居中并保留安全默认焦点。输入层打开时不得触发背后快捷键。
- 云端选择、备份、收藏夹及版本开关保持与桌面相同的后果、警告和禁用原因。账号授权可根据环境改用设备码。不能要求用户先回桌面才能完成设备设置。
- 按钮的样子（`styles.css` 的 `.hh button[data-nav]…`）：主按钮 `.primary` 是强调色底、深色字，选中的 `.hh-chip.on` / `.hh-list-row.on` 是强调色描边（存档转换里再加浅色底），危险的 `.danger` 是红字。基础规则只用一个 `:not(.hh-card, .hh-wide)`：写成两个 `:not` 优先级就超过这几种，它们全都显示不出来（1.0 到 1.1 就是这样）。
- 高亮跟随：`nav.tsx` 每次高亮换到别的元素时发 `hh-highlight` 事件；`useHighlight(attr)` 读高亮元素（或它的祖先）的这个属性。游戏库的大图（`data-card`）和设置的面板（`data-row`）都用它，所以窗口在后台、Steam 的浮层拿走焦点时也跟着变。

## 3. 布局与页面规范（Layout）

- **封面规范**：
  - 真实封面保持 2:3 干净展示，**绝不在封面上叠加文字、状态角标或按钮**。
  - 缺失封面由 [`Cover`](../app/src/components/Library.tsx) 与 [`posterTone`](../app/src/components/kit.tsx) 生成确定性扁平档案封套（`.cover-fallback.tone-0..5`，纯色哑光底 + 首字标识 + 左脊色条）。
  - 网格卡片底部状态与多版本标记不得挤压碰撞；显示可执行文字状态且无程序图标时折叠为紧凑版本数（如 `×3`，完整列表在悬停提示中）。
- **自己的标题栏**（[`TitleBar.tsx`](../app/src/components/TitleBar.tsx)）：主窗口没有系统标题栏（`tauri.conf.json` 的 `decorations: false` + `shadow`）。页面列最上面一条 32px 的 `.titlebar`（`data-tauri-drag-region`：拖动移动窗口，双击最大化），右上角 Windows 样式的 `最小化` / `最大化`（最大化后是 `向下还原`）/ `关闭`（46×32，悬停变亮，关闭悬停是系统的红色 `#c42b1c`，10px 线条图标）。侧栏顶部的标志区也能拖动。标题栏在 `--z-titlebar`（55，在对话框之上、弹出层之下），对话框和抽屉的遮罩从 `--titlebar-h` 往下，所以对话框开着时窗口按钮照样能用。系统负责边缘缩放和贴靠（拖到屏幕边、Win+Z）；自绘的最大化键悬停时**没有** Windows 11 的贴靠布局浮层。大屏幕模式全屏，不显示；离开大屏幕（`onDesktop`：设置或 Start 菜单的「切换到桌面界面」、「关闭大屏幕模式」）都会退出全屏。窗口在桌面界面里还是全屏时，按钮显示 `向下还原`，点一下退出全屏（`set_fullscreen(false)`；读全屏要 `core:window:allow-is-fullscreen`）；桌面上的提问窗口（`.hh-prompt.as-window`）顶部一条只有 `关闭` 的拖动条，关闭等于按 B。
- **导航与进度**　返回列表恢复滚动位置；窗口隐藏停止动画和 UI 轮询。载入先展示骨架，后台刷新不能抢焦点。窄窗保持主动作、数量和当前筛选可见。
- **游戏库**　彩色与灰色区分管理状态，封面不承担状态显示。一个游戏同卡展示多个平等版本。不要因本机是否安装而改变颜色。只备份、不备份和运行中要有可读的状态。待处理只突出需要用户决定的项目。
- **导入和移除**　候选歧义让用户选择。导入按游戏展示进度，部分失败保留成功项和重试入口。不再管理、删除云端历史和删除本机文件有不同后果，分别告知并按风险确认。
- **键盘与批量**　右键与 Shift+F10 使用同一菜单。卡片内操作不能冒泡打开卡片。多选清楚显示范围与数量，区分全库、分组和选中项，退出恢复焦点。跳过项和排队项不能说成上传成功。
- **收藏夹的设置**　桌面与大屏幕复用同一列表。游戏库可见、Steam 可见和成员关系分开，删除需确认。修改后保留筛选与焦点，旧请求不能覆盖新结果。
- **游戏页**　同卡切换版本时同步更新位置、对比和操作目标。优先展示需要选择的进度，再展示设备与版本关系。区分本机路径与云端逻辑位置，明确本机路径变更的设备范围。同步开关说明影响对象，禁用项显示原因；需手动转换的先引导转换。历史行对齐平台、设备、时间和大小，不用时间戳推断当前版本。
- **添加与授权**　自动识别提供手动纠正入口。找不到路径、登录受限和需要首次启动时提供可执行下一步，保留已选项。启动前提示同样支持手柄和键盘安全退出。冲突、覆盖、批量写入见 §5。

---

## 4. 公共组件与浮层体系（Shared Components & Overlays）

### 4.1 事实组件与基础控件

| 组件 | 代码位置 | 职责与强制约定 |
|---|---|---|
| `StatusPill` / `Pill` / `statusVisual` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | **同步状态的唯一数据源**：状态色、语义图标与文案由 `statusVisual(status)`（结合 [`format.ts`](../app/src/format.ts)）统一决定 |
| `SaveCard` / `SaveCompare` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | 存档对比与冲突决策舞台：带 `role="cloud" \| "local"` 来源标识、大号等宽时间、设备、时长差、文件大小、方向连接器（单向取回用蓝箭头，双向冲突用琥珀分歧标）与盾牌承诺小字；冲突时两卡等权、均不为蓝色主按钮。名字只说在哪里的卡（`云端`、`本机`，`byPlace`），两份存档又来自不同版本时，设备前面写出各是哪个版本（`Switch`、`Ryujinx`）：互相同步的版本共用一份历史，同一台设备上的两个模拟器只写设备名分不出来 |
| `PlatformMark` / `DeviceChip` / `When` / `Delta` / `PlayDelta` / `Stat` / `ConvertChip` / `SourceHead` / `Bars` / `Meter` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | 全端与掌机模式共用的原子事实组件；`DeviceChip` 根据硬件 `kind` 显示对应设备图标，本机用强调色，`title` 可以换掉悬停时默认的设备名 |
| `useGameSync` / `SyncRow` / `SyncMark` | [`app/src/components/SyncRow.tsx`](../app/src/components/SyncRow.tsx) | **谁和谁同步的唯一来源**（§3「游戏页」）：一个游戏的每个设备、每个版本连没连着、能不能开关、为什么不能；游戏页和大屏幕的游戏设置都用它 |
| `SteamUseControl` / `SteamBulkBar` | [`app/src/components/SteamGames.tsx`](../app/src/components/SteamGames.tsx) | Steam 游戏三段选择（`不备份 \| 备份 \| 同步`），三态分色区分（中性灰 / 翡翠绿 / 天青蓝），在添加游戏、设置与游戏页复用；`SteamBulkBar` 是对全部 Steam 游戏做的事（全部备份、新装自动备份、全部改成同步），在「添加游戏」的 Steam 页和设置的 Steam 列表上 |
| `usePlatforms` / `PlatformLogo` / `PlatformTag` / `PlatformPlaces` / `SteamRootField` | [`app/src/components/Platforms.tsx`](../app/src/components/Platforms.tsx) | 游戏平台的唯一来源：平台列表（名字、程序、选过的文件夹）、平台标志、平台在哪里和怎么找到它；添加游戏、游戏库的平台筛选和设置共用 |
| `Button` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 同步 `busyRef` 锁防止异步操作重复提交，自动展示行内 spinner 与 `busyText`，禁用态设 `aria-busy`，自动通知所在 `Modal`/`Drawer` 锁定关闭 |
| `Icon` / `IconButton` / `Toggle` / `Badge` / `Spinner` / `Skeleton` / `ProgressBar` / `Empty` / `PathField` / `PathLink` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 基础控件；`Toggle` 旁边没有字说明它开关什么时（一列开关）给它 `label`；`IconButton` 是只有图标的按钮（`title` 就是它的名字，异步操作期间转圈、不能再点）：一行里带字按钮旁边的次要操作用它；列表加载优先用 `Skeleton`（`row`/`card`/`line`，游戏库的封面是 `cover`；微光扫几次即停，不常驻耗电） |
| `Menu` / `ContextMenu` / `menuAt` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 同一套菜单行（`MenuItem`，`primary` 加粗第一行）。`ContextMenu` 开在指针处（键盘打开时开在元素旁），关闭后焦点回到原元素 |
| `useCollections` / `CollectionsMenu` / `CollectionsPanel` / `CollectionsDialog` | [`app/src/components/Collections.tsx`](../app/src/components/Collections.tsx) | **收藏夹的唯一来源**（§3「收藏夹的设置」）：有哪些、显示在哪里、改名、新建、删除，刚改的先显示；筛选条、设置、卡片的 `收藏夹…` 和大屏幕都用它 |
| `BulkBar` / `Tick` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 一次选多个：`BulkBar` 是吸底玻璃操作栏（数量、全选/全不选、动作按钮、`✕`），在层叠栈上，`Esc` 退出，`busy` 时不退；靠左放，右下的 Toast 不挡它。`Tick` 是行或卡片名字前的勾（不是表单控件，点的是整行） |
| `useSaveActions` / `cardAction` / `plainlyOlder` | [`app/src/components/saveActions.tsx`](../app/src/components/saveActions.tsx) | **桌面菜单操作的统一入口**（§4.5）：右键菜单、卡片 `⋯`、游戏页「更多」都调它 |
| `ActivityBar` / `ActivityLine` | [`app/src/components/Activity.tsx`](../app/src/components/Activity.tsx) | 进行中的事怎么显示（§4.4），数据来自 [`activity.ts`](../app/src/activity.ts) |
| `CloudImportDialog` / `ImportState` / `ImportLine` | [`app/src/components/CloudFound.tsx`](../app/src/components/CloudFound.tsx) | 从云端导入：勾选、每个游戏走到哪一步和结果（§3「导入和移除」），数据来自 [`importRun.ts`](../app/src/importRun.ts)；库页、首次引导、云端存档页、大屏幕同一份 |
| `ReportDialog` | [`app/src/components/ReportDialog.tsx`](../app/src/components/ReportDialog.tsx) | 一键报告的唯一入口（`Modal`）：标题、「发生了什么」、Ludonimbus 写好的附带信息（后端已去掉用户名、邮箱、令牌，发前可改）、可选附上存档；「发给开发者」只在构建带中转地址时出现，「在 GitHub 提交」把正文放进剪贴板。触发处：卡片菜单和游戏页「更多」的「识别有误…」（`flag` 图标，紧挨「不再管理」之前）、跨平台的缺少规则 / 不能用、找存档什么都没找到、设置 › 关于的「反馈问题」 |

### 4.2 浮层分类（何时用哪一种）

所有浮层共享 `useLayer` 层叠栈（[`app/src/components/ui.tsx`](../app/src/components/ui.tsx) + [`app/src/overlays.css`](../app/src/overlays.css)）：`Esc` 和点外部仅作用于最顶层（例如对话框里打开菜单，`Esc` 先关菜单）。禁止手写私有弹出层。

| 种类 | 适用场景 | 关闭方式 | 典型例子 |
|---|---|---|---|
| **Toast**（`ui.toast`） | 刚完成操作的结果反馈，可撤销的带「撤销」按钮，不阻断操作 | 自动消失（4.5s / 错误 9s / 带撤销 10s），底部进度细线悬停暂停；`✕`；最多 4 条 | 「已同步」「换成了… + 撤销」、后台同步失败 |
| **要照着做的说明**（`ui.note`） | 说下一步做什么：装好的东西在哪里打开、文件存到了哪、要在终端里运行的命令 | 和 Toast 一样，留 20s | 装好 Decky 插件后、保存 ZIP 后、后台服务切到游戏模式会停 |
| **Tooltip / Hint**（`title=` / `<Tooltip>` / `<Hint>`） | 图标按钮名称、截断文字全文、事实解释、标题旁 `?` 说明 | 移开、`Esc`、点击、滚动 | 操作栏图标按钮、列表截断标题、`?` 说明 |
| **Popconfirm**（`<Popconfirm>` / `ui.confirm({ anchor: focusAnchor() })`） | 意外但无害、可重做的操作，在触发按钮旁轻量确认；**不用于覆盖存档与删除** | 取消、`Esc`、点旁边；危险操作默认聚焦「取消」 | 不再管理、移除 Steam 快捷方式、改回备份、取消关联成就 |
| **Modal**（`<Modal dismiss busy>`） | 覆盖本机存档、删除、换云盘、断开云盘等决策及多步流程 | 见下方关闭规则 | 恢复某个存档、删除存档、跨平台、由 Ludonimbus 同步、添加游戏、和云端不一样 |
| **Alert**（`<Alert tone icon hint action onClose>`） | 继续之前要知道的页面内一行提示（`info`/`ok`/`warn`/`bad`），带图标、文字、`?` 与最多一个按钮；不用于展示刚完成的操作结果 | 不关或 `✕` | 写入前关闭游戏/Xbox 应用、Steam 快捷方式需修复、本机找不到游戏 |
| **Drawer**（`<Drawer width>`） | 次要细节与即时生效的选择器，选择时需保持左侧主页面可见 | `✕`、`Esc`、点旁边（`light`） | 更换封面（`ArtPicker`）、设置里的「最近删除」 |
| **下拉**（`useDropdown` + `.popover`） | 按钮下面的一块，选了不一定关：筛选、排序、视图、一份能直接改的列表。里面打开的（`Popconfirm`、改名的输入框）在它上面，先关里面的。`--room` 是按钮下面到窗口底还有多高，长列表用它定 `max-height`、自己滚动；窗口太矮时页面往上挪一点 | `Esc`、点旁边 | 筛选条的 `收藏夹 ▾`、`平台 ▾`、`排序 ▾` |
| **Menu**（`<Menu>` / `<ContextMenu>`） | 行或操作栏的次级操作菜单，Portal 浮于窗口上不被容器裁切；卡片和列表行的右键菜单是同一套行 | `Esc`、点旁边、方向键导航 | 游戏页「更多」、存档行「更多」、版本条菜单、游戏库卡片右键 |

**`Modal` / `Drawer` 关闭与焦点规则**：
- `dismiss="normal"`（默认）：`✕` 与 `Esc` 可关，**点旁边不关**。保护进行中的流程与决策不被误触关闭。
- `dismiss="light"`：点旁边也可关（仅用于只看不改或即时生效的预览/抽屉）。
- `dismiss="locked"`：只能通过内部按钮响应（必答问题）。
- **`busy` 锁**：底部异步 `Button` 运行中或显式传入 `busy` 时，`✕` 变灰、`Esc` 与点旁边均失效，防止 Steam 配置改一半或存档写入一半被中断。
- **焦点管理**：打开时焦点进入对话框（优先 `[autofocus]`，不误聚焦关闭按钮），`Tab` 循环限制在内；关闭时自动恢复焦点到打开它的触发按钮（`opener`）。

### 4.3 动效清单

- 页面与页签：淡入并轻微上浮；侧栏当前页竖条从中间略回弹展开；页签下划线从中间展开。
- 卡片与行：游戏卡悬停抬起 4px 并加强阴影与微亮边；按钮按下轻缩（`scale(0.97)`）；图片加载完再淡入。
- 浮层：菜单 / `Popconfirm` / `Tooltip` 从锚点方向缩放弹出；`Modal` 背景轻微模糊并从下方 14px 缩放出现；`Drawer` 从右侧滑入；`Toast` 从右下角带回弹升起并平滑重排；大屏幕的消息在画面中间带回弹放大出现，图标稍后弹出；对话框也从中间放大出现，不回弹。
- 进行中：顶部彩条流动并填充、侧栏液滴水面转动并上涨、卡片封面下彩线流动（§4.4）。

### 4.4 进行中的事（Activity）

要等的事（检查、上传、同步、恢复、备份）不只转圈：用 [`activity.ts`](../app/src/activity.ts) 登记，界面自己显示。

- **登记**：`withActivity(label, { total?, detail?, keys?, quiet? }, work)`；循环里用 `a.step(done, detail, keys, part)` 报进度（`part` 是带上做到一半的那些，比如 2.4 / 10，彩条和液面按它填，`3/12` 仍按做完的算）。`keys` 是正在处理的游戏；`quiet` 的事（启动时的全库检查）只显示彩条，不占侧栏那一行。
- **顶部彩条 `ActivityBar`**（`.activity-bar`，固定在窗口最上方 3px）：有总数时按完成比例填充（`scaleX`），没有总数时整条流动；结束后满格停一下再淡出。带 `role="progressbar"`。
- **侧栏一行 `ActivityLine`**（`.activity-line`，在云盘/本机状态卡里）：一颗玻璃液滴（`.activity-orb`，液面随进度上涨）+ 在做什么 + `3/12` + 哪个游戏。侧栏收起时只剩液滴，文字在悬停提示里。
- **卡片**：`busyKeys(useActivities())` 里的游戏，卡片加 `.working`，封面下方流过彩线。
- 一个游戏内部的进度只有从云端导入有：后端发 `import-progress` 事件（`ImportProgress`：等待、核对、下载的 done / total、写入、结果），`App.tsx` 和大屏幕各听一次，交给 `importRun.ts`。其他的事多个游戏按个数算。

### 4.5 存档操作与确认方式

桌面卡片和菜单通过 [saveActions.tsx](../app/src/components/saveActions.tsx) 复用以下词汇。大屏幕和插件按宿主交互呈现。执行资格与现有差异见[架构说明](architecture.md)。

| 词 | 做什么 | 确认方式 |
|---|---|---|
| **同步** | 上传本机改过的；别的设备有更新、且本机存档只是旧版本、没有任何警告时，直接换成云端的（被换掉的先留一份，可撤销）。要选择的情况（存档冲突、带警告的写入）改为打开游戏页看对比 | 不问；结果用 Toast |
| **从云端恢复** | 灰色卡片 → 选平台、选本机的游戏 → 把云端存档写到它放存档的地方；本机存档不见了（全部或一部分）时游戏页主按钮也叫这个 | 面板本身就是确认 |
| **恢复** | 把历史里的某一个存档变成本机当前的 | `Modal`（会覆盖本机存档） |
| **备份** | 一个起了名字、永久保留的存档；起名框预填「备份 N」。给自动存档点星 = 转为备份 | `ui.prompt` |
| **跨平台** | 同一个游戏的存档给另一个平台的版本用（含转换与冲突处理） | `Modal`（`Migrate.tsx`） |
| **不再管理** | Ludonimbus 不再管这个游戏在本机的存档。**不删磁盘上的任何存档文件**，云端的都保留，卡片变灰，随时可以从云端恢复 | `Popconfirm`，文案必须说明存档不会消失 |

- 不再使用的词：取回、上传（作为按钮）、立即同步、设为当前、保留、发到…、存档迁移、从本机移除、已通关、已归档。

---

## 5. 冲突决策与异步安全（Feedback & Flows）

- **冲突页与批量差异弹窗**：
  - 游戏页冲突（[`Progress.tsx`](../app/src/components/Progress.tsx)）与启动前冲突窗（[`Prompt.tsx`](../app/src/handheld/Prompt.tsx)）使用等权双卡对比，两端均为次级按钮并标明来源/目标方向与盾牌保护说明。
  - 标题说清是怎么不一样的，由 [`format.ts`](../app/src/format.ts) 的 `conflictWords(check)` 按 `StatusReport.whoChanged` 给出，游戏页、大屏幕和差异弹窗共用：`两边都改过`（`both`），`云端有几份不同的进度`（`cloud`，这台设备没有新的进度），`两边的存档不一样`（`unknown` 和 `anew`）。看不出来时不说两边都改过。原因放在标题旁的 `?`，`anew` 写「这台的存档没了以后，又从头玩过」：存档自己没了的、启动时选了「不用存档，直接玩」的都是它，不写只对其中一种说得通的话。启动前的窗口、系统通知和 Decky 面板用同样的三种标题，`both` 写 `存档冲突` 或「都有新的改动」。
  - 有 `StatusReport.olderApp` 时看不出来只因为那台设备的一份是旧版本的 Ludonimbus 存的：标题下面一条提示写是哪台、还没更新的话请更新，原因放在提示的 `?`。只说那台用旧版本存过存档：那台可能已经更新了，那一份也可能已经清理掉，更新以前存的照样要选。所以更新只写成「还没更新的话」，不说云端还有没有那一份，也不许诺更新以后问不问。差异弹窗的标签悬停写同一句。大屏幕、启动前的窗口和 Decky 面板没有悬停，原因直接写出来。
  - 本机一份存档都没有（`localFiles` 是 0）时只有一份可选，不给做不到的选项：云端那张卡片的 `使用云端存档` 是主按钮，中间是单向箭头，本机那张写 `这里没有存档`、没有按钮。启动前的窗口标题写 `本机没有存档`，多一个 `不用存档，直接玩`。
  - 有几份要选时一次列一份，选完原地换成下一份，不加「第几份」的计数。启动前的提示接着弹下一份，并先写一句刚才的已经生效。
  - 批量差异弹窗（[`SyncPolicy.tsx`](../app/src/components/SyncPolicy.tsx) `DifferDialog`）区分单向「云端有更新」（主按钮一键「同步」）与要选用哪一份的（标签是 `conflictWords` 的标题，中性「查看对比」跳转双卡页，避免盲目覆盖；快速操作收在「更多」菜单）。
  - 现代客户端明确选择比较中的一侧时附带 `seenOf(check)`。状态改变则重新比较，不能复用过期确认。历史版本、自动判断、旧客户端的执行边界见[架构说明](architecture.md)。
- **本机少了部分存档**：状态还是 `savesMissing`，但 `localFiles > 0`：某个存档位置的文件夹不见了（盘没插、改了名、被删）或读不了，别的还在。没有当成删除上传，也不会自己写回去（从 Steam 启动前除外），等你决定：
  - 名字由 `statusInfo(status, localFiles)` 给出：一个文件都没有是 `本机存档不见了`，还有别的是 `本机少了部分存档`。有本机文件数的地方都要传第二个参数（库的卡片、`SyncPolicy.tsx`、大屏幕、两个 Steam 插件里对应的是 `local.files`）。
  - 游戏页用对比的两张卡（[`Progress.tsx`](../app/src/components/Progress.tsx)），标题旁的 `?` 写是哪个文件夹（`StatusReport.missing`）。云端那边 `从云端恢复`：只写回不见了的，本机有的不动（云端另有更新的进度时是取那份）。本机那边 `使用本机存档`：不见了的当作已删除，别的设备也会跟着删。大屏幕的游戏页是同样的两个选择（[`Handheld.tsx`](../app/src/handheld/Handheld.tsx)），差异弹窗里是 `同步` 和 `⋯` 里的 `用本机的`。
- **存档迁移（[`Migrate.tsx`](../app/src/components/Migrate.tsx) + [`migrate.css`](../app/src/migrate.css)）**：
  - 复用同一套 `SaveCard` 双卡与 Nimbus Vault 变量，清晰列出每个文件去向、匹配依据、阻塞进程（游戏 / Xbox 应用运行中时实时检测）及写入前自动留档承诺。
  - 要用户先去游戏里做点事才能转的，在同一条黄色提示里说做什么，右边 `重新检查`：Xbox 版还没有存档位（`noSlots`），目标还没有存档、转换后的文件不知道叫什么（`needsSave`，N64 的重编译版）。后一种时不写文件夹和留档：还没有东西可写。这两种不是转换出错，不出现「报告这个问题」。
  - 写进 Xbox 版时，它还没有存档位、而游戏规则能反推出名字的文件（`plan.newSlots`）不默认写：文件列表下一行 `.mig-newslots`（`实验性` 黄色徽标、「N 个文件在 Xbox 版里还没有存档位」、`?` 说明、按钮 `建新的存档位`）。点了请求带 `newSlots: true`，这些文件成为 `by: new` 的行，标签写 `新存档位`，下面一个链接 `不建新的存档位` 撤回。换来源或目标时回到不建。
  - 本机装着、没加入游戏库的版本（`OtherInstall`）可以直接当来源或目标，不加进游戏库（来源换 / 目标换的菜单里写 `X 版 · 未加入`）：请求里是 `from.install` / `targetInstall`，后端用 `installs::entry` 在一份不落盘的配置里算出它的条目（`config::scratch`）。写进这样的版本时留档在本机（`plan.keep` = `here`：「写入前，X 现在的存档会先留一份在这台电脑上，可以撤销」），完成后 `撤销` 用 `undoConversion` 放回，`完成` 只关掉（没有它的游戏页可开）。游戏页的「跨平台…」和存档转换页打开的是同一个屏。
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
| 不再管理 | 叫「移除」「删除」，或弹出整屏重型 Modal | 叫「不再管理」，按钮旁 `Popconfirm`，写明本机存档文件不会被删、云端都保留 |
| 等待 | 只有一个转圈，不知道在做什么、做到哪 | `withActivity` 登记：顶部彩条 + 侧栏一行说在做什么、第几个、哪个游戏 |
| 高频操作 | 每次都要点进游戏页 | 卡片右键 / `⋯`；能一键完成的直接在卡片底行给按钮 |
| 质感 | 给静止面板加渐变、光泽、模糊 | 静止保持扁平；只有浮层用玻璃、只有进行中的事用流动色 |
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

1. **静态构建、界面测试与 Rust 检查**：`npm --prefix app run build`、`npm --prefix app test`、`cargo fmt --all -- --check`、`cargo test --workspace --exclude ludonimbus-app`、`cargo clippy --workspace --all-targets -- -D warnings`。
2. **多场景与双语截图检查**：运行 `./scripts/docs-screenshots.ps1`（覆盖 `library-grid`、`library-list`、`game-detail-conflict`、`library-differ`、`migrate`、`art-picker`、`add-game-platforms`、`settings`、`guide-welcome`、`prompt-conflict`、`handheld-game` 等场景；冲突的另外几种不在脚本里，开 `game-detail-conflict-apart`、`-none`、`-unsure`、`-older` 看，前面换成 `handheld-conflict`、`prompt-conflict` 是大屏幕和启动前的窗口；收藏夹另有 `library-collections`、`settings-collections`、`handheld-collections`，并检查 `?lang=en`、`980×620` 窄窗与系统「减少动态效果」）。
3. **键盘、浮层与焦点检查**：确认 `Tab` 可遍历侧栏、筛选条、卡片与弹窗；弹窗打开后焦点被限制在内、`dismiss` 与 `busy` 锁定符合预期、`Esc` 仅关最顶层浮层且关闭后焦点回到触发按钮。
4. **隐藏/重开性能复测**：使用相同隔离数据集与 release 构建比较窗口打开空闲、隐藏到托盘稳定后、重新打开窗口三个阶段的桌面进程与 WebView2 内存/空闲 CPU 及重开耗时。
