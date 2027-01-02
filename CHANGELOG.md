# 更新日志 / Changelog

每个版本的说明会原样显示在 GitHub Release 页面和应用内的更新提示里。每一节都必须同时包含 `### 中文` 和 `### English`，CI 每次都会检查。最上面一节是还没发布的下一个版本，随改动一点点写满。发版流程见 [docs/release-process.md](docs/release-process.md)。

Each section is shown as-is on the GitHub Release page and in the in-app update prompt. Every section must contain both `### 中文` and `### English`; CI checks this every time. The top section is the next, unreleased version and fills up as changes land. See [docs/release-process.md](docs/release-process.md).

## 1.2.0

### 中文

- DroidDeck 里能在应用里更新了，从 1.1.1 和更早的版本到这一版也可以：点更新以后窗口会关掉，过几秒再打开就是新版。只有在 DroidDeck 里用 x86-64 版的，这一次要重新导入新的 AppImage，设置和存档都在。
- 游戏页多了一行「同步」：这个游戏和哪些设备、哪些别的版本同步，在这里看，也在这里开关。同步着的用线连在一起，每个别的版本一个开关，这台设备自己也有一个；关掉以后各留各的进度，什么都不删，再打开时两边不一样会让你选，两张卡片上写着各是哪个版本的存档。现在还不能打开的写着原因，点一下去做该做的事（比如「先转换一次」打开存档转换）。一个版本在一台设备上打开或关掉，有这个版本的其他设备跟着变。
- 默认就同步的更多了：除了同一个版本在你的各台设备之间，存档通用的别的版本和平台也自动连上，不再问「共用进度？」：同一个 Switch 游戏在主机和 Ryujinx、Eden 等模拟器之间，还有怪物猎人 XX、任天堂明星大乱斗 特别版等 26 个游戏的重编译版和 Switch 版之间。别的商店的版本默认不同步，可以打开。只对以后新加入的生效，已经在同步、或者各存各的游戏都不变。
- 又有 13 个 Switch 游戏的重编译版和 Switch 版存档互通：旷野之息、织梦岛、智慧的再现、超级马力欧 奥德赛、超级马力欧兄弟 惊奇、超级马力欧 3D世界 + 狂怒世界、前进！奇诺比奥队长、马力欧激战前锋 战斗联赛、纸片马力欧 折纸国王、纸片马力欧RPG、Metroid Prime 复刻版、宝可梦传说 阿尔宙斯、宝可梦 晶灿钻石。怪物猎人 XX 和宝可梦传说 Z-A 各多认一个重编译版。
- 存档文件夹的名字由每份安装自己编的重编译版，也和 Switch 版存档互通了：王国之泪、异度神剑2、异度神剑3、异度神剑X 终极版、皮克敏4、节奏海拉鲁、MLB The Show 26，Metroid Prime 4 也多认一个。装好以后先启动一次游戏，它建好存档文件夹，下一次同步就把存档取回来；在那之前什么都不写。这台设备上有好几个这样的文件夹时，不会替你猜，也不会混在一起：在游戏页的「存档位置」里选游戏用的那个。重新安装以后文件夹换了名字，也会自动接上。
- Switch 的存档能直接恢复到重编译版：「从云端恢复」里列出本机的重编译版，点「恢复」就取回存档，之后两边一直同步。以前只认模拟器，会提示「这台电脑上要用 Ryujinx、Eden 等模拟器玩它」。
- 织梦岛、宝可梦传说 阿尔宙斯等几个重编译版不再被当成宝可梦传说 Z-A：它们的程序都叫 lasrecomp.exe。已经加错的，移出游戏库再加一次。
- 存档格式不同的版本也能一起同步了：星露谷物语的 PC 版和 Switch 版（主机或模拟器），塞尔达传说 魔吉拉的假面的重编译版和 Project64。默认不打开：先用「存档转换」手动转换一次，进游戏看看没问题，再到「同步」一行打开，之后每次同步自动转换。转换一次就够，你的其他设备不用再转。两边的游戏最好更新到一样新：旧版本的游戏可能读不了新版本的存档。
- 「存档转换」里，Switch 上每个使用者的存档分开列出来，选谁的就转谁的。
- 往还没存过档的重编译版（比如魔吉拉的假面）转换存档时，不再只显示一句看不懂的英文，改为说明先开一次游戏、存一次档。
- 设置里对应两个开关：「新游戏自动同步」（原来的「新游戏独立存档」，意思反过来，你以前的选择不变）和「跨版本、跨平台自动同步」。大屏幕模式里也有，游戏的「同步」在它的「游戏设置」最上面。
- 「用到这里」改名为「用这份存档」：把存档换成那一份，只换这一次。
- 收藏夹能管了：游戏库的菜单栏多了「收藏夹 ▾」，每个收藏夹一行，在那里改名、新建、删除，用两个开关选它显示在游戏库里还是 Steam 里。设置 → Steam 里是同样的一份，大屏幕模式里在游戏库按 X 也有。Steam 里装着整个游戏库的「Ludonimbus」收藏夹现在真的关得掉了：以前每台设备各管各的，在一台上关掉，另一台又会把它建回来。关掉的收藏夹和里面的游戏都留着，随时能再打开；这些选择记在云端，换设备、重装以后还是一样。在 Ludonimbus 里删掉收藏夹时，Steam 里同名的那个如果还装着别的游戏，就原样留着。所有设备和它们的 Steam 插件都更新到这一版才完全生效。
- 设备的时钟慢了时，后加的另一个版本不再顶替游戏原来的卡片。
- 按 Ludusavi 数据库找存档的游戏，在「设置」里写了存档位置，就按写的同步（以前写了不起作用，同步的还是数据库里的位置）。想同时保留数据库的位置，留一行 `{ludusavi}`；以前就写过存档位置的游戏，更新后会自动加上这一行，原来同步的文件一个不少，不需要可以删掉。「排除」对数据库找到的文件也有效了。
- 存档位置是每台设备自己的：游戏设置里写的位置只对这台设备有效，不再随云端带到别的设备。别的设备的存档恢复到这台设备时，放进这台设备的存档位置：文件名对得上的自动放进对应的文件夹，只有一个空着的存档位置就放进那里；都说不清时什么也不写，游戏页提示选择这台设备上的存档文件夹，选一次以后就同步到那里。
- 按 Ludusavi 数据库找存档的游戏，数据库里查不到它在这台设备上的存档位置时，恢复存档不再按存档自带的路径直接写文件：只写进你在「存档位置」里写的文件夹和这台设备上已经找到的存档文件。文件都在一个文件夹里时，游戏页请你选择这台设备上的存档文件夹；否则什么也不写，并说明原因。这种情况下，别人分享的存档（.lnsave）也不再收下。
- 恢复别的设备的存档时，不再删掉那台设备本来就不同步的文件：只有这台设备加的文件夹（比如模组配置），还有那台设备写在「排除」里的文件，都原样留着。两台设备都更新到这一版才完全生效。
- 云端标着「不完整」的存档不再被当成本机存档的备份：本机存档被云端的存档换掉之前、点「备份」时、Switch 取回云端存档之前，内容和它一样的本机存档也照常存上去，换掉以后「撤销」得回来。
- 一台设备的存档位置只放得下游戏的一部分存档文件时（比如另一台设备多同步了一个文件夹），这台设备取回云端的存档以后不再一直显示「有改动」，不再把少了那些文件的版本传上去，也不再在没人改过存档时问该留哪一份。它存上去的版本原样带着它没有的那些文件，云端的每个版本都是完整的。
- 在 Steam 里把游戏改成「同步」以后，Ludonimbus 先在后台把原来的存档存一份，存档大的要等一阵子。这期间你点了「不改了」，或者改选「不备份」，以前不起作用：等它做完，游戏照样改成同步，Steam 云存档也关着。现在以你最后选的为准：那一份还没开始上传就不再传，Steam 云存档和启动选项都会改回去。
- 连不上云盘时，新存档先留在本机等着上传。刚留好程序就突然退出（关机、被强制结束），以前同一份存档会再排一次，已经同步过的游戏接着玩，还会让你在自己的两份存档里选一份。现在认得出是同一份，只上传一次。
- 在游戏页「同步」一行打开或关掉同步时，程序正好突然退出，以前再打开后可能不问你，就用另一边的存档换掉这台设备的（原来那份还在历史版本里）。现在两边不一样时先问你。正在移除游戏时突然退出、以后又加回来的，也一样先问。
- 把游戏移出游戏库再加回来，还没同步就在连不上云盘或暂停同步时玩了：以前连上以后，刚玩的新进度可能被当成旧存档，不问你就换成云端以前的存档（新进度只留在历史版本里）。现在先问你留哪一份，问之前本机的存档不动；新进度也先存进云端的历史版本，选哪一份都找得回来。等待上传的存档一时读不了（比如正被杀毒软件检查）时，这个游戏这次先不同步，稍后再试，不会因此不问就换掉存档。
- 选了「备份」的 Steam 游戏，传上去的存档不再不问就顶掉别的设备的新进度。以前这台设备的存档只要变了就算最新，比如重装以后 Steam 还没把新的带过来就玩了一局，或者几台设备登录的不是同一个 Steam 账号：别的设备下次启动就换成它，新进度只留在历史版本里。现在看不出它是接着别的设备的进度玩的，两份就并排留着，选了「同步」的设备先问你留哪一份。选「备份」的设备从不取别的设备的进度，所以一台选「备份」、另一台选「同步」时，两边都玩过就会问；想不被问，几台设备选一样的。把游戏从「备份」改成「同步」以后，第一次同步也可能问你一次：在那以前存档由 Steam 管，可能有 Ludonimbus 没看到、也没传过的进度。
- 问你留哪一份时，「云端」那张卡片不再列成这台设备自己刚传的那份，你的选择也只管列出来的这两份。以前断网玩过、联网后又玩了一次时会列错，选了本机的，另一台设备的新进度没给你看过就被换掉。现在云端还有没列出来的，就接着问下一份；从 Steam 启动时，开始游戏之前一份份问完，连不上云端或者你没有等它时先开始，剩下的下次再问。不从 Steam 启动的游戏要你选时，Ludonimbus 在托盘里会弹提示，以前打开窗口才知道。
- 要你选用哪一份时，写清是怎么不一样的：两边都改过，还是只有云端的几份不同、这台设备没有新的进度；看不出来的也照实说。以前一律说成两边都改过。这台设备还没有存档时（比如刚重装了游戏），不再列出做不到的「使用本机存档」：可以用云端的，从 Steam 启动时也可以「不用存档，直接玩」。云端的都留着，玩出来的也不会不问就被换掉，之后再选用哪一份。
- 这台设备的存档没了（存储卡坏了、误删了、重装了系统），你又从头玩了一局：以前新开的这一局会不问就传成最新，别的设备下次启动也换成它，原来的进度只留在历史版本里。现在 Ludonimbus 看到存档没了就记下，之后先问你用哪一份，断网时玩的也一样。存储卡插回来、内容没变的，当没发生过。从 Steam 启动时要是还在下载云端的存档、这台设备又没有存档，窗口会写明现在开始是新的一局。
- 接着玩出来、还没有传过的存档，可能正好和云端的某一份一模一样：刚开头、没存什么的时候，或者两台设备玩到了同一个存档点。以前有时会当成就是那一份，不问就换成云端最新的，例如在刚装好、第一次同步就要你选的设备上。现在先问你用哪一份。
- 在一台设备上选用了某一份存档以后，另一台接着那一份玩出来的，不用再选一次。比如掌机总在外面断网玩、电脑上只打开看看：以前选过一次以后，每天还要再选，现在选一次就好。那一场要有 Ludonimbus 看着（从 Steam 启动，或者它开在托盘里）；没看到的，或者这期间云端还多出过别的进度的，还是会问你。
- 连不上云盘时点「备份」，而存档从上次同步以后没有变过：联网以后它只作为备份存着。以前会排成最新的一份，别的设备在这期间玩过的话，要多选一次。
- 云盘刚用上的头几个小时里，断网时玩出来的进度，联网后从 Steam 启动游戏时就先传上去，再决定用哪一份。以前要等这一局玩完才传；这台设备的存档要是没了，或者被换成了别的设备更早传的那一份，启动时就报「云端找不到这个版本」，拿不到那份进度。
- 有设备还在用 1.1.1 或更早的版本时，它传的存档没有写明接着哪一份，别的设备有时看不出能不能直接取，只好问你。现在问的时候，查得到就写明是哪台设备存的；那台设备选的是「备份」时问得最勤。没更新的设备仍然可能把旧进度传成最新，你在那台上不要的进度过后也可能再回来，所以请把几台设备都更新到这一版。更新以前存的，更新以后还可能要你选，例如在一个多月没开过的设备上。被换掉的都还在这个游戏的「存档」里，找到那一份再恢复；更新以前已经被换掉的不会自己回来，也这样找。
- 后台读取云端的游戏信息时，你刚在「关联其他版本」和「游戏时间」里改的，不再被别的设备以前的设置盖掉。
- 某个存档位置的文件夹不见了或者读不了时（SD 卡、移动硬盘没插，文件夹改了名或被删），不再当成删了里面的存档传上去，别的设备上的也就不会跟着被删。游戏显示「本机少了部分存档」，写明是哪个文件夹，接着玩照常备份。文件夹回来就恢复正常；也可以只把不见了的从云端写回来（从 Steam 启动时自动这么做），或者选择用本机现在的。
- 游戏页直接写出这个游戏的存档在这台设备的哪个文件夹、有几个文件，点一下路径就打开，手动替换存档不用再自己找；替换完回到 Ludonimbus 会自动重新检查。找错了文件夹，或者存档挪了地方，点「更换…」重新选：只影响这台设备，不移动也不删除任何文件，可以撤销。大屏幕模式的「游戏设置」里也能看、能换。
- 别的设备的存档恢复到这台设备时，如果唯一的存档位置里已经有这个游戏的别的文件，不再直接放进去（那会删掉里面原有的文件），改为请你选择文件夹。
- 选了「不备份」的 Steam 游戏，「全部同步」不会再上传它。以前从 Decky 面板点「全部同步」，它的存档照样会传上去，连不上云盘时还会排队等着传。点了以后才改成「不备份」或移出游戏库的，还没轮到的也会跳过；中途换了云盘，这一次「全部同步」就停下。云端已有的历史照常能看。别的游戏只是关了自动同步的，仍然可以手动同步。
- 游戏时长不再重复计算。从 Steam 启动、但没有经过 Ludonimbus 启动器的非 Steam 游戏，以前每玩一次，Steam 和 Ludonimbus 各记一遍，时长就多算一倍；同一个模拟器里的几个游戏，以前玩其中一个，另外几个也跟着记时长。现在都只记一次，只记给真正在玩的那个。模拟器自己不记时长、又不是从 Steam 启动时，还分不清玩的是哪个。以前已经多算的不会自动改。
- Decky 插件能自己装好 Ludonimbus：先装了插件、这台设备上还没有 Ludonimbus 时，或者 Ludonimbus 被删掉以后，面板会说清楚，点「下载并安装」就从 GitHub 下载、核对签名、装好并开启后台服务，全程在游戏模式里，关掉菜单也会继续。DroidDeck 里也可以，装好后在 DroidDeck 的应用列表里。还没连接云盘时，点「打开 Ludonimbus」就能在游戏模式里打开它来连接；Steam 里的 Ludonimbus 指向的文件已经没有了，会先改对再打开。
- Decky 插件：从这一版起，DeckyHub（第三方的 Decky 插件目录）认得出装好的 Ludonimbus 插件，以后的新版也可以在那里更新。插件比应用新的时候，应用不再提示「有新版本」，免得点了反而换回旧的。
- 游戏页重新排过。头图下面一行「版本」：一个版本一个带图标的页签，亮着的是这一页的版本，点别的打开那个版本的页面，本机装着还没加入的版本带「+」，点一下加入；原来那一排版本大卡片和上面的「用到这里」不再占着页面顶上（把一个版本的存档用到另一个版本，在「存档转换」里）。「存档位置」和「游戏位置」并排在一行，排成一个样子：路径、状态、「更换…」；Steam 卡片在它们下面，写明「Steam 里的名字」是什么，只留一个按钮（「从 Steam 启动」，坏了时是「修复快捷方式」），其余收进「⋯」。头图矮了一些，宽窗口里也铺满整行。「关联其他版本…」总在「更多」里。
- 大屏幕模式里选中的东西看得出来了：游戏页上亮着的是这一页的版本，存档转换里标出从哪个版本到哪个版本，主要的按钮（比如「开始游戏」）是蓝色。
- 大屏幕模式和 Decky 插件的消息改成屏幕中间的大弹窗，不再是右下角的小字。大屏幕模式里，做完一件事的结果几秒后自己消失，不挡操作；出错的、要你处理的、要照着做的，等你按「知道了」。Decky 插件的弹窗里，两边都有新的进度时可以直接选一份；你正在玩的时候不打断，仍然是 Steam 的通知。
- 大屏幕模式打开后自己检查 Ludonimbus 和 Decky 插件有没有新版本，有的话弹窗写明从哪一版到哪一版、更新了什么，按一下就更新：装好后自动重新打开，插件跟着一起更新。选「以后再说」后这个版本不再弹，「设置」旁边留一个点，设置最上面能更新。桌面界面里插件旧了时，左侧栏也会提示。
- DroidDeck 里从 Steam 打开 Ludonimbus，退出以后 Steam 不再一直显示它正在运行。
- DroidDeck 0.8 里，大屏幕模式的「开始游戏」又能打开没有加到 Steam 的游戏了，以前只提示「无法启动」。
- DroidDeck 0.8 里，夸克网盘和百度网盘能用了，以前连接时只提示「OpenList 没有生成配置文件」或「OpenList 没有启动成功」。
- Linux（包括 Steam Deck 和 DroidDeck）上，登录夸克网盘的窗口不再是空白的。手机没法扫自己屏幕上的码，可以点「手机登录」，用手机号登录。
- Linux 上用夸克网盘或百度网盘时，从 Steam 打开的游戏退出以后，Steam 不再一直显示它正在运行，存档也照常上传；从 Steam 打开的 Ludonimbus 退出以后也是。
- 英文界面的大屏幕模式：在 Steam Deck 的屏幕上，右上角的时间不再被截掉一半。
- 「玩一下再找」不再漏掉游戏刚建好的存档文件夹。在 Linux（包括 Steam Deck）上，游戏第一次存档时新建文件夹、马上写入，这个文件夹以前偶尔不在列表里，只好再玩一次或者自己去找。游戏先把存档写进另一个文件夹、再整个改名或挪过去的，现在也能列出来：以前在 Linux 上列不出来，改名的在 Windows 上也列不出来。
- 旧版 WebView2 上登录 Epic，窗口不再来回闪，能登录上了；页面读不出来时会停下说明。

