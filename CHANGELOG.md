# 更新日志 / Changelog

每个版本的说明会原样显示在 GitHub Release 页面和应用内的更新提示里。每一节都必须同时包含 `### 中文` 和 `### English`，CI 每次都会检查。最上面一节是还没发布的下一个版本，随改动一点点写满。发版流程见 [docs/release-process.md](docs/release-process.md)。

Each section is shown as-is on the GitHub Release page and in the in-app update prompt. Every section must contain both `### 中文` and `### English`; CI checks this every time. The top section is the next, unreleased version and fills up as changes land. See [docs/release-process.md](docs/release-process.md).

## 1.0.2

### 中文

- Steam Deck、DroidDeck 和其他 Linux 设备上能自动认出存档位置了。以前的 Linux 版找不到自带的 Ludusavi，只认识有内置规则的游戏。
- 大屏幕里添加游戏：「扫描文件夹…」能看到游戏程序（.exe），选程序或游戏自己的文件夹都能加；认不出存档的游戏也会列出来，按 A 用手柄找存档，很可能的位置已经勾上；加完可以马上加入 Steam。
- 大屏幕的文件浏览器打开时，高亮有时落在「取消」上，按 A 就关掉了，看起来像选了没反应。现在总是先落在第一个文件夹上。
- 在 Deck 上只从 Steam 打开 Ludonimbus 时，更新后启动游戏用的程序也会跟着更新；从大屏幕加进 Steam 的游戏，不会再因为关掉 Ludonimbus 而启动不了。
- 大屏幕的「添加游戏」和新手引导里有了从 Steam 下载的游戏：按 A 勾选，或者按 X 全选，一次加入。设置里可以打开「新装的 Steam 游戏自动备份」。DroidDeck 里放在存储卡和别的 Steam 库里的游戏也能找到。
- Decky 面板：打开的游戏不在游戏库里时，按「加入 Ludonimbus」就能加进来，不用去桌面模式。在游戏模式里直接从 Steam 启动的游戏，退出后也会自动备份；游戏什么时候开始、什么时候结束由 Steam 说了算，从启动器打开的、程序名对不上的也不会漏。
- Decky 面板里就能打开启动前同步，不用关 Steam：加入游戏时选「同步」，或者对已经在库里的按「启动前也同步」，以后启动前先取回最新的存档。Steam 商店的游戏在玩的时候也能选，退出游戏、Steam 云同步完以后自动改好。装了 Decky 插件时，大屏幕里开关「Steam 自动同步」、加入 Steam 也不用关 Steam 了。
- Steam Deck、DroidDeck 和其他 Linux 设备上，不退出游戏也会备份：游戏存档后过一会儿上传一份，Deck 睡眠前也会，拿起别的设备就能接着玩；Decky 面板里随时可以按「立即备份」。只读存档，不往游戏里写；同一局只留最后一份，设置里可以关掉。
- Steam Deck 上，需要你处理时会弹一条 Steam 通知（装了 Decky 插件）：两边都有新的进度、玩完很久还没传上去、游戏开着而别的设备上已经有更新的进度（唤醒后马上会说，先退出再启动就会取回）。一切正常时不打扰。
- 「联网自动同步」在 Steam Deck 的游戏模式里也会在后台取回别的设备的新进度了，以前要开着 Ludonimbus。
- 睡眠的时间不再算进游戏时间：游戏开着放一晚上，只记真正玩的；游戏开着时没电、关机的，记到最后在玩的时候。
- DroidDeck：从 Steam 能打开 Ludonimbus 了，换了 AppImage 版本也一样；Decky 插件自己运行后台服务，不用先打开 Ludonimbus。以前加到 Steam 的，从 DroidDeck 打开一次 Ludonimbus（Steam 关着时）就会自动改好。
- 在 Linux 上，Windows 游戏的存档到 Steam 给它建的 Proton 文件夹里找，写法和 Windows 上一样，两边可以用同一份云存档。
- 扫描文件夹能认出更多游戏，电脑上也一样：程序放在 bind 这类子文件夹里的、多套了一两层文件夹的、文件夹名带版本号或者是中文的。
- 存档放在「保存的游戏」这类文件夹、文件夹名字又和游戏对不上的 Steam 游戏（比如《闪之轨迹 III》）现在也能备份了。以前加进来却一直找不到存档的，在游戏页的「设置」里点「不再管理」，再从 Steam 游戏里重新备份。
- 电脑上用安装程序装的模拟器（比如 PPSSPP）能自动找到了，PSP 和 3DS 游戏会连游戏文件（ISO 等）一起认出来。以前只认到存档的游戏，在游戏页点「自动查找」就能设好程序和游戏文件；游戏文件换了地方也能这样找回来。
- 游戏库：检查完存档、「所有存档安全」出现时，上面的按钮不会再被挤到下一行；窗口最大化或全屏时，游戏和游戏页的内容铺满整个宽度，右边不再空一块。
- 设置文件不见了、坏了，或者被清空了，会自动恢复成上一份：不用重新登录云盘，游戏库也还在。
- 从云端找回游戏库（换电脑、重装、设置丢了以后）：Ryujinx、Cemu 等模拟器里的游戏，《时之笛》这样的重编译游戏和移植版，都能自动对上，不用再手动添加。以前就从 Steam 启动的游戏接回原来的样子，Steam 里的快捷方式照样能用，不会多出一个；同名的别的版本（Xbox 版、移植版）不会再被当成同一个。
- 同一个游戏有 Steam 版和 Xbox 版（或别的平台的版本）时不会再认错：每个版本是哪个平台的，按云端它自己的存档认，分不清的不自动配；「自动查找」不再跨平台，游戏库里一个程序只能有一个游戏。万一连错了，那一版的存档不会上传，也不会写到这里；1.0.1 认错以后传上去的那一份不算数。
- 从云端导入时，每个游戏写着走到哪一步、下载了多少；几个游戏一起取，快多了，也可以放到后台继续。新手引导里也一样。
- 设置丢过、重装过的电脑会变成一台新设备，以前它的游戏时间会和原来那台加在一起算两遍，现在认得出是同一台。
- 放在桌面或别的文件夹里的便携版模拟器（Eden、Ryujinx 等）能自动找到了，「添加游戏」里显示它们自己的图标。Switch 游戏的更新包和 DLC 不会再被当成启动游戏的文件。
- Google Drive：移除一台 Switch 或关掉它的「直连云盘」，不会再让电脑、掌机等所有设备一起退出 Google 登录。已经被退出的设备重新连接一次就好；几台设备可以同时登录，互不影响。

