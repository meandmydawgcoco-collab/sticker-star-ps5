# Sticker Star Remastered for PS5

> [!WARNING]
> **NEVER run random, untrusted PowerShell scripts from strangers.** Not from issues, comments, Discord or videos.
> A command like `iex (irm ...)` downloads and runs a program from someone else's site, and can take over your PC.
> This project never asks you to paste one: the only PowerShell it uses is in its own files and releases.
> If a comment tells you to run one, don't, and report it.

Paper Mario: Sticker Star (3DS) on a jailbroken PS5, with the Sticker Star PC Remastered
menu and fixes. It runs on [Zakuro](https://github.com/fearkov/zakuro) (version 0.2.33, changed for the PS5) and draws with [PS5_Vulkan](https://github.com/mihawk-99/PS5_Vulkan) (Mesa RADV).

The PC, Android, Mac and Linux version is
[sticker-star-pc](https://github.com/meandmydawgcoco-collab/sticker-star-pc).

## How to play

**No game files are in this repository or its releases, and none ever will be.**
You need a jailbroken PS5, a Windows PC, and your own decrypted dump of the European 3DS game (title `00040000000A5F00`).

1. Download **Sticker-Star-PS5.zip** and **Make-PS5-game-file.zip** from the
   [latest release](https://github.com/meandmydawgcoco-collab/sticker-star-ps5/releases/latest).
2. **On your PC**, unzip the second one and double-click `Make-PS5-game-file.exe`. Pick your game. It makes
   `00040000000A5F00.ps5.prx`, the game's code turned into PS5 code. This took 5 to 6 minutes on a 6-core laptop processor (Ryzen 5 7535HS); older PCs take longer. It keeps the PC busy.
   The first time it downloads a C compiler (Zig, about 100 MB, from ziglang.org or its mirrors).
3. **On your PS5**, put the app's folder `PPSA93160` in `/data/homebrew/`, and copy these next to its `eboot.bin`:
   - your game, as `game.cia` (or `.3ds`)
   - `00040000000A5F00.ps5.prx`
4. Register the app with your homebrew loader and start it.

If a file is missing or didn't copy fully, the app says so in a PS5 notification and stops.

**Never share your `.ps5.prx`**: it's the game's own code, for your PS5 only. The app itself has no game code in it.

## Status

Tested on one PS5 (jailbroken, homebrew installed to `/data/homebrew/PPSA93160`):

- The game runs at full speed with the remaster's settings menu (Touchpad click opens it).
- **All 38 levels played on the PS5 (v0.1.1):** each was loaded from the world map, walked into
  and fought in, with no crash or error in any of them. Battles (stickers, the block cue, enemy HP),
  the world map, the album and Paperize shown as a panel on the one-screen layout all work.
- **Up to true 4K** (Resolution 9x in the menu): about 58 to 60 frames a second in the places tried (levels in worlds 1, 2,
  3 and 5 with fights, and Decalburg), with a short hitch when a new area loads. 5x (1200p) is the default.
- DualSense controls, rumble, adaptive triggers and light bar, the one-screen (smart) layout, the
  texture pack and mods (World 3 keeps its own textures with the TTYD-style mod on).
- Block timing (Easy / Regular / Hard) and the block cue.

Test builds (built with `ZAKURO_TEST_AUTOPLAY=1`, never for playing) can save both screens as pictures
every 5 seconds (a file called `shots` in `zakuro-data`) and take button presses from a file called
`press` there, so a PS5 can be playtested over the network without Remote Play. A normal build ignores
both files.

## Controls

| PS5 | 3DS | In the game |
| --- | --- | --- |
| Circle | A | Jump, talk, confirm (Cross and Circle can be swapped in the settings) |
| Cross | B | Hammer, back |
| Triangle | X | Open the sticker album |
| Square | Y | Paperize (after Kersti teaches it at the end of World 1-1) |
| Options | START | Menu |
| L1 / R1 | L / R | Album pages |
| Touchpad | Touch screen | Touch the bottom screen |
| Touchpad click | | The remaster's settings menu |
| Options + Touchpad click | | Quit to the PS5 home screen |

## Building it yourself

All the source is here as normal files: `zakuro/` is Zakuro 0.2.33 with the PS5 changes, `ps5/` is the PS5 app and
`ps5/maker/` the PC tool. You need a Windows PC with WSL (Ubuntu), about 30 GB free and a couple of hours the first time.

1. **Tools on Windows**: Rust (`rustup target add x86_64-unknown-freebsd`, `rustup component add rust-src`),
   Visual Studio 2022 Build Tools with its clang (or the LLVM release from llvm.org), Git for Windows, and the
   [ps5-payload-sdk](https://github.com/ps5-payload-dev/sdk) v0.50 unpacked in `sdk-bin/`.
2. **The PS5 core**: in Git Bash, `bash ps5/build-core.sh "$PWD/zakuro" "$PWD/target-ss-std"`.
3. **WSL, once**: `sudo bash ps5/wsl/01-packages.sh`, then `bash ps5/wsl/02-build.sh`
   (fetches and builds PS5_Vulkan's RADV).
4. **The app**: in WSL `NO_GAME_CODE=1 bash ps5/wsl/03-link.sh ss`. It makes `ps5/out/app-PPSA93160/`
   (`eboot.bin`, `sce_sys`, `sce_module`).
5. **The PC tool**: in Git Bash with MinGW's gcc, `bash ps5/maker/build.sh`.

Saves, settings and logs are kept in `/data/homebrew/PPSA93160/`.

## Licenses

- **The app and the PC tool you download are GPL-3.0-or-later** (`LICENSE-GPL-3.0.txt`), because they contain parts of
  [PS5_Vulkan](https://github.com/mihawk-99/PS5_Vulkan) (commit `7f492b4c6f67a4e8c8c67a4272cfeef22abea9cc`: its RADV
  driver, its small `libc.prx` and `ps5-native-tool`). This repository, that commit and what its scripts fetch are the full source.
- This repository's own files: also MIT (`LICENSE`). Zakuro and 3dsrecomp: MIT (`zakuro/LICENSE`).
- `ps5/maker/native/`: ps5-native-tool, GPL-3.0-or-later. `ps5/maker/zlib/`: zlib's own license.

Paper Mario is Nintendo's. This project is not made or endorsed by Nintendo.

## Request a feature

Is there something you'd like to see? [Open an issue](https://github.com/meandmydawgcoco-collab/sticker-star-ps5/issues/new) and describe it. Feature requests are shared across all of these game ports, and we'll try to add them to every game, not just this one.
