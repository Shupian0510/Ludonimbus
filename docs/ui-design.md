# UI Implementation Spec / 界面实现规范（Nimbus Vault · 1.0）

> 面向开发者与 AI 代理的可执行 UI 规范。每条规则都对应真实的 CSS 变量、公共组件、页面或验证方法；修改公共组件、视觉变量或交互约定时，必须在同一次改动中同步更新本文件。
>
> 核心代码分布：基础控件与浮层引擎在 [`app/src/components/ui.tsx`](../app/src/components/ui.tsx)，事实与存档组件在 [`app/src/components/kit.tsx`](../app/src/components/kit.tsx)，布局样式在 [`app/src/styles.css`](../app/src/styles.css)，浮层与动效在 [`app/src/overlays.css`](../app/src/overlays.css)，Nimbus Vault 黑曜石视觉变量与主题收口在 [`app/src/theme.css`](../app/src/theme.css)，玻璃浮层与流动色在 [`app/src/flow.css`](../app/src/flow.css)，整理游戏库（收藏、收藏夹的列表、一次选多个）与存档分支树的样式在 [`app/src/organize.css`](../app/src/organize.css)（最后加载），收藏夹（名字、显示在哪里、刚改的先显示）在 [`app/src/components/Collections.tsx`](../app/src/components/Collections.tsx)，存档操作的唯一定义在 [`app/src/components/saveActions.tsx`](../app/src/components/saveActions.tsx)，游戏的分类在 [`app/src/category.ts`](../app/src/category.ts)，云端已有的游戏是本机的哪一个在 [`app/src/cloudMatch.ts`](../app/src/cloudMatch.ts)、在库页发现它们在 [`app/src/cloudImport.ts`](../app/src/cloudImport.ts)、导入它们和每个的进度在 [`app/src/importRun.ts`](../app/src/importRun.ts)，进行中的事在 [`app/src/activity.ts`](../app/src/activity.ts)，窗口可见性与后台省电钩子在 [`app/src/useWindowVisible.ts`](../app/src/useWindowVisible.ts)。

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


「设置 → 大屏幕与 Switch」（[`HandheldPanel`](../app/src/components/HandheldPanel.tsx)）：「加到 Steam」一行的徽章是 已经在 / 还不在 Steam 游戏库里，Ludonimbus 自己的快捷方式还打开下载的那个 AppImage 时是黄色 `需要重新添加` + `?`（`InSteam.stale`）。Linux 上下面多两行，都是 Badge + 小按钮：「Decky 插件」（已安装 / 有新版本 / 未安装 / 没有 Decky Loader；Decky Loader 在运行、DroidDeck 的 Decky 或能开终端时「安装」或「更新」（[`decky.ts`](../app/src/components/decky.ts) 的 `deckyCanInstall`；装和装好后说什么也在那里，`deckyPutIn`：第一次装的说在哪里打开，更新的只说更新到哪一版，终端的说按提示输入密码），总有「保存 ZIP」，保存后行下一句 `muted small` 说怎么装）和「后台服务」（运行中 / 没在运行 / 未开启 + 「开启」或「启动」；没有 systemd 时不显示）。从终端回来时（窗口重新获得焦点）重新读一次。Linux 上 AppImage 刚把自己装好、从装好的位置第一次打开时，一条 Toast 说已安装（`LaunchInfo.installed`）。

### 大屏幕模式（[`app/src/handheld/`](../app/src/handheld/Handheld.tsx)）

- 掌机和电视用，只用手柄，版面照 RecompLauncher 的大屏幕（[`Frame.tsx`](../app/src/handheld/Frame.tsx)）：顶栏 `.hh-topbar` 三栏——左边标志和名字，中间分区胶囊 `.hh-sections`（`LB` 游戏库 · 存档转换 · 成就与截图 · 添加游戏 · 设置 `RB`，和桌面导航一个顺序，当前的白底），游戏的页面换成返回胶囊 `.hh-backpill`（`B` + 回到哪），右边云盘名、时钟 `.hh-clock`（窗口隐藏时不走）和菜单键 `.hh-menubtn`（Start 的图标）。分区在正中，时间和菜单键不够放时往左让；名字要么整个显示、要么不显示（放不下时先去掉名字，再去掉图标），云盘名只用剩下的地方，窄于 1100px 时不显示。英文的分区名长，1300px 以下收紧两边的空（`--beside`），1200px 以下字也小一号。页面背后是 `Backdrop`：看着的那个游戏的背景图（没有就用封面，模糊），上下和左边压暗，字总看得清。LB / RB 在分区之间换（Shell 的 `step`，各分区页面自己接 LB / RB）；分区里自己的页签改用 LT / RT（成就与截图）。触摸和鼠标也能用：顶栏的分区、两边的 LB / RB、返回胶囊、菜单键和底部每个提示 `.hh-hint` 都是按钮，按下去等于按那个键（`usePress()`，`touchOnly()` 给的按钮不进手柄的高亮、按下也不抢高亮）；页面本身的按钮和卡片直接点。
- 游戏库最上面是高亮所在的那个游戏（`Hero`，跟着焦点换：`focusin` 读卡片的 `data-card`）：一行小字（正在玩 / 上次玩 几天前 / 只在云端，强调色大写）、它的 Logo（没有就是大字名字）、状态胶囊、上次同步、游戏时间、几个版本。下面 `最近玩的` 一行宽图卡片（`.hh-wide`，Steam 横图，没有就用背景图或封面，名字和 `几天前 · 几小时` 在图上），只在显示全部、没在搜索时有；再下面是全部游戏的网格，标题行写当前的筛选、数量和排序。X 打开右边的 `Sheet`「筛选与排序」：搜索（[`Keyboard`](../app/src/handheld/Keyboard.tsx)）、显示（全部、收藏、每个没有隐藏的收藏夹、有几种平台时每种平台，各带游戏数）、排序（最近玩的 / 名字 / 游戏时间）、`收藏夹`（第二行是几个显示在 Steam 里，打开下面的「收藏夹」）、有筛选时 `清除筛选`；Y 直接搜索，B 先清搜索再退出，Select 刷新。选中的收藏夹里还没有游戏时，网格的位置一句话说怎么加进来。
- 游戏页（照 RecompLauncher 的游戏页）：背后是这个游戏的背景图；上面两栏 `.hh-game-top`——左边（`.hh-gcol`）版本芯片（有几个版本时，亮着的是这一页，A 打开别的）、Logo 或名字、要你决定的提示（别的版本有更新、冲突，和以前一样带按钮）、一行动作 `.hh-acts`：`开始游戏`（本机能启动时的主按钮：`api.launchGame`，Steam 的和加到 Steam 的经 `steam://rungameid`，其他的经启动程序）、`同步`（Y）、`成就与截图`、`游戏设置`、`X 选项`；右边详情面板 `.hh-panel`（玻璃）：状态胶囊，下面一行一项——上次同步、游戏时间、本机存档（大小和备份数）、成就 `n / m`、同步（连着的设备和版本，`SyncMark`；一个都没连着时写 `没有和其他设备同步`；只在云端的游戏写有它的设备）、联网自动同步、Steam。下面是游戏本体和存档（和以前一样）。X 的 `Sheet`：收藏 / 取消收藏、`加入收藏夹`（每个收藏夹一行一个开关，也有隐藏的，按了不关，可以接着选；最后 `新建收藏夹…` 用屏幕键盘，建好就在里面）、`备份…`（屏幕键盘起名，预填「备份 N」）、Steam（商店版没有；已加入时 `Steam 自动同步` 开关和 Ludonimbus 建的快捷方式的 `从 Steam 移除快捷方式`；没加入时 `把 X 版加入 Steam`，几个版本时写版本）、`联网自动同步`（不能开时灰着、第二行写原因）、`游戏设置`、`识别有误…`、`不再管理`（危险色，前面一条线）。这些做法在 [`gameActions.ts`](../app/src/handheld/gameActions.ts)，和桌面的卡片菜单、游戏页调同样的接口；要先问的（不再管理、关 Steam）用 `useAsk` 的大屏幕对话框。
- 游戏的两个子页面，顶栏都是 `B 游戏名`：`成就与截图`（[`GameMedia.tsx`](../app/src/handheld/GameMedia.tsx)，LB / RB 换页签；成就上面一行 `n / m`、进度条、来源，下面一行一个：图标（自己的，没有用游戏的，再没有是奖杯）、名字和等级 / 分数、说明，隐藏的写「隐藏成就」，解锁的排前面带时间；还没关联时列出找到的奖杯数据，A 关联；截图是网格，A 看大图，大图里 LB / RB 上一张下一张）和 `游戏设置`（[`GameSettings.tsx`](../app/src/handheld/GameSettings.tsx)：同步——和谁同步的开关（§3「同步一行」；`先转换一次` 的打开存档转换，已经选好从那个版本到这个版本，转换完或按 B 回到这里，高亮停在那一个上（`row`））；游戏位置——路径、正常 / 找不到、`自动查找`（找到后问一次，模拟器游戏连游戏文件一起）、`选择程序…`（文件浏览器，exe / AppImage / 没有扩展名）、Xbox 受保护时 `改用 gamelaunchhelper.exe`；Steam（同上，坏了时 `一键修复`，Steam 少记了时长时一行说少了多少和 `恢复时长`，关联了成就来源时 `恢复成就`）；存档位置写明在桌面改；`不再管理`）。`识别有误…` 是 [`Report.tsx`](../app/src/handheld/Report.tsx) 的对话框：Ludonimbus 写好的内容、X 用屏幕键盘写一句、A 发给开发者（构建带中转时；没有时说去桌面提交）。
- 按键图标（[`nav.tsx`](../app/src/handheld/nav.tsx) 的 `Glyph`）是 Kenney「Input Prompts」（CC0）的矢量图，路径在 [`glyphs.ts`](../app/src/handheld/glyphs.ts)（每个按键一组 64×64 的 path，白色部分用 `currentColor`；Xbox 和 PlayStation 的 A/B/X/Y 带它们的颜色）。每个图标都是 30px 的方框（`.hh-glyph`，页签栏里 36px），所以旁边的字不管哪种手柄都对齐；`aria-label` 是按键在那种手柄上的名字。按手柄的 vendor id 选 Xbox / PlayStation / Nintendo / Steam Deck，大屏幕设置里可以固定（`chooseLayout`，存在 localStorage）。Linux 上应用自己也读手柄（[`pads.rs`](../app/src-tauri/src/pads.rs)：evdev，`pad` 事件，大屏幕打开时 `padsStart` 才开始读），和浏览器的 Gamepad API 合在一起（一次按下只算一次，两个手柄同时按着同一个键也是），所以 WebKitGTK 只认得十字键的虚拟手柄（DroidDeck 的）也有全部按键；只在窗口有焦点时算，没焦点时按着的键要松开再按才算（游戏在前面时不会误按到大屏幕）；多了 LT / RT / Start / Select；右摇杆滚动最近的可滚动区域；移动、按下、返回各一个很轻的提示音（`useSounds`，可关）。
- 后端的 `sync-finished`、`library-changed`、`game-stopped` 事件到了就重新读游戏库。
- Start 菜单（右边的 `Sheet`：各个分区，当前的打勾；一条线后 `切换到桌面界面`、`关闭 Ludonimbus 大屏幕模式`）在每一页都能打开：Shell 的 Start 是 `useButtons(…, true)` 的全局处理，只在最上面的页面或对话框没用 Start 时才响应。
- **`Sheet`**（[`Sheet.tsx`](../app/src/handheld/Sheet.tsx)）：从右边滑出的一列（`.hh-sheet`，背后压暗），标题 + 一行一项（图标、名字、第二行小字、勾着的末尾一个勾、危险色、`gap` 前面一条线；`toggle` 的一行是开关，末尾是 `.hh-switch`，A 换一下、不关；`first` 是打开时先高亮的那一行，没有时是第一行），标题下面可以放一段说明（`<p>`，还在等什么用 `.hh-sheet-note`），A 选，B / Start / X 关；子菜单关掉回到上一层，高亮落在刚才那一行，全关掉后回到打开它之前的地方（`nav.tsx` 的 `useHighlightHere`，`Dialog` 也用它；几个一个换一个的，外面再包一次，不然换的那一下就记不得从哪里来的了）。长的列表滚动时上下各留一截（`scroll-padding`），看得到还有下一行。`useAsk()` 给一个 `ask({ title, text, confirm })`，用大屏幕的 `Dialog` 问是或否；`withSteamClosedAsk` 是大屏幕版的 `withSteamClosed`。
- **消息**（[`Notices.tsx`](../app/src/handheld/Notices.tsx)）：`ui.toast` / `ui.note` 在大屏幕里是画面中间的一张大卡片 `.hh-notice`（图标在彩色圆里、23px 的字），右下角不再出现。分两种：
  - **结果**（`ok` / `info`）：自己消失，按字数留 3 到 10 秒（窗口隐藏时不算），底部一条细线走完；页面不变暗，高亮留在原处。`A 知道了` 和 B 只关掉它，别的键、点卡片外面照常起作用并顺手关掉它；新的结果顶掉旧的。
  - **等你看的**（`warn` / `bad`、`ui.note`、带动作的）：页面变暗，高亮落在 `A 知道了`，A、B 或点卡片外面才关掉，动作（撤销…）是第二个按钮、也可以按 X，别的键没有反应；刚出现的 0.35 秒里按的键不算。关掉后高亮回到原来的地方。
  - 一起来的（0.6 秒内）和还没看的合在一张卡里，一行一条。开关、名字这些一眼能看到变化的不再说一遍。