### English

- Save locations are recognized automatically on the Steam Deck, DroidDeck and other Linux devices. The Linux version couldn't find the Ludusavi it comes with, so it only knew games with a built-in rule.
- Adding games in big screen mode: "Scan a folder…" shows game programs (.exe), and you can choose a program or a game's own folder. Games whose saves aren't recognized are listed too: press A to find them with the controller, with the likely place already ticked, and put the game into Steam right after adding it.
- The big screen's file browser sometimes opened with Cancel highlighted, so pressing A closed it and nothing seemed to happen. The first folder is highlighted now.
- On the Deck, when Ludonimbus is only opened from Steam, the program that starts games is updated along with it, and games put into Steam from the big screen no longer fail to start once Ludonimbus is closed.
- Games downloaded through Steam are in the big screen's "Add games" and in its first-run guide: press A to tick them, or X to tick everything, and add them together. Settings can back up Steam games installed from now on by themselves. In DroidDeck, games on a card or in another Steam library are found too.
- Decky panel: when the game you opened isn't in the library, "Add to Ludonimbus" adds it, without going to desktop mode. Games started directly from Steam in Game Mode are backed up after you quit them; Steam itself says when a game starts and ends, so one opened by a launcher, or whose program has another name, isn't missed.
- Sync before launch can be turned on right in the Decky panel, with Steam open: choose Sync when adding a game, or press "Sync before launch too" for one in the library, and the newest saves are taken before it starts. A Steam store game can be chosen while you play it; it's switched once you quit and Steam Cloud is done. With the Decky plugin, turning "Steam auto-sync" on or off and adding games to Steam from the big screen no longer close Steam either.
- On the Steam Deck, DroidDeck and other Linux devices, games are backed up without quitting them: a while after a game saved, and before the Deck sleeps, its saves are uploaded, so you can go on with another device; "Back up now" in the Decky panel does it at any time. The saves are only read, nothing is written into the game; only the last one of a session stays, and Settings can turn it off.
- On the Steam Deck, a Steam notification tells you when there's something to do (with the Decky plugin): two different progresses to choose from, saves still not uploaded a while after playing, or newer progress on another device while the game is open here (said right after waking: quit the game and start it again to get it). Nothing pops up while all is well.
- Online auto-sync takes your other devices' new progress in the Steam Deck's Game Mode too; before, Ludonimbus had to be open.
- Time asleep no longer counts as play time: leave a game open overnight and only the time you played is recorded. When the battery runs out or the device is turned off with a game open, it counts up to the last moment you played.
- DroidDeck: Ludonimbus opens from Steam, also after another version of the AppImage is imported, and the Decky plugin runs the background service itself, without opening Ludonimbus first. If you added it to Steam before, open Ludonimbus from DroidDeck once (with Steam closed) and it is put right.
- On Linux, a Windows game's saves are looked for in the Proton folder Steam makes for it and kept the same way as on Windows, so both can use the same cloud saves.
- Scanning a folder recognizes more games, on PC too: ones whose program is in a subfolder like bind, a folder or two further down, or in a folder named with a version or in another language.
- Steam games that keep their saves in Saved Games or a similar folder whose name doesn't match the game (such as Trails of Cold Steel III) can now be backed up. For a game added earlier whose saves were never found, choose "Stop managing" on its Settings tab, then back it up again from the Steam games.
- Emulators put on a PC by an installer (PPSSPP, for example) are found by themselves, and PSP and 3DS games come with their game file (an ISO and so on). For a game that was only recognized by its saves, "Find automatically" on its page sets the program and the game file; it also finds a game file that was moved.
- Library: the buttons at the top no longer move to a second line when "All saves safe" appears after the saves are checked, and in a maximized or full-screen window the games and a game's page fill the whole width instead of leaving the right side empty.
- If the settings file goes missing, is damaged or gets emptied, the last good one is put back by itself: no signing in to the cloud again, and the library is still there.
- Getting the library back from the cloud (on a new PC, after reinstalling, after the settings were lost): games in Ryujinx, Cemu and other emulators, and recompilations and ports such as Ocarina of Time, are matched by themselves, with nothing to add by hand. Games that started from Steam before come back as they were: their shortcut keeps working and no second one is made. Another version of the same name (the Xbox app's, a port) is no longer taken for the same game.
- A game's Steam and Xbox versions (or another platform's) are no longer mistaken for each other: which platform's a version is goes by its own saves in the cloud, and one that can't be told isn't matched by itself. "Find automatically" stays with the game's platform, and one program can't be two games of the library. Should a game be linked to the wrong version all the same, its saves aren't uploaded and nothing is written; what 1.0.1 uploaded that way doesn't count.
- Importing from the cloud shows how far each game is and how much is downloaded, takes several games at a time, which is much faster, and can go on in the background. The first-run guide does the same.
- A PC whose settings were lost becomes a new device, and its play time was counted together with the old one's, twice. It is recognized as the same PC now.
- Portable emulators on the desktop or in another folder (Eden, Ryujinx and so on) are found by themselves, and "Add game" shows them with their own icons. A Switch game's update or DLC is no longer taken for the file that starts it.
- Google Drive: removing a Switch, or turning off its direct cloud access, no longer signs every device (PCs, handhelds) out of Google. Connect a device that was signed out once more; several devices can stay signed in at the same time.

