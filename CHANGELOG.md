# 更新日志 / Changelog

每个版本的说明会原样显示在 GitHub Release 页面和应用内的更新提示里。每一节都必须同时包含 `### 中文` 和 `### English`，CI 每次都会检查。最上面一节是还没发布的下一个版本，随改动一点点写满。发版流程见 [docs/release-process.md](docs/release-process.md)。

Each section is shown as-is on the GitHub Release page and in the in-app update prompt. Every section must contain both `### 中文` and `### English`; CI checks this every time. The top section is the next, unreleased version and fills up as changes land. See [docs/release-process.md](docs/release-process.md).

## 1.0.0

### 中文

Ludonimbus 现在是你的个人云端游戏数据中心：存档、游戏时间、成就和截图都在你自己的云盘里。存档总是自动上传；从 Steam 启动的游戏在启动前自动同步到最新进度；其他平台、其他版本、模拟器之间什么时候换存档，由你决定。

存档和同步

- 新增：同一个游戏的几个版本（Steam、Xbox 应用、GOG、模拟器、Switch）显示成一张卡，各自保存自己的进度。另一个版本有更新的进度时，游戏页有一行提示，从 Steam 启动前也会问（不会拖慢启动）：用那边的进度、继续用这里的，或者以后自动接上。存档通用的两个版本，也可以在版本条菜单里选「和 X 版共用进度」。
- 改进：不经 Steam 启动的游戏（直接打开、模拟器、Xbox 应用），后台同步只上传，不再自动写进本机（你打开了「联网自动同步」的游戏例外）。云端有更新时显示「云端有更新」，应用在托盘里时弹系统通知（设置里可关），在游戏页按「同步」。启动应用时游戏库提示「N 个游戏和云端不一样」，可以同步、用本机的，或者让这台设备单独存。
- 新增：游戏库顶部的「全部同步」：先上传每个游戏在本机的新存档，再列出要你决定的游戏。
- 改进：只有同一个版本（同一家商店、同一个模拟器）在几台设备之间自动共用存档。
- 新增：Steam 商店装的游戏在「添加游戏 → 平台游戏 → Steam」里一行一个（用 Steam 自己的图标，有 Steam 云的排在前面），选「不备份」「备份」或「同步」。备份：Steam 云照常同步，Ludonimbus 多留一份带历史的备份，从不写入；同步：交给 Ludonimbus，几台设备之间自动接上。可以全部备份，新装的 Steam 游戏也可以自动备份；设置和游戏页用同一个选择。装了 Steam 插件时，改成同步只要确认一次：插件在 Steam 里关掉这个游戏的云存档、改好启动选项，不用重启 Steam；改回来时重新打开。Steam 游戏页和 Decky 面板里备份中的游戏可以直接改成同步。Steam 插件没回应时会说明原因（没有插件连着、Steam 登录的是别的账号、插件太旧等）。选了「不备份」的游戏在游戏库、列表和游戏页都写「不备份」，不再显示上次的「已同步」；云端的历史还在，在游戏页按「重新备份」就能改回来。
- 新增：在 Ludonimbus 里换的封面、横版封面、背景大图、Logo 和图标也会用到 Steam 里，非 Steam 游戏的快捷方式和 Steam 自己的游戏都可以；装了 Steam 插件时马上显示，否则 Steam 重启后显示。替换前 Steam 原来的图片会留一份，可以在「更换封面」里恢复。
- 新增：你选的封面、背景、Logo 和图标会跟着你到其他设备并自动用上，Steam 里的游戏也会换上；以最新的一次选择为准，在 Steam 里换的图也算，随时可以「改回自动」。新加的游戏自动配好封面和背景：Steam 的游戏用 Steam 自己的图片，其余的填了 SteamGridDB API Key 时取最受欢迎的；更换封面时先显示正在用的那张，SteamGridDB 的图按受欢迎程度排。
- 改进：选择用哪份存档时，只用你看到的那份：选的时候另一台设备刚上传、或这里的存档变了，什么都不写，重新比较后再让你选。「同步」没写进来时会说原因（比如 Steam 云在管这个游戏）；「当前」只标内容和这里一样的那份；「恢复」会说清楚其他设备也会拿到它；冲突的两张卡片分量一样。
- 新增：独立存档。一台设备可以存自己的进度，不和其他设备共用；别的设备可以跟随它。
- 新增：「跨平台」：把存档用到同一个游戏的另一个版本（Steam、Xbox 应用、GOG、模拟器……）。先列出每个文件放到哪里、为什么这样对应；游戏或 Xbox 应用还开着时写出名字，关掉后就能继续；写入前先把目标现在的存档留在云端，可以撤销；没用过去的写明原因。虚幻引擎游戏的 Steam 版和 Xbox 版存档名字不一样时，按存档里记的类型对上；Xbox 应用（Game Pass）版的规则来自 XGP-save-extractor 和 XgpSaveTools。写入 Xbox 版是实验性的，只在你自己选择时才写；默认只替换已有的存档位，它还没有的存档位要你另外点「建新的存档位」才会按游戏的规则新建（同样是实验性的，写前留一份、写后读回核对、可以撤销）。
- 新增：本机装着、还没加入的同一个游戏的版本（比如交给 Steam 云管的 Steam 版）出现在游戏页的版本条上，点一下就加入；「跨平台…」和「关联其他版本…」里也能直接选它。在 Xbox 应用里玩完，可以把存档跨平台发到 Steam 版接着玩。
- 新增：「存档转换」页：在同一个游戏的两个版本之间转换存档，两个都不用加进游戏库，比如把 Xbox 应用、Epic、GOG 或 Switch 上的存档转到 Steam 版，之后照常由 Steam 云同步。本机装着的版本、游戏库里的、云端的都能选；只列存档能通用的版本（格式相同，或者有转换规则），云端那份就是本机某个版本自己的存档（同一个商店、同一个模拟器）时不算；存档文件完全一样的版本（Switch 上传的和 Ryujinx、Eden 的）不用转换，在游戏页「存档」里「用到这里」问一次就直接替换。列表里没有的游戏，用「自选两个版本」任选来源和目标，没加入游戏库的游戏和「添加游戏」一样扫描这台电脑找。版本名写安装它的平台：Ludonimbus 加入 Steam 的 Epic 游戏写 Epic，不写 Steam。写入前先留一份目标现在的存档（没加入游戏库的留在这台电脑上），在「最近的转换」里可以撤销。游戏页的「跨平台…」也打开这一页。
- 新增：Switch 游戏的存档可以在 Switch、Ryujinx 和 Eden 之间跨平台互相使用。规则列表里的游戏（比如星露谷物语），Switch 版和 PC 版的存档也能互相使用，用过去时自动转换（星露谷物语 Switch 版的农场存档是压缩的），两边的存档各自照原样保存；另一个平台用更新版本的游戏存的档会先提醒。
- 新增：6 个 Switch 游戏的重编译版和 Switch、Ryujinx、Eden 共用存档：怪物猎人 XX（MHGU Recomp）、任天堂明星大乱斗 特别版（OpenSmash Ultimate）、宝可梦传说 Z-A（ZA Recomp）、Metroid Prime 4: Beyond（mp4-recomp 和 salsburysteaks）、塞尔达传说 御天之剑 HD（Skyward Recomp）、Hyrule Warriors: Definitive Edition（HWDER）。Ludonimbus 也认得这些程序和它们放存档的地方。哪些文件对应来自各项目自己的说明，第一次共用时会问一次。
- 改进：在 Eden 等 yuzu 系模拟器的设置里把 NAND 文件夹移到别处，或者用 Eden 的「存档数据目录」，按游戏同步会到新位置找存档。
- 改进：同步更快，在慢的云盘上尤其明显：启动前检查通常只要一次请求。启动前最多等云端 10 秒；退出后上传超过 10 秒就转到后台继续，不用等着。
- 改进：判断哪一份更新不再看电脑的时钟。两台设备各有进度时一定会问你，不会悄悄覆盖。
- 改进：大存档只上传变化了的文件；上传中断后从断的地方接着传。
- 改进：写入存档是整体完成的，中途出错或断电不会留下半份存档。
- 新增：默认开机启动：登录后在托盘里运行，不打开窗口，在后台同步；可以在「设置 → 常规与同步」里关掉，关掉后更新也不会再打开。Flatpak 版没有这个开关（由后台服务负责）。
- 新增：能看到每个游戏在哪些设备上：游戏页的版本条后面，淡色的一组是也有这个游戏、但还没在同步它的设备，装了却没加入游戏库的标着「未加入」；云端灰卡悬停时写出还有哪些设备有它；「设置 → 设备」里每台设备写着有几个游戏、另有几个装了没加入。每台设备只在云端写一个自己的小清单（没有路径），有变化时最多十分钟写一次。
- 新增：联网自动同步。在游戏页版本条的「本机」菜单里打开，这条存档线上的所有设备一起开关：别的设备玩过以后，新进度在后台自动取回，不经 Steam 启动的游戏也一样。只在游戏（和模拟器）关掉两分钟以后、这里的存档没改过时才写入，写入前留一份，游戏页和提示里都能撤销；两边都改过时什么都不写，提示你选。Steam 云在管的游戏、Xbox 应用的存档、这台设备上手动同步的游戏不能开，菜单里写着原因。游戏库卡片上一个小图标标出开着的游戏。
- 修复：应用在托盘里时，「云端有更新」的系统通知现在会弹出来。以前只有窗口开着时才检查，几乎弹不出来；现在每台设备上传后会马上更新自己在云端的记录，其他设备在后台每隔几分钟（按云盘：本地文件夹 1 分钟，慢的网盘 10 分钟）看一次设备记录列表就知道哪个游戏有新进度，没动静时每轮只要一次请求。
- 新增：坚果云单独一张卡，三步连上：点「打开」到坚果云的「安全选项」，在「第三方应用管理」里给 Ludonimbus 生成应用密码，填上账号和密码。用了登录密码时直接说要换成应用密码。坚果云限制请求次数，后台查新进度每 5 分钟最多一次。
- 新增：百度网盘用百度账号登录就能连接（实验性）：和夸克网盘一样经开源工具 OpenList，用 OpenList 令牌服务的百度应用，不用自己申请应用；自己的百度应用改到「⋯ → 用自己的百度应用…」。OpenList 也有了 Linux（x64 / ARM64）版，Linux 和 Steam Deck 上也能连夸克和百度。
- 新增：N64 重编译版和模拟器之间互转存档：先支持《塞尔达传说 魔吉拉的假面》（Zelda 64: Recompiled ↔ Project64），两边不同的字节顺序由 Ludonimbus 处理。新增 Project64（按 ROM 里的游戏名按游戏同步）。规则里可以写每个平台的存档格式，以后的转换（N64、Switch）都走这一套。

「存档」页签

- 改进：「版本历史」改成「存档」，按来源分组：这里的存档在最上面（当前的、备份，自动历史折叠），另一个版本、Switch、模拟器、另一台设备单独存的各一组。每份存档标出和现在的比新还是旧，别处的主操作是「用到这里」，要转换的写明，不能用的说明原因。每份存档还记下存的时候玩了多久。
- 改进：「恢复」一份存档可以撤销：换之前这里的存档会先保留。「锁定」和「备注」合成「备份」：点星标把一份存档转为备份，一直保留，可以起名字；游戏页的「备份」直接存一份起了名字的备份。
- 新增：把一份存档导出成 `.lnsave` 文件发给朋友；朋友导入后多出一份备份，不改他本机的存档。
- 新增：删除的存档先进「最近删除」，30 天内可以放回。
- 新增：「分支树」：存档页签画成一棵树，每份存档画在它接着玩的那一份下面（以前的列表看法去掉了，两种只差左边的线）。每一行同样的几列对齐：平台、时间、设备、存这份时的游戏时间和比这里多玩或少玩多少、比这里新多少、大小；最新的 12 份先显示，更早的点一下展开。星标直接问一个名字，存成一份备份。回到旧存档继续玩、或者两台设备从同一份各自玩下去，会分出一条新的分支；备份是菱形，替换前保留的进度是空心的，当前的是绿色。
- 新增：存档多的时候可以「选择」多份，一起转为备份、取消备份或删除（删除的进「最近删除」，最新的一份和备份不会删）。

游戏库和界面