- **新版本**（[`Updates.tsx`](../app/src/handheld/Updates.tsx)）：大屏幕打开几秒后自己查 Ludonimbus 有没有新版本，Linux 上还看 Decky 插件旧没旧（[`updates.ts`](../app/src/components/updates.ts) 的 `useUpdates`，桌面界面用同一个：没查成过一会儿再查，之后 6 小时一次，窗口隐藏时不查）。插件在应用里带着，更新应用时一起更新；只有插件旧了时单独更新，不用终端能装才问。
  - 有新的就弹一张对话框「有新版本」，只在分区的页面上、没有别的东西开着、1.5 秒没按过键时：`.hh-newer` 一行一样（名字、从哪一版 → 到哪一版），下面是更新日志里当前语言的那一半（`.hh-newer-notes`），`A 更新并重启`（只有插件时 `更新`）、`B 以后再说`。刚弹出的 0.35 秒里按的键不算。更新时按钮的位置换成进度条和一句话，这时关不掉。在应用里更新不了的（Flatpak）写怎么更新，只有 `A 知道了`。
  - 选过「以后再说」的版本不再自己弹（记在 localStorage）。顶栏「设置」右上角留一个点 `.hh-sections-dot`（不占地方，分区不会挪动），设置最上面是「有新版本」一组，那一行打开同一张对话框。
  - 装好后应用自己重新打开，带着的插件跟着装进 Decky，一条消息说各更新到哪一版（`afterUpdate`，桌面界面也是）。
- 成就与截图（[`Media.tsx`](../app/src/handheld/Media.tsx)）：LT / RT 两个页签（LB / RB 是分区）；成就一行一个游戏（名字、`.hh-bar` 进度条、`n / m`），A 打开游戏页；截图是 `.hh-shots` 网格，A 在对话框里看大图。添加游戏（[`AddGames.tsx`](../app/src/handheld/AddGames.tsx)）：上面两个按钮 `添加模拟器…`（选程序或文件夹 → `emulatorProbe` → 它的游戏一行一个，已加入的写「已在游戏库」，Y 一起 `emulatorAdd`；不能按游戏同步的写桌面的 `emuMemcards`）和 `扫描文件夹…`（浏览器里也列出程序：X 选文件夹 → `scanFolder`，A 选一个程序 → `programFound`；找到的排到最前，能直接加的勾上，只有一个而且不知道存档的直接打开找存档），下面是这台设备上没加入的游戏（快速扫描，再加上 Ludusavi 的扫描，和桌面用同一份 `mergeFound` / `groupOf`），A 勾选，X `全选` / `全不选`（不含整个模拟器），Y `加入 N 个`；`Steam 安装的游戏（N）` 一组（`steamCloudApps`，没有 Steam 自己的工具；每行写 `Steam · 备份`，没有 Steam 云的写 `同步`，一起 `steamCloudAdd`；加的时候才知道认不出存档的，留在本页、挪到下面那组，A 用 `steamCloudFound` 打开找存档）；`需要指定存档位置` 一组单独列在后面，A 打开找存档（[`FindSaves.tsx`](../app/src/handheld/FindSaves.tsx)，`.hh-find`：和桌面的 `SaveFinder` 共用 [`useSaveFinder.ts`](../app/src/components/useSaveFinder.ts)，很可能的排最前、先勾上；A 勾选、Y 添加、X 改名，`选择文件夹…`、`玩一下再找`、`按别的名字找`）。**没识别出存档的游戏不能藏起来。** 加完还不在 Steam 里的问一次要不要加入 Steam。游戏页的成就 `n / m`、`有这个游戏的设备`、`联网自动同步` 在详情面板里（开关在 X 的选项里，不能开时灰掉并写原因）。
- **设置**（[`SettingsPage.tsx`](../app/src/handheld/SettingsPage.tsx)，照 RecompLauncher 的设置）：左边一列，分组小标题 `.hh-lh`（云盘与设备、账号、常规、大屏幕、Steam、Switch、关于），一行一个 `.hh-item`：图标、名字、第二行是现在的值，末尾是开关 `.hh-switch`、几选一 `.hh-seg`（A 换到下一个）或箭头（打开自己的页面）；右边 `.hh-setpanel` 大字说高亮的那一行：分组、名字、值、它做什么（跟着 `useHighlight("data-row")`，不靠系统焦点）。行：云盘（打开 CloudSetup）、设备名（屏幕键盘）、暂停自动同步、设备（页面：本机和其他设备，A 移除别的设备的记录，先问）、账号（页面：`Accounts`）、界面语言（`Sheet`）、云端有更新时通知、玩的时候也备份（Linux）、开机时启动（有时）、最近删除（页面：删除的游戏 A 放回游戏库；删除的存档 A 打开对话框，A 放回、X 彻底删除（先问））、什么时候用大屏幕、按键图标、界面音效、从 Steam 游戏库打开 Ludonimbus、收藏夹（打开下面的「收藏夹」）、Decky 插件和 ZIP、后台服务（Linux）、允许 Switch 连接和配对（配对码大字显示，B 取消）、检查更新（A 马上查，查到了打开「有新版本」对话框，这一行原地换成 `更新到 x.y.z`；打开设置时已经知道有新版本的话，它在最上面的「有新版本」一组里，见上面的「新版本」）、Discord 社区（`chat` 图标；对话框里是邀请链接的二维码和 `在浏览器里打开`）、反馈问题（`ReportBig` 的 `feedback`）、重新打开新手引导、切换到桌面界面、关闭大屏幕模式。窄于 1000px 时没有右边的面板。
- **存档转换**（[`ConvertPage.tsx`](../app/src/handheld/ConvertPage.tsx)）：和桌面的 `Convert.tsx` 同一份游戏列表和同样的规则（`useConvertible`、`fits`、`defaultTarget` / `defaultSource` 从 `Convert.tsx` 导出）。列表一行一个游戏（封面、名字、它的几个版本），Y 搜索，下面是「最近的转换」（转进没加入游戏库的游戏，A 撤销，先问）。A 打开一个游戏：`从` 和 `到` 两排版本芯片（`.hh-cv-chip`：标志、版本、在哪；只在云端的写最新那份的时间），在一排选了另一排的那个就对调，不合适的换成合适的；下面一行「写入前先留一份」和 `转换…`。转换对话框和游戏页的「发到…」用同一块 `PlanNotes`（怎么对应或从什么格式转成什么格式、带不过去的、存档来自更新版本的游戏、挡住它的原因、对上了几个、能撤销）；目标要选文件夹时 X 打开文件浏览器。格式不同的两个版本转换成功以后，说结果的是 `ui.note`（等「知道了」），多一行说能在「游戏设置」的「同步」里打开了。
- **收藏夹**（[`CollectionSheets.tsx`](../app/src/handheld/CollectionSheets.tsx)，从游戏库的 X 和设置 → Steam 打开）：和桌面的 `收藏夹 ▾` 同一份数据和做法（`useCollections`、`nameProblem`、`deleteQuestion`），给手柄用的样子。一张 `Sheet` 列出每个收藏夹，第二行是几个游戏、显示在哪里；A 打开它自己的 `Sheet`：`只看这个收藏夹`（从游戏库打开时）、`在游戏库里显示` 和 `在 Steam 里显示` 两个开关、`改名…`（屏幕键盘，名字不行时键盘里写原因、完成不了）、`删除收藏夹`（里面有游戏时先问）。开关和名字一眼看得到变化，不再弹消息；Steam 没开、插件没装或旧了时标题下面一条 `.hh-sheet-note` 说什么时候生效、插件在哪里装。预览：`?handheld&scene=handheld-collections`。
- 按钮的样子（`styles.css` 的 `.hh button[data-nav]…`）：主按钮 `.primary` 是强调色底、深色字，选中的 `.hh-chip.on` / `.hh-list-row.on` 是强调色描边（存档转换里再加浅色底），危险的 `.danger` 是红字。基础规则只用一个 `:not(.hh-card, .hh-wide)`：写成两个 `:not` 优先级就超过这几种，它们全都显示不出来（1.0 到 1.1 就是这样）。
- 高亮跟随：`nav.tsx` 每次高亮换到别的元素时发 `hh-highlight` 事件；`useHighlight(attr)` 读高亮元素（或它的祖先）的这个属性。游戏库的大图（`data-card`）和设置的面板（`data-row`）都用它，所以窗口在后台、Steam 的浮层拿走焦点时也跟着变。
- 掌机一打开就是大屏幕，所以设置一台设备的事都能在这里用手柄做完：
  - **新手引导**（[`Guide.tsx`](../app/src/handheld/Guide.tsx)）：和桌面引导同一个完成标记（`finishOnboarding`），同样只在没完成、没有云盘、也没有游戏时自动打开（大屏幕设置 → 关于 → `重新打开新手引导`）。顶上一排步骤点（当前的拉长）；步骤：欢迎（三个要点、语言、`开始设置`）→ 云盘（`CloudSetup`，带 `先不连接`）→ 第一台设备 `选一个游戏` → `找到这些存档`（路径、最近的 6 个文件、`备份到云盘`）/ 加入已有云盘 `云盘里已有的游戏`（勾选，本机找到的预先勾上，Steam 装的也算）→ `从云端恢复进度`（勾好以后直接开始：一行一个游戏和它走到哪一步（`importText`），没完成的、本机也有进度的下面一行写原因；还没走完时按钮是 `在后台继续`）→ 连接游戏平台账号（[`Accounts.tsx`](../app/src/handheld/Accounts.tsx)：Xbox 在屏幕上显示大字代码和 microsoft.com/link 的二维码，Epic 开登录窗口；大屏幕设置里也有这一节）→ `设置这台设备`（`.hh-setup-row`：设备名、加到 Steam、Decky 插件、后台服务，高亮落在第一件还没做的事上）→ 完成。Y 跳过这一步，B 上一步，第一页的 B 跳过整个引导。连上云盘后自己往下走。
  - **连接云盘**（[`CloudSetup.tsx`](../app/src/handheld/CloudSetup.tsx)）：一行一个云盘（名字 + 一句说明，正在用的带 `正在用`），顺序和桌面引导一样按语言排；回到列表时高亮落在刚才那一个。表单的每个字段是一行（左标签、右值，密码显示成点），A 打开屏幕键盘；`连接` + `测试连接`，结果一行（`.hh-ok` / `.hh-warn`）。坚果云右边是安全选项页的二维码（`qr_svg`，后端画）；Google Drive 有 TV 应用时（`settings.googleTv`）显示大字登录码 + google.com/device 的二维码，否则打开浏览器，两种都能取消；夸克、百度网盘先下载 OpenList（进度条）再开登录窗口；本地文件夹列同步文件夹，`选文件夹…` 打开 `Browse`。已经连着别的云盘时先问 `改用X？`。
  - **文件浏览器**（[`Browse.tsx`](../app/src/handheld/Browse.tsx)，后端 `browse_dir`）：全屏对话框；上面一排地方（主文件夹、Windows 的各个盘、Linux 的 `/run/media` / `/media` / `/mnt` 下的 SD 卡和 U 盘、DroidDeck 的 `安卓存储`、`/`），当前路径（`.hh-path`），列表先文件夹后文件。A 打开文件夹（文件模式下 A 选文件；文件夹模式给了 `onFile` 时也列出 `exts` 的文件，A 选它），X `选这个文件夹`，LB 上一级，Y 显示隐藏的，B 取消。云盘的本地文件夹、添加模拟器、扫描文件夹、游戏本体的恢复位置和已有的文件都用它；给了 `list` 时列的不是本机，是用户的云盘（没有「地方」和隐藏文件，X 是 `在这个文件夹里找`）。
  - 屏幕键盘（[`Keyboard.tsx`](../app/src/handheld/Keyboard.tsx)）是居中的对话框：RB 切换符号（`@ # / _ = …`，地址、邮箱、密码用），`secret` 时字段是密码框，最后一行多一个 `显示 / 隐藏`；`problem` 说这个名字为什么不行时，原因写在字段下面（那一行一直占着位置，键不会跳），完成不了；最后一行的键随宽度缩放。
  - 只在云端的游戏，游戏页有 `恢复到这台设备`（和引导同一个 `startImport`：本机装着的（`findHere`：快速扫描和 Steam 装的一起对，和库页同一套）就用本机的游戏，否则只加存档，再从云端取回）。游戏本体不知道恢复到哪里时，`选游戏放在哪…` / `选游戏文件放在哪…` 打开文件浏览器；没上传的文件一行一个，A 选文件。
  - 共用的对话框在 [`Dialog.tsx`](../app/src/handheld/Dialog.tsx)。里面比位置长的文字标上 `data-scroll`：右摇杆滚动它，方向键上下没有按钮可去时也是。没连云盘时游戏库最上面一条 `.hh-banner-row`（说明 + `连接云盘`，高亮先落在这里）。

## 3. 布局与页面规范（Layout）

- **封面规范**：
  - 真实封面保持 2:3 干净展示，**绝不在封面上叠加文字、状态角标或按钮**。
  - 缺失封面由 [`Cover`](../app/src/components/Library.tsx) 与 [`posterTone`](../app/src/components/kit.tsx) 生成确定性扁平档案封套（`.cover-fallback.tone-0..5`，纯色哑光底 + 首字标识 + 左脊色条）。
  - 网格卡片底部状态与多版本标记不得挤压碰撞；显示可执行文字状态且无程序图标时折叠为紧凑版本数（如 `×3`，完整列表在悬停提示中）。
