# Overbright

Reimplementation of **Need for Speed: Underground 2** (2004) in Rust and wgpu.

Written from scratch, it plays the game from your own installed copy and behaves like the original until you
change a setting. It adds modern resolutions, any frame rate and optional graphics upgrades.

**[Download for Linux and Windows](https://github.com/InfinityMP/overbright/releases/latest)**

**[Community Discord](https://discord.gg/DYupyQ7rS)**: talk about Overbright, share screenshots and mods. Bugs and
wishes still go into [GitHub issues](https://github.com/j0braun/overbright/issues), one per problem.

Overbright is not affiliated with Electronic Arts. EA has not endorsed and does not support this product.
"Need for Speed" and "Need for Speed Underground 2" are trademarks of their owner.
No game files are included: you need your own PC copy of the game.

## Highlights

- **The original, exactly.** Menus, career, races, physics, AI, traffic, sound and movies are ported from the
  original's code and checked against `SPEED2.EXE`. Every difference from the original is written down in
  [docs/playing/native-deviations.md](docs/playing/native-deviations.md).
- **Modern displays.** Resolutions up to 4K and ultrawide, high refresh rates and any frame rate. The world
  still updates like the original's 60 Hz, so the game plays the same at 30, 60, 144 or 240 fps.
- **Optional graphics upgrades.** Street lamps that light the world and cast shadows, ambient occlusion,
  screen-space or ray-traced reflections (Vulkan; the traced ones show textured scenery, neon signs and the
  street lamps' and cars' light glows on wet roads), volumetric fog and rain, supersampling up to 16×,
  upscaling. Each is off until you switch it on, and Restore Native goes back in one step.
- **A launcher.** Finds and checks your game, prepares the shaders in the background, sets up texture
  mods and the HD HUD mod you already have, and can skip the intro movies and the title screen (each on its
  own) so the game starts straight into the menus.
- **Opt-in VR.** Play in an OpenXR headset: stereo races, the HUD on a panel, recentring. Off until you turn it on
  in Settings › Advanced ([docs/playing/vr.md](docs/playing/vr.md)). The VR support was contributed by
  [i2ichardt](https://github.com/i2ichardt).
- **Experimental online play.** Drive free roam and race (Sprint, Circuit, URL, Street X, Drag, Drift) with friends, hosted from
  your own game or on a server one of you runs. Off by
  default, and with it off the game opens no network connection ([docs/playing/online.md](docs/playing/online.md)).
- **Linux and Windows**, with ready-made builds for both.

## Screenshots

The same places at 1920×1080, at night in rain: the Original preset (left) and every graphics option at its
top value (right: ray-traced reflections and shadows, Modern Lighting + RT, 16× supersampling, High Precision
Post with the full-size glow, volumetric fog, wet roads, rain detail, Ambient Detail). No mods or texture
packs; the HUD is hidden.

| Original | Every option at maximum |
|---|---|
| ![Under the casino canopy in rain, Original preset](docs/screenshots/casino-original.jpg) | ![Under the casino canopy in rain, every option at maximum](docs/screenshots/casino-max.jpg) |
| ![A lantern street in rain, Original preset](docs/screenshots/lantern-street-original.jpg) | ![A lantern street in rain, every option at maximum](docs/screenshots/lantern-street-max.jpg) |
| ![The first race's start in rain, Original preset](docs/screenshots/race-start-original.jpg) | ![The first race's start in rain, every option at maximum](docs/screenshots/race-start-max.jpg) |

## Getting started

1. Install the PC version of Need for Speed Underground 2 from your disc (any region) and patch it to version 1.2.
2. Download the archive for your system from [Releases](https://github.com/InfinityMP/overbright/releases) and
   unpack it anywhere. On Arch Linux and its derivatives you can instead install the community package
   [overbright-bin](https://aur.archlinux.org/packages/overbright-bin) from the AUR, which installs the same release
   archive and updates with your package manager (maintained by its packager, not in this repository).
3. Start `overbright` (`overbright.exe` on Windows). It finds the game or asks for its folder. Press Play.

More about starting:

- The launcher is optional: `game` starts the game directly, and `game --check-game <folder>` checks a game
  folder ([docs/launcher.md](docs/launcher.md)).
- RecompLauncher (a third-party launcher) can install and start Overbright: every release carries a
  `recomplauncher.json` ([docs/playing/recomplauncher.md](docs/playing/recomplauncher.md)).
- To skip the launcher every time, choose Settings › "When Overbright starts: Start the game directly". To see
  the launcher again, hold Shift or Ctrl (or View on a controller) while Overbright starts, or start it with
  `--launcher` (on a Steam Deck: add `--launcher` to the launch options).
- The launcher can check for a newer release when it starts. It asks once, sends nothing until you say yes, and you can
  switch it off again in Settings › Advanced. An update replaces the files in the folder Overbright runs from and keeps the replaced ones until the new version has run once, and
  the launcher offers to go back ([docs/playing/updates.md](docs/playing/updates.md)).
- If a start did not finish, the launcher opens by itself next time and offers safe settings.
- `overbright --support-file` saves a support file for a bug report.
- Your saves from the original game: the launcher's **Saves** page finds them (on Windows, and on Linux inside
  Wine, Proton, Lutris, Bottles and Heroic prefixes) and imports copies; your original files are only read. The
  same page backs up, restores, exports (as a `.zip`), renames, copies and deletes profiles, and makes a backup
  before every change.
- Building from source: [BUILDING.md](BUILDING.md).

## Requirements

| | Linux | Windows |
|---|---|---|
| System | 64-bit x86 (x86-64), glibc 2.28 or newer, X11 or Wayland | Windows 10 or 11, 64-bit. |
| Graphics | The Vulkan loader and a Vulkan driver: Mesa 22 or newer for AMD and Intel graphics, or NVIDIA's own driver | A Vulkan driver (Direct3D 12 is a fallback, untested) |
| Sound | PipeWire, PulseAudio or ALSA | Built in |

The game: your own install of Need for Speed Underground 2 for PC from any disc release, patched to version 1.2,
of any region.

- Overbright reads the game's data files (models, textures, sounds, text, tracks). It does not run or read
  `SPEED2.EXE`, so the copy-protected disc executable is fine, and the folder works without an executable too.
  The engine's own numbers are built into Overbright ([docs/original/exe-tables.md](docs/original/exe-tables.md)).
- The region (North American or European edition) is taken from the installed car folders
  ([docs/playing/region.md](docs/playing/region.md)).

On Linux without a Vulkan driver, the launcher and the game say which package to install (Ubuntu, Debian, Mint:
`sudo apt install libvulkan1 mesa-vulkan-drivers`; Fedora: `sudo dnf install vulkan-loader mesa-vulkan-drivers`;
Arch, SteamOS: `vulkan-icd-loader` with `vulkan-radeon` or `vulkan-intel`).

The Linux archive was tested in a container of each of these distributions, on Mesa's software Vulkan driver
(lavapipe, no real graphics card): `--version`, the game check, the menu and free roam drawn, and the launcher
([docs/developing/building-releases.md](docs/developing/building-releases.md), "Linux: what a player needs").

| distribution | glibc | Mesa | result |
|---|---|---|---|
| Ubuntu 22.04, 24.04 | 2.35, 2.39 | 23.2, 25.2 | works |
| Linux Mint 22 | 2.39 | 25.2 | works |
| Debian 12, 13 | 2.36, 2.41 | 22.3, 25.0 | works |
| Fedora 40, 41, 45 | 2.39, 2.40, 2.44 | 24.1, 25.0, 26.2 | works |
| AlmaLinux 9 (RHEL 9 family) | 2.34 | 25.2 | works |
| Arch (stands in for SteamOS) | 2.44 | 26.2 | works |
| openSUSE Leap 15.6, Tumbleweed | 2.38, 2.44 | 23.3, 26.2 | works |
| Ubuntu 20.04, Debian 11 | 2.31 | 21.2, 20.3 | starts, checks the game, the launcher runs; that Mesa's software driver cannot draw the game (needs Mesa 22) |
| AlmaLinux 8 (RHEL 8 family) | 2.28 | 23.1 | starts, checks the game, the launcher runs; its software driver does not start, so drawing was not tested |

## What is in

The front end from the game's own menus, fonts and text; Career, Quick Race (every race type and Free Run),
Customize, options, EA Trax, credits and profiles in the original's save format. Bayview in free roam with
traffic, events, shops, outruns, sponsors and the ending; replays. Automatic and manual gearboxes, keyboard,
mouse and controllers. A portable mode that keeps everything beside the program (below). Add-on cars and parts
from mod packs ([docs/modding/add-on-cars.md](docs/modding/add-on-cars.md)), opt-in VR and experimental online play
(both off until you turn them on).

## Known issues

Each item says what you notice, when, and whether there is a way around it. Every deliberate difference from the
original, with its switch, is in [docs/playing/native-deviations.md](docs/playing/native-deviations.md).

**Platforms and setup**

- **The Windows version is checked under Wine before each release**, not on a Windows PC of the project's own;
  players run it on theirs. On Windows, Vulkan is used first;
  Direct3D 12 is tried only when no Vulkan driver opens, and it is untested: under Wine it opens but draws
  nothing (Wine's shader compiler rejects the shaders). If the game shows no picture on Windows, update the
  graphics driver so that Vulkan is available.
- **On some Windows 11 PCs the launcher closes a second after it opens**
  ([#19](https://github.com/j0braun/overbright/issues/19)). The cause is not known yet. Please run
  `game.exe --support-file` from Overbright's folder (Win+R, the full path, then the flag) and attach the
  support file it saves to the issue: it holds the launcher's log, the graphics adapters and Windows' own crash
  entries for the launcher ([docs/troubleshooting.md](docs/troubleshooting.md)).
- **One edition of the game's data was tested:** the European PC 1.2 release with English game files.
  A North American install is recognised by its CARS folder and gets that region's car lists, shared
  textures, credits and Best Buy code ([docs/playing/region.md](docs/playing/region.md)). Its movies, which are named without a
  language suffix, play since 0.3.1 ([#107](https://github.com/j0braun/overbright/issues/107)); beyond that, no
  North American install was tested. Other text languages can be chosen (Settings › Advanced › Game language in the
  launcher, or `game --language German`): English, French, German, Italian, Spanish, Dutch, Swedish and Danish.
  **Only Spanish and Italian were tried besides English** (on a ROG Ally Z1E with Bazzite: the menus and text start in the
  chosen language); the other languages were not tested. `game --check-game` reports another
  language's text file as "not verified", since Overbright knows no size or checksum for it. Korean, Japanese, Chinese
  and Thailand are listed as not supported. Overbright carries the European PC 1.2 release's engine numbers; whether another release's executable used different
  ones is not known.
- **LOD Fade with multisampling may close the game on AMD's Windows driver**
  ([#155](https://github.com/j0braun/overbright/issues/155)): with Enhanced graphics, LOD Fade on and more than
  1 sample per pixel, the game can close while it prepares the graphics. At 1 sample per pixel this is fixed.
  If it happens, turn LOD Fade or multisampling off.
- **Controllers** were tested with a virtual Xbox 360 pad only. Rumble (on Windows the PlayStation pads' HID rumble too), PlayStation and Switch pads and the
  Steam Deck's controls were not tried on real hardware.

**Not in the game**

- **The original's Online and LAN modes:** the menus are there, as in the original. Online shows the original's
  offline message; LAN's "Looking for LAN servers" search finds no games. (Split screen has no menu entry in the
  original PC game either.) Overbright has its own experimental online play instead, off by default: free roam
  together and races (Sprint, Circuit, URL, Street X, Drag, Drift), hosted by one player or on a server you run ([docs/playing/online.md](docs/playing/online.md)).

**Deliberate changes you will notice**

- **The first start opens a 1280×960 window**, not a full screen at the desktop's resolution. Pick the size and
  full screen in the launcher's Settings or in the game's Display options.
- **Enter skips every movie and in-game scene.** The original has its own skip rule for each; there is no switch
  back to those rules.

**Differences from the original that are still open**

- **Random choices:** rivals' line-ups and cars, traffic and outrun encounters follow the original's rules, and
  most random draws happen at the original's places in its order, but not all of them (some front-end, audio
  and traffic-walk draws). So the same save does not give the same picks the original would give;
  the odds are the same.
- **Physics after a wall hit:** from the same start, your car stays within a few centimetres of the original's
  path through braking, cornering, handbrake turns and launches. Held against a wall it turns off the wall the
  same way as in the original, but can leave it a few seconds sooner or later.
- **AI near traffic and after a shove:** free-roam encounter racers hit traffic cars about six times as
  often as in the original, so more traffic cars stop for good with queues behind them. A drag rival that is
  shoved goes back to its lane more slowly than in the original and can be totaled by it. Quick Race circuit
  traffic dodges and queues more. What is matched and what is open:
  [docs/original/coverage/](docs/original/coverage/README.md).

**Performance**

- **The F3 performance overlay's system rows** (CPU and GPU load, clocks, temperatures, memory) show "n/a" on
  Windows. On Linux the GPU rows read AMD GPUs; Intel GPUs show "n/a" and NVIDIA readings are untested.
- **Ray-traced reflections** need a Vulkan GPU with ray queries and about 350–425 MB more video memory at 4K
  than before the ray-tracing rework. In them, cars keep a flat colour, and the wet road's finest ripples are
  a little softer (each frame traces a quarter of the pixels and the rest come from a history). On wet roads
  and cars the rays decide the reflection; railings, foliage and the race-start crowd, which the traced scene
  leaves out, come from the screen where they are visible there.
- Integrated GPUs run the original look well; the heavier upgrades want a dedicated GPU (each option shows
  its cost on the settings page).

**Studio (preview, open work in #98 and #419)**

- **Not there yet:** sharing a mod through a shared mod index (#98). Export is on the Mod page
  ([Studio](docs/modding/studio.md#the-mod-page)).
- **Looks** is in Studio's window (Ctrl+6) and on the command line (`overbright-studio-cli`,
  [docs/modding/studio-looks.md](docs/modding/studio-looks.md)). Its before / after view is one picture with a divider you drag (or move with the arrow keys or the pad).
- **Automation** is in Studio's window (Ctrl+U) and on the command line: external tools, forms, templates and check rules a mod declares as files, and any history step as a command line you can copy and run
  ([docs/modding/studio-automation.md](docs/modding/studio-automation.md)). Extensions and the per-field merge with its Conflicts page are in the window too.
- **Live** is a Studio page for people who run their own lobby or world server: see who is online, kick, mute and ban with a reason, undo a mistake, and read a tamper-evident audit log, through the server's local socket, SSH or an operator key. Opt-in; Overbright operates no server ([operator guide](docs/running-a-lobby-server.md#admin-access)).
- **Add-on cars and parts, car builds and the career board** are in Studio's window. An added car or part is a
  record in a mod pack ([cars](docs/modding/add-on-cars.md), [parts](docs/modding/add-on-parts.md)); a car build
  can be saved, shared and carried in a pack ([docs/modding/car-builds.md](docs/modding/car-builds.md)); the career
  board edits events and checks that each one can be reached ([docs/modding/career.md](docs/modding/career.md)).
- **Importers** bring in a car, a sound pack or a script from the community's formats, from the Import dialog
  ([docs/modding/community-formats.md](docs/modding/community-formats.md)).
- Tested on Linux, and on Windows under Wine.

**Map editor** (in preview)

- A custom race can only use the roads of its base track's area (one of the game's races in the region), not
  the whole city; the editor's validation names the checkpoints and legs that leave it.
- Moved or deleted scenery takes its collision and floors with it; an added solid gets the collision the original
  gives the same solid; knock-over props behave normally.
- Studio's window is read by screen readers (Orca, NVDA) and has UI size, high contrast and reduced motion in Settings; the map editor is part of that window (World and Races). Copy and paste in text fields use the system's clipboard tools (`wl-copy`, `xclip`, `xsel`, `clip`) and work inside the window without them.
- Tested on Linux, and on Windows under Wine.

A difference from the original that is not listed here or in docs/playing/native-deviations.md is a bug: please
report it.

## Texture mods

Overbright ships no texture art. Add the texture mods you already have on the launcher's **Mods** page, which
also turns mods on and off (Use mods: all at once). It takes:

- TexMod packages (`.tpf`);
- TexWizard packs: a folder with `meta.json` and `textures.bin`, a `.zip` of one, or the packs a TexWizard
  install in your game folder loads;
- the HD HUD mod: its HUD part, extracted, and its map part.

Mods belong to their authors and stay on your computer; Overbright neither ships nor downloads any
([docs/modding/texture-packs.md](docs/modding/texture-packs.md)).

To make your own pack: Overbright's pack format is a folder with a `pack.toml` (name, author, licence,
priority) and the images in `world/`, `car/` and `any/`, named by the game's texture names. Installed packs
live in Overbright's data folder under `packs/`. Started with `--editor`, the game has a texture editor (F7)
that lists the textures on screen, exports them and shows your edited versions live in such a pack
([docs/modding/texture-editor.md](docs/modding/texture-editor.md)).

## Map mods

The map editor is part of Overbright Studio (`overbright-studio`, a **preview**): its World and Races workspaces.
Open Studio from the launcher's Dev page, or on a map mod from the Mods page. With the editor you can:

- fly over the city and move, delete and add props;
- build races of your own (start line, grid, checkpoints and finish on the roads of one of the game's race
  tracks), checked as you go;
- simulate a race without a window and watch the replay, with the game's real cars and their lights (or as
  boxes); the recording is a documented run file that two runs can be compared with;
- see the game's collision walls and invisible barriers (View ▸ Collision);
- press **Test race** to start the game beside the editor, straight on the race's grid, with only that mod as
  it is in the editor. Unsaved changes are included: the game plays a copy, and only Save writes the mod. The
  game ends when the race does, and the editor marks the race tested.

A work light keeps the night city readable while you edit; Game look shows it as the game draws it. Map mods
are saved in Overbright's data folder and applied on top of the original data; the game's files and your career
save are never changed ([docs/modding/map-editor.md](docs/modding/map-editor.md)). The launcher's Mods page turns map mods on
and off, imports and exports them as `.zip` files, and opens one in Studio's World workspace.

Studio comes with a command-line tool (`overbright-studio-cli`) for scripts
([docs/modding/studio-start.md](docs/modding/studio-start.md)). The download has four programs: the launcher
(`overbright`), the game (`game`), Studio (`overbright-studio`) and its command-line tool.

## Where your files go

| | Linux | Windows |
|---|---|---|
| Settings, logs, crash reports | `~/.local/share/overbright/` | `%LOCALAPPDATA%\Overbright\` |
| Saved games | `~/.local/share/NFS Underground 2/` | `%LOCALAPPDATA%\Overbright\NFS Underground 2\` |
| Backups of saved games (the launcher's Saves page, Save Backups) | `~/.local/share/NFS Underground 2 Backups/` | `%LOCALAPPDATA%\Overbright\NFS Underground 2 Backups\` |
| Cache (rebuilt when missing) | `~/.cache/overbright/` | `%LOCALAPPDATA%\Overbright\cache\` |

Overbright never writes into the game's folder or the original's own save folder
([docs/playing/platform-dirs.md](docs/playing/platform-dirs.md)).

### Portable mode

To keep everything next to the program (a game carried on a portable drive), turn on Portable mode in the
launcher (Settings › Advanced › Storage; it offers to copy what is kept now and can be turned off the same way),
or put an empty file named `portable.txt` (or a folder named `portable`) beside `overbright` and `game`. Settings, saved games, the caches, logs, crash reports, screenshots and mods then go to
the folder `data` beside them, and the game folder is remembered relative to the program when it is on the
same drive. The launcher's header then says "Portable". Nothing already kept is moved: to take it along, copy
the contents of the folders in the table above into `data` (saved games into `data/NFS Underground 2`; the cache
can be left behind, it is rebuilt). On Windows the graphics driver's own shader cache stays in its usual place.
Delete `portable.txt` to go back.

The same Storage page shows every folder Overbright uses (game folder, HUD mod folder, saved games, settings,
cache, logs and support files, screenshots, texture packs, map mods), each with Change…, Open and Reset to
default. Changing one offers to copy the files there (each checked; the old folder is kept, nothing is deleted)
and applies from the next start, to the launcher and the game alike. The choices are kept in `locations.txt`
in the settings folder of the table above (in `data/` in portable mode, relative to the program where it can be).

## Reporting a problem

Open an issue at [github.com/j0braun/overbright/issues](https://github.com/j0braun/overbright/issues) and attach
a **support file**: one text file with the logs of the last starts, your settings, the game folder's check, the
graphics adapters and drivers and the system, home folders and user names removed. In the game press
**Ctrl+F8**; when the launcher or the game closes at once, run `game --support-file` (Windows: `game.exe
--support-file`) from Overbright's folder. Where it goes, what it holds and where the logs are:
[docs/troubleshooting.md](docs/troubleshooting.md). A difference from the original game is a bug unless it is listed in
[docs/playing/native-deviations.md](docs/playing/native-deviations.md).

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first. The short version: the default game must stay exactly the
original; every change is checked against the original's code; nothing from the game or other projects goes
into the repository; and every commit is signed off with `git commit -s`.

Building from source: [BUILDING.md](BUILDING.md). How the code is laid out: [ARCHITECTURE.md](ARCHITECTURE.md).
All the documentation, by reader: [docs/README.md](docs/README.md). How to write it: [docs/STYLE.md](docs/STYLE.md).
What is known about the original's files and code, with addresses: [docs/formats.md](docs/formats.md).
The asset format for base sets and mod packs (draft 1; its core library exists, no program reads game data
through it): [docs/modding/asset-format/](docs/modding/asset-format/README.md).

## How it was made

Written in Rust by studying the original executable and comparing it with the original running under Wine,
largely together with Claude (Anthropic).

## Licence

GNU General Public License, version 3 or (at your option) any later version: [LICENSE](LICENSE). Third-party
code and its licences: [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