### English

- Ludonimbus can now be updated from within the app in DroidDeck, also from 1.1.1 and older to this version: after you press Update, the window closes and a few seconds later opens again as the new version. Only the x86-64 build in DroidDeck has to be imported again this once, with the new AppImage; your settings and saves are kept.
- The game page has a new "Sync" row: it shows which devices and which of the game's other versions it syncs with, and is where you change that. What syncs is joined by a line; every other version has a switch, and so does this device. Turned off, each side keeps its own progress and nothing is deleted; turned on again, you choose when the two differ, and the two cards say which version each save is from. What can't be turned on yet says why, and a click takes you to what helps ("convert once first" opens Save conversion). A version turned on or off on one device is so on your other devices with that version too.
- More syncs by default: besides the same version on your devices, other versions and platforms with the same saves are joined by themselves, and "Share the progress?" is no longer asked. That is the same Switch game on the console and in Ryujinx, Eden and other emulators, and 26 games' recompilations with their Switch versions, such as Monster Hunter Generations Ultimate and Super Smash Bros. Ultimate. Another store's version is off and can be turned on. This goes for what you add from now on: games that sync already, or keep their progress apart, stay as they are.
- The recompilations of 13 more Switch games share their saves with the Switch version: Breath of the Wild, Link's Awakening, Echoes of Wisdom, Super Mario Odyssey, Super Mario Bros. Wonder, Super Mario 3D World + Bowser's Fury, Captain Toad: Treasure Tracker, Mario Strikers: Battle League, Paper Mario: The Origami King, Paper Mario: The Thousand-Year Door, Metroid Prime Remastered, Pokémon Legends: Arceus and Pokémon Brilliant Diamond. One more recompilation each of Monster Hunter Generations Ultimate and Pokémon Legends: Z-A is recognized.
- Recompilations whose save folder has a name each install makes up share their saves with the Switch version too: Tears of the Kingdom, Xenoblade Chronicles 2, Xenoblade Chronicles 3, Xenoblade Chronicles X: Definitive Edition, Pikmin 4, Cadence of Hyrule and MLB The Show 26, and one more recompilation of Metroid Prime 4. Start the game once after installing it: it makes its save folder, and the next sync brings the saves. Until then nothing is written. With several such folders on a device, Ludonimbus neither guesses nor mixes them: choose the one the game uses under "Save location" on its page. After a reinstall, where the folder has another name, it goes on by itself.
- A Switch's saves can be restored straight into a recompilation: "Restore from cloud" lists the one on this PC, Restore brings the saves, and the two stay in sync from then on. Before, only emulators were accepted.
- The recompilations of Link's Awakening, Pokémon Legends: Arceus and a few others are no longer taken for Pokémon Legends: Z-A: their programs are all called lasrecomp.exe. One that was added wrongly has to be removed from the library and added again.
- Versions with saves in different formats can sync too: Stardew Valley on PC and on the Switch (a console or an emulator), and the recompilation of The Legend of Zelda: Majora's Mask with Project64. It is off by default: convert once by hand in Save conversion, check the result in the game, then turn it on in the "Sync" row, and every sync converts by itself from then on. One conversion is enough for all your devices. Best keep the game as new on both sides: an older version of it may not read a newer one's save.
- Save conversion lists the saves of each user of a Switch apart, so you choose whose to convert.
- Converting into a recompilation that has no save yet (Majora's Mask, say) now says to start the game once and save, instead of "the rule gives this platform no file name".
- Settings has a switch for each: "Sync new games" (it was "New games keep own saves", the other way round; what you chose stays) and "Sync across versions and platforms". Big screen mode has them too, and a game's "Sync" is at the top of its Game settings.
- "Use here" is now called "Use this save": the saves here become that one, this once.
- Collections can be managed: the library's bar has a new "Collections" menu with a row for each, where you rename, add and delete them, and two switches choose whether one shows in the library and in Steam. Settings → Steam has the same list, and so does big screen mode (press X in the library). The "Ludonimbus" collection in Steam with your whole library can now really be turned off: each device used to decide for itself, so another one made it again. A collection that is off keeps its games and can be turned on again at any time; these choices are kept in the cloud, so a new or reinstalled device starts with them. Deleting a collection in Ludonimbus leaves the one in Steam as it is when it has other games in it. It takes full effect once all your devices and their Steam plugins have this version.
- On a device whose clock is behind, another version added later no longer takes over the game's card.
- For games whose saves Ludusavi's database finds, the save locations you write in Settings are now the ones synced (before, they made no difference and the database's were synced). To keep the database's as well, keep a `{ludusavi}` line; games that already had their own locations get this line when you update, so nothing they synced is left out, and you can remove it. "Exclude" now applies to the files the database finds too.
- Save locations belong to each device: the locations written in a game's settings apply to this device only and no longer travel to other devices through the cloud. Saves from another device go into this device's save locations: into the matching folder when the file names match, into the one empty save location when there is one. When nothing says, nothing is written and the game page asks for the save folder on this device; choose it once and the saves sync there from then on.
- For games whose saves Ludusavi's database finds, when the database says nothing about the game on this device, restoring no longer writes files wherever the save's own paths point: only files under the save locations you wrote, and save files already found on this device, are written. When the files are all in one folder, the game page asks for the save folder on this device; otherwise nothing is written and the message says why. A save someone shared (.lnsave) isn't taken in either in that case.
- Restoring another device's saves no longer deletes files that device doesn't sync: folders only this device added (a mod's settings, say) and files the other device leaves out under "Exclude" stay as they are. It takes full effect once both devices have this version.
- A save in the cloud that is marked incomplete no longer counts as the backup of the saves on this device: before the cloud's saves replace them, when you back up by hand, and before a Switch takes the cloud's saves, saves with the same content are uploaded all the same, so the replacement can be undone.
- When a device's save locations hold only part of a game's save files (another device syncs one more folder, say), that device no longer shows the game as changed right after taking the cloud's saves, no longer uploads versions without those files, and no longer asks which saves to keep when nobody changed any. The versions it makes take the files it doesn't hold over as they are, so every version in the cloud is whole.
- After you choose "Sync" for a game inside Steam, Ludonimbus first keeps a copy of its saves as they were, in the background, which can take a while for large ones. Pressing "Don't switch", or choosing "Don't back up", meanwhile had no effect: once it was done, the game synced all the same, with Steam Cloud off. Now what you chose last counts: the copy is no longer uploaded unless its upload had already begun, and Steam Cloud and the launch options are put back.
- When the cloud can't be reached, new saves wait on this device to be uploaded. When Ludonimbus was ended right after that (the PC shut down, say), the same saves were queued a second time, and after playing on, a game synced before asked you to choose between two saves of your own. Now they are recognized as the same and uploaded once.
- When Ludonimbus was ended just as you turned syncing on or off in the game page's "Sync" row, it could later replace this device's saves with the other side's without asking (the ones from before stayed in the version history). Now it asks first when the two differ. The same goes for a game that was being removed at that moment and is added again later.
- A game taken out of the library and added again, then played before it synced while the cloud couldn't be reached or syncing was paused: once the cloud was back, the new progress could be taken for an older save and replaced by the cloud's earlier one without asking (it was left only in the version history). Now you are asked which saves to keep, and the saves here stay as they are until then. The new progress goes into the cloud's version history first, so you can get it back whichever you keep. When saves waiting for upload can't be read for a moment (an antivirus is scanning them, say), the game isn't synced that time and is tried again later; that never gets your saves replaced without asking.
- A Steam game set to "Back up" no longer pushes another device's newer progress aside without asking. Whatever changed on such a device used to count as the newest, after a reinstall, say, when you played before Steam had brought the newer saves, or with another Steam account on each device: your other devices took it at their next launch, and the newer progress was left in the version history only. Now, when nothing shows that it went on from the other devices' progress, the two are kept side by side, and a device set to "Sync" asks which to keep. A device set to "Back up" never takes another one's progress, so with one on "Back up" and one on "Sync" you are asked whenever both have been played; to not be asked, choose the same on all of them. After you change a game from "Back up" to "Sync", its first sync may ask you once, too: Steam kept the saves until then, and there may be progress that Ludonimbus didn't see and never uploaded.
- When you are asked which saves to keep, the "Cloud" card no longer shows the ones this very device has just uploaded, and your choice only settles the two you are shown. After playing offline and once more when back online, it could show the wrong ones, and keeping this PC's saves then replaced another device's newer progress that you had never been shown. Now, when the cloud has more that weren't shown, you are asked about the next one. For a game started from Steam that happens before it starts; if the cloud can't be reached or you don't wait for it, the game starts first and you are asked about the rest next time. When a game that isn't started from Steam needs you to choose, a notification says so while Ludonimbus is in the tray; before, you only saw it in the window.
- When you have to choose which saves to use, you are told how they came to differ: both sides changed, or only the cloud has several that differ and this device has no new progress; when nobody can tell, it says that. Before, it always said that both had changed. On a device that has no saves yet (after reinstalling the game, say), "Use this PC's saves", which couldn't work, is no longer offered: use the cloud's, or, starting from Steam, "Play without saves". Everything in the cloud stays, what you play isn't replaced without asking either, and you choose which to use afterwards.
- When the saves on a device were gone (a broken memory card, deleted by mistake, the system reinstalled) and you started the game over, the new game was uploaded as the newest without asking, your other devices took it at their next launch, and your progress from before was left in the version history only. Now Ludonimbus notes that the saves are gone when it sees it, and asks which saves to use afterwards, also for what you played offline. A memory card that comes back with the same saves changes nothing. When you start a game from Steam while the cloud's saves are still downloading and there are none on this device, the window says that playing now starts a new game.
- What you have played and not uploaded yet may come out exactly like saves the cloud has already: early in a game, with little to save, or when two devices got to the same save point. Before, it was sometimes taken for those and replaced by the cloud's newest without asking, for example on a device that was just set up and whose first sync has to ask. Now you are asked which to keep.
- After you choose which saves to use on one device, what another device played on from those same saves doesn't need another choice. With a handheld that is always played offline and a PC where you only look at the game, for example, you had to choose again every day; now once is enough. Ludonimbus has to be watching that session (started from Steam, or with it in the tray). You are still asked about one it didn't see, and when other progress came to the cloud meanwhile.
- "Back up" while the cloud can't be reached, with saves that haven't changed since the last sync: it is kept as a backup only. Before, it became the newest version once back online, and if another device had been played meanwhile, you had to choose once more.
- In the first hours with a new cloud, progress you made offline is now uploaded as soon as you start the game from Steam online, before Ludonimbus decides which saves to use. Before, it was uploaded only after you had finished playing; if the saves on this device were gone, or were ones that another device had uploaded earlier, the launch said "This version wasn't found in the cloud" and you didn't get that progress.
- Saves uploaded by a device that still has 1.1.1 or older don't say which ones they went on from, so another device sometimes can't tell whether it may simply take them, and has to ask. It now names the device that made those saves when that can be told; it asks most often when that device is set to "Back up". A device that isn't updated can still upload old progress as the newest, and progress you turned down on it may come back later, so update all your devices to this version. Saves from before the update may still need a choice afterwards, for example on a device that wasn't used for more than a month. Whatever was replaced is still under Saves on the game's page: find it there and restore it. Progress that was replaced before the update doesn't come back by itself either.
- While the games are read from the cloud in the background, what you just changed under "Link another version" and "Play time" is no longer replaced by what another device set earlier.
- When the folder of one save location is gone or can't be read (an SD card or external drive isn't connected, the folder was renamed or deleted), the saves in it are no longer uploaded as deleted, so your other devices no longer delete theirs. The game says "Some saves missing here" and names the folder, and playing on backs up as usual. Once the folder is back, all is as before; you can also write back only what is missing from the cloud (a launch from Steam does it by itself), or keep what is here now.
- The game page now shows which folder on this device holds the game's saves and how many files are in it. Click the path to open it, so there is no more looking for it when you replace saves by hand; back in Ludonimbus, the game is checked again by itself. If it's the wrong folder, or the saves moved, choose "Change…": that applies to this device only, moves and deletes no file, and can be undone. Big screen mode has it too, under Game settings.
- When another device's saves come to this device and its only save location already has other files of the game in it, they are no longer put there right away (which deleted the files that were there); the game page asks for the folder instead.
- "Sync all" no longer uploads Steam games set to "Don't back up". Pressed in the Decky panel, it uploaded their saves all the same, or queued them when the cloud couldn't be reached. A game you set to "Don't back up" or remove from the library after pressing it is skipped too if its turn hasn't come, and connecting another cloud meanwhile ends that "Sync all". The history already in the cloud can still be viewed, and other games that only have auto-sync turned off can still be synced by hand.
- Playtime is no longer counted twice. A non-Steam game started from Steam without Ludonimbus's launcher had each session counted by Steam and again by Ludonimbus, and playing one game in an emulator also added the time to your other games in it. Now each session counts once, for the game that was played. When the emulator keeps no playtime and the game wasn't started from Steam, which game it was still can't be told. Time already counted twice isn't corrected by itself.
- The Decky plugin can install Ludonimbus itself: when the plugin came first and Ludonimbus isn't on the device yet, or after Ludonimbus was deleted, the panel says so, and "Download and install" downloads it from GitHub, checks its signature, installs it and turns on the background service, all in Game Mode and with the menu closed too. It works in DroidDeck as well, which then has it in its list of apps. While no cloud is connected, "Open Ludonimbus" opens it right in Game Mode to connect one; a Ludonimbus in Steam that starts a deleted file is put right first.
- Decky plugin: from this version on, DeckyHub, a third-party catalog of Decky plugins, recognizes the installed Ludonimbus plugin and can update it to later versions. When the plugin is newer than the app, the app no longer offers an update that would put the older one back.
- The game page has a new layout. Under the artwork is a Versions row: one tab with an icon per version; the lit one is the version this page is about, a click on another opens that version's page, and a version installed here but not added yet has a "+" and is added with one click. The row of large version cards with "Use here" no longer sits at the top of the page (saves are taken from one version to another in Save conversion). Save location and Game location sit side by side and look alike: the path, its state, "Change…"; the Steam card is under them, says what "Name in Steam" is, and has one button (Start from Steam, or Repair shortcut when it is broken) with the rest under "⋯". The artwork is a little lower and fills the whole row in a wide window too. "Link another version…" is always under "More".
- Big screen mode shows what is chosen: the lit version on a game's page is the one the page is about, Save conversion marks which version it goes from and to, and main buttons such as Play are blue.
- Messages in big screen mode and from the Decky plugin are now large popups in the middle of the screen, no longer small text in the corner. In big screen mode, the result of what you did goes by itself after a few seconds and is never in the way; what went wrong, needs you or tells you what to do next stays until you press "Got it". The Decky plugin's popup lets you choose right there when two devices both have new progress; while you play a game it doesn't interrupt, and a Steam notification says it as before.
- Big screen mode looks for a newer Ludonimbus and a newer Decky plugin by itself after it opens. A popup says from which version to which and what is new, and one press updates: Ludonimbus opens again when it's done, and the plugin is updated with it. After "Later" that version isn't asked about again; a dot stays at Settings, where the first row updates. The desktop sidebar also says when the plugin is out of date.
- In DroidDeck, Steam no longer goes on showing Ludonimbus as running after you quit it.
- In DroidDeck 0.8, Play in big screen mode starts games that aren't in Steam again; it only said that they couldn't be started.
- In DroidDeck 0.8, Quark and Baidu Netdisk work; connecting them only said "OpenList didn't create its configuration file" or "OpenList didn't start".
- On Linux (Steam Deck and DroidDeck included), the window for signing in to Quark is no longer empty. A phone can't scan a code on its own screen: press 手机登录 there to sign in with your phone number.
- On Linux with Quark or Baidu Netdisk, Steam no longer goes on showing a game as running after you quit it, and its saves are uploaded as usual; the same for Ludonimbus itself when it was opened from Steam.
- Big screen mode in English: the clock at the top right is no longer cut off on the Steam Deck's screen.
- "Play and find" no longer misses a save folder a game has just made. On Linux (Steam Deck included), a folder made for the first save and written into right away was sometimes not listed, so you had to play again or look for it yourself. Saves a game writes into another folder and then renames or moves as a whole are listed too: such a folder was missing on Linux before, and a renamed one on Windows as well.
- With an older WebView2, the window for signing in to Epic no longer flickers back and forth, and the sign-in works; when the page can't be read, it stops and says so.