- **自己的标题栏**（[`TitleBar.tsx`](../app/src/components/TitleBar.tsx)）：主窗口没有系统标题栏（`tauri.conf.json` 的 `decorations: false` + `shadow`）。页面列最上面一条 32px 的 `.titlebar`（`data-tauri-drag-region`：拖动移动窗口，双击最大化），右上角 Windows 样式的 `最小化` / `最大化`（最大化后是 `向下还原`）/ `关闭`（46×32，悬停变亮，关闭悬停是系统的红色 `#c42b1c`，10px 线条图标）。侧栏顶部的标志区也能拖动。标题栏在 `--z-titlebar`（55，在对话框之上、弹出层之下），对话框和抽屉的遮罩从 `--titlebar-h` 往下，所以对话框开着时窗口按钮照样能用。系统负责边缘缩放和贴靠（拖到屏幕边、Win+Z）；自绘的最大化键悬停时**没有** Windows 11 的贴靠布局浮层。大屏幕模式全屏，不显示；离开大屏幕（`onDesktop`：设置或 Start 菜单的「切换到桌面界面」、「关闭大屏幕模式」）都会退出全屏。窗口在桌面界面里还是全屏时，按钮显示 `向下还原`，点一下退出全屏（`set_fullscreen(false)`；读全屏要 `core:window:allow-is-fullscreen`）；桌面上的提问窗口（`.hh-prompt.as-window`）顶部一条只有 `关闭` 的拖动条，关闭等于按 B。
- **应用壳与可收起侧栏（RecompLauncher 风格）**：
  - 顶部核心主导航：`游戏库`（在管理的游戏和云端已有的游戏，待处理角标在它上面；内含 `待处理` / `收藏` 筛选、平台筛选与排序）、`存档转换`（把一个版本的存档用到另一个版本，两个都不用加进游戏库）、`成就与截图`（跨游戏成就墙与云截图画廊）。以前的「游戏」「同步中心」「设备」三页并掉了：每个游戏的开关在游戏页「设置」页签，待处理、全部同步和重新检查在游戏库，暂停自动同步和跨游戏的「最近删除」在设置 →「常规与同步」，设备在设置 →「设备」，哪些设备共用一个游戏的进度在游戏页的版本条。
  - 底部工具坞：有新版本时最上面一条 `.update-chip`（`新版本 x.y.z 可用`，打开 `UpdateDialog`：更新内容、Linux 上写 Decky 插件会一起更新；只有 Decky 插件旧了时是 `更新 Decky 插件`，按一下就装）、云盘/本机状态卡（有事在做时多一行 `ActivityLine`，见 §4.4）、分隔线、一键`大屏幕模式`（如可用）、`反馈`（`flag` 图标：随时打开报告对话框，先选要反馈什么——缺少规则、识别有误、找不到存档、转换不了、其他问题，每样一句提示写什么，换一样就重新写好附带信息；`ReportDialog` 的 `choose`）、`设置`与`收起侧栏 / 展开侧栏`切换（`232px ↔ 68px`，状态持久化至 `ln.sidebarCollapsed`）。
  - 换页时主区域回到顶部；回到列表页（游戏库等）时回到离开时的位置。内容要先读一下的页面在内容出来后再回到那里；这期间用户自己滚动、点击或按键就不再动它。