## 1.0.1

### 中文

- Steam Deck 和 Linux 只要下载一个 AppImage：第一次打开时它会把自己装好，加进应用菜单、开好后台服务，以后在应用里一键更新。不用再解压，也不用在桌面模式的终端里运行脚本。
- Decky 插件一键安装：Steam Deck 上装了 Decky Loader 时，点「安装」就装好，不用终端，也不用密码。DroidDeck 里在 More → Decky 装好 Decky Loader 以后也是一键；「保存 ZIP」改成存到安卓的 Download 文件夹，DroidDeck 的 From ZIP 能直接选到。
- 新手引导多了一步「设置这台设备」：一键把 Ludonimbus 加到 Steam 游戏库，在 Steam 大屏幕和游戏模式里直接打开它；Linux 上顺便装好 Decky 插件、开好后台服务。
- 大屏幕模式里也能一键更新：有新版本时会提示，在 设置 › 关于 按一下就下载安装。
- Ludonimbus 有 Discord 社区了（有中文频道）：新手引导的最后一页、设置 › 关于和大屏幕的设置里都能加入（大屏幕里扫码），提问、反馈和抢先试用预览版都可以来。
- 每个版本的发布说明里直接列出各平台的下载和对应的安装说明。

### English

- Steam Deck and Linux need just one AppImage: the first time you open it, it installs itself, adds itself to the application menu and turns on the background service, and from then on it updates from within the app. No more unpacking, and no script to run in a Desktop Mode terminal.
- One-click Decky plugin: on a Steam Deck with Decky Loader, Install puts it in right away, with no terminal or password. In DroidDeck it's one click too once Decky Loader is set up in More → Decky, and "Save ZIP" now saves to Android's Download folder, where DroidDeck's From ZIP finds it.
- The first-run guide has a new "Set up this device" step: add Ludonimbus to your Steam library in one click, to open it from Big Picture and Game Mode; on Linux it also installs the Decky plugin and turns on the background service.
- One-click updates in big screen mode too: when a new version is out you're told, and one press in Settings › About downloads and installs it.
- Ludonimbus has a Discord community: join it from the last page of the first-run guide, Settings › About or the big screen's settings (scan the code), for questions, feedback and early preview builds.
- Each release's notes now list the download for every platform with its install guide.