- 改进：游戏库里是交给 Ludonimbus 管理存档的游戏：一个个加，或者在「添加游戏」里勾选几个、一次全部加，Steam 的游戏不会一上来全列进来。最下面「云端已有」一节是灰色的卡片，写着是哪个平台的存档、最近在哪台设备玩、多久以前，点开就能「从云端恢复」。这台电脑也装了的，卡片上一个「导入」：加进游戏库，本机没有进度就取回云端的存档，有进度就并排对比，存档要转换的转到「存档转换」；Steam 装的也认得出：从云端恢复时选它的 Steam 版，加回来以后选备份还是同步（同步会关掉这个游戏的 Steam 云）；「不再管理」以后灰卡留着封面；第一次发现时顶部提示一次，可以勾选一起导入。「平台」下拉按游戏平台、模拟器、其他三类筛选，带平台的标志和数量。
- 改进：同一套说法用到底：同步、从云端恢复、恢复、备份（要起名字）、跨平台、不再管理（本机的存档文件不会被删，云端的也都留着）。卡片菜单和游戏页用的是同一套操作。
- 改进：「待处理」只算要你决定的事；正在进行的上传、同步和恢复显示成游戏库顶部的彩色进度条和侧栏里的一行。菜单、对话框这类浮层换成半透明的玻璃质感。
- 改进：卡片的封面保持干净，下面一行显示各版本的标志、同步状态和游戏时间。
- 改进：Steam 开着时「加到 Steam」不用关掉 Steam（需要新版 Steam 插件：Millennium 或 Decky）：插件直接加快捷方式，图片马上显示。游戏模式里也一样。
- 新增：新 Logo：像素风的云和一颗星，应用图标、托盘、网站都换了。「加到 Steam」的 Ludonimbus 有了自己的封面、横版图、背景大图、Logo 和图标；以前加过的启动时自动补上。
- 改进：窗口去掉了系统标题栏，右上角是 Ludonimbus 自己的最小化、最大化、关闭按钮，页面最上面一条和侧栏顶部可以拖动窗口、双击最大化；对话框开着时这些按钮照样能用。拖到屏幕边缘贴靠、边缘缩放照旧。从大屏幕切换回桌面界面时退出全屏；窗口还是全屏时，「向下还原」按钮退出全屏。
- 改进：界面重做。存档的来源、设备、时间、新了多少、多玩了多久都用图标和小标记显示，不再是一串文字；说明收在「?」里。界面细节更精致，加了克制的动效：页面和对话框淡入、菜单从按钮处弹出、卡片悬停抬起、封面加载完淡入；系统设置了「减少动态效果」时不播放。悬停说明、「不再管理」这类小确认、页面里的提示行用同一套样式；正在进行的流程、要写存档或要你决定的对话框（比如「由 Ludonimbus 同步」）不会因为点到旁边就关掉。更换封面改为右侧抽屉，选了就能在旁边看到效果。
- 改进：游戏库可以按自定义顺序、名称、时长、最近玩过、最近同步或待处理优先排序。选「自定义」时拖动卡片排顺序（卡片有焦点时 Alt+← / Alt+→，菜单里「移到最前」）。
- 新增：像 Steam 一样整理游戏库：游戏可以「收藏」，也可以放进自己建的收藏夹（卡片右键「收藏夹…」，或者把卡片拖到上面的收藏夹上；收藏夹右键可以改名、删除），筛选里每个收藏夹一项。「选择」多个游戏后可以一起收藏、放进收藏夹、同步和备份（按住 Ctrl 点卡片也能选）。收藏、收藏夹和顺序存在云端，每台设备都一样。
- 新增：云端已有、这台电脑没有的游戏（灰色的卡片）可以删除：卡片右键「删除…」，或者「选择」几个后一起删除。所有版本的存档移到「设置 → 常规与同步 → 最近删除」，30 天内可以放回，之后彻底删除；删除之后又有设备上传过存档的，会回到游戏库，不会被删掉。
- 新增：收藏夹和 Steam 双向同步（需要 Steam 插件，Millennium 或 Decky）：★ 收藏对 Steam 的「收藏」，你建的收藏夹对 Steam 里同名的收藏夹，两边都能加游戏、移出、改名和删除。Steam 里另有一个「Ludonimbus」收藏夹，装着游戏库里所有在 Steam 中的游戏，可以在 Steam 或「设置 → Steam」里改名，也可以关掉。只动游戏库里的游戏，Steam 自己的收藏夹和动态收藏夹不碰。
- 改进：游戏名可以用中文、封面照样好找：在「更换封面」里用英文名搜到游戏、选一张图后，Ludonimbus 记住它是 SteamGridDB 上的哪个游戏，下次直接按它搜，背景、Logo、图标这些还缺的图片也从它自动配上；Steam 里显示的还是你起的游戏名。
- 改进：同一个游戏的几个版本（Steam、Xbox、Epic、GOG、模拟器……）是平等的：最近玩的那个是当前版本，卡片显示它、点开就是它，版本标志里它排第一并亮起（看 Ludonimbus 记的游戏时段和 Steam 自己的「上次玩」）。
- 改进：游戏页最上面先看到进度：现在的存档和别处最新的存档并排显示，要你决定时每张卡片一个按钮；头图变矮，右下写明这个游戏怎么同步（比如「从 Steam 启动时同步，退出时上传」），主按钮写明会做什么；头图按画的比例更高地显示，底部渐变进页面；操作栏下面和 0.6 一样是两张最常用的卡片（Steam 卡片写明从 Steam 启动会怎样，可以直接「从 Steam 启动」）：Steam 自动同步（加入 Steam）和游戏位置，再下面是存档历史；游戏本体在「设置」页签。
- 改进：一个游戏有几个版本时，游戏页的进度里一个版本一张卡片：亮着的是这一页的版本，别的版本点名字就切过去，有存档的写最新那份和「用到这里」，最近玩的写「最近玩」；本机装着、还没加入的是虚线卡片，点「加入游戏库」。只有这台设备的存档、没什么可比的时候不显示卡片；只有这台设备有这个游戏时也不显示设备那一条，它的设置在「更多」里。「加入 Steam」写明加的是哪个版本（游戏库卡片菜单里每个能加的版本一行）；Steam 商店的版本本来就在 Steam 里，不再出现这一项。和别的版本同在游戏库时，Steam 里的名字带上版本，比如「Hollow Knight (Epic Games)」。
- 改进：游戏库的卡片显示所有版本里最要紧的状态（冲突、存档不见了、云端有更新），筛选里有「待处理」，「N 个游戏和云端不一样」列出云端有更新的游戏。列表视图每行一样高、不换行；封面可以选大小。
- 改进：从 Steam 启动前的「别的版本有更新的进度」和存档冲突，在桌面上也用一个居中的窗口并排显示两份存档，不再是纯文字的系统对话框。
- 改进：桌面端采用扁平黑曜石「Nimbus Vault」风格与原创品牌图标（为 16/24/32 像素与系统托盘单独简化轮廓）；侧栏支持收起，主入口只有「游戏库」「存档转换」「成就与截图」，底部是掌机模式与设置。待处理、全部同步和重新检查在游戏库；暂停自动同步和所有游戏的「最近删除」在「设置 → 常规与同步」；设备改名、移除不用的设备在「设置 → 设备」；每个游戏哪些设备共用进度，看游戏页的版本条。「成就与截图」汇总全库成就墙与云截图画廊；窗口隐藏到托盘后自动暂停前端定时刷新、轮询与动画。
- 改进：设置页改为左栏分类、右栏聚焦的双栏分页结构；设备图标按硬件区分台式机、笔记本、掌机和 Steam Deck；首次引导以第一份备份结束：第一台设备选一个游戏、确认找到的存档、备份；第二台设备选云盘里已有的游戏，从云端恢复进度；最后一步可以登录 Xbox、Epic 账号（「设置 → 账号」也挪到了云盘下面）。
- 新增：游戏时间加上了 Steam、Ryujinx（Ryubing）、Cemu、Eden 等 yuzu 系模拟器、PPSSPP 和 Dolphin 自己记的时间（包括用 Ludonimbus 之前玩的），同一段时间只算一次：同一个 Steam 账号在几台电脑上只算一份，一个游戏的几个版本不再重复相加，也不按存档推算。鼠标停在时长上能看到按来源和按设备的分项。
- 新增：Steam 把非 Steam 游戏的游戏时间清零或弄丢了时，游戏页会提示「Steam 里的游戏时间少了 …」，点「恢复」改回它之前记到的时间：只改 Steam 设置文件里的这一个数，改之前先备份，需要时自动关闭、再打开 Steam。Ludonimbus 自己的总时长不会跟着变少。
- 修复：Steam 插件现在把所有设备的总时间显示在 Steam 游戏页的「游戏时间」里。以前只改了游戏库悬停和排序用的那份数据，游戏页显示的仍是 Steam 自己的数（没在 Steam 里玩过的游戏干脆没有这一项）。
- 新增：手柄界面，适合 Windows 掌机。认得出 Xbox 全屏体验和常见的掌机（ROG Xbox Ally、Legion Go S / Go 2、Steam Deck OLED 等）：在全屏体验或 Steam 大屏幕模式里打开 Ludonimbus 直接进手柄界面，游戏启动时的提示也自动全屏。字号跟着屏幕走，用 PlayStation / Nintendo 手柄时显示对应的按键名。
- 改进：「添加游戏」按三类游戏分页，每类给出最常用的设置：「平台游戏」是 Steam、Xbox 应用、Epic、GOG、EA、Ubisoft、Rockstar、Amazon、Battle.net 装的游戏，按平台列出，一个个添加、勾选几个一起添加或一次全部添加，Steam 的游戏选备份还是同步，其他平台的可以同时加入 Steam；「模拟器游戏」先选模拟器，再勾选有存档的游戏（每个可以配上游戏文件，加完可以接着加入 Steam）；「其他游戏」是重编译游戏、独立的 PC 游戏和 Ludusavi 找到存档的游戏，也可以选游戏程序或游戏文件夹、只添加存档、扫描文件夹。添加了一个游戏后，接着显示它还要设置的几件事：存档在哪（怎么找到的、本机有多少）、加入 Steam（从 Steam 启动时自动同步）、封面，一行一个按钮，「完成」打开游戏页。Steam 的游戏不会自己加进来，首次引导里「Steam 游戏的存档也备份一份」默认不勾。没找到的平台可以「自动扫描」每个盘上它常用的文件夹，或者手动选它装游戏的文件夹，重装系统后留在别的盘上的游戏也能找回来；「位置」里列出平台自己记着的装游戏的文件夹；「设置 → Steam → 其他游戏平台」里也能改。已经卸载、只剩存档的游戏收在最下面「只找到存档，游戏没装」，标出是哪个平台的。「找存档位置」按 Ludusavi 数据库、游戏引擎（Unity、Unreal、Godot、Ren'Py、GameMaker、RPG Maker）、Steam 云文件夹和 Wine 前缀给出建议，很可能的那个已经勾好，确认即可，也可以打开 PCGamingWiki 上的存档位置；什么都没找到时说明还能怎么找。选了模拟器程序或游戏文件（.nsp、.xci、.iso、.rvz…）会自动认出。
- 新增：认得 2025 年起按用户安装的新版 Epic 启动器（装在 `AppData\Local\Epic Games\Launcher`）：读它自己的安装记录和默认安装文件夹，装在别的盘上的游戏不用再手动选文件夹，游戏名用 Epic 的正式名字（「Alan Wake 2」，而不是文件夹名「AlanWake2」）。Epic 云存档的文件夹也用来当存档位置：Ludusavi 数据库不认识的 Epic 游戏也知道存档在哪。
- 改进：按名字找存档和封面时，空格、标点和罗马数字不再挡路：「AlanWake2」「Alan Wake 2」都能对上 Ludusavi 数据库里的「Alan Wake II」（别名也算）；SteamGridDB 搜不到连写的名字时自动拆开再搜，也会用 Ludusavi 里的名字搜。
- 改进：手动添加的游戏也会认出是哪个平台装的（Epic Games、Xbox……），在游戏库里归到那个平台。
- 修复：更换封面很慢：每选一张图都要等 Steam 插件回应，插件接了请求却不回时要等半分钟。现在选了马上显示，放进 Steam 在后台做；插件 8 秒不回就直接写 Steam 的文件，失败一次后十分钟内不再等它；插件里每一步都有时限，不会卡住。重开「更换封面」不再重新搜索；有图片的页签都带勾，自动配上的也算。
- 改进：「掌机模式」改叫「大屏幕模式」，掌机和电视都适用。在 SteamOS 游戏模式、DroidDeck、Xbox 全屏体验里打开 Ludonimbus 默认就是大屏幕；设置里分「自动 / 总是打开大屏幕 / 从不」，「总是」每次都进大屏幕；Ludonimbus 已经在托盘里时从游戏模式再打开一次，也会切到大屏幕。大屏幕的版面照 RecompLauncher：顶上一排分区（游戏库、存档转换、成就与截图、添加游戏、设置），LB / RB 切换；背后是看着的那个游戏的背景图；游戏库最上面大大地显示高亮的那个游戏，下面一行「最近玩的」宽图，X 打开「筛选与排序」；游戏页左边是动作（开始游戏、同步、成就与截图、游戏设置），右边是详情（上次同步、游戏时间、本机存档、成就、设备、联网自动同步、Steam），X 打开选项：收藏、加入收藏夹、起名备份、加入 Steam / Steam 自动同步、联网自动同步、识别有误、不再管理。每个游戏的成就（还能关联找到的奖杯数据）、截图和设置（游戏位置自动查找或用文件浏览器选、Steam、不再管理）也都能用手柄做。大屏幕的设置也照 RecompLauncher：一列分组，右边大字说明高亮的那一项；能改语言、云端有更新时通知、开机启动，看设备（移除旧设备的记录）、最近删除（放回或彻底删除），打开 Switch 连接并配对，反馈问题。「存档转换」也在大屏幕上：选游戏、选从哪个版本到哪个版本，看清文件怎么对应再写入，最近的转换可以撤销。按键图标按手柄自动选 Xbox、PlayStation、Nintendo 或 Steam Deck 的样子（也可以自己选），用的是真实手柄的图标（Kenney 的 Input Prompts），和文字对齐，多了扳机、Start / Select，右摇杆滚动，操作有轻微的音效（可关）。游戏库用 LB / RB 在全部、收藏、收藏夹和各个平台之间切换，X 排序（最近玩的、名字、游戏时间），Y 用自带的屏幕键盘搜索；Start 打开菜单。游戏页多了「开始游戏」：从 Steam 加入的游戏经 Steam 启动，其他的经 Ludonimbus 的启动程序，开始前和退出后都会同步。后台同步完、游戏退出后，界面马上更新。
- 新增：大屏幕模式的菜单里多了「成就与截图」（LB / RB 在成就进度和截图之间切换，A 看大图）和「添加游戏」（这台设备上找到的、还没加入的游戏，A 勾选、Y 一起加入）。设置里可以用屏幕键盘给这台设备改名、暂停自动同步、检查更新；游戏页显示成就进度、哪些设备有这个游戏，以及「联网自动同步」开关。
- 新增：大屏幕模式有自己的新手引导，掌机第一次打开就用手柄走完：连接云盘（桌面上的几种都能连：坚果云、WebDAV、S3 用屏幕键盘填，坚果云生成应用密码的页面扫二维码在手机上打开；Google Drive 在屏幕上显示登录码，用手机输入；夸克、百度网盘在弹出的窗口里扫码；本地文件夹用大屏幕自己的文件浏览器选，SD 卡也行），然后备份第一个游戏或从云端恢复已有的游戏，最后设置这台设备（改名、加到 Steam，Linux 上安装 Decky 插件、开启后台服务）。设置里也能连接和换云盘、装 Decky 插件、开后台服务、重新打开引导；没连云盘时游戏库最上面有「连接云盘」。「添加游戏」里能添加模拟器（选它的文件夹）、扫描文件夹；只在云端的游戏能「恢复到这台设备」；恢复游戏本体时在这里选位置、提供没上传的文件。屏幕键盘多了符号（@ / _ 等）和密码的显示 / 隐藏。只有手动找存档位置还在桌面模式里做。
- 新增：一键报告问题。游戏卡片菜单和游戏页「更多」里的「识别有误…」、跨平台里的「报告缺少的规则」、找存档什么都没找到时的「报告找不到的存档」，以及「设置 → 关于」的「反馈问题」，都会写好一份报告：游戏、平台、规则、存档的文件名和大小、版本和最近的日志；路径里的用户名、邮箱和令牌已经去掉，发之前可以修改。「发给开发者」不需要 GitHub 账号：经开发者的服务器在 GitHub 上建一个公开的 issue，可以附上这个游戏的存档（只给开发者看，90 天后删除）。也可以「在 GitHub 提交」，正文放在剪贴板里。


