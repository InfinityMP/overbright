# Modding

Pages for modders: texture packs, the editors, Studio and the asset format (a draft). Overbright ships no replacement
art; every pack is one you add yourself.

## Start here

| Page | What it covers |
|---|---|
| [From install to a shared mod](getting-started.md) | The whole path: open Studio, the tutorials, a race, Changes, a test, the checks and the export. |
| [Share your mod as a pack](share-a-pack.md) | The `.zip` and `.obpk` files, what they hold, and how a friend adds one. |
| [Example mod pack](example-pack.md) | A small pack made for this documentation (`examples/mod-pack/garage-example/`): an added car, its values, a preset ride and a career change, built, exported and loaded end to end. |
| [Open files for the game's data](open-files.md) | What the open asset format gives a mod: overlays for every player, the kinds that are open files now (cars, meshes, world, roads, collision, textures, career) and the tools around them. |

## Texture mods

| Page | What it covers |
|---|---|
| [Texture packs](texture-packs.md) | Where packs go, the pack kinds Overbright reads, the HUD mod, the order packs apply in. |
| [TexMod (.tpf) packs](texmod-import.md) | Using `.tpf` packages made for the original: the format and the import rules. |
| [Reload Packs When Changed](pack-hot-reload.md) | See changes to a pack in the running game without a restart. |
| [Texture pack cache](texture-pack-cache.md) | How packs are compressed and cached so loads stay fast. |
| [Upscaled world texture pack](texture-pack-generator.md) | Making an upscaled pack from your own game files, on your machine. |

## Sound mods

| Page | What it covers |
|---|---|
| [Sound packs](sound-packs.md) | Engine and car sound packs in the game folder, the Car Sound Tuner setting, and what to check when a pack is not heard. |
| [Sounds in a mod pack](pack-sounds.md) | A mod pack's own speech, ambience, menu and effect sounds in WAV, FLAC, Ogg or MP3 in place of the game's, with the original's volume, looping and place. |
| [Replacement movies](replacement-movies.md) | A mod pack's own video in place of one of the game's movies (intro, scenes, tutorials), and what happens when the file does not play. |

## Race mods

| Page | What it covers |
|---|---|
| [Saved races in Quick Race](saved-races.md) | Race presets from a pack, listed after Free Run in Quick Race and played as a Quick Race that writes no career progress. |

## Car mods

| Page | What it covers |
|---|---|
| [Example mod pack](example-pack.md) | An added car, its values, a preset ride and a career change in one small pack you can copy. |
| [Add-on cars (in progress)](add-on-cars.md) | Where a pack puts an added car's files and declares it (`cars/added.toml`), the one registry that gives it a record, a type slot, parts and presets, the clash list, and why original cars and native saves are never touched. |
| [Add-on vinyls](add-on-vinyls.md) | Vinyls a pack adds to the Graphics Shop (`vinyls/vinyls.toml` and pictures) for the cars it has art for: bought, fitted, painted with the original's layers and colours, kept in the sidecar and carried in a pack file. |
| [Add-on parts](add-on-parts.md) | Parts a pack adds for any car (`cars/parts.toml`): bought, fitted and kept in the sidecar, last in their slot's walk so no native save moves. |
| [Car builds](car-builds.md) | A car with its parts, paint, vinyls and performance upgrades as one small versioned file in a mod (`builds/`), saved and loaded in Studio, shared with the mod's export, and what a build of an added car needs. |

## Career mods

| Page | What it covers |
|---|---|
| [Career values](career.md) | Changing the career's numbers (event purses, traffic and AI throttle, stage banks and skill, sponsor pay, cash pickups, the style tricks, track records and map calibration) from Studio's Data page or a `records/<kind>.toml` file, and what stays fixed so saves keep working. |

## Tools

| Page | What it covers |
|---|---|
| [Texture editor](texture-editor.md) | A texture browser in the game for making your own packs. |
| [Map editor and map mods](map-editor.md) | Moving, adding and removing scenery and races; map mods and how they load. |
| [Getting started with Studio](studio-start.md) | What Studio is in this preview, how to start it from the launcher, and what comes later. |
| [Studio Cars, Browser and the game link](studio.md#cars) | Making a car as a copy (Ctrl+9), exporting and watching a model in your own 3D program, and the test run that takes cars, parts, presets and tables into the running game ([the game link](studio.md#the-game-link)). |
| [Overbright Studio](studio.md) | Studio's window (preview): the rail, the docks, Home, World and Races, Changes, addresses, and how it works by keyboard and by pad. |
| [Studio command-line tool](studio-cli.md) | The map editor's edits, a file of edits with a dry run and the map checks from a shell or a script, with JSON output and fixed exit codes. |
| [Studio automation](studio-automation.md) | External tools, forms, templates and check rules a mod declares as files, and any history step as a command line you can copy and run. |
| [Studio HUD](studio-hud.md) | See the in-game HUD on every screen shape and place its parts: offsets, sizes, anchors, each change one step of the mod's history. |
| [Studio Looks](studio-looks.md) | Paint a game texture in your own paint program: work files, each save one step of the mod's history, live in the test game. |
| [HUD layout](hud-layout.md) | Move, resize or hide objects of the in-game HUD from a mod pack; the native HUD stays the default. |
| [Menus and fonts](menus.md) | Change any object of the menus and the HUD (colour, place, text, picture, animation) and single characters of the fonts from a mod pack. |
| [Animation](animation.md) | Change single animations: doors, searchlights and trains of the city, the cars' opening parts, the paths, events and characters of the in-engine scenes. |
| [Fog, effects and visible sections](world-effects.md) | Change a region's horizon fog, its placed smoke and steam, the effects themselves and which sections are drawn from where, from a mod pack. |
| [Translating the tools' words](translations.md) | A language file for the launcher's, the editor's and Studio's own words. |

## Asset format (draft)

[asset-format/](asset-format/README.md): the format for base sets and mod packs. It is mostly a design: its core
library (`crates/ob-asset-format`) exists and tests the examples and schemas, Studio and its command-line tool
use it for a mod's changes and checks, and the map editor's run files ([runs.md](asset-format/runs.md)) are one
of its kinds. The game reads the career, the car data, the world, roads, collision and textures from it when a base set holds them as open files
([Open files for the game's data](open-files.md)); the rest of its data comes from the original's files.

## Reference

| Page | What it covers |
|---|---|
| [Community car and mod tool formats](community-formats.md) | The community's car, sound and script tools: what each writes, how it is licensed, and what Overbright can import. |