## 1.1.1

### 中文

- Steam Deck 游戏模式里不再一直提示「找不到保存的 WebDAV 密码」：在桌面模式里填的密码和登录以前存在 KWallet 里，游戏模式读不到；现在存进只有你的账户能读的本机文件，两种模式都能用。坚果云和其他 WebDAV、S3、Google Drive 等登录都是这样。已经存进 KWallet 的，更新后在桌面模式里打开一次 Ludonimbus 就转过来了，或者重新连接一次。Bazzite 等有游戏模式的系统也一样。
- 开着 GitHub 加速器或会检查 HTTPS 的杀毒软件时，不再报 UnknownIssuer、「无法获取 Millennium 的最新版本」：系统信任的证书，Ludonimbus 也信任。用自己的根证书的 NAS 和公司网络同理。
- InfiniCloud（原 TeraCLOUD）：连接测试通过、同步却说没有这个文件夹的读写权限（403），修好了。往还没有的文件夹里写文件时它回答 403，Ludonimbus 现在会建好文件夹再写一次。

### English

- Steam Deck: Game Mode no longer keeps saying "The saved WebDAV password is missing". Passwords and sign-ins entered in Desktop Mode were kept in KWallet, which Game Mode can't reach; they now go into a file only your account can read, which both modes use. That covers Nutstore and other WebDAV, S3, and sign-ins such as Google Drive. Ones already in KWallet move over the first time you open Ludonimbus in Desktop Mode after the update, or when you reconnect. The same goes for Bazzite and other systems with Game Mode.
- No more UnknownIssuer or “Couldn't get the latest Millennium version” with a GitHub accelerator or an antivirus that scans HTTPS: Ludonimbus trusts the certificates the system trusts. The same goes for a NAS or company network with its own root certificate.
- InfiniCloud (formerly TeraCLOUD): syncing no longer says the account can't write the folder (403) after the connection test passed. It answers 403 for a file in a folder that isn't there yet; Ludonimbus now makes the folder and tries again.

