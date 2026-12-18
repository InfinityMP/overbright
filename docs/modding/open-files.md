# Open files for the game's data

The original keeps its data in packed binary files. Overbright's asset format keeps the same data as files you can
read and edit: text for numbers and tables, glTF for car models. This page says what is available now and how a mod
uses it. The format itself is on [asset-format/](asset-format/README.md).

Sounds and movies in open formats (WAV, FLAC, Ogg, Opus, MP3; AV1 in IVF, WebM, Matroska) are plain files a mod puts in `audio/` and `movies/`: [Sounds in a mod pack](pack-sounds.md) and [Replacement movies](replacement-movies.md).

## Two ways a mod reaches the data

1. **Overlays, for every player.** A mod pack changes single values of the game's own records without carrying the
   records: `records/car.toml`, `part.toml`, `preset.toml` and one file per career kind. It works on the original
   files as they are, needs no import and no base set, and a pack made this way works for every player with the game.
   Pages: [Career values](career.md), [Record overlays](asset-format/records.md), Studio's Data page
   ([Studio](studio.md#data)).
2. **Open files in a base set.** The import that makes a base set from your game folder can *graduate* a kind: the
   unit's original files are replaced by the open files, checked to give the same data (the model hash and the
   byte-for-byte rebuild; [import.md](asset-format/import.md) §4.1). The game then reads those files. Graduation is
   on demand, and a kind that fails its check stays as it was.

With nothing graduated and no pack on, the game reads the original files exactly as before.

**Disk space.** The import alone takes the size of your game files (about 1.8 GB). Graduating every kind takes about
**2.7 GB**: the original files stay beside the open ones (1.05 GB), the 29 cars' vinyl images are 0.64 GB (compressed
without loss, 22 MB per car), the solids 0.6 GB and the other images 0.3 GB. `overbright-import plan` shows the estimate
per kind and in total before anything is written; a graduation that does not fit stops before it starts, and one that
runs out of space midway stops cleanly with the finished units intact ([import.md](asset-format/import.md) §10). Graduate
the kinds you need (`--kind`) to keep the set smaller. A set graduated before the vinyl images were compressed (20 GB)
is shrunk by the next `graduate`, unit by unit.

## The kinds that are open now