## 1.0.0

### 中文

Ludonimbus 1.0 来了！它现在是你的个人云端游戏数据中心：存档、游戏时间、成就和截图，都放在你自己的云盘里。从 Steam 启动的游戏照样自动同步；其他平台、其他版本之间什么时候换存档，由你决定。

这次的主要新功能：

- 一个游戏一张卡：同一个游戏的 Steam、Xbox、Epic、GOG、模拟器和 Switch 版本放在一起，各自的进度都留着。别的版本玩得更远时会提醒你，点一下就能接着玩。
- 存档转换：把存档带到同一个游戏的另一个版本，比如 Xbox 应用和 Steam 之间、Switch 和 Ryujinx / Eden 之间、星露谷物语的电脑版和 Switch 版之间。写入前会先留一份，随时能撤销。
- 联网自动同步：给一个游戏打开以后，你在别的设备上玩出的新进度会在后台自动取回来，不从 Steam 启动也一样。
- 模拟器更好用：选一个文件夹，就列出模拟器里的全部游戏，还没存档的也能加；每个模拟器一个管理面板，换模拟器程序时所有游戏跟着走。
- 游戏时间看得明白：Steam、Xbox、Epic 和各个模拟器记的时间合在一起，同一段只算一次；点开能看到每部分从哪来，算错或漏算了可以自己改。登录 Xbox 和 Epic 账号后，它们记的时间也算进来，Xbox 的成就也一起显示。
- 和 Steam 更合得来：游戏一键加入 Steam，Steam 开着也不用关，封面、背景和 Logo 自动配好；在 Ludonimbus 里改名，Steam 里跟着改；Steam 少记了游戏时间、成就显示不对时，点一下就能恢复；收藏和收藏夹会和 Steam 双向同步，拖动卡片就能整理游戏库。
- 大屏幕模式：用手柄操作的界面，掌机和电视都合适，选好游戏直接开玩。
- 更多设备：Linux、Steam Deck 和 DroidDeck 都能用了（预览）；Switch 自制软件版现在也能不经过电脑，直接把存档备份到云盘（预览）。
- 游戏本体也能备份：模拟器游戏、重编译游戏和你自己添加的游戏，可以连游戏本体一起放进云盘，Switch 游戏还会带上更新和 DLC。
- 百度网盘可以直接用百度账号登录了（实验性）。
- 遇到问题点一下就能反馈：认错了游戏、找不到存档、缺少转换规则时，侧栏左下角的「反馈」会帮你写好报告，不需要 GitHub 账号。
- 全新的像素风图标，界面也更清爽了。

