# Game rules / 游戏规则

`rules/games/<id>.yaml` is one game whose saves are the same files on several platforms: its versions there sync with each other by default, unless their saves are converted on the way (`format`). Each file is built into the program, and comes with a small sample of the saves on each platform.

`rules/games/<id>.yaml` 是一个游戏的规则：它在几个平台上存的是同样的文件，这几个平台的版本默认一起同步，存档要转换的（写了 `format`）除外。每个文件编译进程序，旁边带一份各平台的样例存档。

Programs (emulators, recomps, launchers) are not described here: they are in `adapters/`.

模拟器、重编译游戏、启动器的规则不在这里，在 `adapters/`。

Rules reach users without a release: what `main` holds is published, signed, and downloaded once a day (`docs/release-process.md`, "只发规则"). A rule that needs code (a new format) waits for a release.

规则不用等发版：合并进 `main` 的规则会签名发布，装好的程序每天下载一次（`docs/release-process.md` 的「只发规则」）。要改代码的（新格式）等下一个版本。

## Adding a game / 加一个游戏

1. Write `rules/games/<id>.yaml` (see below and `stardew-valley.yaml`).
2. Put a save folder for at least two platforms next to it, as the game leaves it there: `rules/games/<id>/<platform>/…`. A few small files are enough; it doesn't have to be a real playthrough, but its layout and file names must be the game's.
3. Run `ludonimbus rules check rules/games/<id>.yaml` (or `cargo run -p ludonimbus-cli -- rules check …`). CI runs the same check on every file.
4. Say in the pull request how you checked where the saves are and that the files really are the same on both platforms.

1. 写 `rules/games/<id>.yaml`（字段见下面，参考 `stardew-valley.yaml`）。
2. 旁边放至少两个平台的存档文件夹，照游戏在那个平台上留下的样子：`rules/games/<id>/<平台>/…`。几个小文件就够，不用是真的进度，但文件夹结构和文件名要和游戏的一样。
3. 运行 `ludonimbus rules check rules/games/<id>.yaml`（或者 `cargo run -p ludonimbus-cli -- rules check …`）。CI 会对每个文件做同样的检查。
4. 在 PR 里写清楚你是怎么核对存档位置、怎么确认两个平台上的文件确实一样的。

## Fields / 字段

```yaml
id: stardew-valley              # the file's name; lowercase letters and digits joined by "-"
name: Stardew Valley
names: { zh-CN: 星露谷物语 }     # optional: the name in other languages
ids:                            # which versions it covers
  - nx:0100E65002BB8000         #   a Switch game (console or emulator), by title id
  - ludusavi:stardew valley     #   a PC version Ludusavi knows, by its title (lowercase)
  - name:stardewvalley          #   any version with this name (letters and digits, lowercase)
  - adapter:zelda64recomp       #   a recompilation or port, by its key in adapters/ (one program, one game)
  - n64:NZSE                    #   an N64 game, by the 4-letter code in its cartridge header
lines:
  - id: main                    # one line per game for now
    files: "*/*"                # which files in the save folder are saves (default: all);
                                #   any letter case, * doesn't cross /
    platforms:                  # where the save folder is on each platform
      pc: { saves: StardewValley/Saves }   # the ending of the folder's path
      switch: { saves: "{nxsave}" }        # a Switch game's save data itself
      some-recomp: { saves: profile/save/* }   # * is one folder each install names itself
    version:                    # optional: how to read the game version that wrote a save
      file: "*/SaveGameInfo"    #   a file among the saves
      xml: gameVersion          #   the XML element with the version
      newerOnly: true           #   an older game can't load a save a newer one wrote
    checked:                    # what has been tried for real, by pair of platforms
      pc-switch: untested. …
```

### A folder each install names itself / 每份安装自己起名的文件夹

Some recompilations keep saves in a folder named after an account id they make up at the first start (`profile/save/<id>/`), so its name differs on every device and after every reinstall. `*` in `saves` stands for that one folder. It is always a whole part of the path, used once, below a folder with a fixed name (`profile/save/*`, not `*/save`, `save/a*` or `**`), and the platform has no `format`. Ludonimbus looks for the folder on the device each time; it never takes the name from another device, and never makes the folder:

- None yet: nothing is written. Once the game has started and made it, the next sync brings the saves.
- Exactly one: that is it.
- Several, empty ones too: nothing is read or written, and the versions don't sync, until the user picks the one the game uses (Save location on the game's page). The saves in two such folders are never taken for one save, in the cloud either.

In the samples the folder in the place of `*` is left out, as the rest of the path is: `rules/games/<id>/<platform>/` is the folder itself. Use `*` only when the project's source says that the name is made up; where it is always the same, write it.

有的重编译版第一次启动时自己编一个账号 ID，存档放在用它命名的文件夹里（`profile/save/<ID>/`），所以每台设备上、每次重装以后名字都不一样。`saves` 里的 `*` 就代表这一个文件夹。它总是路径里完整的一段，只写一次，上面要有名字固定的文件夹（`profile/save/*`，不能是 `*/save`、`save/a*`、`**`），这个平台也不能写 `format`。Ludonimbus 每次都在这台设备上找这个文件夹，不会用别的设备上的名字，也不会自己建：

- 还没有：什么都不写。游戏启动过、建好以后，下一次同步把存档取回来。
- 正好一个：就是它。
- 有好几个（空的也算）：不读也不写，版本之间不同步，直到用户选定游戏用的那个（游戏页的「存档位置」）。两个这样的文件夹里的存档绝不会当成一份，云端的也一样。