| Kind | Holds | Page |
|---|---|---|
| `cars` | car types, preset rides, performance packages and the part database (`global/cars/`, `global/parts/`): one record per file, every byte of the record written | [cars.md](asset-format/cars.md) |
| `meshes` (with `meshes-lists`, `meshes-globalb`) | the cars' and rims' solid lists, and the lists of the world streams, garage platforms, scene bundles and InGameCommon, as glTF 2.0 files (open them in a 3D program); the vertex and index data is the original's bytes | [meshes.md](asset-format/meshes.md) |
| `world` | the regions' stream-section tables and their scenery placements (`world/<REGION>/region.toml`, `sections/<n>.toml` + `.bin`), each placement keyed `placement:<REGION>/<scenery>/<index>`; the game reads the scenery from them when a base set holds them; the other chunks of the track files stay as the original's bytes | [world.md](asset-format/world.md) |
| `roads` (with `route-paths` and `track-markers`) | the regions' road networks, AI route files, route triggers, barriers, checkpoint lists and track position markers (`world/<REGION>/routes/`): arrays in `.bin` files with a text description, the region's triggers and barriers in one `paths.toml`; the game reads the route files from them | [roads-ai.md](asset-format/roads-ai.md) |
| `collision` | each stream section's collision pack (faces, references and cells in a `.bin` file with a text header), the barrier groups and the knock-over props' volumes (`world/<REGION>/collision/`); the game's world load reads them, and Studio's collision view shows them | [collision.md](asset-format/collision.md) |
| `camera-tracks` | the cameras of the replay and the shop scenes: the route cameras of `TRACKS/<R>.BUN`, and the generic and typed cameras of `InGame*.bun` (`world/<R>/anim/*.cameras.toml`, `global/anim/*.cameras.toml`); the game reads the replay director's, the replays' and the shop scenes' cameras from them | [animation.md](asset-format/animation.md) |
| `world-lighting` | each region's lights (`lights.toml`), light flares (`flares.toml`) and fog maps (`fog.toml`); the game reads its fog parameter maps and lights from them | [world.md](asset-format/world.md) |
| `world-effects` | each region's horizon fog (`horizon.toml`), particle effects (`effects.toml`) and placed emitters (`emitters.toml`, only where there are any: smoke, steam, the shops' markers) | [world.md](asset-format/world.md), [Fog, effects and visible sections](world-effects.md) |
| `world-visibility` | which sections of a region are drawn from where: the outlines and the visible lists (`visibility.toml`) | [world.md](asset-format/world.md) |
| `audio` (units `audio-frontend`, `audio-ingame`, `audio-engine`, `audio-common`) | the sound banks of `SOUND/` (`audio/<unit>/banks/<DIR>/<NAME>.toml`: the events and slots, with the bank's samples in `<NAME>.bin`, as the game codes them), the engine recordings (`audio/<unit>/recordings/`), the mix maps (`audio/common/mixmaps/`) and the reverb presets (`audio/common/reverb/`) | [audio.md](asset-format/audio.md) |
| `audio-streams` (in unit `global`) | the speech banks and the music of `SDATA/sdat.viv`: per bank the lines and events as text (`audio/speech/<bank>/bank.toml`) beside the speech `lines.bin`, and the music map as text (`audio/music/<map>/map.toml`) beside `streams.bin` | [audio.md](asset-format/audio.md) |
| `movies` (with `movie-table`) | the game's 31 movies: per movie `movies/<name>/video.ivf` (the VP6 frames), `audio.bin` (the sound with the original interleave) and `movie.toml`, and the table of movie volumes (`movies/table.toml`) | [movies.md](asset-format/movies.md) |
| `smackables` | the knock-over props: their kinds, links and groups (`smackables.toml`) and where they stand (`props.toml`) | [world.md](asset-format/world.md) |
| `world-anims` | the world animations: the animated objects and where they stand (`anims.toml`, only in the regions that have any) | [world.md](asset-format/world.md) |
| `textures` | the game's texture packs as a TOML record and a KTX 2.0 image per texture; the game and Studio's Looks read them when a base set holds them | [textures.md](asset-format/textures.md) |
| `ui` (with `ui-globalb`, `textures-frontb`) | the menus, the HUD and the fonts: every menu package and font of the game's menu files as text (`ui/<file>/packages/`, `ui/<file>/fonts/`), and the menu textures of `FrontB.lzc`; the game reads its whole front end from them. A mod pack changes single objects and glyphs with or without a base set ([Menus and fonts](menus.md)) | [ui.md](asset-format/ui.md) |
| `strings` (with `text-files`) | every language's string table with its character map (`text/<language>/strings.toml`, `charmap.bin`), the credits, the save messages, the licence texts and the subtitle cues | [text.md](asset-format/text.md) |
| `anim-banks` (with `anim-parts`, `anim-globalb`, `scenes`, `scene-table`) | the animation data: the world's, the cars' opening parts' and the in-engine scenes' channels (kept as the original's objects with a readable list), the cars' hinges, each scene's characters and event track, and the table that says which scene a race may start or end with. A mod pack changes single channels and entries with or without a base set ([Animation](animation.md)) | [animation.md](asset-format/animation.md) |
| `career` | events, stages, sponsors, milestones, shops, messages, challenges, cash pickups, car unlocks, style tricks and track records and the magazines as text files (`global/career/`); the game reads the career from them | [career.md](asset-format/career.md) |

Every other kind stays in the encoding of the game folder inside the base set (stage 0). Each kind's page says what is
implemented and what is design only.

## What a modder can do with it

- **Edit values** in Studio's Data page or with `data set`; the result is an overlay file in the mod, so the base set
  is never touched ([Studio command line](studio-cli.md)).
- **Change the menus and the HUD**, one object at a time ([Menus and fonts](menus.md)).
- **Change an animation**, one channel, event or character at a time ([Animation](animation.md)).
- **Add a car** with its own unit and a record copied from a car the game has ([Add-on cars](add-on-cars.md)); the
  [example pack](example-pack.md) does this end to end.
- **Bring in a car or a model** from your own 3D program: the Browser exports a model as glTF and watches the file, one
  undo step per save ([Studio Browser](studio.md#browser)).
- **See it in the game at once.** A Studio test run carries cars, parts, presets, engine tables, menus and props into the
  running game in place ([The game link](studio.md#the-game-link)).
- **Convert what the community made**: car folders, engine sound packs and endscripts, through the import dialog
  ([Community formats](community-formats.md)).

## Tools

`overbright-import plan` lists, per unit, whether it will graduate, regraduate, is current or stays kept;
`overbright-import graduate --kind <kind>` applies the plan crash-safely (a journal and a lock; a half-done set is
never mounted). It is a developer tool that reads the original's formats; players of a release use the launcher's
import. See [import.md](asset-format/import.md) §4 and [versioning.md](asset-format/versioning.md) §4.2.