升级说明

- 从 0.6 升级什么都不用做：游戏、存档和游戏时间都会带过来，云端原来的文件一个都不动。请把所有设备都更新到 1.0，还在 0.6 的设备看不到 1.0 存的存档。
- Windows 安装包暂时还没有代码签名。安装时如果 Windows 提示「已保护你的电脑」，点「更多信息」→「仍要运行」。

### English

Ludonimbus 1.0 is here! It's now your personal cloud hub for game data: saves, play time, achievements and screenshots, all in your own cloud storage. Games you start from Steam still sync by themselves, and you decide when saves move between platforms and versions.

What's new:

- One card per game: the Steam, Xbox, Epic, GOG, emulator and Switch versions of a game sit together, each keeping its own progress. When another version has played further, Ludonimbus tells you, and one click carries on from there.
- Save conversion: take your saves to another version of the same game, such as between the Xbox app and Steam, between a Switch and Ryujinx or Eden, or between Stardew Valley on PC and on Switch. Your current save is kept first, so you can always undo.
- Online auto-sync: turn it on for a game and the progress you make on your other devices is fetched in the background, even when you don't start the game from Steam.
- Better emulator support: pick a folder and see every game the emulator has, even ones without saves yet. Each emulator gets a panel of its own, and when you switch to another build of an emulator, all its games follow.
- Play time that adds up: what Steam, Xbox, Epic and your emulators counted is put together, with no hour counted twice. Open it to see where the time comes from, and fix anything counted wrong or missed. Sign in to Xbox and Epic and their play time counts too, with your Xbox achievements alongside.
- Friendlier with Steam: add games to Steam in one click without closing Steam, with covers, backgrounds and logos picked for you. Rename a game in Ludonimbus and Steam follows. If Steam loses play time or shows achievements wrong, one click puts them right. Favorites and collections sync both ways with Steam, and you can arrange your library by dragging cards.
- Big screen mode: a controller-friendly interface for handhelds and TVs. Pick a game and play.
- More devices: Linux, Steam Deck and DroidDeck (preview). The Switch homebrew app can now back up your saves straight to your cloud, without a PC (preview).
- Back up the games themselves: emulator games, recompiled games and games you added yourself can go to your cloud too, Switch games with their updates and DLC.
- Baidu Netdisk: sign in with your Baidu account (experimental).
- Report a problem in one click: when a game is recognized wrong, saves can't be found or a conversion is missing, Feedback at the bottom of the sidebar writes the report for you, no GitHub account needed.
- A new pixel-art icon and a cleaner look.

Upgrading

- Nothing to do when upgrading from 0.6: your games, saves and play time come along, and none of the old files in your cloud are touched. Please update all your devices to 1.0: a device still on 0.6 can't see saves made by 1.0.
- The Windows installer isn't code-signed yet. If Windows says it protected your PC, click More info → Run anyway.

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