模拟器

- 新增：添加模拟器：在「添加游戏 → 模拟器游戏」里选模拟器所在的文件夹（便携版也行），Ludonimbus 认出是哪个模拟器、存档在哪，并列出它的所有游戏：有存档的，以及它的游戏文件夹（模拟器自己的设置、RecompLauncher 的 ROM 文件夹）里还没有存档的。勾选就加入；还没有存档的，玩过以后开始备份。只备份游戏存档，从不备份模拟器本身。
- 新增：游戏库按平台分组时，模拟器那一组有「管理」：换模拟器程序（它的游戏都跟着换），看存档在哪，添加放游戏的文件夹，每个游戏一个开关决定是否交给 Ludonimbus 管理，隐藏不想看到的游戏，新游戏有了存档就自动加入，以及把整体同步的模拟器改成按游戏同步。
- 新增：Ryujinx 的后续版本 Ryubing 显示成 Ryubing，Linux 上也能找到它的 Flatpak 版。Eden 等 yuzu 系模拟器里只有编号的游戏，找到游戏文件时用文件名当游戏名。游戏页的「文件」里列出游戏文件在哪。
- 新增：PSP、GameCube 和 Wii 游戏在 RetroAchievements 上玩过的，游戏页的成就里直接提示是哪个游戏，点一下就关联。

其他平台

- 新增：「设置 → 账号」：登录 Xbox（在 Microsoft 网页上输入代码），Xbox 应用版的游戏显示 Xbox 记的游戏时间（包括在主机上玩的）和成就，玩过的游戏自动关联；登录后马上读入，不用等下次打开。RetroAchievements 账号也挪到这里。登录只保存在这台设备上，不经过开发者的服务器。
- 新增：「设置 → 账号」里也能登录 Epic Games（在 Epic 自己的登录页上，窗口不保存任何东西），Epic 装的游戏算上 Epic 记的游戏时间。Epic 没有读成就的公开接口，所以不读成就。
- 改进：Epic 和 GOG 装的游戏按平台自己的安装记录认出是哪个版本，装在自己选的文件夹里也一样；同一台电脑上 Steam 版和 Epic 版都装了时，Epic 版不再把 Steam 账号文件夹里的存档当成自己的。
- 修复：在安卓的 DroidDeck 中打开 Ludonimbus 的 x86-64 AppImage 时，窗口空白或启动后立即退出。
- 新增：侧栏左下角「反馈」：先选要反馈什么（缺少规则、识别有误、找不到存档、转换不了、其他问题），Ludonimbus 写好它知道的情况，看过改过后发给开发者或在 GitHub 提交。自定义规则没覆盖到的游戏，用它报告最快。
- 改进：游戏库卡片上的状态写出文字并带图标（✓ 已同步、↑ 待上传、⚠ 冲突…），不再只是一个圆点；大屏幕的状态也用图标。
- 改进：「Ludonimbus」这几个字用标志的像素字，和 Steam 里的图一样（侧栏、大屏幕、网站顶栏）。
- 改进：游戏名随时能改，改的只是显示的名字，Ludonimbus 和 Steam 里都跟着变（Steam 开着时经 Steam 插件直接改，插件没连上时问一次要不要关 Steam）；认出它的其他版本、找存档、配封面仍按它原来的名字（数据库里的），改名不会把它和其他版本拆开。
- 改进：游戏页的 Steam 卡片写出 Steam 里加入的是哪个版本（带它的图标：Xbox、Epic、模拟器、重编译启动器各不相同）和 Steam 里叫什么，不一样时一键改过来；随时能「修复快捷方式」（Ludonimbus 建的快捷方式在 Steam 里没了就重新建）、「改名」，Steam 少记了时长时能「恢复时长」，Steam 里的成就显示得不对时「恢复成就」（重新读一次成就来源，Steam 的游戏页按读到的显示；大屏幕的游戏设置里也有这两个）；同一个游戏的另一个版本在 Steam 里时也写出来，点一下打开它。
- 新增：游戏页的游戏时间点开是「游戏时间」面板：看得到时间从哪里来（Steam、Epic、Xbox 账号记的，每台设备上模拟器记的，Ludonimbus 自己记的时段）和每台设备玩了多久。算错了（比如算进了另一个游戏的 Steam 应用）可以「不算」；漏算了，在「漏算了？」里选平台，从它记了时间的游戏里挑出这个游戏「算上」。改动跟着游戏到其他设备，各台算的一样。
- 修复：游戏库里拖动卡片没反应：拖封面时浏览器自己的图片拖动把指针抢走了。现在按住卡片拖就行：拖到收藏、某个收藏夹或「新收藏夹」上加入（新收藏夹放下时起名），拖到另一张卡片旁边排顺序，什么排序下都可以，放下后排序换成「自定义」；拖到页面上下边缘会自动滚。
- 修复：Millennium 版 Steam 插件做完的事一直没告诉 Ludonimbus：换封面、快捷方式图标、读 Steam 云都等到超时（日志里「no answer from the Steam plugin」），收藏夹也从没和 Steam 同步过。Millennium 发不带内容的请求时分块上传，本机接口以前不收；现在收，插件也改成带上内容。
- 修复：删除或改名的收藏夹过一会儿又回来了。云盘慢的时候（Google Drive 上打开 Ludonimbus 后刷新游戏库要一分钟左右），刷新结束时用的是改之前读到的样子；现在刷新期间在这台设备上做的改动（收藏夹、收藏、排序、刚加的游戏）都留着。删除和改名收藏夹也是点了马上变，没写成功再变回去。
- 修复：更新后任务栏、开始菜单和桌面快捷方式还是旧图标（Windows 自己的图标缓存）。现在每个新版本第一次打开时让 Windows 重新读一遍图标。
- 修复：DroidDeck 里大屏幕只有十字键能用：Linux 上 Ludonimbus 自己读手柄的全部按键（WebKitGTK 只认得一部分的手柄也是），只在它的窗口在前面时才算。DroidDeck 的桌面模式里没有手柄，在那里打开 Ludonimbus 默认是桌面界面；大屏幕也能用触摸和鼠标操作：点顶上的分区、返回、菜单键，底部的按键提示点一下就等于按那个键。Flatpak 版也能用手柄了。
- 新增：Linux 和 Steam Deck 版（预览）：桌面应用、游戏模式下的后台同步和 Decky 插件。快捷菜单面板能启动后台服务、列出并同步所有游戏、处理任何游戏的冲突、全部同步、暂停 / 继续同步、保留这一份，状态实时更新并显示封面。扫描和找存档会看 SD 卡和其他硬盘；后台服务以低优先级运行、注销后继续。另有 Flatpak 包（预览）。
- 新增：DroidDeck 和 ARM 版 Linux：每个版本都有 x86-64 和 ARM64（aarch64）两种 AppImage 单独下载（`Ludonimbus-<版本>-<架构>.AppImage`），DroidDeck 的「从 GitHub 导入」会选 ARM64 版。Linux 版也能在应用里自动更新，后台服务跟着换成新版。
- 新增：「设置 → 大屏幕与 Switch」里一键安装 Decky 插件：打开终端，按提示输入密码就装好；没装 Decky Loader 时先用它的官方安装器装上。也可以「保存 ZIP」，从 Decky 的开发者设置（或 DroidDeck 的插件导入）安装。只下载了 AppImage 时，同一处可以开启后台服务，游戏模式里照样同步。
- 改进：在 AppImage 里「加到 Steam」的 Ludonimbus 快捷方式指向 AppImage 文件本身，不再指向关掉就消失的临时位置；以前加过的会自动改好。后台服务也跟着 AppImage 走：换了位置、装了新版都会跟上。
- 改进：Linux 上认得出更多模拟器：主目录的 Applications 和 EmuDeck 的 Emulation/tools、装好的 Flatpak、PATH 里的程序，以及 Steam ROM Manager 用 EmuDeck 启动脚本建的快捷方式。模拟器的标志用桌面上显示的那个图标（Flatpak、AppImage 管理器建的启动项、系统软件包）。
- 改进：新设备的名字默认是机型（Steam Deck、Steam Deck OLED、DroidDeck），不再是每台 Deck 都一样的 steamdeck；DroidDeck 记为掌机。
- 改进：本机存档全不见了时（删掉了、SD 卡拔了），不会把空存档传上去，显示「本机存档不见了」，可以「从云端恢复」；从 Steam 启动时自动恢复。
- 新增：Switch 上的自制软件客户端通过局域网和电脑上的 Ludonimbus 同步存档（预览），界面和 Switch 自带的菜单一样，中文和英文：每个同步的使用者一个页签，游戏带图标和状态；「备份」从不覆盖；「取回存档…」从这台 Switch、保留的存档、别的 Switch 或电脑上的版本里选一份，先留一份再写入，可以撤销。游戏在这台 Switch 上还没有存档时自动建好，存档空间不够时自动扩大。几台 Switch 上同名的使用者共用存档；Switch 的名字、同步哪些使用者、是否分成不同使用者都在电脑的「设置 → Switch」里设。需要 Switch 客户端 0.3.0。
- 改进：Switch 放进收件箱的备份等电脑收取时，游戏库顶上一条提示写着有几个在等，点「现在收取」马上收；收取时侧栏显示进度，收完提示收进了几个（没收下的、收取失败的也说）；大屏幕里用提示条说。
- 改进：只有 Switch 有的游戏（Switch 自己备份上来的）也自动配封面：按它的名字和它其他版本的名字（模拟器、PC 版常是英文名）找，配好的图也放进云盘，其他设备一起显示。其他设备加入、还没有图的游戏同样补上。
- 改进：游戏库里每个来源都有标志：Epic、GOG、EA 等平台的游戏用这台电脑上它们启动器的图标，Switch 主机自己的存档用 Ludonimbus for Switch 的图标。
- 新增：Switch 直连云盘（在电脑的「设置 → Switch」里每台 Switch 单独打开）：电脑不开时，Switch 自己把备份放进云盘里它的收件箱，电脑下次运行时收进存档库；电脑把每个游戏最新的存档放进它的发件箱，连同电脑上 Ryujinx、Eden、重编译版和有规则的 PC 版各自最新的存档（需要转换的先转换好），Switch 从那里取回。Switch 回到局域网时让电脑当场收下收件箱里的备份。支持 WebDAV（含坚果云）、S3 和 Google Drive（给这台 Switch 单独登录，可以单独撤销）；夸克、百度网盘和本地文件夹继续经局域网。需要 Switch 客户端 0.3.0。