- **游戏库（[`Library.tsx`](../app/src/components/Library.tsx)）**：
  - **一个库**：交给 Ludonimbus 管理存档的游戏，和最下面云端已有、这台电脑还没导入的游戏。游戏是在「添加游戏」里一个个、勾选几个或一次全部加进来的（Ludonimbus 不会把 Steam 的游戏一上来全列出来让人操作）；在库里就代表在管理。游戏页操作栏下面是 Steam、存档位置和游戏位置三张卡，其余设置在「设置」页签；卡片菜单里也有 `更换封面…`，和每个能加入 Steam 的版本一行 `加入 Steam…`（几个版本时 `把 X 版加入 Steam…`；Steam 商店的版本、已有快捷方式的不列）。
  - 页头：搜索、视图、`选择`（图标按钮，见下方「一次选多个」）、`全部同步`（`.split-btn`：右边的 ▾ 里是 `重新检查` 和 `暂停自动同步` / `继续同步`）、蓝色 `添加游戏`（本页唯一的主按钮）。`全部同步`先重读云端列表并上传本机改过的，再把别的设备更新过的游戏列出来确认一次；确认之前不写任何存档。`重新检查` 重读云端列表、逐个检查每个游戏。
  - **页头不因状态换行**（`.lib-head`）：标题侧和按钮侧的宽度基准是固定值（`flex: 3 1 110px` / `1 1 590px`），一行还是两行只由窗口宽度和标题决定；检查完才出现的 `所有存档安全` 胶囊（`.vault-safe`）、`全部同步` 的数字都不能推动按钮。副标题行（`.page-sub-row`）是 `container-type: inline-size`、固定留 22px 高，胶囊按剩下的宽度写全文 → `所有存档安全` → 只有盾牌（全文在 `title` 里）；按钮侧变窄时只有搜索框缩（224px → 90px）。往页头加东西时先在 980、1280 宽和中英文下量一遍。
  - **页面宽度**：`.page` 和游戏页的 `.detail-body` 没有最大宽度：游戏库、存档转换、成就与截图、游戏页铺满主区域（封面网格按宽度加列，游戏页的内容和上面的操作栏右边对齐）；只有表单类页面自己限宽（设置 1180px）。
  - 筛选与排序条（`.lib-bar`，库里有游戏时总在）：左侧为高对比扁平筛选芯片（`全部`、`待处理`、`★ 收藏`（有收藏的游戏时才有，只看收藏的，运行期间记住 `ln.fav`）、每个没有隐藏的收藏夹一个（`.chip-col`，书签图标，长名字截断在 200px，只看它里面的，运行期间记住 `ln.col`；空的也有，写 0；右键菜单见下面「收藏夹」）），芯片多了往下排，第二行起和页面一样宽（右侧的下拉是浮动的 `.lib-tools`，芯片绕着它排）；右侧是 `收藏夹 ▾`（`CollectionsMenu`，见下面）、`平台 ▾`（`PlatformFilter`：一个下拉，按三类列出分类——游戏平台、模拟器（含主机）、其他（重编译、PC 游戏、用户自己的分组），每个带平台程序的标志和数量；选中后按钮上写它的名字；运行期间记住 `ln.category`；视图菜单里可以藏起来）和 `排序 ▾`（`SortMenu`：和平台同样的下拉 `.plat-pop`，不用系统的 `<select>`；`自定义` / `按名称` / `按时长` / `最近玩过` / `最近同步` / `待处理优先`，持久化至 `ln.sort`）。这几个下拉和视图菜单共用 `ui.tsx` 的 `useDropdown`（§4.2「下拉」）。`最近玩过` 按这个游戏所有版本里最近的一次算，`最近同步` 按本机版本最近一次同步算。
  - **分类**（[`category.ts`](../app/src/category.ts)）：卡片当前版本的游戏平台（`GameView.installedBy`：Steam 自己的游戏、加进来时或快速扫描认出是 Xbox / Epic / GOG / EA / Ubisoft / Rockstar / Amazon / Battle.net 装的；顺序同 `stores::PLATFORMS`），其余按来源分组（`groupBySource`：模拟器、主机、重编译、PC 游戏）；和某个游戏平台同名的来源分组（以前加的、还没记下 `installedBy` 的 Xbox 应用游戏，用户自己命名为 `Steam` 的分组）归到那个平台，不会出现两个同名分类。「添加游戏 → 游戏平台」的 `在游戏库查看` 通过 `LibraryFocus` 打开这里，选好那个平台。视图菜单的 `按平台分组` 按同样的分类分节，每节头上有 `全部同步` / `全部备份`；模拟器那一节还有 `管理`（只在本机记着这个模拟器时）。
  - **管理模拟器**（[`EmulatorPanel.tsx`](../app/src/components/EmulatorPanel.tsx)，右侧 `Drawer`）：模拟器、`便携版` 小标；`程序` 一行带 `更换…`（换了以后它的游戏都跟着换；程序找不到时上面一行黄色 `Alert`）；`存档位置`（`?`：只备份这里的存档，不备份模拟器）；`游戏文件夹`（模拟器自己设置里的自动读，这里加别的，`添加文件夹…`，每行可移除）；`新游戏有了存档就加入`（开关，`?`）。然后 `游戏` 列表：每个游戏一行，名字、`有存档` / `还没有存档`，行尾一个开关 = 交给 Ludonimbus 管理；打开直接加入，关掉用 `Popconfirm` 问一句（存档留着）；没在管理的行尾有 `隐藏`（眼睛图标），隐藏的收在 `已隐藏 N 个游戏` 下面。整体同步的模拟器上面一行 `Alert`：`改成按游戏同步`（`Popconfirm`）。最下面危险色链接 `不再管理这个模拟器`（`Popconfirm`：它的游戏离开游戏库，存档留着）。
  - **整理：收藏、收藏夹、自定义顺序**（像 Steam 的收藏夹）：哪些游戏在里面、排第几，都是游戏在云端记录上的标签（`library/<id>.json` 的 `tags`，[`shelf.rs`](../crates/core/src/shelf.rs)）；收藏夹自己的选择（显示在哪里、空的也留着、以前叫什么）在云端根目录的 `collections.json`（[`collections.rs`](../crates/core/src/collections.rs)）。每台设备都一样；设置后立刻显示（标签由 `shelved` 先顶上，云端的卡片说一样后让位；收藏夹由 `useCollections` 先顶上，见下面）。
    - `收藏`：`favorite`。名字右边一颗实心星（琥珀），`.card-flags`，列表视图同样在名字后；封面上不放。
    - 收藏夹：`col:<名字>`（1–40 个字）。名字像 Steam 那样比较，不分大小写，不能和另一个收藏夹一样，也不能是 Steam 里装着整个游戏库的那个的名字（它和「Ludonimbus」都留着；`nameProblem` 边输入边说原因，后端说了算）。在这里建的、最后一个游戏被拿出来的，空着也在，直到删除。卡片菜单和选择底栏的 `收藏夹…` 打开 `CollectionsDialog`（[`Collections.tsx`](../app/src/components/Collections.tsx)，`dismiss="light"`：每个开关立刻生效）：`★ 收藏` 和每个收藏夹（隐藏的也有）一个开关（选了几张卡片、只有部分在里面时写 `部分`），下面输入名字 `新建`。把卡片拖到 `★ 收藏` 或某个收藏夹的芯片上也是加入（芯片放大、描强调色，`.chip.drop-over`）；拖着时芯片最后多一个虚线的 `＋ 新收藏夹`（`.chip-new`），放上去问名字，建好就在里面。只看一个空的收藏夹时，网格的位置是 `Empty`：`选择游戏…` 打开整个库的「选择」，底栏只有一个主按钮 `加入「X」`，加完就看着它。云端列表的刷新慢（Google Drive 上一分钟左右）时，刷新期间在这台设备上设的标签不会被刷新读到的旧样子盖掉（`savelib::refresh`）。加入、移出的 Toast 可撤销。
    - **收藏夹的设置：一份列表，两个地方**（`CollectionList`）：筛选条的 `收藏夹 ▾`（`CollectionsMenu`，`.cl-pop`，440px）和设置 → Steam 的 `收藏夹` 面板（`CollectionsPanel`，`#settings-collections`，行高一点、用线分开）。一行一个：图标、名字（菜单里点它只看它，隐藏的也能这样看一眼）、几个游戏、`✎`（原地改名：`Enter` 或点别处保存，`Esc` 放弃、菜单不关，名字不行时下面写原因）、`🗑`（里面有游戏时 `Popconfirm`，空的直接删；游戏都还在），末尾两列开关 `游戏库` 和 `Steam`。最上面是 Steam 里装着整个游戏库的那个（`整个游戏库`，默认「Ludonimbus」，只有 Steam 一列），然后 `★ 收藏`（不能改名、删除），再是用户的，最下面输入名字 `新建`。
      - 两个开关互不相干，都能随时再打开，都不动里面的游戏：`游戏库` 关掉只是筛选条里不显示；`Steam` 关掉是从 Steam 里移除、不再同步。Steam 里的那个还装着别的游戏时留在那里，名字后面一个 `?` 说明。没有「全部关掉」的总开关。
      - 这台设备上没有 Steam 时没有 Steam 那一列和装着整个游戏库的那一行；没连云盘时只有那一行，下面一句说连上云盘能做什么。两样都没有时不显示。
      - 改动什么时候到 Steam：插件连着时几秒内，什么也不说；否则列表下面（面板里是上面）一行 `InSteamLine`：`打开 Steam 后生效` / `重启 Steam 后生效` / `更新 Decky 插件后生效` + `去更新` / `装了 Steam 插件才会显示在 Steam 里` + `去安装`（`collections_in_steam`，列表显示着时每 3 秒问一次，窗口隐藏时不问）。
      - 在列表里改的一眼看得到，不弹 Toast（删除除外）。芯片的右键菜单（`改名…`、`在 Steam 里显示`（打勾）、`从菜单栏隐藏`、`删除收藏夹`；`★ 收藏` 只有中间两项）里改的别处看不出来，用带 `撤销` 的 Toast 说。
      - 改了先显示（`useCollections`）：云端要几秒，每个改动先叠在 `Overview` 上（收藏夹和游戏的标签一起），一个接一个地写，写完重新读库再拿掉；失败时变回去并说原因。叠着的改动是每个组件自己的 state，不是 `useSyncExternalStore`：它要和新的 `Overview` 在同一次渲染里换掉，否则中间有一帧两边都没有它，开关会闪一下，大屏幕的高亮会丢。库页、设置和大屏幕都用它。
    - 自定义顺序：`ord:<键>`，键是分数索引（[`order.ts`](../app/src/order.ts)：62 进制、按字符串比较，两张卡之间总能再插一个），一张卡一个。把卡片拖到另一张旁边（同一节里，什么排序都行：不是 `自定义` 时放下后排序换成 `自定义`，其他卡片按刚才显示的顺序得到位置；目标卡片左或右边出现一道强调色竖线，`.drop-before` / `.drop-after`；拖着的卡片变淡，指针旁跟着封面和名字 `.drag-ghost`），只写这一张卡片；第一次排时，还没有位置的卡片按现在的顺序一起得到位置。键盘：卡片有焦点时 `Alt+←` / `Alt+→`；菜单里 `移到最前`。没有只能拖的操作。卡片换位置时从原处滑到新处（`useFlip`，只动 `transform`，「减少动态效果」时不动；比较的是布局里的位置，滑到一半重新渲染不会跳，半路上又换了位置就从看到的地方接着滑）。拖动从按下移动 6px 开始，否则是点击；拖完的那次点击不打开游戏。开始拖后指针被卡片捕获（`setPointerCapture`），拖到页面上下边缘时页面跟着滚；系统收走指针（`pointercancel`）时拖动结束、什么都不变。封面图片 `draggable={false}`、卡片上 `onDragStart` 取消：浏览器自己的图片拖动会抢走指针，拖动就失灵。
    - 以前的 `置顶` 去掉了（云端记录上留下的 `pinned` 标签不再读）。
    - **和 Steam 同步**：`★ 收藏` 对 Steam 的「收藏」，每个收藏夹对 Steam 里同名的收藏夹，两边都能加、移出、改名、删除；Steam 里另有一个收藏夹装着库里所有在 Steam 中的游戏（默认「Ludonimbus」）。每个都能单独从 Steam 里关掉，在哪台设备上关都一样，换设备、重装以后也还是关着的（选择在云端）。经 Steam 插件（Millennium、Decky），没有插件时只在 Ludonimbus 里；见 [steam-plugin.md](steam-plugin.md)「收藏夹」。
  - **Switch 收件箱**（[`nxInbox.ts`](../app/src/nxInbox.ts)）：直连云盘的 Switch 把备份放进收件箱、电脑还没收进时，筛选条上面一条 `banner-info`：`Switch 有 N 个备份等待收取 ?` + `现在收取`；收取时写 `正在收取 … 的 N 个备份…`（按钮灰着），侧栏的活动行同时写 `正在收取 Switch 的备份`；收完消失，toast `已收取 … 的 N 个备份`（有没收下的另一条警告，失败一条红色）。大屏幕没有活动行，只说结果。数据来自 `nx-inbox` 事件（`NxInboxNews`，`nx.rs` 每 5 分钟和点「现在收取」时先数收件箱里没收的、再收、再说结果），窗口后开时 `nxInboxNews` 补上最后一次。「设置 → 大屏幕与 Switch」里那台 Switch 的收取行前面加粗写 `N 个备份等待收取`。
  - **颜色**：彩色卡片 = 存档由本机管理；灰色卡片（`.card.missing`，排在「云端已有」分隔线之后）= 存档在云端、这台电脑还没导入，点开是「从云端恢复」页。灰卡底行（`.card-cloud`）：哪个平台的存档（版本标记，或这一个版本的标志 / 名字；平台来自卡片的存档线 `kind`，`CloudOnlyView.installedBy`，Steam 的存档写 Steam、用 Steam 的标志，也按这个平台归类）、最近在哪台设备玩（`DeviceChip`）、多久以前（来自本机有的游戏时间记录，不多发云端请求）；悬停一句话说全。
  - **本机也装了的灰卡**：库页在后台跑一次快速扫描（[`cloudImport.ts`](../app/src/cloudImport.ts) 的 `useCloudMatches`，一分钟内共用一次结果），由 [`cloudMatch.ts`](../app/src/cloudMatch.ts) 的 `matchCloud` 对上本机装着、还没加进来的游戏（首次引导、云端存档页、大屏幕用同一个）。
    - 对全部云端游戏一起算，最像的先配，**本机的一个游戏只对一个云端游戏**，而且只认这个版本自己：存档照原样能用。PC 游戏按 Ludusavi 标题、同一个游戏（`family`）、名字，平台一样的先配，Xbox 应用的存档只对 Xbox 版。是哪个平台的，看这个游戏自己的存档线（`installedBy`：同一张卡上 Steam 版、Xbox 版各有一条线，按线认，不按整张卡），线没写的再看别的设备（`devices[].platform`）；云端有同一个游戏的几个版本、分不清这是哪一个的**不自动配**，由用户在云端存档页选。重编译、移植按规则；游戏的跨平台规则说存档通用的重编译版也对得上（`keepsAlike`，排在这个版本自己后面），加进来是它自己的版本，和云端那个版本同步；模拟器的按模拟器和存档；Switch 自己的卡只在有设备在模拟器里接着玩它（`emu:<模拟器>`、已加入）时对上那个模拟器的游戏，加进来后接着存到那张卡。没有这种规则的同名移植版、别的模拟器、别的平台的存档要「存档转换」，这里不给。
    - Steam 快捷方式已经走 Ludonimbus、游戏却不在库里的（设置丢过、重装过），扫描按它启动的那个游戏列出来（`Found.wrappedKey`，[`wrapped.rs`](../crates/core/src/wrapped.rs)），最先配；加回来用原来的 key，Steam 里什么都不改。快捷方式没变、条目却不知道它的，应用启动时自己接上（`relink`）。
    - Steam 装的游戏不在快速扫描里，按没加入游戏库的安装（`otherInstalls`，`store` 是 `steam`）对上：`steamFound` 把它当成 Steam 装的扫描结果，照 Steam 自己的游戏加进来。
    - 游戏库里一个程序（同样的启动选项，模拟器除外）只能有一个条目（`games::with_program`）：再加一次、或者把别的游戏改成它，都会说是哪个游戏在用。连错了版本的条目（Xbox 版的程序、Steam 版的存档线，反过来也一样）不上传也不写入（[`otherversion.rs`](../crates/core/src/otherversion.rs)），状态是 `出错`，游戏页上面一条红色 `Alert` 说为什么、怎么改。
    - 对上的卡片底行一个 `导入`（菜单第一行也是它）：把游戏加进库，本机没有进度、或者只是旧的一份，就取回云端的存档；本机另有进度就先加进来，游戏页并排对比后由用户选（后端 [`cloudimport.rs`](../crates/core/src/cloudimport.rs)，和「从云端恢复」页同一套）。
  - **第一次发现时提示一次**：有新的这类游戏时，顶部一行（`CloudFoundLine`）：`这台电脑上装了 N 个云端已有存档的游戏` + `?` + 蓝色 `导入…` + `✕`。`导入…` 打开勾选列表（`CloudImportDialog`，默认全勾，每行封面、名字、平台或模拟器的标签、会发生什么：`取回云端的存档` / `本机也有存档：导入后对比` / `加进来；Steam 云管着的存档不动`）。
    - 点 `导入 N 个` 后，同一个对话框变成进度：顶上一条总进度（`ProgressBar`），每行右边是它走到哪一步（`ImportState`：`等待中`、`正在核对`、`1.2 MB / 3.4 MB` 加一条小进度条、`正在写入`；结果是 `已取回` / `和云端一样` / `本机更新，会自动上传` / `本机也有进度` 加 `对比` / `没完成` 加写着原因的 `?`），底部 `正在从云端恢复 n / N`。**长的事不能只有转圈。**
    - 全部先加进库（马上出现在游戏库里），再三个一起取存档；一个没完成不影响别的。可以关掉对话框（`在后台继续`）：顶部那一行换成 `ImportLine`（转圈、`正在从云端恢复 n / N`、进度条、`查看`），换到别的页面也照样走，做完一条 Toast（`importSummary`）；开着的话停在结果上，`完成` 关掉。
    - 提示过的记在 `ln.cloudOffered`（`✕`、关掉列表、导入后都算），之后只在灰卡上。
  - **三节**（`sectionOf`）：Ludonimbus 在本机管理的游戏 → `不备份 N`（分隔线，云带斜线图标）→ `云端已有 N`。每节里按所选的排序排；按平台分组时每组里也是这个顺序。
  - **版本平等，当前 = 最近玩的**：Steam、Xbox、Epic、GOG、模拟器的版本是同一个游戏的平等版本，没有「主版本 + 关联」。后端给每个版本算「上次玩」（[`lastplayed.rs`](../crates/core/src/lastplayed.rs)）：Ludonimbus 记的游戏时段 → Steam 自己的记录（只读：Steam 装的游戏读 `localconfig.vdf` 的 `LastPlayed`，Steam 快捷方式读 `shortcuts.vdf` 的 `LastPlayTime`）→ 两样都没有时才用本机存档最后改动的时间顶替（同步和恢复也会改它，所以它从不压过真的玩过）。当前版本 = 本机能启动的版本里最近玩的（没有能启动的，看本机有存档的，再看只在云端的），由 `GameView.current` / `CloudOnlyView.current` 给出。卡片用当前版本的封面和名字，点开就是它的页面；版本标记（`Marks`）里当前版本排第一并亮起（`.mark.current`，只在有几个版本时），悬停多两行：`当前：最近玩的版本`、`上次玩：…`。游戏页的版本切换里，最近玩的版本带 `最近玩` 标签。
  - **不备份**：Steam 装的游戏选了 `不备份`（`syncRule.ts` 的 `notBackedUp`：有 `store` 且 `autoSync` 关），条目和云端的历史都留着，但 Ludonimbus 现在什么都不保管，所以到处说 `不备份`，不说上次检查的「已同步」：卡片变淡（`.card.idle`，不是灰色）、色点旁写出 `不备份`、放在 `不备份` 那一节；列表里状态是 `不备份`、上次同步是 `—`、自动同步一列写 `不备份`。它不算待处理（游戏库的芯片、侧栏角标都不算），不进「和云端不一样」，`全部同步` 和分组的全部同步 / 备份跳过它，菜单里没有 `同步` 和 `备份`。游戏页状态是 `不备份`，头图右下写「不备份：Steam 云同步，Ludonimbus 不存历史」，主按钮是 `重新备份`（改回备份，历史还是原来的），旁边不再有起名的 `备份`：改回来之前 Ludonimbus 不碰这个游戏。从备份改成不备份的 Toast 带 `撤销`。掌机界面同样写 `不备份`。
  - 卡片底行的状态是图标 + 文字（`StatusDot`：`✓ 已同步`、`↑ 待上传`、`↓ … 有更新`、`⚠ 冲突`、`☁ 只在云端`，状态的颜色在图标上），不只是一个圆点；卡片窄时文字截短，悬停写全（几个版本时写是哪个版本的）。状态的图标只有一张表（`format.ts` 的 `statusInfo`，`kit.tsx` 的 `statusVisual` 和大屏幕的状态胶囊都用它）。卡片显示所有版本里最急的状态（冲突 → 本机存档不见了 → 出错 → 别的设备有更新，写成「DESKTOP 有更新」）。等上传的不算待处理。本机存档只是旧版本、没有任何警告时，卡片底行直接给一个小的 `同步` 按钮（`.card-act`）；其余要决定的事点开游戏页看对比。
  - **右键菜单**：卡片和列表行右键（或 `Shift+F10`）打开 `ContextMenu`；指针或键盘在卡片上时名字旁出现 `⋯`（`.card-more`），内容相同。第一行是这张卡片点一下会做的事（加粗）。`不再管理` 之前是 `更换封面…`（右侧 `Drawer` 里的 `ArtPicker`）、`加入 Steam…`（还不在 Steam 里、程序在时，对话框里的 `AddToSteam`），再之前是整理的一组：`收藏` / `取消收藏`、`收藏夹…`、`移到最前`（排序是 `自定义` 时）、`选择`（`useSaveActions().menu` 的 `organize`）。灰卡的菜单第一行是 `导入`（本机装了时）或 `添加到这台电脑`，最后一行是危险色的 `删除…`（见下面「删除云端已有的游戏」）。封面上不放任何东西。
  - **删除云端已有的游戏**（[`cloudtrash.rs`](../crates/core/src/cloudtrash.rs)）：只有灰卡能删（本机在管理的先 `不再管理`）。灰卡菜单的 `删除…` 或选择底栏的 `删除…`（选中的没有灰卡时变灰并说明；有本机的也照样只删灰卡，确认框里说几个不删）先 `Modal` 问一次（危险色）：所有版本的存档移到「设置 → 常规与同步 → 最近删除」，30 天内可放回；最近在别的设备上玩过的，多一行说那台设备再上传时它会回来。卡片记录上打 `del:<时间>` 标签（一张卡一个），每台设备的游戏库都不再列它（`Overview.deleted` 单独给「最近删除」）。Toast 可撤销。30 天后（每次刷新云端游戏列表时后台最多六小时看一次）或在「最近删除」里 `彻底删除`：删掉它文件夹里的所有文件和记录；删除之后又有设备上传过的（存档的 ULID 晚于删除时间）不删，放回游戏库。
  - **一次选多个**（`选择`）：页头的选择按钮、菜单里的 `选择`，或按住 `Ctrl` / `⌘` 点卡片进入。选的时候点卡片（或 `Enter` / `空格`）是选中它：名字前一个勾（`Tick`），封面缩一点并描一圈主色（`.card.picked`），卡片底行的一键按钮和 `⋯` 收起；列表行底色变蓝（`.tr.picked`）。下方吸底一条玻璃 `BulkBar`：`已选 N 个`、`全选` / `全不选`、`同步`、`备份…`（同一个起名框）、`收藏` / `取消收藏`（选中的都已收藏时是取消）、`收藏夹…`、危险色的 `删除…`（只删灰卡），`✕` 或 `Esc` 退出；做完一件事不退出，可以接着做。同步和备份只对本机在管理的版本（`localGames`，和分组的全部同步一样），选的全是只在云端的时候两个按钮变灰并说明。
  - 卡片是 `div[role=button]`（里面有按钮），`Enter` / `空格` 打开。正在检查、上传、同步的卡片在封面下方流过一条彩线（`.card-flow`，不占高度）。
  - 列表视图每行等高（56px）、不换行；窗口窄（`≤ 1180px`）隐藏本机和时长两列。灰色的行在「上次同步」一列写最近在哪台设备、什么时候玩的。最后一列是自动同步规则（`RuleTag`，来自 `syncRule.ts`；开关开着、但还不知道游戏程序（`byHand`）时写 `待选程序`，不写 `手动`，`手动` 只表示开关关着），程序或快捷方式要修时是黄色 `需要处理`。网格封面大小（小 / 中 / 大）持久化记住。
  - 检测到掌机而未按掌机设置时，顶部给一行可关闭的提示条（首次引导不再问）。
  - 第一次打开、总览还没读到时是骨架（`LibrarySkeleton`：标题和一屏封面占位），别的页面还是转圈。