样例里不写 `*` 那个文件夹，和路径的其他部分一样：`rules/games/<id>/<平台>/` 就是它本身。只有项目的源码说明名字是自己编的才用 `*`；名字固定的就照写。

## Formats / 格式

When the versions keep the same progress in different files (an N64 game's cartridge memory as a recompilation's file, an emulator's `.eep`, RetroArch's `.srm`; one save named differently on each platform; Stardew Valley's farms, compressed on the Switch), each platform names its `format`, and the line names the `canon`: the form every one of those formats decodes to and encodes from. Ludonimbus converts on the way (decode with the source's format, encode with the target's). What the target's format has no place for stays behind, and the user is told before anything is written. Versions whose formats differ never sync with each other by themselves: the user can turn it on once they have converted saves between the two platforms by hand. The line they share then holds the files of the version whose line it is, and the other version converts whenever it uploads or takes one (`crates/core/src/converted.rs`).

几个版本把同样的进度存在不同的文件里时（N64 游戏的卡带存储：重编译版的文件、模拟器的 `.eep`、RetroArch 的 `.srm`；同一个存档在各平台上名字不同；星露谷物语的农场存档在 Switch 上是压缩的），每个平台写上 `format`，这条线写上 `canon`：这些格式都能解码成、编码自的那种形式。转换时 Ludonimbus 先用来源的格式解码，再按目标的格式编码。目标格式放不下的部分留在原处，写入前会告诉用户。格式不同的版本不会自己一起同步：用户在这两个平台之间手动转换过一次以后，可以打开。打开以后，共用的那条线里是原来那个版本写的文件，另一个版本每次上传和取回时转换（`crates/core/src/converted.rs`）。

```yaml
lines:
  - id: main
    canon: bytes                # the canonical form (every format below must decode to it)
    platforms:
      pc: { saves: Game/Saves, format: bytes, file: SAVE.BIN }   # format: a codec's id
      switch: { saves: "{nxsave}", format: bytes, file: save.dat } # file: the save's name, for formats of one file
```

- A format for every platform, or for none. A format that is one file needs `file`.
- Formats Ludonimbus knows (`crates/core/src/convert/`): `bytes` (one file as it is, canon `bytes`); canon `n64` (a cartridge's EEPROM, SRAM, FlashRAM and Paks): `n64-recomp` (N64Recomp's `<game id>.bin`), `n64-emulator` (Project64 / mupen64plus `<name>.eep/.sra/.fla/.mpk`, `file` is the name), `n64-retroarch` (RetroArch's `.srm`); canon `stardew` (Stardew Valley's farm folders as the PC keeps them): `stardew-pc`, `stardew-switch` (each farm's save zlib-compressed, `SaveGameInfo` plain; the PC's `_old` copies stay behind).
- A platform's own `files` picks this game's saves in a folder other games share (an emulator's `Save`). Without `file`, the converted save takes the name of the target's own save file there (an N64Recomp game's `<game id>.bin`), so play it once first.
- The samples (`rules/games/<id>/<platform>/`) must decode to the same thing on every platform.

- 要么每个平台都写格式，要么都不写。一个文件的格式要写 `file`。
- Ludonimbus 认得的格式（`crates/core/src/convert/`）：`bytes`（一个文件原样，canon 是 `bytes`）；canon `n64`（卡带的 EEPROM、SRAM、FlashRAM 和记忆卡）：`n64-recomp`（N64Recomp 的 `<游戏 ID>.bin`）、`n64-emulator`（Project64 / mupen64plus 的 `<名字>.eep/.sra/.fla/.mpk`，`file` 写名字）、`n64-retroarch`（RetroArch 的 `.srm`）；canon `stardew`（星露谷物语的农场文件夹，按 PC 的样子）：`stardew-pc`、`stardew-switch`（每个农场的主存档用 zlib 压缩，`SaveGameInfo` 不压缩；PC 的 `_old` 备份不带过去）。
- 平台自己的 `files` 用来在别的游戏共用的文件夹（模拟器的 `Save`）里挑出这个游戏的存档。没写 `file` 时，转换后的存档用目标那边已有的存档文件名（N64Recomp 游戏的 `<游戏 ID>.bin`），所以要先玩一次。
- 样例存档（`rules/games/<id>/<平台>/`）在每个平台上解码出来要一样。

## Platforms / 平台

- Platforms are `pc`, `switch`, an emulated console's game id from `adapters/emulators.yaml` (`gc-wii`, `wiiu`, `3ds`, `psp`, `vita`, `ps3`, `ps4`: every emulator of that console shares it), or the key of another program in `adapters/` (a recompilation, a port, or an emulator without a game id such as `retroarch`).
- With `newerOnly`, a save made on another platform by a newer game is not brought over by itself; the user is told first.
- Files in the save folder that `files` doesn't name (settings and the like) stay on each platform.

- 平台是 `pc`、`switch`、`adapters/emulators.yaml` 里模拟的主机的游戏 ID（`gc-wii`、`wiiu`、`3ds`、`psp`、`vita`、`ps3`、`ps4`：这台主机的所有模拟器共用），或者 `adapters/` 里其他程序的 key（重编译、移植版，或者没有游戏 ID 的模拟器，比如 `retroarch`）。
- 写了 `newerOnly`，另一个平台上用更新版本的游戏存的档不会自动换过来，会先告诉用户。
- 存档文件夹里 `files` 没写到的文件（设置之类）留在各自的平台上。
