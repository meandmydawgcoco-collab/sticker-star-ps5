# Sticker Star Remastered for PS5

> [!WARNING]
> **NEVER run random, untrusted PowerShell scripts from strangers.** Not from issues, comments, Discord or videos.
> A command like `iex (irm ...)` downloads and runs a program from someone else's site, and can take over your PC.
> This project never asks you to paste one: the only PowerShell it uses is in its own files and releases.
> If a comment tells you to run one, don't, and report it.

Paper Mario: Sticker Star (3DS) on a jailbroken PS5, with the Sticker Star PC Remastered
menu and fixes. It runs on [Zakuro](https://github.com/fearkov/zakuro) (the PS5 core is a patch to
Zakuro 0.2.33) and draws with [PS5_Vulkan](https://github.com/mihawk-99/PS5_Vulkan) (Mesa RADV).

The PC, Android, Mac and Linux version is
[sticker-star-pc](https://github.com/meandmydawgcoco-collab/sticker-star-pc).

## Bring your own game

**No game files are in this repository or its releases, and none ever will be.**
You need your own decrypted dump of the European 3DS game (title `00040000000A5F00`).

The PS5 app that runs fast has the game's own code built into it, made from your dump on
your PC. That app is yours alone: never share your `eboot.bin`. So this release is the
source and the scripts to build it, not a ready-made app.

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

Not yet done:

- Loading the game's code from a separate file (`00040000000A5F00.ps5.so`) instead of
  building it into the app. Until that works, you must build the app yourself.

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

## Building the app

You need a Windows PC with WSL (Ubuntu), about 30 GB free and a couple of hours the first time.

1. **Tools on Windows**: Rust (`rustup target add x86_64-unknown-freebsd`, `rustup component add rust-src`),
   Visual Studio 2022 Build Tools with its clang (or the LLVM release from llvm.org), Git for Windows, and the
   [ps5-payload-sdk](https://github.com/ps5-payload-dev/sdk) v0.50 unpacked in `sdk-bin/`.
2. **Zakuro with the PS5 changes**: get Zakuro's source at version 0.2.33 (https://github.com/fearkov/zakuro) into `zakuro-ss/`,
   then `git apply zakuro-patch/sticker-star-ps5.patch` inside it.
3. **The PS5 core**: in Git Bash, `bash ps5/build-core.sh zakuro-ss target-ss-std`.
4. **WSL, once**: `sudo bash ps5/wsl/01-packages.sh`, then `bash ps5/wsl/02-build.sh`
   (fetches and builds PS5_Vulkan's RADV).
5. **Your game's code**: build [3dsrecomp](https://github.com/fearkov/3dsrecomp) and run
   `3dsrecomp port "<your dump>.cia" ps5/out/game-code-ss` with `CC` set to the SDK's
   `prospero-clang.cmd -fPIC -fvisibility=hidden`. Then in WSL `bash ps5/wsl/04-game-code.sh ss`.
6. **The app**: in WSL `bash ps5/wsl/03-link.sh ss`. It makes `ps5/out/app-PPSA93160/`
   (`eboot.bin`, `sce_sys`, `sce_module`).
7. **On the PS5**: copy that folder to `/data/homebrew/PPSA93160/`, put your game there as
   `game.3ds` (or `.cia`), and register the app with your homebrew loader.

Saves, settings and logs are kept in `/data/homebrew/PPSA93160/`.

## RecompStore

`ps5/package/sticker-star/recompstore-entry.json` is the catalog entry. Its title ID
`PPSA93160` was checked as free in RecompStore's catalog. Because the fast app holds your
game's code, the store can't hand out a ready-made one, so it isn't listed there yet.
It will be once the separate game-code file loads on the console.

## Licenses

- This repository's own files: MIT (`LICENSE`).
- Zakuro: MIT (`zakuro-patch/LICENSE-zakuro.txt`).
- PS5_Vulkan, its Mesa fork and payload SDK fork are fetched by `02-build.sh` under their own licenses
  (GPL-3.0-or-later / MIT). None of their files are in this repository.

Paper Mario is Nintendo's. This project is not made or endorsed by Nintendo.

## Request a feature

Is there something you'd like to see? [Open an issue](https://github.com/meandmydawgcoco-collab/sticker-star-ps5/issues/new) and describe it. Feature requests are shared across all of these game ports, and we'll try to add them to every game, not just this one.