- **存档转换（[`Convert.tsx`](../app/src/components/Convert.tsx) + [`convert.css`](../app/src/convert.css)）**：把一个游戏某个版本的存档用到另一个版本，最常见的是别的商店的、Switch 的存档转到 Steam 版。两个版本都不用加进游戏库：转完的 Steam 版照常由 Steam 云同步，要管理再在游戏库里添加。
  - 页头：标题旁 `?`、`N 个游戏可以转换`、搜索。
  - 列表：同一个游戏有两个以上存档能通用的版本、其中至少一个在本机的游戏（版本 = 游戏库里的版本，本机的或只在云端的，加上本机装着、没加入游戏库的 `OtherInstall`：Steam 装的、Xbox / Epic / GOG / EA… 装的；它们属于哪个游戏由后端按 `savelib::ids` 判断，`OtherInstall.family`；都不在库里的几个安装按 `group` 成一组；再加上 Switch 上每个使用者的存档 `PlayerSaves`，写 `Switch · 使用者`，代替游戏库里代表这台 Switch、自己没有存档的那一个，[`players.rs`](../crates/core/src/players.rs)；它们要问云端，4 秒还没回来就先列别的；从游戏页上某个使用者的标记点进来时一直等到有结果，免得先选中了别的版本）。每个版本带后端给的存档格式（`GameView` / `CloudOnlyView` / `OtherInstall` 的 `format`，[`savelib.rs`](../crates/core/src/savelib.rs) 的 `SaveFormat`：`kind` 是哪种安装的存档（`steam`、`xbox`、`emu:cemu`、`switch`…），`scope` 是存档格式，`rule` 是它遵循的跨平台规则）：
    - 只在云端的版本，`kind` 和本机某个版本一样（都是 Steam 的、都是 Cemu 的……），就是那个版本自己的存档，不算一个要转换的版本（用游戏库灰卡的 `导入` 或「从云端恢复」）。云端游戏的 `kind` 来自卡片的存档线，都说同一种时才有；1.0 之前的存档线没写时，模拟器、移植和 Switch 的游戏按它的定义算，PC 游戏不知道是哪个商店的。
    - 两个版本能转换 = `scope` 相同或者 `rule` 相同（`shareFormat`），而且存档不是同一份文件（`files` 不同，`sameFiles`）：`fits`。存档文件完全一样的版本（Switch 上传的和 Ryujinx、Eden 的：`savelib::files_of` 给它们同一个名字）不用转换，在游戏页「存档」里「用到这里」直接替换。和本机任何版本都转不了的版本不列（手动设成同一个游戏的 Wii U 版和 Switch 版）；一个游戏剩不到两个版本就不列这个游戏。
    - 每行：封面、名字、各版本的标记（不在本机的变淡）、`N 个版本`。版本的名字：模拟器的名字，Switch 上传的写 `Switch`（`variantLabel`：主机自己的存档写主机名，不写「游戏主机」）；本机的版本知道是哪个游戏平台装的（`installedBy`）时写那个平台：Ludonimbus 加入 Steam 的 Epic 游戏写 `Epic`，不写 `Steam`（`Steam` 只给 Steam 装的，和平台不明的 Steam 快捷方式）。
  - 点开一行：`从`（单选芯片：本机的版本是 `本机`，只在云端的写最新那份存档的时间，读到之前不能选（`api.newestToConvert`：正和别的版本一起同步的，是它们共用的那份进度，不是它以前自己的）；没加入的写 `未加入游戏库`）和 `到`（本机的版本和没加入的安装）。两行都列出全部版本（`到` 只列本机的）；在一行里点另一行选着的那个就对调方向，`从` 一行末尾还有一个 `对调` 图标按钮（`.cv-swap`）：两个版本都在本机时两个方向都能转（Xbox → Steam、Steam → Xbox）。选的一边和另一边转不了时（一个游戏里有几种格式），另一边换成能转的。默认到 = 没加入的 Steam 版，否则别的没加入的、库里的 Steam 游戏、本机任一版本；从 = 能转进它的版本里最近玩的。下面盾牌小字说明写入前留档在哪，一个蓝色 `转换…` 打开存档迁移屏（`MigrateDialog`，预选好从和到）。从游戏页的「同步」一行打开时（`into`、`other`）已经选好从哪个版本到哪个版本，转换完回到那个游戏页。格式不同的两个版本转换成功后，结果下面多一行（`.caption.next`，强调色 `link` 图标）说能在「同步」里打开了（`canSyncNow`）。
  - **自选两个版本**（列表第一行，`.cv-free`：合着时虚线框，左边 `sliders` 图标，一行副标题）：列表里没有的游戏（没被认成同一个游戏、不在游戏库里）也能转。展开后 `从` 和 `到` 各一个下拉（`VersionSelect`，`.cv-select-btn` + 浮层 `.cv-pop`：上面搜索，下面分 `本机` / `未加入游戏库` / `云端` 三组，每行平台标志、游戏名、版本名；方向键在搜索和行之间移动，`Esc` 或点外面关上，键盘回到按钮）。`从` 可以是任何版本（只在云端的读到最新那份存档才能转），`到` 是本机的版本；一边选了另一边选着的那个，另一边清空。`未加入游戏库` 一组除了 `OtherInstall`，还有展开时和「添加游戏」一样扫描到的游戏（`quickScan` 再加 Ludusavi 的，`mergeFound`）：知道存档位置、不在游戏库、不是 Steam 装的、不是整个模拟器（`Found.wholeEmulator`）的；扫描没完时列表底下一行转圈 `正在找这台电脑上的游戏…`。这样的版本交给迁移屏时是一个 `found:<扫描 id>` 的「没加入的安装」，请求里带扫描结果本身（`MigrationSource.found` / `MigrationRequest.targetFound`），后端用 `installs::found_entry` 在不落盘的配置里算出它的条目。盾牌小字：两个版本 `shareFormat` 不成立时换成黄色一句 `两个版本的存档格式不同，文件多半不能直接用`（`转换…` 照样能点：迁移屏会说哪些文件转不了，`noRule`）；`sameFiles` 时是 `info` 图标一句 `两个版本的存档是同一种文件，会直接替换`；扫描到的游戏格式不知道，照常写留档在哪。迁移屏两边存档是同一种文件时（`plan.same`）标题不写「跨平台」：`用到这里` / `发到另一个版本`。
  - 「最近的转换」：转进没加入游戏库的游戏时它原来的存档留在本机（[`keephere.rs`](../crates/core/src/keephere.rs)，`%APPDATA%\Ludonimbus\conversions\`，最近 20 次、30 天）；每行游戏名、`来自 X`、时间和 `撤销`（`Modal` 确认：转换之后玩出的进度会被换掉），撤销过的写 `已撤销`。
- **云端存档页（灰色卡片，[`CloudGameDetail.tsx`](../app/src/components/CloudGameDetail.tsx)）**：第一屏是「从云端恢复」面板（`.restore-panel`）：① 哪个平台的存档（云端有的平台，芯片）→ ② 恢复到本机的哪个游戏（单选：本机装着的 Steam 版（`otherInstalls` 里 `same`、`store` 是 `steam` 的，名字下面一行 Steam 标志；云端的存档是 Steam 的、或者没有别的匹配时默认选它）；本机找到的同名游戏，刚装好没运行过的也算；游戏库里存档通用的别的版本，比如 Switch 游戏的重编译版，反过来也是（`format.alike`，来自游戏的跨平台规则；标 `在游戏库里`，没有别的匹配时默认选它），按 `恢复` 就是打开两边的同步（[`cloudJoin.ts`](../app/src/cloudJoin.ts)，大屏幕用同一个），再打开它的游戏页，本机另有进度时在那里选；自己选的程序；只恢复存档：Switch 自己的存档没有这一项，什么都没找到时按钮是灰的，底行写要选什么程序）→ 一个蓝色 `恢复`（正在恢复时写走到哪一步）。`Steam 里的快捷方式…` 列出没加入游戏库的快捷方式，也有已经走 Ludonimbus、启动的就是这个游戏的那一个。底行盾牌小字说明不会覆盖本机已有的别的进度。选了 Steam 版时多一行 `怎么管理`：`备份` | `同步`（`steamUse` 的说法和「?」；Steam 说它没有 Steam 云时只有 `同步`），底行小字换成那一项的说明，按钮是 `加入并备份` / `加入并同步…`：都是先照 Steam 自己的游戏加进游戏库（`steamCloudAdd`，存档还是本机的，不从云端写），`同步` 再打开 `TakeOverDialog` 关掉这个游戏的 Steam 云；做完（或关掉那个框）打开它的游戏页。头图下面、面板上面是和游戏页一样的版本切换（`VersionSwitch`，见下面「版本切换」）。面板下方才是云端的游戏本体备份、`设备 ?` 一行（`CloudDevices`：哪些设备有它，胶囊和「同步一行」的一样、没有开关；右边 `关联其他版本…` 和 `拆成单独的游戏`）、游戏时间与存档列表。
- **成就与截图（[`MediaHub.tsx`](../app/src/components/MediaHub.tsx)）**：顶部汇总总时长、游戏数与成就完成度；下方分「成就墙」与「截图画廊（支持按游戏筛选与灯箱预览）」两页签。
- **设置页（双栏分页）**：采用左导航右内容的双栏布局（`.set-wrap`：左侧固定 212px 分类栏 `.set-nav`，右侧聚焦内容区 `.set-body`），分为 8 个独立分页：`云盘与网络`、`常规与同步`、`设备`、`Steam`、`掌机与 Switch`、`封面与成就`、`账号`、`关于`。`账号`（[`AccountsPanel`](../app/src/components/AccountsPanel.tsx)）：Xbox（只在构建时注入了 Microsoft 应用时出现；没登录是一句说明 + 蓝色 `登录 Xbox`，点了打开 Microsoft 页面、面板里显示要输入的代码（`复制`、`打开页面`、转圈的 `等你在网页上登录…` 和 `取消`）；登录后是玩家代号徽标、「玩过 N 个游戏，游戏库里有 M 个 · 多久以前」、`刷新`、`退出登录`（`Popconfirm`））、Epic Games（没登录时一句说明 + `登录 Epic Games`，点了打开 Epic 自己的登录窗口，面板里转圈 `在打开的窗口里登录 Epic…` 和 `取消`；登录后是名字徽标、「N 个游戏有游戏时间，游戏库里有 M 个 · 多久以前」、`刷新`、`退出登录`（`Popconfirm`）；不读成就）和 RetroAchievements 账号（从 `封面与成就` 挪过来）。`常规与同步` 里 Linux 上多一行 `玩的时候也备份`（开关 + 「?」，`backupWhilePlaying` 是 `null` 时不显示），最上面是 `暂停自动同步`（开关，暂停时游戏库顶部一行带 `继续同步`）和 `最近删除`（`查看…` 打开右侧 `Drawer` 里的 [`RecentlyDeleted`](../app/src/components/RecentlyDeleted.tsx)：先是 `删除的游戏`（从游戏库删掉的灰卡，同一个游戏的几个版本一行：删除了多久、几天后彻底删除，`放回游戏库` / `彻底删除`（危险色 `Modal`）；彻底删除时发现删除后又有设备上传过就放回并说明），再是 `删除的存档`（每个游戏 30 天内删除的存档，新的在前，`放回存档` / `彻底删除`（`Popconfirm`）））。`设备`（[`DevicesPanel`](../app/src/components/DevicesPanel.tsx)）：连接到同一个云盘的设备，本机在最前（`本机` 标签），每台写最近在线和同步几个游戏，旧版本的带黄色 `需要更新`（`?` 说明）；`⋯` 里 `改名`（任何一台，改的是云端的设备记录，本机的名字也在这里改）和 `移除设备`（别的设备，`Popconfirm`：只删它在云端的登记，存档和历史都在）。`关于` 里版本下面一行 `游戏规则`（`?` 说明）：`<日期> 的规则`、`检查更新`、`自动更新`（开关）。窄窗（`≤ 860px`）自动收敛为顶部横向可滚分类条。所有 `?scene=settings-*` 预览参数自动路由到对应分页。`Steam` 分页在 Steam 面板之后是「收藏夹」（`CollectionsPanel`，§3「收藏夹的设置」），再是「其他游戏平台」（`OtherPlatformsPanel`）：每个平台一行，名字在左，右边是 `PlatformPlaces`。从别处打开设置可以带一个元素的 id（`at`），页面读好后滚到那里（`去安装` 打开 Steam 插件那一块）。
- **游戏页（进度在最前）**：
  - 头图宽而矮（`width: 100%` + `aspect-ratio: 4 / 1`，200–320px，图上下各裁掉一点；一定要写宽度：高度到了上限时，没写宽度的头图会按比例变窄，宽窗口右边就空出一块；只有封面时模糊铺满、200px；没有图 132px），底部渐变到页面底色（theme.css `.hero-shade` 末端是 `--bg`），下面的版本行和操作栏也是 `--bg`，图和页面之间没有分界；左下标志或名称，右下说明**自动同步规则**（来自 `syncRule.ts`），细节在 `?`。
  - **版本切换**（`VersionSwitch`，[`SaveLibrary.tsx`](../app/src/components/SaveLibrary.tsx)；头图和操作栏之间的一行 `.vswitch`）：游戏库的一页只看一个游戏的一个版本，这一行在版本之间切换。开头小字 `版本 ?`，后面一个版本一个页签（`.vtab`，34px 高、8px 圆角：程序自己的图标 `source.logo` + 版本名；这台设备上没有它的图标时用一个不带品牌的图标：主机 / 模拟器和重编译 / 电脑，Steam 用应用自带的 Steam 标志，不自己画商店的标志）。亮着的（`.on`，强调色描边 + `--accent-soft` 底，`aria-current="page"`）是这一页的版本，下面的同步、存档、位置和 Steam 都是它的；点别的页签打开那个版本的页面。只在云端的版本后面带一朵云，本机没装的图标变灰（`.away`），`title` 写它在哪里、是不是最近玩的。本机装着还没加入游戏库的版本是虚线页签（`.vtab.add`，前面一个 `+`），点一下加入（`useVersions` 的 `fresh` / `add`）。游戏只有一个版本、也没有可加入的：这一行不显示。**这里不拿存档**：把一个版本的存档用到另一个版本在「存档转换」里（`?` 里写着），「存档」页签下面的别的来源也还能 `用这份存档`。排版参照 Material Design 3：选中用色调填充而不只靠描边，一项一个图标 + 一个词，8px 间距，一行里只有一个带字的主要按钮、其余是图标按钮（带 `title`）。
  - **进度**（[`Progress.tsx`](../app/src/components/Progress.tsx)）：只在要你决定时显示，对比的两张 `SaveCard`（`SaveCompare`）：两边都改过、本机少了部分存档、云端较新、别的版本有更新的进度，各带它的一个操作。没有要决定的：什么都不显示（这台设备的存档是哪一份，操作栏右边已经写了）。
  - 操作栏（玻璃，吸顶）：一个主按钮说明动作（`同步`；本机存档不见了或还没写过时是 `从云端恢复`；选了 `不备份` 的 Steam 游戏是 `重新备份`，把它改回备份，旁边没有起名的 `备份`；冲突时降级为次级禁用态避免喧宾夺主），`备份`（带字，起名对话框预填默认名）、打开存档文件夹（图标按钮），再是「更多」；右侧为状态胶囊（`Pill`、上次同步时间与设备、本机大小、总时长）。总时长是个按钮（`.stat-btn`，悬停还是分项），点开右边的 **游戏时间面板**（[`PlaytimePanel.tsx`](../app/src/components/PlaytimePanel.tsx)，`Drawer`）：大字总时间；`来源` 一行一个时钟（平台、标题的名字或编号（Steam 写 `应用 …`）、`账号` 或 `在 <设备>`、时间，`不算` / `算上`；手动算上的标 `手动算上`、按钮 `不再算`；不算的变淡、时间划掉、标 `不算`），最后一行 Ludonimbus 自己记的时段；`设备` 用 `Bars`；`漏算了？` 一排平台芯片（这台设备上能挑的：游戏自己的模拟器，否则 Steam / Epic / Xbox），选一个出搜索框和它记了时间的游戏（名字、编号、时间、`算上`），已经算上的不列。改动经 `playtime_exclude` / `playtime_link`，存在游戏的 `playtimeFix` 里，跟着云端卡片到别的设备（更新的那份为准）。
  - **Steam 卡片**（两张位置卡下面，和它们加起来一样宽，第三方游戏）：从上到下三行。标题行 `Steam 自动同步 ?` + 开关；一行说从 Steam 启动现在会怎样（带图标）；最下面一行 `.card-foot`，左边是事实框，右边是操作。事实框 `.card-rows`（`<dl>`，凹下去的一块，最宽 560px，一行一件：左边灰色的是什么、中间是值、行尾一个图标按钮）：库里有几个版本时 `加入的版本` + 这个版本的标志和名字（`PlatformMark`：Ryujinx、Epic、Xbox、重编译各自的图标，不只靠名字分），`Steam 里的名字` + 快捷方式该叫的名字（`SteamView.wanted`，游戏名，有别的版本时括号写版本），行尾铅笔 = `改名`（`ui.prompt`，改的是显示的名字，Steam 跟着改）；Steam 没开、它文件里的名字和该叫的不一样时一行警告 `Steam 里现在还叫「…」` + `改过来`。`.card-foot` 右边只有一个带字的按钮：正常时 `从 Steam 启动`，坏了时蓝色 `修复快捷方式`（重新经 Ludonimbus 启动、按程序找回换了 appid 的、Ludonimbus 建的丢了就重新建，名字也改回来）；其余收进行尾的 `⋯`（`更多 Steam 操作`，每项做什么在它的 `?` 里）：`修复快捷方式`（没坏时在这里）、`恢复时长`（Steam 少记了时长时）、`恢复成就`（关联了成就来源时：Steam 里第三方游戏的成就是插件按 Ludonimbus 的记录画的，Steam 自己不存；这里重新读一次来源，`achievementsApi.refresh`，插件 20 秒内按新的画）、`从 Steam 移除快捷方式`（Ludonimbus 建的，危险色）。这个版本不在 Steam 里、同一个游戏的另一个本机版本在时，先一行 `Steam 里加入的是另一个版本：` + 它的标志 + `打开那个版本`，再是加入的提示和按钮。改 Steam 的操作都走 `useSteamAction`：先照常试（Steam 插件能做的直接做），要关 Steam 时问一次。
  - **显示的名字和匹配用的名字**：游戏的 `name` 只是显示的（Ludonimbus 和 Steam 里），随时能改；第一次改名时原来的名字记成 `title`（`games::match_name`），认出其他版本（`name:` id）、找存档、配封面都按它，改名不会把它和其他版本拆开。设置里名字一栏的 `?` 写着它按哪个名字匹配。
  - 下方依次为问题 `Alert`（如有）→ **进度**（要你决定时，见上面）→ 「同步」一行（见下面「同步一行」）与撤销行 → **最常用的三张卡**（`.cards2`）：第一行 `存档位置` 和 `游戏位置` 并排，第二行 Steam 占满整行（`.cards2 > :nth-child(3)` 跨两列；≤ 1060px 三张排成一列）。Steam（商店装的是 `SteamGamePanel` 的三段选择；其他见上面「Steam 卡片」；没加入时一行是加入的好处，最下面蓝色 `加入 Steam…`，有几个版本时写成 `把 X 版加入 Steam…`，对话框标题也带版本）。**三张卡一种排版**：标题行（图标、名字、`?`，右边最多一个开关或原因）→ 内容 → 最下面一行左边是状态、右边是操作，只有一个带字的按钮，其余是图标按钮或 `⋯`。两张位置卡一样高：一张的路径折了行，另一张的操作那一行照样贴着卡片底边、和它对齐（`.place` 的 `align-content: space-between`）。`游戏位置`：和存档位置的一行同样的 `.place`（一行放得下时路径、状态、操作在同一行，路径占剩下的宽度；放不下时状态和操作折到路径下面）——路径（`PathLink`，点了在文件管理器里显示；找不到时不能点），`.place-foot` 左边 `✓ 正常`（`.place-note.ok`）或黄色 `找不到 ?`，右边放大镜图标按钮 `自动查找`（`IconButton`）和 `更换…`（没设置时 `选择程序…`）；Xbox 受保护的程序换成启动助手，没设置时 `PlatformFolders`；`自动查找` 找到后的确认框列出程序，模拟器游戏再列游戏文件，程序没变、只找到游戏文件时只列它 → 页签（存档、截图、成就、本机文件、设置）。
  - **存档位置卡片**（[`SavePlaces.tsx`](../app/src/components/SavePlaces.tsx)，数据来自 [`saveplaces.rs`](../crates/core/src/saveplaces.rs) 的 `save_folders`）：三张卡的第一张（左边，`游戏位置` 在它右边）。一个真实文件夹一行（`.place`，`游戏位置` 用同一种），不显示模板：路径是 `PathLink`（`.path-open`，右边 `folder-open` 图标，点了就在文件管理器里打开），后面（卡片窄时在下面一行）`.place-foot`：左边 `N 个文件 · 大小`（`.place-note`；不在了是黄色 `文件夹不在`，这时路径不能点），右边 `更换…`；超过 3 个折成 `另外 N 个`。只列有存档的、用户自己写的、和上次同步的存档该在的文件夹；规则和数据库的其他候选不列；整个都算存档的文件夹里面的位置并进它那一行。`更换…`（`pickFolder` → `changeSaveFolder`）不弹确认框：不移动、不删除文件，Toast 带 `撤销`；别的文件夹不动。新文件夹里有同名的存档、或还是空的，就当作同一份存档换了地方（记进 `folders_here`，云端的路径不变），否则按它自己的路径同步。原来文件夹里「排除」的，在新文件夹里照样排除。整个盘、「文档」这样的公共文件夹、整个游戏的文件夹不收，说明原因。用户换过、又有规则或数据库可依据时，下面一个 `换回自动找到的位置`。不能换的在标题右边写原因（`fixedBy`）：模拟器游戏、Xbox 应用的容器、正在和别的版本同步的。从这里打开过文件夹（包括操作栏和「更多」里的）以后，窗口回到前面时重新检查这个游戏一次。大屏幕的「游戏设置」是同样的内容，一行一个文件夹，按 A 用 `Browse` 另选。预览：`?scene=game-steam-settings`、`?scene=game-detail-missing`。
  - **存档放在这台设备的哪里**（[`placement.rs`](../crates/core/src/placement.rs)）：存档位置是每台设备自己的，云端的文件夹对应到这台设备的哪个文件夹记在 `GameEntry.folders_here`（不上传）。文件名对得上、或只有一个空着的存档位置（里面没有这个游戏的文件）时自动记下；都说不清时什么也不写，`GameView.unplaced` 带上那个文件夹，问题 `Alert` 里一条黄色 `云端有 N 个存档文件，不知道放在这台设备的哪里`（`folder` 图标），`?` 写它们在哪台设备的哪个路径、只对这台设备有效，按钮 `选择存档文件夹…`（`pickFolder` → `placeSavesHere` → 同步）。这时不再另显示同一件事的红色上次错误。大屏幕的游戏页是同样的一条 `.hh-banner.warn`，按钮自动获得焦点，打开大屏幕自己的文件浏览器（`Browse`）。预览：`?scene=game-detail-unplaced`、`?handheld&scene=handheld-unplaced`。
  - **联网自动同步**（[`sync/auto.rs`](../crates/core/src/sync/auto.rs)）：操作栏「更多」里一项 `联网自动同步`（带勾、`?` 说明；不能开时灰掉，`title` 和 `?` 都写原因 `savelib.autoBlocked`，开着的总能关）。开着时游戏库卡片名字旁一个 `.flag-auto` 同步小图标（强调色），页头规则是 `online`（`syncRule.ts`）。后台取回别的设备的存档时，窗口开着就 Toast「《X》已取回 Y 的存档」带 `撤销`（`api.undoReplace`），在托盘里就弹系统通知；冲突只弹通知，不写。窗口回到前面时调用 `api.wakeBackground()`，后台马上看一次。
  - **同步一行**（[`SyncRow.tsx`](../app/src/components/SyncRow.tsx) 的 `useGameSync` 和 `SyncRow`；哪些能同步、默认值和怎么切换在 [`versions.rs`](../crates/core/src/versions.rs) 开头）：这个游戏和哪些设备、哪些版本同步，就在这里看和开关。开头小字 `同步 ?`（`.gsync-label`，和上面的 `版本 ?` 一样），后面一个对象一个胶囊（`.gsync-chip`，32px 高）：本机、有同一个版本的别的设备、别的版本（程序的图标和名字 + 在哪台设备；几台时写 `N 台设备`；Switch 的写 `Switch · 使用者`）。
    - **连着的用线连起来**（`.mine`：强调色描边、`--accent-soft` 底，两个胶囊之间一条带端点的线）：它们同步同一份进度。没连着的是虚线框，没有线。本机关掉以后，还互相连着的别的设备之间是灰线（`.others`）。顺序是连着的、别的设备那一串、关着的、要先转换一次的、不能开的、还没同步过的；状态一变，胶囊滑到新位置（[`useFlip.ts`](../app/src/useFlip.ts)），新的线以同样的节奏从它这头画到左边那个（从左边那头画，半路上会压在那一个的开关上），切换中的线是跑动的虚线。
    - **能开关的，整个胶囊就是开关**（`role="switch"`，右边的小开关是 `.gsync-switch`）：本机（这台设备和不和别的设备同步；没有别的设备有这个版本、又没关着时没有开关），和每个别的版本。点了先按切换后的样子画，失败时退回去并说原因；成功不弹提示，两边进度不一样时照常让用户选。本机关着时别的版本的开关不能动（点了说 `先打开这台设备的同步`）。别的设备关掉了的只写 `已关`：那是它自己的开关，要在那台设备上打开。
    - **存档格式不同的版本**（规则里有转换：星露谷物语的 PC 版和 Switch 版、魔吉拉的假面的重编译版和 Project64）**默认关着，手动转换过一次才能打开**（2026-12-12 用户定）。没转换过时没有开关，写 `先转换一次`（`.gsync-tag.next`：强调色，前面一个 `transfer` 图标；悬停说要做什么），点了直接打开「存档转换」，已经选好从那个版本到这一页的版本（`versionMark`、`versionOfMark`），转换完回到这一页。转换过以后是普通的开关，名字后面一个小的 `transfer` 图标（`.gsync-converts`）表示每次同步要转换，悬停里多一句。转换过一次，所有设备上、这一对平台的版本都算（记在游戏卡上，[`converted.rs`](../crates/core/src/converted.rs)）。
    - **不能开的没有开关，后面一两个字说为什么**（`.gsync-tag`；悬停说清楚，点了用 Toast 说，带上能做的事）：`从 Xbox 版打开`（打开 Xbox 版的页面）、`不通用`、`Steam 云`（那个版本由 Steam 云管着，先改成「同步」）。还没同步过的写 `待同步`，装了没加入游戏库的写 `未加入`。
    - **默认**：同一个版本在各台设备之间开着（设置 `新游戏自动同步`）；规则确认存档通用的别的版本、别的平台，在后来的那个第一次同步时自己打开（设置 `跨版本、跨平台自动同步`）；别的商店的版本关着，可以打开；Xbox 版只从它自己的页面打开；存档格式不同的关着，先手动转换一次才能打开。已经各存各的不会自己连上。别的版本的开关是这个游戏的，不是这台设备的：在一台设备上打开，有这个版本的其他设备下次同步时跟着变。
    - Steam 商店的游戏没有交给 Ludonimbus 同步时（`不备份`、`备份`），开头是 Steam 图标和 `Steam 云同步`，线是灰的，本机没有开关。
    - 没有别的设备和版本时这一行不显示；云端连不上时显示上次看到的。**只说同步开着还是关着**，不用「共用进度」「单独存」「存档线」这些词。只和几台关掉了同步的设备互相同步（`只和 X 同步`）在「更多」里，有这样的设备时才有。
    - 这个版本在这台设备上的其他设置（`自动同步`、`联网自动同步`、`改存档位置…`、`拆成单独的游戏`，`useVersions`；Steam 商店游戏的三段选择在 Steam 卡片上）和 `关联其他版本…` 在操作栏的「更多」里。
    - 大屏幕：`游戏设置` 最上面是同样的开关，一行一个，左边一列圆点（开着的实心、连着的用竖线连起来），下面一行说明高亮的那一个。预览：`?scene=game-detail`（一台连着、一台关着）；游戏库里的 Celeste、旷野之息（Ryujinx）、星露谷物语（先转换一次，转换完能打开）、Slay the Spire 各是一种情况。
  - 「设置」页签放游戏本体和存档设置；Steam 快捷方式坏了或程序找不到时页面顶部一行 `Alert` 带按钮；最底部「不再管理」使用 `Popconfirm`（不是危险色：不删任何存档文件）。
  - 「存档位置」框里是游戏自己的列表（`GameView.ownSaves`），**写了就只用写的**：替换内置规则，也替换 Ludusavi 数据库的位置（`spec::effective`）。空着时的灰色提示写它代表什么（`defaultSaves`）：内置规则的位置，或 Ludusavi 数据库在这台电脑上的位置（`使用 Ludusavi 数据库里的位置：…`）。`{ludusavi}` 一行代表数据库的位置，留着它就两边都用；框是空的时候「添加文件夹…」和「查找存档…」勾选的会先加上这一行，所以「添加」不会变成替换。说明在 `?` 里（Ludusavi 游戏用 `savesHintLudusavi`）。「排除」对 Ludusavi 找到的文件同样有效；它和存档位置一样只管这台设备，`?` 里写明（`excludeHint`）。
- **存档行**：每一行都是同样的六列（`SavePlat` 总占一格，没记平台的旧存档也是，列不会错位）：`平台标志（24px，名字在悬停里）| 时间（备份是名字 + 时间，自动的后面是备注）| 设备 | 游戏时间（存这份时的总时长，后面是和这里的存档比多玩或少玩的 `PlayDelta`）| 比较（比这里的新多少）| 大小 | 主操作（恢复）· 星标 · 更多`。窗口窄时先压比较一列，大小和按钮不被挤到一起。星标：不是备份时问一个名字（预填「备份 N」）存成备份，是备份时取消。
- **存档页签的看法与批量**（[`Saves.tsx`](../app/src/components/Saves.tsx)）：这里的存档多于一份时画成分支树（只有这一种看法），上方一行（`.saves-bar`）右侧是树的 `?` 和 `选择`（只有本机的游戏有）。最新的 12 份（当前的那份更早时到它为止）先显示，更早的折在下面的 `更早的 N 份` 里。
  - 别的来源一组一组列在下面（`SaveSources.tsx`）。这个版本用不了的版本（`take` 是 `never`：存档格式不同、没有规则，比如手动设成同一个游戏的 Wii U 版）不列，页面顶上的版本切换里还看得到它。关掉了同步的设备在组头标 `同步已关`；这台设备关着时，还有一组 `其他设备的存档`。`用这份存档` 是换成这一份，只这一次（要一直一样，在「同步」一行打开）：同一张卡上存同样文件的线，和存档文件完全一样的别的版本（`take` 是 `copy`：Switch 上传的存档用到 Ryujinx、Eden），都是 `Modal` 问一次就直接写（别的版本走 `migrationRun`，和恢复一样先留档），Toast 带 `撤销`；其余的别的版本（`convert`）打开迁移屏；真的要转换的（`xbox`、`rule`）组头带 `需要转换`，只是放在别的文件夹的（`files`）不带（`convertedHow`）。
  - **分支树**（[`SaveTree.tsx`](../app/src/components/SaveTree.tsx)）：这条线上的全部存档按时间从新到旧，每份画在它接着玩的那一份（`parent`）下面，像 `git log --graph`：一条分支一个车道（14px，五种颜色循环，`--lane`），某份存档有几份接着玩的，就从它分出几条（悬停圆点说「从这里分出 N 条」）；接着玩的那份已被保留规则清理的，圆点下一小段虚线。圆点：当前的（这里的存档就是它）是大一号的绿点带光圈，备份是琥珀色菱形，替换前保留的是空心，其余是车道色。行是上面的存档行（同样的列、按钮和菜单），每行第一行固定 44px，圆点在它中间（`NODE_Y`）；行之间的 6px 由线补上（`.tree-cell` 上下各伸 3px）。`?` 说明分支从哪来。
  - **一次选多份**：点 `选择` 后行变成选择（行首一个勾，点整行选中）；吸底 `BulkBar`：`已选 N 个`、`全选`（显示着的那些，展开了更早的就包括它们）、`转为备份` / `取消备份`、`删除`（危险色，先 `Modal` 问一次：进「最近删除」，30 天内可放回）。后端一次打开存档线做完（`delete_snapshots`、`keep_snapshots`）；最新的一份和备份不删，结果 Toast 两行：做了几份、几份没做以及原因。
- **添加游戏**（[`AddGame.tsx`](../app/src/components/AddGame.tsx)，从游戏库的主按钮打开）：选哪些游戏交给 Ludonimbus 管理存档；加进来的出现在游戏库里。按三类游戏分三个页签，每类在添加时给出最常用的设置：`平台游戏`（游戏平台装的）、`模拟器游戏`、`其他游戏`。云端已有的存档不在这里加：它们是游戏库里的灰色卡片。
  - **游戏平台**（[`Platforms.tsx`](../app/src/components/Platforms.tsx)）：上面一排是 `stores::PLATFORMS` 的全部平台（`.ag-chip`），找到的带游戏数，没找到的是虚线框（`.ag-chip.missing`）、没有数字。找到 = 有它的程序、有为它选的文件夹，或者扫描找到它装的游戏（Steam：`overview.steamFound`）。
  - 找到的平台：标志、名字、`N 个游戏`、`N 个已添加`（`Stat`）；右侧有已添加的游戏时一个链接 `在游戏库查看`（打开游戏库并按这个平台筛选），非 Steam 平台还有 `全部添加（N）`（N ≥ 2，只加知道存档位置的）。Steam 下面是 `SteamBulkBar`（全部备份 = 一键全部加入并备份、新装的 Steam 游戏自动备份、`⋯` 备份中的全部改成同步）。再下面一行折起来的 `位置`（`.pf-where`，没有游戏时展开：Steam 是和设置同一个 `SteamRootField`，其他是 `PlatformPlaces`），然后是游戏列表。
  - 游戏列表（`.ag-list` + `.ag-row-game`，行高 58px，`flex: none`，可滚动时不会被压扁）：勾选框、图标、名字、本机存档（Steam 自己的游戏是 Steam 云状态）、操作。还没加的在前，已加的在后（变淡，写它的状态 `已添加` / `备份` / `同步` / `不备份`，旁边 `查看` 打开游戏页）。还没加、存档位置知道的：可勾选，行尾 `添加` 一键加（一键加一个之后接着是「添加之后」那一页）；不知道的：不能勾选，行尾 `找存档位置…`（对话框里的 `SaveFinder`）。Steam 自己的游戏要加的时候才知道：一键加一个、没有规则知道它的存档时直接打开 `SaveFinder`，一起加或 `全部备份` 时用一条提示说有几个；之后那几行也变成 `还不知道存档位置` + `找存档位置…`。超过 8 个时有按名字筛选；能勾选的超过 1 个时有 `全选`。
  - 勾选了游戏时底部吸附一条（`.scan-foot`）：`已选 N 个游戏`、加入时的设置、蓝色 `添加 N 个`。设置：Steam 是 `添加为 备份 | 同步`（默认备份；选同步时先按备份加入，再对 Steam 云在管的游戏打开 `TakeOverAllDialog`，没有 Steam 云的游戏加入后本来就是同步）；其他平台在有能加入 Steam 的游戏时是 `同时加入 Steam`（勾上后加完接着打开 `AddToSteam`）。加完的行马上变成已添加，游戏库随之重读。
  - 没找到的平台：`没找到 X` + `?`，下面 `自动扫描`（蓝色）和 `手动选择…`。`自动扫描` 看每个盘上这个平台常用的文件夹（`stores::find_dirs`），找到它的记录里没有的游戏就把文件夹记进 `platform_dirs`；`手动选择…` 选它装游戏的文件夹（或一个游戏自己的文件夹），里面既没有它的程序也没有它装的游戏时拒绝。认游戏文件夹靠平台留下的东西：Epic `.egstore`、GOG `goggame-*.info`、EA `__Installer`、Amazon `fuel.json`、Battle.net `.build.info`、Xbox `Content\MicrosoftGame.config`；Ubisoft、Rockstar 没有记号，选给它们的文件夹里每个有游戏程序（不是平台自己的程序）的子文件夹算一个。选了或找到文件夹后快速扫描重读，列表里马上出现那里的游戏（读的时候头部转圈）。
  - `PlatformPlaces`：程序所在文件夹一行（`drive` 图标，Epic 去掉 `Portal\Binaries\Win64`）、平台自己的记录和设置里装游戏的文件夹各一行（`library` 图标，`PlatformView.libraries`：Epic 的默认安装文件夹和装过的游戏所在的文件夹（2025 年起按用户安装的 Epic 读 `%LOCALAPPDATA%\com.epicgames.eglv2`），Xbox 应用的 `XboxGames`……；自己找到的，没有 `✕`）、每个选过的文件夹一行（`folder` 图标，`✕` 不再读取，Toast 可撤销），都带打开文件夹的图标按钮；折起来的 `位置` 那一行先写装游戏的文件夹，没有时写程序的文件夹；下面 `自动扫描` / `再选一个文件夹…`。平台列表在 `usePlatforms()` 里读一次，改动后 `reloadPlatforms()` 让所有地方跟着刷新。
  - **模拟器游戏**（`EmulatorGames`，[`AddManual.tsx`](../app/src/components/AddManual.tsx)）：先选模拟器（本机的，带它自己的图标：程序从 Steam 快捷方式、游戏库、RecompLauncher、安装记录、各盘的游戏文件夹、Windows 记得运行过的程序（[`ranprograms.rs`](../crates/core/src/ranprograms.rs)，桌面上的便携版靠它）里找，程序不在了用上次认出的图标；`选择文件夹…` 选模拟器所在的文件夹、`浏览…` 选它的程序，便携版也行）。认出程序后（`emulator_probe`，[`emulibrary.rs`](../crates/core/src/emulibrary.rs)）列出它知道的全部游戏：头部是模拟器、`便携版` 小标、程序和存档位置两行 `Place`；下面先是 `有存档的游戏`，再是 `还没有存档的游戏`（从模拟器自己设置的游戏文件夹、RecompLauncher 的 ROM 里找到，旁边 `?`）。每行名字、ID、`有存档` / `还没有存档`、游戏文件名；已在游戏库的写 `已添加`，经同一主机的另一个模拟器同步的写 `经 Ryujinx 同步`，都不能勾。勾了两个以上、里面有游戏文件的，底部多一个 `同时加入 Steam`；旁边 `整个模拟器一起备份`。只能整体备份的模拟器（记忆卡）只有这一项。程序没找到的模拟器（只有存档）照旧列有存档的游戏，每个可以配上游戏文件。在「其他游戏」里选到模拟器程序时跳到这里，直接是它的游戏。
  - **其他游戏**：上面一行手动添加的按钮（`.ag-hand`）：`选择程序或游戏文件…`、`选择游戏文件夹…`（点了直接打开选择框，没选就回来）、`只有存档…`、`扫描文件夹…`，旁边 `?`；下面一行链接说平台装的游戏、模拟器里的游戏在另外两个页签（`.ag-elsewhere`）。列表是快速扫描、Ludusavi 和扫描过的文件夹里不是平台装的、也不是模拟器游戏的那些：可以直接添加的、需要找存档位置的、Steam 云在同步的、存档在注册表里的、只找到存档的、已经添加的。
  - **添加之后**（[`NewGameSetup.tsx`](../app/src/components/NewGameSetup.tsx)）：添加了一个游戏（一键 `添加`、找存档后添加、手动添加、模拟器里只勾一个）后，对话框里接着显示它：封面缩略图、`✓ 已添加`、名字和 `GameTag`；下面一张表（`.ngs-steps`），每行一个状态圆点（绿勾 = 好了，蓝色箭头 = 建议做）、说明和最多一个按钮：`存档`（怎么知道的：内置规则 / Ludusavi 数据库 / 你选的位置，和本机存档大小）、`云端存档`（存档位置知道时才有：云端还没有 → 会自动上传；和云端一样；云端有、本机没有或本机的旧 → 蓝色 `取回`；两边都有新进度 → `对比`（`?` 说明），打开游戏页看并排的两张卡片；后面跟着云端那份是哪台设备、什么时候存的）、`Steam`（已加入，或 `加入 Steam…`，在这里打开 `AddToSteam`）、`封面`（已配好，或还在后台自动找；`更换…` / `选择…` 在这里打开 `ArtPicker`）。底部 `继续添加`（回到原来的页签和平台，列表没动）和蓝色 `完成`（关掉对话框，打开游戏页）。勾选几个一起添加时没有这一页，还是上方的「还不在 Steam 里」提示。
  - **找存档位置**（`SaveFinder`）：Ludusavi 数据库（按 Steam 应用 ID、名字，名字只比字母和数字、罗马数字当数字、别名也算：`AlanWake2` 对上 `Alan Wake II`）、游戏引擎和 Steam 的约定（Steam 同步过的文件夹、开发商在 Steam 里设定的云存档文件夹）、同名文件夹给出建议。两份结果都到了以后，很可能的那个先勾上（本机有存档的 Ludusavi 条目 → 有存档的很可能的文件夹 → 按名字找到的 Ludusavi 条目 → 还没玩过时引擎约定的文件夹），确认后点 `添加`；什么都没找到时是一行黄色 `Alert`，`?` 里说还能怎么找（玩一下再找、自己选文件夹、PCGamingWiki、换个名字搜）。Epic 游戏没有 Ludusavi 条目时用 Epic 自己的云存档文件夹（目录缓存里的 `CloudSaveFolder`）。
  - Steam 游戏的完整列表（一行一个、有 Steam 云排在前、三段 `SteamUseControl`，上面是 `SteamBulkBar`）也在「设置 → Steam → Steam 游戏 → 选择…」里。
- **更换封面**（[`ArtPicker.tsx`](../app/src/components/ArtPicker.tsx)，右侧 `Drawer`）：搜索框旁的 `?` 说明游戏名可以用中文、在这里用英文名搜。用了 SteamGridDB 上某个游戏的图之后，记住这个游戏（`GameEntry.art_game`：它在 SteamGridDB 的 id 和名字）：下次打开直接按它的名字搜并选中它，搜索框下一行小字「已记住：按「…」找图片」；自动配图（[`autoart.rs`](../crates/core/src/autoart.rs)）也从它取，换了游戏就马上把还缺的几种图补上。Steam 里显示的仍是游戏自己的名字。按名字搜不到时把连写的名字拆开再搜（`AlanWake2` → `Alan Wake 2`），自动配图还会用 Ludusavi 里的名字搜。页签上的勾表示这种图现在有一张（自动配的、你选的都算），关掉再打开也在；SteamGridDB 的搜索结果和图片列表在应用运行期间记住，再打开不再转圈。选一张图立即生效：图片先存进 Ludonimbus，放进 Steam 在后台做（`art-steam` 事件），这期间这一页下方一行 `正在放进 Steam…`；Steam 插件 8 秒不回就改写 Steam 的文件，失败一次后十分钟内不再等插件。
- **首次引导**：欢迎 → 连接云盘 → 选游戏并确认存档 → 第一份备份 / 取回 → 连接游戏平台账号（`XboxAccount`、`EpicAccount`，和「设置 → 账号」是同一个面板；可跳过）→ 设置这台设备（找到 Steam、Ludonimbus 还不在 Steam 里（或它的快捷方式打开的是旧的下载）时，或在 Linux 上才有；和大屏幕引导的 `设置这台设备` 同样的几件事，一行一个 `.ob-device-row`：图标、名字和一句说明、右边徽章或小按钮——从 Steam 游戏库打开 Ludonimbus（只有徽章，加入是这一步的蓝色主按钮 `加到 Steam 并继续`，经 `withSteamClosed`，加好后直接到完成；已经在 Steam 里时主按钮是 `下一步`）、Decky 插件、后台服务）→ 完成。取回那一步勾好就开始，一行一个游戏和它的 `ImportState`（和库页的导入同一个），没完成的「?」写着原因；还没走完时按钮是 `在后台继续`，走完是 `下一步`。选游戏那一步的「Steam 游戏的存档也备份一份」默认不勾：Steam 的游戏只在你勾上、或者在「添加游戏」里选了时才加进来。流程型界面，点旁边不关，按 `Esc` 仅在无上层浮层时关闭，关闭后恢复焦点。
- **启动前提示（`--prompt`）**：桌面端为居中独立窗（约 `940×480`），掌机/大屏幕自动全屏，复用同一套双卡对比组件。
- **掌机界面（`.hh`）**：复用同一套 `kit.tsx` 组件并放大字号（16–19px，卡片时间 32px），由 [`app/src/handheld/nav.tsx`](../app/src/handheld/nav.tsx) 提供空间导航（`data-nav`、`data-current`）和 Xbox / PlayStation / Nintendo 键标自适应。

---

## 4. 公共组件与浮层体系（Shared Components & Overlays）

### 4.1 事实组件与基础控件

| 组件 | 代码位置 | 职责与强制约定 |
|---|---|---|
| `StatusPill` / `Pill` / `statusVisual` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | **同步状态的唯一数据源**：状态色、语义图标与文案由 `statusVisual(status)`（结合 [`format.ts`](../app/src/format.ts)）统一决定 |
| `SaveCard` / `SaveCompare` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | 存档对比与冲突决策舞台：带 `role="cloud" \| "local"` 来源标识、大号等宽时间、设备、时长差、文件大小、方向连接器（单向取回用蓝箭头，双向冲突用琥珀分歧标）与盾牌承诺小字；冲突时两卡等权、均不为蓝色主按钮。名字只说在哪里的卡（`云端`、`本机`，`byPlace`），两份存档又来自不同版本时，设备前面写出各是哪个版本（`Switch`、`Ryujinx`）：互相同步的版本共用一份历史，同一台设备上的两个模拟器只写设备名分不出来 |
| `PlatformMark` / `DeviceChip` / `When` / `Delta` / `PlayDelta` / `Stat` / `ConvertChip` / `SourceHead` / `Bars` / `Meter` | [`app/src/components/kit.tsx`](../app/src/components/kit.tsx) | 全端与掌机模式共用的原子事实组件；`DeviceChip` 根据硬件 `kind` 显示对应设备图标，本机用强调色，`title` 可以换掉悬停时默认的设备名 |
| `useGameSync` / `SyncRow` / `SyncMark` | [`app/src/components/SyncRow.tsx`](../app/src/components/SyncRow.tsx) | **谁和谁同步的唯一来源**（§3「同步一行」）：一个游戏的每个设备、每个版本连没连着、能不能开关、为什么不能；游戏页和大屏幕的游戏设置都用它 |
| `SteamUseControl` / `SteamBulkBar` | [`app/src/components/SteamGames.tsx`](../app/src/components/SteamGames.tsx) | Steam 游戏三段选择（`不备份 \| 备份 \| 同步`），三态分色区分（中性灰 / 翡翠绿 / 天青蓝），在添加游戏、设置与游戏页复用；`SteamBulkBar` 是对全部 Steam 游戏做的事（全部备份、新装自动备份、全部改成同步），在「添加游戏」的 Steam 页和设置的 Steam 列表上 |
| `usePlatforms` / `PlatformLogo` / `PlatformTag` / `PlatformPlaces` / `SteamRootField` | [`app/src/components/Platforms.tsx`](../app/src/components/Platforms.tsx) | 游戏平台的唯一来源：平台列表（名字、程序、选过的文件夹）、平台标志、平台在哪里和怎么找到它；添加游戏、游戏库的平台筛选和设置共用 |
| `Button` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 同步 `busyRef` 锁防止异步操作重复提交，自动展示行内 spinner 与 `busyText`，禁用态设 `aria-busy`，自动通知所在 `Modal`/`Drawer` 锁定关闭 |
| `Icon` / `IconButton` / `Toggle` / `Badge` / `Spinner` / `Skeleton` / `ProgressBar` / `Empty` / `PathField` / `PathLink` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 基础控件；`Toggle` 旁边没有字说明它开关什么时（一列开关）给它 `label`；`IconButton` 是只有图标的按钮（`title` 就是它的名字，异步操作期间转圈、不能再点）：一行里带字按钮旁边的次要操作用它；列表加载优先用 `Skeleton`（`row`/`card`/`line`，游戏库的封面是 `cover`；微光扫几次即停，不常驻耗电） |
| `Menu` / `ContextMenu` / `menuAt` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 同一套菜单行（`MenuItem`，`primary` 加粗第一行）。`ContextMenu` 开在指针处（键盘打开时开在元素旁），关闭后焦点回到原元素 |
| `useCollections` / `CollectionsMenu` / `CollectionsPanel` / `CollectionsDialog` | [`app/src/components/Collections.tsx`](../app/src/components/Collections.tsx) | **收藏夹的唯一来源**（§3「收藏夹的设置」）：有哪些、显示在哪里、改名、新建、删除，刚改的先显示；筛选条、设置、卡片的 `收藏夹…` 和大屏幕都用它 |
| `BulkBar` / `Tick` | [`app/src/components/ui.tsx`](../app/src/components/ui.tsx) | 一次选多个：`BulkBar` 是吸底玻璃操作栏（数量、全选/全不选、动作按钮、`✕`），在层叠栈上，`Esc` 退出，`busy` 时不退；靠左放，右下的 Toast 不挡它。`Tick` 是行或卡片名字前的勾（不是表单控件，点的是整行） |
| `useSaveActions` / `cardAction` / `plainlyOlder` | [`app/src/components/saveActions.tsx`](../app/src/components/saveActions.tsx) | **存档操作的唯一定义**（§4.5）：右键菜单、卡片 `⋯`、游戏页「更多」都调它 |
| `ActivityBar` / `ActivityLine` | [`app/src/components/Activity.tsx`](../app/src/components/Activity.tsx) | 进行中的事怎么显示（§4.4），数据来自 [`activity.ts`](../app/src/activity.ts) |
| `CloudImportDialog` / `ImportState` / `ImportLine` | [`app/src/components/CloudFound.tsx`](../app/src/components/CloudFound.tsx) | 从云端导入：勾选、每个游戏走到哪一步和结果（§3「本机也装了的灰卡」），数据来自 [`importRun.ts`](../app/src/importRun.ts)；库页、首次引导、云端存档页、大屏幕同一份 |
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

### 4.5 存档操作（一处定义）

词汇和行为都只在 [`saveActions.tsx`](../app/src/components/saveActions.tsx) 定义一次，界面上任何地方出现同一个词，做的是同一件事。

| 词 | 做什么 | 确认方式 |
|---|---|---|
| **同步** | 上传本机改过的；别的设备有更新、且本机存档只是旧版本、没有任何警告时，直接换成云端的（被换掉的先留一份，可撤销）。要选择的情况（两边都改过、带警告的写入）改为打开游戏页看对比 | 不问；结果用 Toast |
| **从云端恢复** | 灰色卡片 → 选平台、选本机的游戏 → 把云端存档写到它放存档的地方；本机存档不见了（全部或一部分）时游戏页主按钮也叫这个 | 面板本身就是确认 |
| **恢复** | 把历史里的某一个存档变成本机当前的 | `Modal`（会覆盖本机存档） |
| **备份** | 一个起了名字、永久保留的存档；起名框预填「备份 N」。给自动存档点星 = 转为备份 | `ui.prompt` |
| **跨平台** | 同一个游戏的存档给另一个平台的版本用（含转换与冲突处理） | `Modal`（`Migrate.tsx`） |
| **不再管理** | Ludonimbus 不再管这个游戏在本机的存档。**不删磁盘上的任何存档文件**，云端的都保留，卡片变灰，随时可以从云端恢复 | `Popconfirm`，文案必须说明存档不会消失 |

- 不再使用的词：取回、上传（作为按钮）、立即同步、设为当前、保留、发到…、存档迁移、从本机移除、已通关、已归档。
- `cardAction(game, check)` 决定卡片上那一个按钮；`plainlyOlder(game, check)` 判断能不能一键同步（状态为云端有更新 / 本机存档不见了 / 可恢复，没有警告，`seenOf(check)` 存在，游戏没在运行）。
- 自动上传在 [`App.tsx`](../app/src/App.tsx)：窗口可见、云盘可用、没暂停时，状态为「本机有改动 / 还没上传」且开着自动同步的游戏逐个上传；同一份本机内容只试一次（按 `状态:本机哈希` 记），文档截图场景里不跑。

---

## 5. 冲突决策与异步安全（Feedback & Flows）

- **冲突页与批量差异弹窗**：
  - 游戏页冲突（[`Progress.tsx`](../app/src/components/Progress.tsx)）与启动前冲突窗（[`Prompt.tsx`](../app/src/handheld/Prompt.tsx)）使用等权双卡对比，两端均为次级按钮并标明来源/目标方向与盾牌保护说明。
  - 批量差异弹窗（[`SyncPolicy.tsx`](../app/src/components/SyncPolicy.tsx) `DifferDialog`）区分单向「云端有更新」（主按钮一键「同步」）与双向「两边都改过」（中性「查看对比」跳转双卡页，避免盲目覆盖；快速操作收在「更多」菜单）。
  - 所有覆盖写入均携带 `seenOf(check)` 快照绑定；若云端或本机中途变动，后端拒绝写入并重新比较。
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

1. **静态构建与 Rust 检查**：`npm --prefix app run build`、`cargo fmt --all -- --check`、`cargo test --workspace --exclude ludonimbus-app`、`cargo clippy --workspace --all-targets -- -D warnings`。
2. **多场景与双语截图检查**：运行 `./scripts/docs-screenshots.ps1`（覆盖 `library-grid`、`library-list`、`game-detail-conflict`、`library-differ`、`migrate`、`art-picker`、`add-game-platforms`、`settings`、`guide-welcome`、`prompt-conflict`、`handheld-game` 等场景；收藏夹另有 `library-collections`、`settings-collections`、`handheld-collections`，并检查 `?lang=en`、`980×620` 窄窗与系统「减少动态效果」）。
3. **键盘、浮层与焦点检查**：确认 `Tab` 可遍历侧栏、筛选条、卡片与弹窗；弹窗打开后焦点被限制在内、`dismiss` 与 `busy` 锁定符合预期、`Esc` 仅关最顶层浮层且关闭后焦点回到触发按钮。
4. **隐藏/重开性能复测**：使用相同隔离数据集与 release 构建比较窗口打开空闲、隐藏到托盘稳定后、重新打开窗口三个阶段的桌面进程与 WebView2 内存/空闲 CPU 及重开耗时。