## 1.1.0

### 中文

- 游戏文件不用传两遍：云盘里已经有的大文件，备份游戏本体时直接选它就行。按内容认，改过名字也没关系。Google Drive 在浏览器里选，Ludonimbus 只看得到你选的；其他云盘选文件夹或文件。
- 恢复也能用已有的文件：大文件可以选本机或云盘里的那一份，不用从备份下载，大屏幕里也可以。从云盘取的时候断了会接着下，有进度，可以取消。
- 换设备恢复马上能玩：模拟器的游戏会接上本机的模拟器和恢复的文件。Google Drive 不再说「云端缺少数据块」，已经备份的不用重传。
- 大文件怎么备份，在「游戏本体」卡片上就能选：上传、用云盘里已有的，或者不上传、只附上种子或下载说明。
- 坚果云：更新存档改为直接上传，避开 409；超过 750 个文件的文件夹会一页页列全，大的游戏本体不会再因此说缺少数据块。
- 百度网盘、夸克、OpenList：上传不再动不动就报 500、423。一键连接的百度网盘和夸克，失败了会换一种方式再试，还不行就写明网盘说了什么。
- 游戏规则自动更新：存档位置、跨平台共用和转换的规则每天更新，新支持的游戏不用等新版本。「设置 → 关于」里可以马上检查或关掉。
- 更多 Steam 游戏直接能备份：比如《闪之轨迹 I–IV》的亚洲版。没用 Steam 云同步过的也能知道存档在哪；还不知道的，点「找存档位置…」。有 Steam 云的游戏不再写成「没有 Steam 云」。
- 大屏幕从云端恢复：认得出 Steam 装的游戏了，以前只加了存档，或者配到了别的平台的同名版本。
- Steam Deck 和其他 Linux：连接 Google Drive 时浏览器能打开了；下载新版 AppImage 打开，马上就是新版本；界面里的中文都是黑体了。