安全和可靠性

- 改进：游戏本体备份只给第三方游戏（模拟器的游戏、重编译游戏、自己添加的游戏）；商店装的游戏从商店重新下载。模拟器的游戏只备份游戏本体（Switch 游戏自动带上 Ryujinx 选用的更新和 DLC）和它的设置，模拟器本身不再备份；重编译游戏的程序默认不备份（RecompLauncher 能重新下载），需要时勾上。以前带模拟器程序的版本照样能恢复；游戏页提示一次，可以删掉这些旧版本腾出空间（要确认，已经有新版本时才能删）。
- 新增：游戏本体的大文件可以不上传（「备份设置 → 不上传的文件」）。已经在云盘里的（比如放游戏的文件夹），备份只记它在云盘里的位置，恢复时从那里下载；「在云盘里找…」按名字和大小一次对上。本地或同步文件夹、WebDAV（含坚果云）、S3 和经 OpenList 的夸克、百度网盘都能用；Google Drive 和自己的百度应用看不到 Ludonimbus 以外的文件，写明了原因。也可以只记校验值，恢复时由你选这个文件，Ludonimbus 核对是不是同一个；可以附一个小文件（最多 4 MB，比如怎么重新获取它的说明），恢复时用系统默认程序打开。云盘里的那份变了或不见了，下次备份就照常上传。
- 新增：大屏幕模式的游戏页能备份和恢复游戏本体（恢复到上次的位置；不知道位置时用文件浏览器选，没上传的文件也在这里提供）。
- 改进：游戏本体备份从不包含密钥、固件、BIOS 和主机的系统存储（NAND 等）：便携版模拟器放在程序旁边的这些文件、放在 ROM 旁边的密钥，一律不上传；「也备份密钥、固件、BIOS」这个选项去掉了。以前备份过的版本照样能恢复。
- 改进：恢复存档和游戏本体时，只写到游戏的存档位置和你选的文件夹；云端被改过的版本或别人分享的存档，不能再把文件放到别处。
- 改进：Switch 局域网连接、Google Drive 登录页和应用界面更难被局域网或本机的其他程序利用；「打开」只会打开网页和文件夹，不会运行程序。
- 改进：备份大游戏、往 Google Drive 和百度网盘上传大文件时占用的内存更少。
- 新增：云端缺了内容的存档版本标为「不完整」：不会被下载或恢复，任何一台有这份内容的设备都会自动补好；补不回来的 14 天后移到「最近删除」。
- 改进：S3 和 WebDAV 云盘一时繁忙时，稍等后自动重试。
- 修复：断电或强制关机可能让配置文件变成空的；电脑睡眠唤醒后，两个程序可能同时修改配置，丢失改动或登录。
- 修复：Windows 上状态文件正好被别的程序（杀毒软件、索引）占着的那一刻，可能清空所有游戏的同步记录。
- 修复：本地文件夹或 NAS 云盘读不到时被当成空的云盘。
- 修复：百度网盘刚被替换的文件被当成不存在；Google Drive 在电脑睡眠后用了过期的登录；夸克网盘长时间运行后变成离线。
- 修复：另一台设备清理云端数据时开始备份游戏本体，新上传的数据可能被删掉。
- 修复：直接启动、通过模拟器或 Xbox 应用运行的游戏，在运行时也能被同步或备份。
- 修复：以管理员身份运行的游戏在 Windows 上被当成没在运行。
- 修复：一个游戏同时装了 Steam 版和 Xbox 应用版时，Xbox 版会把 Steam 版的存档文件夹当成自己的，看不到自己的存档；Steam 版也可能带上 Xbox 版的存档容器。现在各自只认自己的存档，Ludusavi 数据库里还没有 Xbox 版路径的新游戏也能找到它的存档容器。
- 修复：备用的成就弹窗每次启动只出现一次；关闭夸克网盘登录窗口后要等 10 分钟才取消登录。
- 修复：没有缩略图的截图在图库里是空白的；手动添加游戏时，Windows 上的安装文件夹被填成了程序本身。
- 修复：在 Ludusavi 数据库里选好游戏后「添加」按钮没反应；Ludonimbus 加入 Steam 后自己被当成游戏。
- 修复：Steam 装的游戏页上，「Ludonimbus」那一项比 Steam 自己的项目低、被截掉。
- 改进：Ludonimbus 自己的成就小窗口默认关闭：全屏玩游戏时它会和 Steam 的成就弹窗重复出现。需要时在「设置 → 成就」里打开。
- 修复：Linux 上（包括 Flatpak 版）能找到 Dolphin 设置里的游戏文件夹，添加 Dolphin 游戏时会填好它启动的游戏文件。
- 修复：Linux 设备默认用电脑名，不再都叫「我的电脑」；在 Linux 上手动选程序时可以选 AppImage 和没有扩展名的程序。
- 修复：给另一台设备改名时，不再抹掉新版本写进那台设备记录里的信息。

说明

- 从 0.6 升级不需要做什么：云端原来的文件一个都不动，游戏、存档和游戏时间都会带过来。请把所有设备都更新到 1.0：还在 0.6 的设备看不到 1.0 存的存档。
- 新增服务条款页面；隐私政策写得更完整。
- Ludonimbus 不会有自己的百度应用（没有继续做百度开放平台的审核）：百度网盘经 OpenList 登录（见上），也可以用自己的百度应用。

### English

Ludonimbus is now your personal cloud hub for game data: saves, play time, achievements and screenshots live in your own cloud. Saves are always uploaded; games started from Steam get the newest progress before they launch; when to move saves between platforms, versions and emulators is up to you.

Saves and sync

