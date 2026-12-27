# Playing with Bytefield on macOS, step by step

This guide takes you from nothing to a game of Battlefield 1942 with Bytefield on a Mac. Mods, the HD Remaster
textures, graphics and multiplayer work as on Windows: see [the Windows guide](windows.md), sections 5 to 7.

*Status: built and tested by the CI on macOS, and played on an Apple M1; Intel Macs have not been tried. Parts marked
**(to be confirmed)** still need a run on a real Mac. If something here is wrong for you, please [tell us](../../CONTRIBUTING.md#reporting-a-bug).*

## 1. What you need

- macOS 11 (Big Sur) or later, on Apple silicon or Intel. Bytefield draws with Metal, which every Mac that runs macOS 11 has.
- The files of your copy of **Battlefield 1942**, version 1.6 (1.61 also works). Bytefield only reads the game's files: it
  never runs the original `BF1942.exe` and never asks for the CD key.
- About 2 GB for the game, plus 1–2 GB per mod.

## 2. Put Battlefield 1942 on the Mac

The game's installer is a Windows program, so there are two ways to get its files onto a Mac:

- **Copy an installed game.** Install the game (and the 1.6 patch) on a Windows PC as in [the Windows guide](windows.md),
  step 2, then copy the whole `Battlefield 1942` folder, the one with `Mods/bf1942` in it, to the Mac, for example to
  `~/Games/Battlefield 1942`. You will choose that folder on Bytefield's first screen.
- **Install it with CrossOver or Whisky** (both run Windows installers on a Mac). Run the disc's `Setup.exe` and the 1.6
  patch in a bottle and keep the default folder (`C:\Program Files (x86)\EA GAMES\Battlefield 1942`). Bytefield looks in
  CrossOver's bottles (`~/Library/Application Support/CrossOver/Bottles`) and Whisky's
  (`~/Library/Containers/com.isaacmarovitz.Whisky/Bottles`) and finds the game there on its own.

**(to be confirmed)** whether the 2002 installer runs in CrossOver and Whisky for every edition, and whether the files
of the old Mac edition of the game can be used.

## 3. Build Bytefield

There are no ready-made packages for macOS: Bytefield is built from its source, once, in the Terminal.

1. Install Xcode's command line tools: `xcode-select --install`.
2. Install Rust with [rustup](https://rustup.rs) (the command on its page, then open a new Terminal window).
3. Download the source (the green **Code → Download ZIP** button on the project's page, or `git clone`) and, in its
   folder: `cargo build --release -p bytefield-client -p bytefield-server -p bytefield-content`. It takes a few minutes.
4. The programs are in `target/release`: `bytefield` (the game), `bytefield-content` (the content tool) and
   `bytefield-server` (a dedicated server). Only the first is needed to play.

## 4. First start

1. In the source folder: `target/release/bytefield`.
2. If the game was found (in a CrossOver or Whisky bottle), it goes straight to the menu. If not, a first screen lists
   the folders it found or lets you type one: type the folder where `Mods/bf1942` lives (`~/Games/Battlefield 1942` is
   fine) and press Enter. It remembers it, so it will not ask again.
3. In the menu: **MULTIPLAYER → CREATE GAME**, pick a map and the number of bots, **START**. In game, before you
   spawn, choose a spawn point with ← → and a kit with 1–5, then **READY**.

## 5. Keys on a Mac keyboard

The controls are the same as on a PC. On a Mac keyboard the function keys F1–F12 may control brightness, sound and
Mission Control instead: hold **fn** with them, or turn on **System Settings → Keyboard → Keyboard Shortcuts → Function
Keys → Use F1, F2, etc. keys as standard function keys**. Mac keyboards have no Print Screen key: macOS's own
**Shift-Command-4** takes a screenshot.

## 6. When something goes wrong

- In game, press **Ctrl+F11** (Ctrl+fn+F11 on most Mac keyboards) right when it happens, type a short note and press
  Enter. It saves a screenshot and the game state in `~/.cache/bytefield/tickets`. A crash also leaves a folder there.
- The log of the last run is `~/.cache/bytefield/logs/latest.log` (the one before, `previous.log`).
- Zip that folder and `latest.log` and attach them to a [bug report](../../CONTRIBUTING.md#reporting-a-bug).
- Those folders start with a dot, which the Finder hides: in a Finder window, **Go → Go to Folder…** and type the path,
  or press **Shift-Command-.** to show hidden files.

## Where things are

| What | Where |
|---|---|
| Content and graphics configuration | `~/.config/bytefield/content.cfg` |
| Menu options, controls | `~/.config/bytefield/settings.cfg`, `controls.cfg` |
| Marks, crashes | `~/.cache/bytefield/tickets` |
| Log (last run and the one before) | `~/.cache/bytefield/logs` |
| Mods and packs found on their own | `~/.local/share/bytefield/content` |

To start over from scratch, delete `~/.config/bytefield`.