### English

- No uploading twice: when backing up game files, choose the copy of a big file already in your cloud. It's told by content, whatever it's called. Google Drive's are picked in the browser, and Ludonimbus sees only those.
- Restore with files you have: for big files, choose a copy on this device or in your cloud instead of downloading it from the backup, in big screen mode too. A cloud download that broke off goes on.
- Restored and ready to play: emulator games get this device's emulator and the restored file. Google Drive no longer says chunks are missing; nothing needs to go up again.
- Big files, right on the Game files card: upload them, use the copy in your cloud, or leave them out with a torrent or download notes.
- Nutstore: saves are uploaded directly, avoiding the 409, and folders of over 750 files are listed page by page, so big game backups no longer miss chunks.
- Baidu Netdisk, Quark, OpenList: far fewer 500 and 423 errors; one-click Baidu and Quark try a failed upload another way, and say what the netdisk answered.
- Game rules update daily: newly supported games don't wait for a release. Settings → About checks now or turns it off.
- More Steam games: for example the Asian Trails of Cold Steel I–IV. Saves are known even before Steam Cloud synced them, or use "Find the saves…".
- Big screen restore: recognizes games Steam installed.
- Steam Deck and other Linux: the browser opens when connecting Google Drive, a newer AppImage takes over right away, and Chinese text is in a sans serif.