- New: several versions of one game (Steam, Xbox app, GOG, emulators, Switch) show as one card, each keeping its own progress. When another version has newer progress, the game page says so in one line and a Steam launch asks first (without holding the launch): use that progress, keep this one, or always continue from there. Two versions whose saves match can also be set to "Share progress with the X version" in the version bar's menu.
- Improved: games that don't start through Steam (started directly, in an emulator, in the Xbox app) only upload in the background and are never written to by themselves (unless you turned on online auto-sync for them). Newer saves in the cloud show as "Updated in the cloud", a system notification tells you while the app is in the tray (can be turned off in Settings), and "Sync" on the game page takes them. At start the game library says "N games differ from the cloud" and lets you sync, keep this PC's, or let this device keep its own.
- New: "Sync all" at the top of the game library uploads each game's new saves from this PC, then lists what needs a choice.
- Improved: only the same version of a game (same store, same emulator) shares saves across devices by itself.
- New: games installed from the Steam store are listed under Add game → Platform games → Steam (with Steam's own icons, games with Steam Cloud first), each set to Don't back up, Back up or Sync. Back up: Steam Cloud keeps syncing and Ludonimbus keeps a second copy with history, never writing; Sync: Ludonimbus syncs the game and your devices pick up from each other. Back up all at once, and back up new Steam installs automatically; Settings and the game page use the same control. With the Steam plugin, switching to Sync is one confirmation: the plugin turns Steam Cloud off for the game and sets its launch options in Steam, without restarting Steam, and turns it back on when you switch back. Backed-up games can be switched to Sync right from their Steam page or the Decky panel. When the Steam plugin doesn't answer, Ludonimbus says why (no plugin connected, Steam signed in to another account, plugin too old…). A game set to Don't back up says "Not backed up" in the game library, the list and on its page instead of its last "Synced"; its history stays in the cloud, and "Back up again" on its page brings it back.
- New: artwork changed in Ludonimbus (cover, wide cover, background, logo, icon) goes into Steam too, for non-Steam shortcuts and Steam's own games: right away with the Steam plugin, otherwise after Steam restarts. Steam's own image is kept before it is replaced and can be restored from "Change artwork".
- New: the artwork you choose (cover, background, logo, icon) follows you to your other devices and is used there, in Steam too; the newest choice wins, images changed in Steam count, and you can go back to automatic anytime. New games come with a cover and background picked: Steam's own for Steam games, the most popular on SteamGridDB for others when you have an API key; Change artwork shows the image in use first, with SteamGridDB images ordered by popularity.
- Improved: a side you pick is the one you saw: if another device uploaded or the saves here changed while you chose, nothing is written and you're asked again with what's there now. A sync says why when it didn't write (for example, Steam Cloud keeps this game); "Current" marks only the save whose content this device has; "Restore" says the other devices get it too; both conflict cards weigh the same.
- New: a device's own saves. A device can keep its own progress instead of sharing with the others, and another device can follow it.
- New: Cross-platform uses a game's saves in its other versions (Steam, Xbox app, GOG, emulators…). It first shows where each file goes and why; names the game or the Xbox app while it's still open and continues once they close; keeps the target's current saves in the cloud first so it can be undone; and says why anything stayed behind. Unreal Engine games whose Steam and Xbox saves are named differently are matched by the save type recorded inside; the Xbox app (Game Pass) rules come from XGP-save-extractor and XgpSaveTools. Writing into the Xbox version is experimental and happens only when you choose it; by default only existing save slots are replaced, and slots it doesn't have yet are made, named by the game's rule, only when you also click "Make new save slots" (experimental too: kept first, read back after writing, undoable).
- New: a version of the same game that is installed here but not added yet (such as a Steam version left to Steam Cloud) shows on the game page's version bar; one click adds it. "Cross-platform…" and "Link another version…" offer it too. Play in the Xbox app, then send the save to the Steam version and carry on there.
- New: a Save conversion page converts saves between two versions of a game without adding either to the library: for example from the Xbox app, Epic, GOG or the Switch to the Steam version, which Steam Cloud then syncs as usual. Versions installed here, in the library or in the cloud can be picked; only versions whose saves carry over are listed (the same format, or a rule for converting them), and saves in the cloud that are a version's own on this PC (the same store, the same emulator) don't count; versions with the very same save files (the Switch's uploads and Ryujinx's or Eden's) need no converting: "Use here" on the game page's Saves tab asks once and replaces the saves. For a game the list doesn't have, "Pick two versions" takes any source and target, finding the games outside the library the way "Add game" scans this PC. A version says which platform installed it: an Epic game Ludonimbus put in Steam says Epic, not Steam. What the target has now is kept first (on this PC for a game outside the library), and "Recent conversions" can undo it. "Cross-platform…" on a game page opens this page too.
- New: saves of Switch games can be used across the Switch, Ryujinx and Eden. For games in the rule list (such as Stardew Valley), the Switch and PC versions can use each other's saves too, converted on the way (Stardew Valley's Switch version keeps its farms compressed), while each side keeps its saves as they are; a save made by a newer version of the game on the other platform comes with a warning.
- New: recompilations of 6 Switch games share saves with the Switch, Ryujinx and Eden: Monster Hunter Generations Ultimate (MHGU Recomp), Super Smash Bros. Ultimate (OpenSmash Ultimate), Pokémon Legends: Z-A (ZA Recomp), Metroid Prime 4: Beyond (mp4-recomp and salsburysteaks), The Legend of Zelda: Skyward Sword HD (Skyward Recomp) and Hyrule Warriors: Definitive Edition (HWDER). Ludonimbus also recognises these programs and where they keep saves. Which files correspond comes from each project's own documentation, and you're asked once the first time they share.
- Improved: when the NAND folder is moved in the settings of Eden or another yuzu-family emulator, or Eden's "Save Data Directory" is used, per-game sync finds the saves in the new place.
- Improved: sync is faster, most of all on slow clouds: the check before launch usually takes one request. A launch waits for the cloud for at most 10 seconds; an upload that takes longer than 10 seconds after exit carries on in the background.
- Improved: which save is newer is no longer decided by the PC's clock. When two devices both have progress you are always asked; nothing is overwritten silently.
- Improved: large saves upload only the files that changed, and an interrupted upload continues where it stopped.
- Improved: saves are written as a whole; a failure or a power cut halfway never leaves half a save.
- New: Ludonimbus starts with the computer by default: after you sign in it runs in the tray without a window and syncs in the background. Turn it off in Settings → General & sync; it stays off across updates. The Flatpak has no such switch (its background service does this).
- New: see which devices have each game. At the end of a game page's version bar, a faint group shows the other devices that have the game but don't sync it yet, with "not added" on ones that installed it without adding it; hovering a grey cloud card says which devices have it; Settings → Devices says how many games each device has, and how many more it installed without adding. Each device writes one small list of its own to the cloud (no paths), at most every ten minutes when it changed.
- New: online auto-sync. Turn it on in the "This PC" menu of a game's version bar; it's on or off for every device on that save line at once. When another device played, its new progress comes here in the background, for games that don't start through Steam too. It writes only once the game (and its emulator) has been closed for two minutes and the saves here haven't changed; what was here is kept and can be undone on the game's page and from the toast. When both sides changed, nothing is written and you're asked to choose. It can't be on for games Steam Cloud keeps, the Xbox app's saves, or games synced by hand on this device, and the menu says why. A small icon on the game library's cards marks the games that have it on.
- Fixed: the "newer saves in the cloud" system notification now shows while the app sits in the tray. Before, the checks only ran with the window open, so it hardly ever came. Now each device updates its record in the cloud right after an upload, and the others look at the list of device records every few minutes in the background (by cloud: 1 minute for a local folder, 10 for the slow netdisks) to learn which games have news; while nothing changes, a round costs one request.
- New: Jianguoyun (Nutstore) has a card of its own and connects in three steps: "Open" its Security Options, generate an app password for Ludonimbus under Third-party App Management, and enter the account and password. Entering the login password instead says to use an app password. Jianguoyun limits requests, so the background looks for new progress at most once every 5 minutes.
- New: Baidu Netdisk connects with a Baidu account sign-in (experimental): through the open-source OpenList, as Quark does, with the Baidu app of OpenList's token service, so no app of your own is needed; your own Baidu app moved to "⋯ → Use your own Baidu app…". OpenList now comes for Linux (x64 / ARM64) too, so Quark and Baidu work on Linux and the Steam Deck.
- New: saves convert between N64 recompilations and emulators: first The Legend of Zelda: Majora's Mask (Zelda 64: Recompiled ↔ Project64), with the two sides' different byte order taken care of. Project64 is supported (per game, by the game's name in the ROM). Rules can give each platform's save format, which later conversions (N64, Switch) build on.

The Saves tab

- Improved: "Version history" is now "Saves", grouped by where saves come from: the ones here first (current, backups, automatic history folded away), then one group each for another version, the Switch, an emulator, or a device that keeps its own. Each save is compared with the current one; saves from elsewhere have "Use here", saying when they are converted and why when they can't be used. Each save also records how long the game had been played.
- Improved: restoring a save can be undone: the saves here are kept first. "Lock" and "Note" became backups: star a save to turn it into a backup, kept for good, and give it a name; "Back up" on the game page makes a named backup right away.
- New: export a save as a `.lnsave` file for a friend; importing it adds one backup and changes nothing on their PC.
- New: deleted saves go to "Recently deleted" first and can be put back for 30 days.
- New: a branch tree. The Saves tab draws each save under the one it was played on from (the old list view is gone: the two differed only by the lines on the left). Every row has the same columns, lined up: platform, time, device, play time when it was saved and how much more or less than the save here, how much newer it is, size; the newest 12 show first and the earlier ones open with a click. The star asks for a name and keeps the save as a backup. Going back to an older save and playing on, or two devices playing on from the same save, starts a new branch; backups are diamonds, progress kept before it was replaced is hollow, the current save is green.
- New: with many saves, "Select" several to turn them into backups, undo that, or delete them together (deleted ones go to "Recently deleted"; the latest save and backups are never deleted).

Game library and interface

- Improved: the game library holds the games whose saves you hand to Ludonimbus: added one by one, or ticked or all at once in "Add game"; Steam's games aren't all listed from the start. At the bottom, "In the cloud" has grey cards saying which platform the saves are from, the device that played last and how long ago; opening one offers "Restore from cloud". When one is installed on this PC too, its card has "Import": it joins the library and takes the cloud's saves when there is no progress here, shows both side by side when there is, and goes to Save conversion when the saves need converting. A game Steam installed is found too: restoring offers its Steam version, added back backed up or synced as you pick (syncing turns its Steam Cloud off); a game no longer managed keeps its cover on its grey card. The first time such games are found, one line at the top offers to import them, ticked in a list. The "Platform" menu filters by game platform, emulator or other, with the platforms' logos and counts.
- Improved: one vocabulary throughout: Sync, Restore from cloud, Restore, Back up (with a name), Cross-platform, Stop managing (the save files on this PC stay, and so does everything in the cloud). The card menu and the game page share the same actions.
- Improved: "Needs you" counts only what needs a decision; uploads, syncs and restores in progress show as a coloured progress bar at the top of the game library and a line in the sidebar. Menus, dialogs and other floating layers are translucent glass.
- Improved: covers stay clean; the row under a cover shows the versions' logos, the sync status and the play time.
- Improved: "Add to Steam" no longer closes Steam while it runs (with the new Steam plugin, Millennium or Decky): the plugin adds the shortcut and its images show at once. The same in Game Mode.
- New: a new logo, a pixel-art cloud with a star, on the app icon, the tray and the website. Ludonimbus in the Steam library ("Add to Steam") has its own cover, wide image, hero, logo and icon; a shortcut added before gets them at the next start.
- Improved: the window has no system title bar any more: Ludonimbus's own minimize, maximize and close buttons sit at the top right, and the strip at the top of the page and the top of the sidebar move the window (double click maximizes); the buttons keep working while a dialog is open. Snapping to screen edges and resizing at the edges work as before. Going back from the big screen to the desktop view leaves full screen; a window still full screen gets Restore, which leaves it.
- Improved: a redesigned interface. Where a save comes from, its device, time, how much newer it is and how much more was played are shown as icons and small tags instead of lines of text; explanations are behind the "?" marks. A refined look with restrained motion: pages and dialogs fade in, menus pop from their button, cards lift on hover, covers fade in once loaded; nothing animates when the system asks for reduced motion. Tooltips, small confirmations (such as "Stop managing") and inline alerts share one style; dialogs that run a flow, write saves or ask for a decision (such as "Sync with Ludonimbus") no longer close when you click beside them. Changing artwork opens a side panel, so the page beside it shows each pick at once.
- Improved: the game library can be ordered your own way, by name, play time, recently played, recently synced or what needs you first. With "Custom", drag cards into the order you like (Alt+← / Alt+→ on a focused card, "Move to the front" in its menu).
- New: organize the game library the way Steam does: mark games as favorites, and put them in collections of your own (Collections… in a card's right-click menu, or drop a card on a collection above; right-click a collection to rename or remove it), each with its own filter. Several selected games can be added to favorites or a collection, synced and backed up together (Ctrl+click a card to select it). Favorites, collections and the order are kept in the cloud, the same on every device.
- New: games in the cloud that this PC doesn't have (grey cards) can be deleted: Delete… in a card's right-click menu, or several at once after Select. The saves of every version go to Settings → General & sync → Recently deleted, where they can be put back for 30 days before they are deleted for good; a game that a device uploaded saves to after it was deleted comes back to the library instead of being deleted.
- New: collections sync with Steam both ways (with the Steam plugin, Millennium or Decky): ★ Favorites with Steam's favourites, and each of your collections with Steam's collection of the same name; games can be added, taken out, renamed and deleted on either side. Steam also gets a "Ludonimbus" collection with every library game that is in Steam, which you can rename in Steam or in Settings → Steam, or turn off. Only the library's games are touched, never Steam's own or dynamic collections.
- Improved: when backups a Switch put in its inbox wait for the PC, a notice at the top of the game library says how many, and Take in now takes them in at once; while they're taken in the sidebar shows it, and afterwards a message says how many came in (and any refused, or a failure); the big screen says it with toasts.
- Improved: games only a Switch has (backed up by the Switch itself) get covers automatically too, found by their name and their other versions' names (an emulator's or PC version's, often in English); the images go to the cloud so other devices show them too. Games another device added without images get them the same way.
- Improved: every source in the game library has a logo: games of Epic, GOG, EA and other platforms show their launcher's icon from this PC, and a Switch's own saves show Ludonimbus for Switch's.
- Improved: a game can keep a name in your language and still find its artwork: search for it by its English title in Change artwork and pick an image, and Ludonimbus remembers which game on SteamGridDB it is, searches for that next time, and takes the images it still lacks (background, logo, icon) from it automatically. Steam keeps showing the name you gave the game.
- Improved: a game's versions (Steam, Xbox, Epic, GOG, emulators…) are equals: the one played last is the current one, shown on the card and opened by it, first and lit among the versions' logos (from Ludonimbus's play sessions and Steam's own "last played").
- Improved: the game page starts with the progress: the current save next to the newest ones elsewhere, one button per card when you need to choose; the banner is shorter and states how the game syncs (for example "Syncs at Steam launch, uploads on exit"), and the main button says what it will do; the banner shows more of the art and fades into the page; under the action bar, as in 0.6, are the two cards used most (the Steam card says what starting from Steam does, with Start from Steam right there): Steam auto-sync (Add to Steam) and the game's location, then the save history; game files are on its Settings tab.
- Improved: a game with several versions shows one card per version in its page's progress: the lit one is the version the page is about, another's name opens it, one with saves shows its newest with Use here, and the one played last says "Last played"; a version installed here but not added yet is a dashed card with Add to library. With only this device's saves and nothing to compare, no cards show; with no other device having the game, the devices strip is gone too and its settings are under More. "Add to Steam" says which version it adds (the library card's menu has one row per version that can go there); the Steam store's version is in Steam already and no longer offers it. Next to another version in the library, the name in Steam says the version, such as "Hollow Knight (Epic Games)".
- Improved: game library cards show the most urgent state of any version (conflict, saves missing, updated in the cloud), with a "Needs you" filter, and "N games differ from the cloud" lists the games with newer saves in the cloud. The list view keeps rows even without wrapping; covers come in three sizes.
- Improved: before a Steam launch, "newer progress in another version" and save conflicts show the two saves side by side in a centred window on the desktop too, instead of a text-only system dialog.
- Improved: flat obsidian "Nimbus Vault" desktop UI with original dual-size brand/tray icons and a collapsible sidebar with just three views (Game library, Save conversion, Achievements & shots) plus Handheld mode and Settings at the bottom. What needs you, Sync all and Check again are in the game library; pausing auto-sync and every game's Recently deleted are in Settings → General & sync; renaming this device and removing unused ones are in Settings → Devices; which devices share a game's progress shows on its page's version bar. Achievements & shots gathers achievement progress across games and the cloud screenshots; frontend polling, refreshes and animations pause while the window is hidden in the tray.
- Improved: Settings uses a two-column categorized layout with left navigation and focused panels; device icons tell desktops, laptops, handhelds and the Steam Deck apart by their hardware; the first-run guide ends with the first backup: the first device picks a game, checks its saves were found and backs it up; a second device picks the cloud's games and restores their progress from the cloud; its last step signs in to Xbox and Epic (and Settings → Accounts moved right under the cloud).
- New: play time includes what Steam, Ryujinx (Ryubing), Cemu, the yuzu-family emulators such as Eden, PPSSPP and Dolphin counted themselves (also before Ludonimbus), and every hour counts once: one Steam account on several PCs is one count, a game's versions aren't added up twice, and nothing is worked out from saves. Hover the play time for the breakdown by source and by device.
- New: when Steam zeroes or loses a non-Steam game's play time, the game page says "Steam's playtime is … short" and Restore puts back what Steam had counted: only that one number in Steam's settings file changes, the file is backed up first, and Steam is closed and reopened when needed. Ludonimbus's own total doesn't drop with it.
- Fixed: the Steam plugin now shows the play time of all devices in the Play time field of Steam's game page. It used to change only what the library hover and sorting read, so the game page still showed Steam's own number (or nothing for a game never played from Steam).
- New: a gamepad interface for Windows handhelds. It recognises the Xbox full screen experience and common handhelds (ROG Xbox Ally, Legion Go S / Go 2, Steam Deck OLED and others): opened in the full screen experience or Steam Big Picture, Ludonimbus goes straight to the gamepad interface, and questions when a game starts are full screen too. Text scales to the screen, and PlayStation and Nintendo controllers see their own button names.
- Improved: "Add game" has a tab for each of three kinds of games, each with what is usually set for it. Platform games: the games Steam, the Xbox app, Epic, GOG, EA, Ubisoft, Rockstar, Amazon and Battle.net installed, listed by platform, added one by one, ticked and added together, or all at once; Steam's games are set to Back up or Sync, and other platforms' games can be added to Steam too. Emulator games: the emulator, then its games that have saves (each can get its game file, and they can go into Steam right after). Other games: recomps, PC games of their own and games Ludusavi found saves for; or choose a game's program or folder, add saves alone, or scan a folder. Right after one game is added, what's left to set for it follows: where its saves are (how they were found, how much is here), Add to Steam (it then syncs by itself when started from Steam) and its cover, one button per row; Done opens the game. Steam's games are never added by themselves, and "Back up the saves of Steam games too" in the first-run guide starts unticked. A platform that wasn't found can be scanned for in the folders it usually uses on each drive, or you choose the folder it installs games to, which also brings back games left on another drive after reinstalling Windows; its Location lists the folders the platform itself installs games to; Settings → Steam → "Other game platforms" has the same. Saves of games that were uninstalled sit at the bottom under "Saves only, game not installed", tagged with their platform. "Find the saves" suggests places from Ludusavi's database, the game's engine (Unity, Unreal, Godot, Ren'Py, GameMaker, RPG Maker), Steam's cloud folder and Wine prefixes, with the likely one already ticked for you to confirm, and links to the save locations on PCGamingWiki; when nothing is found it says how else to find them. Picking an emulator's program or a game file (.nsp, .xci, .iso, .rvz…) is recognised.
- New: the Epic Games Launcher installed per user since 2025 (in `AppData\Local\Epic Games\Launcher`) is recognised: its own install records and default install folder are read, so games on another drive no longer need their folder chosen, and they carry Epic's own names ("Alan Wake 2", not the folder's "AlanWake2"). Epic's cloud save folder serves as the save location too, so Epic games Ludusavi's database doesn't know still have their saves found.
- Improved: spaces, punctuation and Roman numerals no longer stop saves and artwork from being found by name: "AlanWake2" and "Alan Wake 2" both match "Alan Wake II" in Ludusavi's database (aliases count too); a name written in one piece is split apart when SteamGridDB finds nothing for it, and Ludusavi's name for the game is searched as well.
- Improved: games added by hand are recognised as their platform's too (Epic Games, Xbox…), and the game library files them under it.
- Fixed: changing artwork was slow: every pick waited for the Steam plugin, half a minute when the plugin took the request and never answered. A pick now shows at once and goes into Steam in the background; when the plugin doesn't answer within 8 seconds Steam's files are written instead, and after a failure it isn't waited for again for ten minutes; every step inside the plugin has a time limit, so it can't get stuck. Opening Change artwork again doesn't search again, and every tab with an image is ticked, automatic ones included.
- Improved: "handheld mode" is now "big screen mode", for handhelds and TVs alike. Opened in SteamOS Game Mode, DroidDeck or the Xbox full screen experience, Ludonimbus starts in it; the setting is Automatic / Always open the big screen / Never, and Always really always does; opened again from Game Mode while Ludonimbus sits in the tray, it switches to the big screen too. The big screen is laid out like RecompLauncher's: a row of sections at the top (game library, save conversion, achievements & screenshots, add games, settings) that LB / RB go through, the art of the game in view behind; the game library leads with the highlighted game shown large and a row of wide pictures of the ones played last, and X opens Filter & sort; a game's page has its actions on the left (Play, Sync, achievements & screenshots, game settings) and its details on the right (last sync, play time, saves here, achievements, devices, online auto-sync, Steam), and X opens its options: favorite, add to a collection, a named backup, Add to Steam / Steam auto-sync, online auto-sync, misdetected, stop managing. Each game's achievements (linking the trophy data found), screenshots and settings (its location found automatically or picked with the file browser, Steam, stop managing) work with the controller too. Big screen Settings follow RecompLauncher too: one list in groups, the highlighted setting explained large on the right; change the language, cloud update notifications and starting with Windows, see the devices (removing an old one's record), recently deleted (put back or delete for good), turn on Switch connections and pair one, and report a problem. Save conversion is on the big screen too: pick a game and which version's saves go into which, see how the files match before they're written, and undo a recent conversion. Button glyphs follow the controller (Xbox, PlayStation, Nintendo or Steam Deck, or your choice), drawn as on the real controllers (Kenney's Input Prompts) and lined up with their labels, the triggers, Start and Select join in, the right stick scrolls, and moving and pressing make small sounds (can be turned off). In the game library LB / RB go through all games, favorites, collections and each platform, X sorts (played last, name, play time) and Y searches with the big screen's own keyboard; Start opens a menu. A game's page has Play: games added to Steam start through Steam, the others through Ludonimbus's launcher, which syncs before and after. The screen updates right after a background sync or when a game exits.
- New: big screen mode's menu has Achievements & shots (LB / RB switch between achievement progress and screenshots, A shows one large) and Add games (games found on this device that aren't in the library: A ticks, Y adds them together). Its settings rename this device with the on-screen keyboard, pause auto-sync and check for updates; a game's page shows its achievement progress, which devices have it, and the online auto-sync switch.
- New: big screen mode has its own getting started guide, so a handheld is set up with the controller from the first run: connect a cloud (every one the desktop has: Nutstore, WebDAV and S3 typed on the on-screen keyboard, with a QR code that opens Nutstore's app-password page on a phone; Google Drive with a code shown on screen and entered on a phone; Quark and Baidu Netdisk scanned in a sign-in window; a local folder picked with the big screen's own file browser, an SD card too), then back up a first game or restore the cloud's games, then set up the device (its name, Ludonimbus in Steam, and on Linux the Decky plugin and the background service). Settings connects and changes the cloud, installs the Decky plugin, turns on the background service and opens the guide again; while no cloud is connected the library starts with "Connect a cloud". Add games adds an emulator (by its folder) and scans a folder; a game only in the cloud can be restored to this device; restoring game files picks their place and the files that weren't uploaded right there. The on-screen keyboard gained symbols (@ / _ …) and showing or hiding a password. Only finding a game's saves by hand is left to desktop mode.
- New: report a problem in one click. "Recognised wrongly…" in a game card's menu and the game page's More, "Report the missing rule" in Cross-platform, "Report the saves not found" when Find the saves finds nothing, and Feedback in Settings → About all write the report for you: the game, its platform and rule, its save files' names and sizes, the version and the latest log lines, with your user name, e-mail addresses and tokens taken out; change anything before it goes. "Send to the developer" needs no GitHub account: it opens a public issue on GitHub through the developer's server, and can attach the game's saves (for the developer only, deleted after 90 days). Or "Open on GitHub", with the text on the clipboard.


Emulators

- New: add an emulator: in Add game → Emulator games, choose the folder an emulator is in (a portable one too). Ludonimbus works out which emulator it is and where it keeps saves, and lists all its games: the ones with saves, and the ones in its game folders (its own settings, RecompLauncher's ROM folders) that have none yet. Tick them to add them; one without saves starts being backed up once you've played. Only game saves are backed up, never the emulator.
- New: with the library grouped by platform, an emulator's group has "Manage": change the emulator's program (its games follow), see where its saves are, add folders with its games, turn Ludonimbus's management of each game on or off, hide games you don't want to see, add new games by themselves once they have saves, and switch an emulator synced as a whole to game-by-game sync.
- New: Ryujinx's successor Ryubing shows as Ryubing, and on Linux its Flatpak is found too. Games in Eden and the other yuzu-family emulators that only had a number are named after their game file when it's found. The game page's Files show where the game file is.
- New: for PSP, GameCube and Wii games you've played on RetroAchievements, the game page's achievements suggest which game it is, linked with one click.

Other platforms

- New: Settings → Accounts. Sign in to Xbox (by entering a code on Microsoft's page), and Xbox app games show the play time Xbox counted (consoles included) and their achievements, linked by themselves for the games the account played, read in as soon as you sign in. The RetroAchievements account moved here too. The sign-in is kept on this device only and never goes through the developer's servers.
- New: sign in to Epic Games in Settings → Accounts too (on Epic's own login page, in a window that keeps nothing), and games the Epic Games Launcher installed add the play time Epic counted. Epic has no public way to read achievements, so they aren't read.
- Improved: games the Epic Games Launcher or GOG installed are told apart by the platform's own install records, also in a folder of your choosing; with the Steam and Epic versions of a game on one PC, the Epic version no longer takes the saves in the Steam account's folder for its own.
- Fixed: the x86-64 AppImage could open a blank window or quit at startup in DroidDeck on Android.
- New: Feedback at the bottom of the sidebar: pick what it's about (a missing rule, a misdetected game, saves not found, a conversion that fails, something else), and Ludonimbus writes in what it knows for you to read, change and send to the developer or open on GitHub. The quickest way to report a game the built-in rules don't cover yet.
- Improved: a library card says its status in words with an icon (✓ Synced, ↑ Not uploaded, ⚠ Conflict…), not just a dot; the big screen's statuses have icons too.
- Improved: the name "Ludonimbus" is set in the logo's pixel letters, as on its Steam images (sidebar, big screen, the website's header).
- Improved: rename a game any time: only the name shown changes, in Ludonimbus and in Steam (through the Steam plugin while Steam runs, or asked once to close Steam without it); its other versions, saves and artwork are still found by its original name (the databases'), so a rename never parts it from its other versions.
- Improved: the game page's Steam card says which version is in Steam (with its icon: Xbox, Epic, an emulator or a recompilation's launcher each have their own) and what Steam calls it, with a click to put it right when it differs; Repair shortcut is always there (a shortcut Ludonimbus made that's gone from Steam is made again), so is Rename, Restore play time when Steam counts less than it had, and Restore achievements when Steam shows them wrong (the achievement source is read again and Steam's game page shows what was read; both are in the big screen's game settings too); another version of the game in Steam is said too, a click away.
- New: click a game's play time on its page for the Play time panel: where the time comes from (what Steam, Epic and Xbox counted for the account, each device's emulator counts, the sessions Ludonimbus recorded itself) and how long each device played. Something counted wrongly (another game's Steam app, say) can be left out; for missing time, pick a platform under Missing time? and count this game among the ones it counted time for. The corrections go to the game's other devices, so every device counts the same.
- Fixed: dragging a card in the game library did nothing: the browser's own image drag took the pointer away from the cover. Now press and drag a card: onto Favorites, a collection or New collection to add it (a new collection is named on the drop), or beside another card to place it, in any order (the library switches to Custom when you drop); dragging to the top or bottom of the page scrolls it.
- Fixed: the Millennium Steam plugin never got its answers to Ludonimbus: changing artwork, the shortcut's icon and reading Steam Cloud all waited until they timed out ("no answer from the Steam plugin" in the log), and collections never synced with Steam. Millennium sends a request with no content in chunks, which the local API refused; it takes them now, and the plugin sends some content.
- Fixed: a collection deleted or renamed came back a while later. On a slow cloud (refreshing the library takes about a minute on Google Drive after Ludonimbus opens), the refresh ended with what it had read before the change; changes made on this device during a refresh (collections, favorites, the order, a game just added) now stay. Deleting and renaming a collection also shows at once, and goes back if it couldn't be written.
- Fixed: after an update, the taskbar, the Start menu and the desktop shortcut kept the old icon (Windows' own icon cache). The first time a new version opens, it now has Windows read the icons again.
- Fixed: in DroidDeck only the d-pad worked in the big screen: on Linux Ludonimbus reads all of a controller's buttons itself (also of one WebKitGTK knows only part of), counted only while its window is in front. DroidDeck's desktop mode has no controller, so Ludonimbus opened there starts in the desktop view; and the big screen works by touch and mouse too: tap a section at the top, Back or the menu button, and a button hint at the bottom does what its button does. Controllers work in the Flatpak too.
- New: Linux and Steam Deck (preview): the desktop app, background sync in Gaming Mode and a Decky plugin. The quick access panel starts the background service, lists and syncs every game, settles any game's conflict, syncs all, pauses and resumes syncing and keeps a save, with live status and covers. Scanning and the save finder look at SD cards and other drives; the background service runs at low priority and keeps running after logout. There is also a Flatpak package (preview).
- New: DroidDeck and ARM Linux: every release has x86-64 and ARM64 (aarch64) AppImages on their own (`Ludonimbus-<version>-<arch>.AppImage`); DroidDeck's "Import from GitHub" picks the ARM64 one. Linux builds update themselves in the app too, and the background service moves to the new version with them.
- New: install the Decky plugin from Settings → Big screen & Switch in one go: a terminal opens, type your password when asked and it's done; without Decky Loader its official installer runs first. Or "Save ZIP" and install it from Decky's developer settings (or DroidDeck's plugin import). With just the AppImage downloaded, the background service can be turned on in the same place, so Game Mode keeps syncing.
- Improved: Ludonimbus's own shortcut that "Add to Steam" makes inside an AppImage points at the AppImage file, not at a temporary place that is gone once it closes; ones added before are put right by themselves. The background service follows the AppImage too, when it moves or a newer one is installed.
- Improved: Linux finds more emulators: the home folder's Applications and EmuDeck's Emulation/tools, installed Flatpaks, programs on PATH, and Steam ROM Manager shortcuts made with EmuDeck's launchers. An emulator's logo is the icon your desktop shows for it (Flatpaks, launchers AppImage managers made, system packages).
- Improved: a new device is named after its model (Steam Deck, Steam Deck OLED, DroidDeck) instead of "steamdeck" on every Deck; DroidDeck counts as a handheld.
- Improved: when a game's saves are all gone on this device (deleted, SD card removed), an empty save is never uploaded; it shows "Saves missing here" with "Restore from cloud", and a Steam launch restores them.
- New: a homebrew client on the Switch syncs saves with Ludonimbus on your PC over the local network (preview), in an app that looks and works like the Switch's own menus, in English and Chinese: a tab per user that syncs, games with their icons and statuses; Back up never overwrites; "Take a save…" picks one from this Switch, kept saves, your other Switches or the PC's version, keeps a copy first, and can be undone. A game with no save on this Switch yet gets one, and a save too small is made bigger. Users with the same name share saves across Switches; the Switch's name, which users sync and whether a user is kept separate are set on the PC under Settings → Switch. Needs Switch client 0.3.0.
- New: a Switch can reach the cloud directly (turned on per Switch under Settings → Switch on the PC): while the PC is off, the Switch puts its backups in its inbox in the cloud and the PC takes them into the save library when it runs next; the PC puts each game's newest save in the Switch's outbox, along with the newest save of the game's Ryujinx, Eden, recompiled and (for games with a rule) PC versions, converted where needed, and the Switch takes them from there. Back on the network, the Switch has the PC take its inbox in at once. Works with WebDAV (Nutstore too), S3 and Google Drive (a sign-in made for that Switch alone, revocable on its own); Quark, Baidu Netdisk and local folders keep going through the PC on the network. Needs Switch client 0.3.0.

Security and reliability

- Improved: game backups are for third-party games only (emulated, recompiled, added by hand); games a store installed download from the store again. An emulated game backs up the game itself (a Switch game takes along the update Ryujinx uses and its DLC) and its settings; the emulator itself isn't backed up any more. A recompiled game's program is off by default (RecompLauncher downloads it again) and can be ticked. Older versions with an emulator in them still restore; the game page says so once and can delete them to free the space (once confirmed, and only when a newer version is there).
- New: big game files don't have to be uploaded (Backup settings → Files not uploaded). For one already in your cloud (a folder you keep games in, say), the backup keeps only where it is there and restoring downloads it from there; "Find in the cloud…" matches them by name and size in one go. Local or synced folders, WebDAV (Nutstore too), S3, and Quark and Baidu Netdisk through OpenList work; Google Drive and your own Baidu app can't see files outside Ludonimbus's folder, and that's said. Or keep only its checksum: restoring asks you for the file and checks it's the same one, and a small attachment (4 MB at most, such as a note on how to get it again) opens with the system's program. When the copy in the cloud changes or goes away, the next backup uploads the file as usual.
- New: big screen mode's game page backs up and restores the game files (restoring to where they were last time; where that isn't known the folder is picked with the file browser, and files that weren't uploaded are given there too).
- Improved: game backups never contain keys, firmware, BIOS or a console's system storage (NAND and the like): these files next to a portable emulator, or keys lying next to a ROM, are never uploaded, and the "Also back up keys, firmware and BIOS" option is gone. Versions backed up before still restore.
- Improved: restoring saves or game files writes only to the game's save locations and the folders you pick; a tampered version in the cloud or a shared save can no longer put files anywhere else.
- Improved: the Switch LAN connection, the Google Drive sign-in page and the app's pages are harder for other programs on the network or this PC to abuse; "open" only opens web pages and folders and never runs a program.
- Improved: backing up big games and uploading big files to Google Drive and Baidu Netdisk use less memory.
- New: a save version whose content is missing in the cloud is marked "Incomplete": it is never downloaded or restored, any device that still has the content puts it back, and one that can't be completed goes to Recently deleted after 14 days.
- Improved: S3 and WebDAV clouds that are busy for a moment are tried again after a short wait.
- Fixed: a power cut could leave the settings file empty; after the PC woke from sleep, two programs could change the settings at once and lose a change or a sign-in.
- Fixed: on Windows, if another program (a virus scanner, the indexer) had the state file open at that moment, every game's sync record could be lost.
- Fixed: a local folder or NAS cloud that couldn't be read was taken for an empty cloud.
- Fixed: Baidu Netdisk took a file that had just been replaced for missing; Google Drive used an expired sign-in after the PC slept; Quark went offline after running for a long time.
- Fixed: a game backup that started while another device cleaned up the cloud could have its new data deleted.
- Fixed: games started directly, through an emulator or the Xbox app could be synced or backed up while they ran.
- Fixed: on Windows, games running as administrator were taken for not running.
- Fixed: with a game installed both from Steam and from the Xbox app, the Xbox version took the Steam version's save folder for its own and never saw its own saves; the Steam version could pick up the Xbox version's save containers. Each now keeps to its own saves, and the Xbox version finds its containers even for new games Ludusavi's database has no Xbox path for yet.
- Fixed: the fallback achievement popup appeared only once per run; closing the Quark sign-in window cancelled the sign-in only after 10 minutes.
- Fixed: screenshots without a thumbnail were blank in the gallery; adding a game by hand on Windows filled in the program itself as its install folder.
- Fixed: "Add" did nothing after choosing a game in Ludusavi's database; Ludonimbus itself showed up as a game once added to Steam.
- Fixed: on a Steam-installed game's page, the Ludonimbus item sat lower than Steam's own items and was cut off.
- Improved: Ludonimbus's own achievement window is off by default: in full-screen games it appeared as well as Steam's achievement popup. Turn it on under Settings → Achievements if you want it.
- Fixed: on Linux (the Flatpak too), the game folders set in Dolphin are found, and adding a Dolphin game fills in the game file it starts.
- Fixed: Linux devices are named after the computer instead of all being "My PC", and choosing a program by hand on Linux accepts AppImages and programs without an extension.
- Fixed: renaming another device no longer drops what a newer version wrote into that device's record.

Notes

- Upgrading from 0.6 needs nothing from you: none of the old files in the cloud are touched, and games, saves and play time carry over. Update all your devices to 1.0: a device still on 0.6 can't see saves made by 1.0.
- A terms of service page was added; the privacy policy is more complete.
- Ludonimbus won't have a Baidu app of its own (Baidu's open-platform review is not being pursued): Baidu Netdisk signs in through OpenList (see above), or with your own Baidu app.

## 0.6.2

### 中文

- 改进：没有自己图标的成就（例如根据存档判断的时之笛、旷野之息的成就）不再显示空白方块，改为显示游戏的图标：Steam 里的图标、在 Ludonimbus 里选的图标、Steam 快捷方式的图标，或者游戏程序里的图标；都没有时显示一个奖杯符号。Ludonimbus 里的成就列表、Steam 游戏页和解锁提醒都会用上。

### English

- Improved: achievements without an icon of their own (such as those Ludonimbus tells from saves for Ocarina of Time and Breath of the Wild) no longer show an empty square. They show the game's icon instead: its icon in Steam, the one chosen in Ludonimbus, the Steam shortcut's icon, or the icon built into the game's program; a trophy glyph when there is none. This applies to the achievement list in Ludonimbus, the game's Steam page and unlock popups.

## 0.6.1

### 中文

- 改进：游戏库的封面上不再叠加来源图标，封面完整可见；「显示选项」里的「显示来源标识」开关也随之去掉。列表视图仍在游戏名下方写着来源。
- 改进：分类、分组标题和列表里的标志换成模拟器、重编译和 Xbox App 自己的图标，直接从这台电脑上装好的程序里读取，不再用 Ludonimbus 自己画的机型图标；程序不在这台电脑上时只显示名字。
- 新增：「显示选项」里可以关掉「显示分类」，隐藏游戏库上方的分类。

### English

- Improved: library covers no longer have a source icon on top, so the art is fully visible; the "Show source badges" switch under View options is gone with it. The list view still shows each game's source under its name.
- Improved: categories, group headings and the list now show the emulators', recomps' and the Xbox app's own icons, read from the programs installed on this PC, instead of device icons drawn by Ludonimbus; when a program isn't on this PC, only its name is shown.
- New: turn off "Show categories" under View options to hide the categories at the top of the library.

## 0.6.0

### 中文

- 新增：游戏时间。每台电脑记录自己玩了多久（从 Steam 启动的和直接打开的都算），同步到云盘后所有设备相加；第一次使用时导入 Steam 已经记录的时间。游戏库和详情页显示总时间，鼠标悬停看各设备明细；Steam 里显示的游戏时间也换成所有设备的总时间。
- 新增：Steam 截图同步（默认关闭，在「设置 → Steam → 截图同步」打开）。从 Steam 截的图会上传到云盘；选「上传并下载」时，其他电脑截的图会放进这台电脑同一个游戏的 Steam 截图文件夹。详情页新增「截图」标签，本机和云端的截图都能看。
- 新增：在 Steam 游戏页点「Ludonimbus 云存档」，直接列出云存档的版本历史，可以恢复到任意版本，不用打开 Ludonimbus。
- 新增：游戏来源。游戏库的封面角落用图标标出每个游戏来自哪里（Dolphin、Ryujinx 等模拟器各用所模拟机型的图标，重编译 / 移植，PC 游戏，Xbox；鼠标悬停显示名字），可以按来源筛选，或在「显示选项」里按来源分组；每个分组可以一键「全部同步」「全部备份」，同一个模拟器的游戏一起管理。标识可以关掉；在游戏的「设置」里可以把游戏放进自己起名的分组（例如手动添加的模拟器游戏）。
- 新增：首次使用引导多了一步「在 Steam 中显示云存档状态」，可以在引导里直接安装 Steam 插件，也可以跳过。
- 新增：游戏本体备份。在游戏详情页的「游戏本体」卡片把游戏备份到云盘（不含存档、日志和缓存），以后只上传改动的部分。模拟器游戏分成程序、游戏文件、设置和 mods 几部分（可选再加密钥和固件），几个游戏共用的模拟器只传一次。游戏删了或换了电脑，可以在 Ludonimbus 或 Steam 游戏页「从云端安装」，装好后存档自动拉取。设置里新增「云盘测速」；百度网盘非会员下载很慢，备份前会提示。
- 新增：成就。读取 shadPS4、Lantern、RPCS3 的奖杯和 RetroAchievements 的记录，也能根据存档判断成就（Switch 游戏用社区的 TrophyNX 规则，时之笛 Longshot 用 Ludonimbus 自带的规则）。Steam 游戏页显示进度和成就列表，游戏中解锁时弹出 Steam 的成就提醒，记录在多台电脑之间同步。PS4 游戏的官方奖杯名称需要在 shadPS4 或「设置 → 成就」里填写 PS4 奖杯密钥，没有时显示编号和图标。

### English

- New: playtime. Each PC records how long you play (started from Steam or directly), and the cloud adds it up over all your devices; the minutes Steam already counted are imported the first time. The library and the game page show the total, with a per-device breakdown on hover, and the playtime Steam shows for the game becomes the total too.
- New: Steam screenshot sync (off by default; turn it on in Settings → Steam → Screenshot sync). Screenshots taken in Steam are uploaded to your cloud; with "upload and download", screenshots from your other PCs go into this PC's Steam screenshot folder of the same game. The game page has a new Screenshots tab showing screenshots on this PC and in the cloud.
- New: click "Ludonimbus Cloud Saves" on a game's page in Steam to see the version history of its cloud saves and restore any version, without opening Ludonimbus.
- New: game sources. An icon in the corner of each cover shows where the game comes from (an emulator such as Dolphin or Ryujinx, drawn as the device it emulates; a recomp or port; a PC game; Xbox), with the name on hover. Filter the library by source, or group it by source under View options; each group has "Sync all" and "Back up all", so all games of one emulator are managed together. The badges can be turned off, and a game's Settings tab can put it in a group you name (for example an emulator game you added by hand).
- New: the first-run guide has an optional step that installs the Steam plugin, so cloud save status shows in Steam.
- New: game backup. Back up a game to your cloud from the "Game files" card on its page (saves, logs and caches left out); later backups upload only what changed. Emulator games are split into the program, the game files, and settings and mods (optionally keys and firmware too), so an emulator shared by several games is uploaded once. After deleting a game or on a new PC, "Install from the cloud" in Ludonimbus or on the game's Steam page puts it back, then pulls the saves. Settings has a new cloud speed test; Baidu Netdisk without a membership downloads slowly, and you're told before backing up.
- New: achievements. Ludonimbus reads trophies from shadPS4, Lantern and RPCS3 and your RetroAchievements records, and can tell achievements from saves (community TrophyNX rules for Switch games, Ludonimbus's own rules for Ocarina of Time on Longshot). The game's Steam page shows progress and the list, Steam's achievement popup appears when one unlocks in game, and records sync between your PCs. Official PS4 trophy names need a PS4 trophy key, set in shadPS4 or in Settings → Achievements; without one you see numbers and icons.

## 0.5.0

### 中文

- 新增：夸克网盘一键连接（实验性）。在「设置 → 云盘」用夸克 App 扫码登录，Ludonimbus 会下载开源工具 OpenList（只在第一次，约 57 MB，校验 SHA-256），在本机后台运行它，自动挂载夸克并连接。存档放在网盘的「Ludonimbus」文件夹里；登录失效时扫码重新登录即可。夸克的登录信息只保存在本机，断开时删除。
- 新增：英文界面。默认跟随 Windows 的显示语言，可以在「设置 → 语言 / Language」切换，立即生效；托盘菜单、从 Steam 启动时的弹窗和 Steam 里的云存档状态也跟着切换。
- 新增：首次使用引导。第一次打开时介绍功能、问你的用途，带你连接云盘、填写 SteamGridDB API Key，最后可以直接扫描本机游戏。每一步都能跳过，在「设置 → 关于」里可以重新打开。
- 新增：使用文档网站 <https://shupian0510.github.io/Ludonimbus/>，中英双语，每个功能都有图文说明。「设置 → 关于」里加了文档、GitHub 和反馈问题的链接。
- 改进：WebDAV 服务器返回 5xx 错误时，提示里会带上服务器给出的原因。

### English

- New: one-click Quark (experimental). Scan a QR code with the Quark app in Settings → Cloud; Ludonimbus downloads the open-source OpenList (only the first time, about 57 MB, SHA-256 checked), runs it in the background on this PC, mounts Quark and connects to it. Saves go in the "Ludonimbus" folder of your drive; when the sign-in expires, scan again. The Quark sign-in stays on this PC and is deleted when you disconnect.
- New: English interface. It follows the Windows display language and can be changed in Settings → Language / 语言, right away; the tray menu, the dialogs shown when a game starts from Steam and the cloud status inside Steam follow it too.
- New: a first-run guide that introduces Ludonimbus, asks what you use it for, helps you connect a cloud and enter a SteamGridDB API key, and ends with a scan of this PC. Every step can be skipped; reopen it from Settings → About.
- New: documentation site at <https://shupian0510.github.io/Ludonimbus/> in Chinese and English, with step-by-step screenshots. Settings → About links to it, to GitHub and to issue reporting.
- Improved: WebDAV 5xx errors now include the server's message.

## 0.4.0

### 中文

- 新增：「添加游戏 → 扫描本机」一次列出 Steam 里的非 Steam 游戏、Epic / GOG / Xbox 应用安装的游戏、RecompLauncher 安装的游戏、模拟器里有存档的游戏，以及 Ludusavi 数据库里本机已经有存档的游戏，勾选后批量添加。Steam 云已经在同步的游戏单独列出。放在别处的游戏可以「扫描文件夹…」。
- 新增：找存档向导。认不出的游戏可以搜索 Ludusavi 数据库、从常见位置里挑、「玩一下再找」（启动游戏存一次档，列出刚才被写入的文件夹），或者手动选文件夹；存档很大、可能含有缓存时会提醒。
- 新增：一键加入 Steam。不在 Steam 里的游戏可以单个或批量加入 Steam，并自动开启云存档同步。Ludonimbus 建的快捷方式可以在详情页移除。
- 新增：从 SteamGridDB 自动配好或手动挑选封面、背景、Logo 和图标（需要你自己的 API Key，在设置里填写），也可以用本地图片；详情页可以随时更换封面。
- 新增：只找到存档的游戏，会自动去 Epic、GOG、Xbox、已安装的程序和常用游戏文件夹里找游戏位置；详情页的「自动查找…」也能用。选游戏程序时可以直接打开 Steam、Xbox、Epic、GOG、EA、Ubisoft 的安装目录。
- 新增：Xbox 应用（PC Game Pass）的游戏通过 `gamelaunchhelper.exe` 启动，Ludonimbus 等游戏本身退出后再上传存档。
- 新增：模拟器按游戏同步。Dolphin、Cemu、Azahar / Citra / Lime3DS、RPCS3、shadPS4、PPSSPP、Vita3K、RetroArch、Ryujinx 可以只同步一个游戏的存档：扫描会列出模拟器里有存档的游戏，Steam 快捷方式带游戏文件时自动读出游戏 ID。Ryujinx 换电脑后会自动在当前用户档案下新建存档。
- 新增：内置规则扩充到 19 个模拟器和 140 多个重编译 / 移植游戏（大部分来自 RecompLauncher 的游戏目录）；RecompLauncher 建的 Steam 快捷方式也能认出。

### English

- New: "Add game → Scan this PC" lists non-Steam shortcuts, games installed by Epic, GOG, the Xbox app and RecompLauncher, games with saves inside emulators, and games from Ludusavi's database that have saves on this PC, ready to add in bulk. Games Steam Cloud already syncs are listed apart. Games kept elsewhere can be found with "Scan folder…".
- New: a save finder for unknown games: search Ludusavi's database, pick from common locations, "play and find" (save once in the game and see the folders it wrote to), or choose a folder by hand. Very large saves that may include caches are flagged.
- New: one-click "Add to Steam" for games that are not in Steam, one by one or in bulk, with cloud saves turned on. Shortcuts made by Ludonimbus can be removed from the game page.
- New: artwork (cover, background, logo, icon) picked automatically or by hand from SteamGridDB with your own API key (set in Settings), or from local images; the cover can be changed on the game page at any time.
- New: games found by their saves are looked up in Epic, GOG, Xbox, installed programs and common game folders to find where they are installed; "Find automatically…" on the game page does the same. The program picker opens Steam, Xbox, Epic, GOG, EA and Ubisoft install folders in one click.
- New: Xbox app (PC Game Pass) games start through `gamelaunchhelper.exe`, and saves are uploaded after the game itself exits.
- New: per-game saves for emulators. Dolphin, Cemu, Azahar / Citra / Lime3DS, RPCS3, shadPS4, PPSSPP, Vita3K, RetroArch and Ryujinx can sync a single game: the scan lists games with saves inside the emulator, and shortcuts that start a game file are recognised by its game ID. On another PC, Ryujinx gets a new save for the current user profile automatically.
- New: built-in rules for 19 emulators and 140+ recomps and ports (mostly from RecompLauncher's catalog); Steam shortcuts made by RecompLauncher are recognised.

## 0.3.0

### 中文

- 新增：WebDAV 云盘。支持群晖、威联通等 NAS，坚果云、Nextcloud，也可以通过 OpenList / AList 接入百度网盘、阿里云盘、夸克等。设置页提供常用服务的填写示例，保存前可以先「测试连接」。
- 新增：S3 兼容存储，例如 NAS 上的 MinIO、阿里云 OSS、腾讯云 COS、Cloudflare R2。
- 新增：换云盘时，可以一键把原来云盘里的全部存档和历史版本复制到新云盘。中途断开也没关系，再点一次会从没复制的部分继续；原来的云盘不会被修改。
- WebDAV / S3 的密码保存在 Windows 凭据管理器里，不写入配置文件，断开时删除。
- 百度网盘一键登录已经开发完成，正在等待百度开放平台审核，通过后会在后续版本中开放。

### English

- New: WebDAV clouds: NAS (Synology, QNAP…), Jianguoyun, Nextcloud, and Chinese netdisks such as Baidu, Aliyun and Quark through OpenList / AList. The settings page has presets for common services and a "Test connection" button.
- New: S3-compatible storage such as MinIO on a NAS, Aliyun OSS, Tencent COS and Cloudflare R2.
- New: when you switch clouds, Ludonimbus offers to copy every save and its full history to the new cloud. An interrupted copy picks up where it stopped, and the old cloud is never changed.
- WebDAV / S3 passwords are kept in the Windows Credential Manager, never in the config file, and removed when you disconnect.
- One-click Baidu Netdisk sign-in is ready and waiting for Baidu's open-platform review; it will be enabled in a later update.

## 0.2.0

### 中文

- 新增：在 Steam 里显示云存档状态。在「设置 → 在 Steam 中显示云存档状态」点「一键安装」，Ludonimbus 会从 GitHub 下载并校验开源插件框架 Millennium，安装到 Steam，再启用 Ludonimbus 插件。之后 Steam 游戏页的「开始游戏」栏会显示「Ludonimbus 云存档：已是最新」这类状态，从 Steam 启动、游戏中、上传中都会实时显示，也可以直接点同步按钮，或点它打开 Ludonimbus。
- 插件只负责显示，不接触网盘账号；需要 Ludonimbus 在托盘中运行。可以随时在设置里移除插件，Ludonimbus 更新时插件也会自动更新。
- 改进：同一个游戏不会再同时运行两次同步（界面、后台监视和 Steam 里的同步按钮共用一把锁）。

### English

- New: cloud save status inside Steam. In Settings → "Show cloud save status in Steam", click "Install". Ludonimbus downloads and verifies the open-source Millennium plugin framework from GitHub, installs it into Steam and enables the Ludonimbus plugin. The play bar of a game's library page then shows the status ("Ludonimbus cloud saves: up to date"), live while launching, playing and uploading, with a sync button; clicking it opens the game in Ludonimbus.
- The plugin only displays information and never touches your cloud account; Ludonimbus must be running in the tray. The plugin can be removed in Settings at any time and is updated together with Ludonimbus.
- Improved: the same game is never synced twice at once (the app, the background watcher and the sync button in Steam share one lock).

## 0.1.2

### 中文

- 新增：「游戏进程退出就上传，不等启动器关闭」，可以在每个游戏的「设置」里开关。适合启动器会一直开着的游戏：游戏一关就上传，关闭启动器时再检查一次。塞尔达传说：时之笛（Longshot）默认开启。
- 不经过 Steam、直接打开游戏时，托盘里的后台监视也遵循这个设置。
- 游戏设置页的「游戏进程」会显示内置规则里的进程名。

### English

- New: "Upload when the game process exits, without waiting for the launcher to close", configurable per game in its settings. Useful for launchers that stay open: saves are uploaded as soon as the game closes and checked again when the launcher closes. On by default for The Legend of Zelda: Ocarina of Time (Longshot).
- The tray watcher follows the same setting for games started outside Steam.
- The "Game process" field shows the process names from the built-in rule.

## 0.1.1

### 中文

- 修复：从 Steam 启动塞尔达传说：时之笛后，退出游戏要等最长 60 秒才上传，期间 Steam 一直显示「运行中」。原因是规则把 Longshot 一直留在磁盘上的锁文件当成「游戏还在写存档」；现在只有锁文件正被占用时才等待，最多 20 秒。
- 修复：在 Steam 里点「停止」强制结束后，存档没有上传。现在托盘里的 Ludonimbus 会发现并立即补传。
- 改进：从 Steam 启动游戏前的同步更快：Google Drive 文件夹 id 缓存到本地，设备信息等记录改到游戏退出后再更新。
- 改进：启动器运行超过 20 秒时，退出后不再额外等待 8 秒。
- 改进：游戏结束后界面自动刷新同步状态；每 10 分钟重新检查一次云端。

### English

- Fixed: after playing The Legend of Zelda: Ocarina of Time from Steam, the upload waited up to 60 s after exit while Steam kept showing the game as running. The rule treated Longshot's leftover lock file as "still writing saves"; Ludonimbus now only waits while a lock file is actually in use, for at most 20 s.
- Fixed: saves were not uploaded after pressing "Stop" in Steam. The Ludonimbus tray app now notices and uploads right away.
- Improved: faster sync before launching from Steam. Google Drive folder ids are cached locally, and bookkeeping happens after the game exits.
- Improved: no extra 8 s wait after exit when the launcher ran for more than 20 s.
- Improved: statuses refresh automatically after a game exits, and every game is re-checked against the cloud every 10 minutes.

## 0.1.0

### 中文

第一个版本。

- 像 Steam 云存档一样同步非 Steam 游戏的存档：从 Steam 启动前拉取，退出后上传。
- 云盘：一键连接 Google Drive（存档在你自己的 Drive 里），或者任意文件夹（Google Drive / OneDrive 电脑版同步的文件夹、NAS、移动硬盘）。
- 版本历史：每个版本记录时间、设备名和触发方式，可以恢复、导出 zip、锁定、写备注；自动清理旧版本，手动备份永久保留。
- 冲突处理：两台设备都改过存档时让你选择，没选的那份也保留在版本历史里。
- 离线可用：连不上云端时直接启动游戏，退出后的存档先存在本机，联网后自动补传。
- 模拟器更新不会断：快捷方式只记录游戏 id；解压新版本到新文件夹时自动找到；快捷方式被改动时提醒并一键修复。
- 内置规则：塞尔达传说：时之笛（Longshot）、火焰纹章：万缕千丝（fefw recomp）、Bloodborne（Lantern Engine）；PC 游戏可以从 Ludusavi 数据库搜索添加。
- Steam 风格的游戏库（网格 / 列表），使用你在 Steam 里设置的封面；托盘后台监视不经过 Steam 启动的游戏。
- 应用内自动更新。

注意：安装包暂未进行代码签名，Windows 可能提示「未知发布者」，点「更多信息 → 仍要运行」即可。修改 Steam 快捷方式时需要暂时关闭 Steam（Ludonimbus 会自动关闭并重新打开）。

### English

First release.

- Steam-Cloud-like save sync for non-Steam games: saves are pulled before launching from Steam and uploaded after the game exits.
- Storage: one-click Google Drive (saves live in your own Drive), or any folder (a Google Drive / OneDrive desktop sync folder, a NAS share, a USB drive).
- Version history: every version records the time, device and trigger; restore it, export it as a zip, lock it or add a note. Old automatic versions are cleaned up; manual backups are kept forever.
- Conflicts: when two devices both changed the saves, you choose which one to use; the other one stays in the history.
- Works offline: if the cloud is unreachable the game starts anyway; new saves are kept locally and uploaded later.
- Emulator updates don't break sync: Steam shortcuts only store a game id, a new version extracted into a new folder is found automatically, and edited shortcuts are detected and repaired with one click.
- Built-in rules: The Legend of Zelda: Ocarina of Time (Longshot), Fire Emblem: Fortune's Weave (fefw recomp), Bloodborne (Lantern Engine). PC games can be added from the Ludusavi database.
- Steam-style library (grid / list) using your Steam custom artwork; a tray watcher handles games started outside Steam.
- In-app auto-update.

Note: the installer is not code-signed yet, so Windows may show "Unknown publisher"; click "More info → Run anyway". Changing Steam shortcuts requires closing Steam briefly (Ludonimbus closes and reopens it).