## 1.0.2

### 中文

- Steam Deck 自动认出存档：以前的 Linux 版只认识有内置规则的游戏，现在和 Windows 上一样；Windows 游戏两边可以用同一份云存档。
- 不退出游戏也会备份（Steam Deck 和其他 Linux 设备）：游戏存档后过一会儿上传一份，Deck 睡眠前也会，拿起别的设备就能接着玩。只读存档，不往游戏里写，设置里可以关掉。
- 设置丢了会自己恢复：设置文件不见了、坏了或者被清空了，会恢复成上一份，不用重新登录云盘，游戏库也还在。
- 从云端找回游戏库：模拟器里的游戏、重编译游戏和移植版都能自动对上，以前从 Steam 启动的游戏接回原来的样子；每个游戏写着走到哪一步，几个一起取，快多了。
- 同一个游戏的几个版本不再认错：Steam 版、Xbox 版各按自己的存档认。万一连错了，那一版的存档不会上传，也不会写到这里；1.0.1 认错以后传上去的那一份不算数。
- Decky 面板：打开的游戏不在游戏库里时，按一下就能加入；启动前同步不用关 Steam 就能打开；玩的时候可以「立即备份」。
- Steam 通知（Decky 插件）：只在要你处理时弹，比如两边都有新的进度、存档还没传上去、游戏开着而别的设备上有更新的进度。
- 大屏幕里添加游戏：从 Steam 下载的游戏可以一次加入，设置里可以打开「新装的 Steam 游戏自动备份」；扫描文件夹能选游戏程序（.exe），认不出存档的用手柄找，加完可以马上加入 Steam。
- 游戏模式更可靠：直接从 Steam 启动的游戏，退出后也会备份；「联网自动同步」在后台也生效；加进 Steam 的游戏，不会再因为关掉 Ludonimbus 而启动不了。
- DroidDeck：从 Steam 能打开 Ludonimbus 了，Decky 插件自己运行后台服务，存储卡上的游戏也能找到。以前加到 Steam 的，从 DroidDeck 打开一次 Ludonimbus（Steam 关着时）就会改好。
- 模拟器更好找：用安装程序装的（比如 PPSSPP）和放在别的文件夹里的便携版（Eden、Ryujinx 等）都能自动找到，显示它们自己的图标。PSP 和 3DS 游戏会连游戏文件一起认出来，换了地方点「自动查找」；Switch 游戏的更新包和 DLC 不会再被当成游戏。
- 扫描文件夹能认出更多游戏：程序在子文件夹里的、多套了一两层文件夹的、文件夹名带版本号或者是中文的。
- 存档在「保存的游戏」里的 Steam 游戏（比如《闪之轨迹 III》）能备份了：以前加进来却一直找不到存档的，在游戏页的「设置」里点「不再管理」，再从 Steam 游戏里重新备份。
- 游戏时间更准：睡眠的时间不算进去；游戏开着没电、关机的，记到最后在玩的时候；设置丢过的电脑不会再算两遍。
- Google Drive：移除一台 Switch 或关掉它的「直连云盘」，不会再让所有设备一起退出登录。已经被退出的设备重新连接一次就好。
- 界面：游戏库顶上的按钮不会再被挤到下一行；窗口最大化或全屏时，内容铺满整个宽度；大屏幕的文件浏览器总是先落在第一个文件夹上。

### English

- Saves recognized on the Steam Deck: the Linux version only knew games with a built-in rule; now it's as on Windows, and a Windows game can use the same cloud saves on both.
- Backed up without quitting the game (Steam Deck and other Linux devices): its saves are uploaded a while after it saved and before the Deck sleeps, so you can go on elsewhere. They're only read, nothing is written into the game, and Settings can turn it off.
- Lost settings come back: a settings file that goes missing, is damaged or gets emptied is put back by itself. The cloud stays signed in and the library is still there.
- Getting the library back from the cloud: games in emulators, recompilations and ports are matched by themselves, and games that started from Steam come back as they were. Each one shows how far it is, and several are taken at a time, which is much faster.
- Versions of a game are no longer mistaken for each other: the Steam and the Xbox version each go by their own saves. Should a game be linked to the wrong one all the same, its saves aren't uploaded and nothing is written; what 1.0.1 uploaded that way doesn't count.
- Decky panel: a game that isn't in the library is added with one press, sync before launch is turned on with Steam open, and "Back up now" works while you play.
- Steam notifications (Decky plugin): only when there's something to do, such as two different progresses, saves that aren't uploaded yet, or newer progress on another device while the game is open here.
- Adding games in big screen mode: games downloaded through Steam are added together, and Settings can back up Steam games installed from now on; scanning a folder lets you choose a game program (.exe), find its saves with the controller and put it into Steam right away.
- More reliable in Game Mode: games started directly from Steam are backed up after you quit them, online auto-sync works in the background, and games put into Steam no longer fail to start once Ludonimbus is closed.
- DroidDeck: Ludonimbus opens from Steam, the Decky plugin runs the background service itself, and games on a card are found. If you added Ludonimbus to Steam before, open it from DroidDeck once (with Steam closed) and it is put right.
- Emulators are easier to find: ones put on a PC by an installer (PPSSPP, for example) and portable ones in another folder (Eden, Ryujinx and so on), shown with their own icons. PSP and 3DS games come with their game file, and "Find automatically" finds one that was moved; a Switch game's update or DLC is no longer taken for the game.
- Scanning a folder recognizes more games: ones with the program in a subfolder, a folder or two further down, or in a folder named with a version or in another language.
- Steam games that save in Saved Games (such as Trails of Cold Steel III) can be backed up: if one was added before and its saves were never found, choose "Stop managing" on its Settings tab, then back it up again from the Steam games.
- Play time is more accurate: time asleep isn't counted, a session cut off by an empty battery counts up to the last moment you played, and a PC whose settings were lost isn't counted twice.
- Google Drive: removing a Switch, or turning off its direct cloud access, no longer signs every device out. Connect a device that was signed out once more.
- Interface: the library's buttons stay on one line, a maximized or full-screen window is filled, and the big screen's file browser always starts on the first folder.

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
