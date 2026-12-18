# Studio command-line tool

`overbright-studio-cli` does what the map editor does, from a shell or a script: every edit is a command with
plain or JSON output and a fixed exit code, a file of edits can be checked with a dry run and then applied as one
step, and the map checks run from the command line. It is a console program on Linux and Windows, so a shell
waits for it and reads its output.

```
overbright-studio-cli help                                   # every command, flag and exit code
overbright-studio-cli help race point add                    # one command's flags
overbright-studio-cli pack create --name "Docks remix"       # a new mod in the map mods folder
overbright-studio-cli race set --mod maps/docks --race loop --laps 3 --dry-run
overbright-studio-cli ops apply --mod maps/docks --file edits.jsonl --label "Night version"
overbright-studio-cli checks run --mod maps/docks --json
```

## Commands

A command's words are its stable name with spaces (`race point add` is `race.point.add`). The list, each
command's flags, their types and which are needed come from Studio's command registry, the same one the editor
and its schema export (`crates/ob-studio/schema/studio.json`) use, so `help` is always complete.

| Command | Kind | What it does |
|---|---|---|
| `saves list` | read | The game's profiles (read only) and Studio's working copies |
| `saves show` | read | A profile or its working copy read into career, cars, unlocks, statistics and settings, with the check on open |
| `saves copy` | run | Make a working copy of a profile in Studio's folder (the profile is only read) |
| `saves set` | run | Change a field of a working copy (`--field`, `--value`; written with `--yes`, after a backup); experimental fields are marked. A part (`part.career.1.0x09`, value a part's name or hash) and an owned part (`slot.1.own.0x09.TSUNAMI`, on or off) are checked against the game's part tables (`--game`) |
| `saves parts` | read | The parts a car of a working copy takes (`--car career 1`): the slots it can change, or one `--slot`'s parts with hash, level, owned bit, fitted and owned |
| `saves compare` | read | What differs between a working copy and its profile (`--with profile`) or its earlier state (`--with backup`), or between any two profiles or copies (`--name` and `--with` each `profile:NAME`, `copy:NAME` or a name) |
| `saves cars` | read | The cars a career slot can be changed to (`saves set --field slot.1.car`) |
| `saves duplicate` | run | A second working copy under another name (`--to`) |
| `saves rename` | run | Another name for a working copy (`--to`) |
| `saves remove` | destructive | Remove a working copy and its backups (`--yes`) |
| `saves restore` | run | Put one of a copy's backups back (`--backup N`) |
| `saves export` | run | Write a copy as `<to>/<NAME>/<NAME>` for a test run, its save sidecar (added cars) beside `<to>` in `NFS Underground 2 Mods/`; refused in the game's profile folder and where the sidecar would land in the player's |
| `saves sets` | run | Profile sets: `--action list`, `make`, `export`, `restore`, `remove` |
| `saves undo` | run | Put a working copy back to before its last apply |
| `saves fields` | read | The fields `saves set` writes, verified or experimental, and the read-only fields with the reason each is locked |
| `props move` | edit | Move a prop (`--key`, `--position`, and `--heading` or `--rotation`) |
| `props delete` | edit | Hide an original prop or remove an added one |
| `props reset` | edit | Put an original prop back as the original has it |
| `props add` | edit | Add a prop of one of the region's objects (`--solid`, `--position`, optional `--heading` or `--rotation`, `--id`, `--ground`) |
| `props duplicate` | edit | Copy a prop to a new place |
| `props drop` | edit | Stand a prop on the floor under it |
| `props stream` | edit | Load and draw an added prop with stream section `--section` (the Streaming tab's fix); without `--section` the prop takes its nearest placement's section again |
| `props swap` | edit | Put another of the region's textures on one texture of a prop (`--key`, `--from` the texture its model has, `--to` the one it gets; `--to` equal to `--from` takes the swap back; refused when the new texture would change the model's edges) |
| `props tint` | edit | Multiply a prop's colours by `--tint` (`r,g,b`, each 0 to 2); without `--tint` the tint is taken back |
| `props look reset` | edit | Take every swapped texture and the tint off a prop |
| `lamps put` | edit | Place a lamp (`--id`, `--position x,y,z`, `--colour r,g,b` 0 to 255, `--radius` m, `--inner` m, `--intensity` 0 to 4) or change the one with that id; what is left out keeps its value (a new lamp needs `--position`; a new lamp is orange at strength 0.5) |
| `lamps remove` | edit | Take a placed lamp away (`--id`) |
| `roads put` | edit | Add a road through `--points` (`[[x, y, z], ...]`, or `[x, y, z, left, right]` with half widths; `--width` for all), or change the added road `--id`; `--start` and `--end` name the roads its ends join; `--forward`, `--backward`, `--speed`, `--racers` its lanes |
| `roads lanes` | edit | Give a road other lanes (`--road`, both lists `--forward` and `--backward`, `[]` for none; optional `--speed`, `--racers`) |
| `roads point add` | edit | Put a point into a road (`--road`, `--after`, optional `--position`) |
| `roads point move` | edit | Move a road's point (`--road`, `--point`, `--position`) or give it other half widths (`--width`) |
| `roads point delete` | edit | Take a road's point out (`--road`, `--point`) |
| `roads split` | edit | Cut a road in two at `--point`; `--id` names the later part |
| `roads join` | edit | Join the roads `--a` and `--b` where they meet near `--at x,y` |
| `roads separate` | edit | Take a join away: by its id (`--join`), or an added road's (`--road` with `--end start` or `end`) |
| `roads delete` | edit | Take a road out (`--road`) |
| `roads reset` | edit | Put an original road, or its `--point`, back as it was |
| `roads show` | read | The roads the mod changes and what is wrong with them; those near a place (`--near x,y`, `--reach` m); or one road (`--road`) with its points and lanes |
| `collision remove` | edit | Take out a wall of the original's static collision (`--target '{"original": [[x, y, z], ...]}'`, its corners as the collision view's Inspector shows them) or a drawn wall or ground (`--target '{"drawn": "wall-1"}'`) |
| `collision wall` | edit | Draw a wall from `--from` to `--to` (each `[x, y, z]` on the road), `--height` metres tall, with surface id `--surface` (optional `--id`) |
| `collision mesh` | edit | Build (or rebuild) the walls and floors of a prop this mod added (`--key`, `{"added": "id"}`) from its model's mesh; optional `--surface` (default the last build's, else 16), `--levels`, `--flip`. A second build changes nothing; a build after a move replaces the old faces. Warnings about thin or open meshes are in the result's `notes` |
| `collision ground` | edit | Draw ground over `--outline` (3 to 32 points `[[x, y, z], ...]`), with surface id `--surface` (optional `--id`) |
| `race create` | edit | Make a race on a base track (`--track`, optional `--kind`, default sprint, and `--id`) |
| `race delete` | edit | Delete a race |
| `race set` | edit | Change a race's `--name`, `--id`, `--track`, `--kind`, `--laps` or `--backward`; several at once are one step |
| `race point add` | edit | Add a checkpoint, grid slot or AI line point, or place the start or finish line (`--part` checkpoint, grid, start, finish or ai_line, `--position`, optional `--index`, `--heading`) |
| `race point move` | edit | Move a race point to `--position`, or a checkpoint one place `--later` (or `--later=false`: earlier) in the route |
| `race point delete` | edit | Delete a race point (`--part`, optional `--index`) |
| `race put` | edit | Put a whole race in place (`--to`, the race as JSON) |
| `pack create` | run | Make a new map mod with nothing changed yet (`--name`; optional `--folder`, else made from the name, and `--maps`, the mods folder, default the map mods folder; `--region` is the region it is edited on; `--template sprint`, `circuit` or `sample` starts it with a sprint along the docks, a three-lap circuit downtown or the sample race pack, as Home's templates do) |
| `pack details` | edit | Change the mod's `--name`, `--author` and `--description` (those left out stay) |
| `pack put` | edit | Put the whole map in place, from a map file (`--file`) |
| `pack export` | run | Export the mod as one file to share (`--to` a `.zip`, or a new folder), without its work files; textures made from the original game's pixels need `--derived-ok` ([Studio](studio.md#the-mod-page)) |
| `modpack export` | run | Export the mod as a mod pack file, `<id>-<version>.obpk` (`--to` a `.obpk` or a folder; optional `--version`, default 1.0.0, `--licence` as an SPDX expression, else the pack stays on this computer; `--derived-ok` as for `pack export`). Its placements, races and textures are the asset format's own files ([layering](asset-format/layering.md#7-todays-mod-registries-as-legacy-packs)) and the provenance is the launcher export's |
| `modpack convert` | run | Convert a plain map mod or an Overbright texture pack (format 1: `world/`, `car/`, `any/`; `--from` a folder or `.zip`) to a mod pack file (`--to`; optional `--id`, `--version`, `--licence`, `--derived-ok`). The provenance says `converted`; what the pack format has no place for is listed (`left out`), a folder that is neither kind is refused. A converted texture pack stays on this computer. Needs no `--mod` |
| `modpack report` | read | What a mod pack changes compared with the game, in words (`--pack` a `.obpk` file, a pack folder, or the id of an installed pack; optional `--to` also writes the text to a file): who made it and for which game copy, its credits, each prop it moves, removes or adds, its races, the textures it replaces, and what it overrules among the packs that are on (an installed pack only). Needs no `--mod`; nothing is mounted or switched on |
| `hud export` | read | The native HUD as a starting layout file for a mod pack ([HUD layout](hud-layout.md)): every object of the four HUD packages with values that change nothing, each with a comment saying what it is (`--to` a file, which is never written over; without it the file is printed); needs the game |
| `cars show` | read | The cars the mod adds (each a copy of another car), the checks of each and the mod's added parts; needs the game ([Studio Cars](studio.md#cars)) |
| `cars add` | edit | Make a new car from a copy: `--name` (capital letters, digits, `_`, up to 31) and `--from` (a game car or one the mod added), as one undo step; `--unlock`, `--engine`, `--zero-60` and `--zero-100` set at creation what the next three commands set; needs the game |
| `cars unlock` | edit | Set which career event's win offers an added car in the car lot and Quick Race (`--name`, `--event`; `cars add --unlock` sets it at creation); with no `--event` the car is offered from the start again, as one undo step |
| `cars engine` | edit | Set the original car whose engine sound an added car has (`--name`, `--engine`, a racer such as `RX7`); with no `--engine` the copied car's again, as one undo step; an unknown or traffic car is refused; needs the game |
| `cars times` | edit | Set an added car's own 0–60 and 0–100 mph factors (`--name`, `--zero-60`, `--zero-100`, each 0.1 to 10), which the dyno's times are multiplied by; one left out is the copied car's again, as one undo step; needs the game ([what they do](add-on-cars.md#engine-sound-and-060-factors)) |
| `cars remove` | edit | Take an added car out (`--name`), with the cars copied from it, as one undo step |
| `cars part add` | edit | Add a part (`cars/parts.toml`, [add-on parts](add-on-parts.md)): `--car` (a game car, one the mod added, or `*`), `--slot`, `--name`, `--copy_of` (the source part's hash or name) and optional `--level` 1 to 3, as one undo step; refused with the loader's own words when the loader would leave it out; needs the game |
| `cars part remove` | edit | Take an added part out by its `--name`, as one undo step; the file's other parts and comments stay |
| `career show` | read | The career's stages with each event (type, track, laps, reward), what opens it and what it gives, as the [Career board](studio.md#career-board) shows them; `--stage` and `--event` narrow it; read-only; needs the game |
| `career check` | read | The reachability check over the career: events that can never open, stages that can never end and the limits of the original's tables, each with the number of its limit; `--event` says why one event is locked or what opens it; read-only; needs the game ([Career values](career.md#reachability-check)) |
| `hud art` | read | The UI textures, fonts and menu packages the mod changes (`frontend/textures/images`, `global/textures/images/ui`, `frontend/ui/fonts`, `frontend/ui/packages`), each with what the game does with it: replaces the original, not a texture of the game, or does not read ([HUD layout](hud-layout.md), "UI art"); needs the game |
| `hud fonts` | read | The game's own fonts as font files to start a mod's from (`--format bin`, the game's own format, or `toml`, [open files](menus.md#change-a-font); `--to` a folder, never written over a file; without it the names are listed); needs the game |
| `hud packages` | read | The game's menu and HUD packages by name; `--package` prints one as the open file a mod changes it with, `--object` only one object of it, `--to` writes it (never over a file) ([Menus and fonts](menus.md)); needs the game |
| `world files` | read | What a region (`--region`, default `L4RA`) has of horizon fog, placed emitters, effects and visible lists; `--file` lists the entries of one, `--item` prints one as the file a mod changes it with (`world/<REGION>/<file>`), `--to` writes it (never over a file) ([Fog, effects and visible sections](world-effects.md)); needs the game |
| `hud show` | read | The mod's HUD layout: each object it moves, resizes, hides or anchors ([Studio HUD](studio-hud.md)) |
| `hud start` | edit | Start the mod's HUD layout from the native HUD (every object, nothing changed) as one undo step; never over a layout the mod has; needs the game |
| `hud set` | edit | Change one HUD object's entry in the mod's layout (`--package`, `--object`, and `--dx`, `--dy`, `--scale`, `--hidden`, `--anchor` or `--reset`) as one undo step |
| `pack repair` | edit | Repair a `map.obmap` that no longer reads, where a safe repair exists (a sprint or drift race with more than one lap runs its one lap), as one step |
| `edit group` | edit | Several edits as one step (`--label`, `--ops`: the edits as a JSON list) |
| `ops apply` | edit | Apply an operations file as one step (`--file`, optional `--label`) |
| `looks open` | run | Open a texture in your own paint program: writes its work file (`--texture world:0x1A2B3C4D`; the game's pixels, or `--blank` for an empty canvas) ([Studio Looks](studio-looks.md)) |
| `looks import` | edit | Take a texture's work file in now, as one step (`--texture`) |
| `looks watch` | run | Watch the work files and take each save in as one step (optional `--seconds`; default until Ctrl+C) |
| `looks list` | read | The mod's changed textures and work files, with where their pixels started |
| `props solids` | read | The region's placeable solids, as the prop browser lists them (`--filter` words of the name, `--category` knock-over, barriers, signs, street, trees or all; default all), with where they are placed; needs the game |
| `race tracks` | read | The region's base tracks a race can be on, as the race panel lists them (number, name, the race modes the career runs on it and its neighbourhood); needs the game |
| `looks find` | read | Find the region's world textures by name words or hash: `looks find road` or `--text 0x1A2B3C4D`; gives each texture's id for `looks open`, name, hash, size and where it is used (the models that draw it and the sections they are in), the same search as Studio's Browser; needs the game |
| `collision show` | read | What the World view's collision layer shows in `--mode` `off`, `invisible` (invisible walls and the race and career barriers) or `all` (default; also the walls behind scenery and the floors), counted as the window builds it; with `--mod` the mod's removed and drawn collision applies; needs the game |
| `runs list` | read | The mod's kept runs (simulations and recordings), newest first, as the Runs workspace lists them |
| `runs show` | read | Open a run (`--run`): its race, seed, how it ended, the results, the problems it found, its replay check and its problem marks ("is here" with the note of what should be there) |
| `runs findings` | read | What went wrong over one or several runs (`--runs`, names separated by commas), as the editor's What went wrong lists it: stuck cars, crashes (into a named prop of the mod, a car or a wall), wrong way, a route driven against the base track's direction (with the fix the editor offers, Switch to Backward or Forward), missed checkpoints and trouble at the start, grouped by place with how many runs it happened in, each with its time, car and spot. It changes nothing in the mod; leaving the base track's roads needs the game files and is not checked here |
| `runs telemetry` | read | One car's telemetry in a run (`--run`, optional `--car`, default the player's slot 0): speed over time, distance from the racing line when the mod has the run's race, its events, and the gear, rpm and pedals of a run recorded with the drive channels |
| `runs ai` | read | What an AI car did over a run recorded with the AI channel (`--run`, optional `--car`, default the first car with records): its action and goal as spans of the timeline, how long each action ran and the speed it aimed for; a run without the channel fails with `error.reason` `no_ai` and says how to record it |
| `runs perf` | read | How a test run performed (`--run`, optional `--worst` how many long frames to list, default 5): the frame times (mean, median, 95th and 99th percentile, worst), the longest frames with the spans that ran in them and the game's profiler spans by total time; needs the trace the game wrote with Profile test runs on (`error.reason` `no_trace` otherwise) |
| `runs profile` | run | Write a run's trace as a complete Chrome trace file for a profiler (`--run`, `--to` a file, `--overwrite` to replace one): Perfetto (ui.perfetto.dev), chrome://tracing, Speedscope and the Firefox Profiler open it |
| `runs compare` | read | Compare a run with another (`--run`, `--with`, optional `--car`): the tick its state hashes part and when the car is over a metre from where the first has it |
| `runs diff` | read | Where two runs part ways (`--run`, `--with`): the first tick where any record differs (inputs, each car's pose, speed, lap, wheels and drive channels, events, AI) with every value that differs there, and the first tick whose state hash differs |
| `runs diffstates` | read | Every field that differs between two world state files (`--state`, `--with`: file paths), each with its part of the world, its path and both values |
| `runs check` | read | Whether a run (`--run`) is complete and can be raced against as a ghost (optional `--race`, default the run's own, `-` for free roam): its header, end, every tick, its channels (drive, the state hash of every tick, inputs) and the cars' looks, and whether it passed the replay check (a ghost is offered only then); a run that is not complete fails with every reason, one per line |
| `runs replay` | run | The cross-rate replay check of a run recorded with its inputs (`--run`; the game folder from `--game`, `NFSU2_ROOT` or the launcher): the game (beside Studio's program) replays it headless at 30, 60, 120 and 200 frames a second on the mod as it is now and compares every tick's state hash with the run's; it says the run passes, or the rate and tick where it first differs (or that a replay stopped early), and keeps the verdict with the run (`<run>.notes.json`): only a run that passes is offered as a ghost (docs/modding/asset-format/runs.md, 3.9) |
| `runs note` | run | What should be at a run's problem mark (`--run`, `--tick` the mark's tick as `runs show` lists it, `--text`; an empty text removes it), kept with the run |
| `runs race` | edit | Make a race from a run's driven line (`--run`; optional `--id` default `from-<run>`, `--name`, `--track` when the run is not of a race, `--kind`, `--every <m>`): the start, checkpoints at the base track's road junctions the line passes (every `--every` metres instead; every 200 m when the game's road is not found) and the finish, in the run's direction, as one history step (docs/modding/asset-format/runs.md, 3.7) |
| `runs rename` | run | Rename a run (`--run`, `--to`); never over another run |
| `runs delete` | run | Delete a run file (`--run`); there is no dry run and no undo |
| `data kinds` | read | The kinds the Data grid shows (placement, race, the game's own records: car, part, preset, and the game's strings) with their columns and row counts |
| `data show` | read | One kind's table as the Data grid shows it (`--kind`; optional `--columns a,b` to show only those columns, `--search` words, `--filter column=text`, `--sort column`, `--desc`), each value with where it comes from (original, yours, another mod) |
| `data set` | edit | Write one cell as the grid does (`--kind`, `--row` the row's key as `data show` gives it, `--field` the column, `--value` as typed into the cell): one undo step, with a request, a diff and `--dry-run` like any edit |
| `data export` | run | Write one kind's table as a CSV file to `--to` (never inside the game's folder), as `data show` narrows it (`--kind`; optional `--search`, `--filter`, `--sort`, `--desc`): a `row` column with each row's key, then the columns by their field names |
| `data import` | edit | Bring a CSV file (`--from`, as `data export` writes it; a column by its field or label) back as cell edits for `--kind`: only the cells that differ, each checked like `data set`, all as one undo step with a request, a diff and `--dry-run` like any edit; one refused cell (or an unknown row or column) refuses the whole file |
| `places show` | read | Where the shops, the garage, the car lots and the race starts of free roam stand, with the mod's moves (`--place` letters of the name to narrow it) |
| `places move` | edit | Move one (`--place CRIB_1`, any of `--x`, `--y`, and the experimental `--z`, `--heading`, `--gps-x`, `--gps-y`, `--gps-z`): one undo step that writes `records/place.toml` |
| `places reset` | edit | Put a moved place back (`--place`) |
| `districts show` | read | The districts of free roam with the name each shows, its size and corners, with the mod's edits (`--district` for one, with every corner) |
| `districts name` | edit | Give a district another of the game's thirteen names (`--district AIRPORT --name EL_NORTE`, or `none`): one undo step that writes `records/district.toml`, with what is worth knowing about the edit |
| `districts move` | edit | Move one corner (`--district`, `--corner` counted from 1, `--x`, `--y`) |
| `districts insert` | edit | Add a corner after another one (`--district`, `--corner`; `--x` and `--y`, default halfway to the next corner) |
| `districts delete` | edit | Take a corner out (`--district`, `--corner`) |
| `districts reset` | edit | Make a district the game's own again (`--district`) |
| `strings files` | read | The game's credits and save messages as the files a mod changes them with: their names, or with `--file` one of them, printed or written to `--to` (never over a file). See [translations.md](translations.md) |
| `anim list` | read | What the game animates: the regions, cars and in-engine scenes; with `--unit` one's files and channels. See [Animation](animation.md) |
| `anim export` | read | One channel (`--channel`) or one file (`--file scene.toml`, `events.toml`, `pivots.toml`, `scene-table.toml`) of a `--unit` as the file a mod starts from, printed or written to `--to` (never over a file) |
| `anim check` | read | The mod's animation, scene, credits and save-message files as the game takes them: what is used and what is left out, with the reason (exit 3 when something is) |
| `strings languages` | read | The languages the game can start in: the game's own files and the languages mods add, which one the game is set to, and how many strings this mod gives in each |
| `strings addlanguage` | edit | Add a language to the mod (`--name`, such as `Klingon`): its manifest `text/<language>/language.toml`, so the launcher offers it, one undo step; its strings start as the English ones and are changed with `data set --kind strings` or `strings import` |
| `strings export` | run | Write a language's strings (`--language`, default the one the game is set to) as a translator's table to `--to` (never inside the game's folder): CSV, or PO for a `.po` file, every string with the original's text beside the mod's; `--changed` only the strings the mod gives |
| `strings import` | edit | Bring a translator's table (`--from`, CSV or PO as `strings export` writes it) back as the mod's texts for `--language`: one undo step with a request, a diff and `--dry-run` like any edit; a line with no text is untranslated and left out (`--keep-empty` keeps it as a blank string), a fuzzy PO entry too; one refused line refuses the whole file |
| `bench launch` | read | One car's standing start as the garage works it out (`--car`, `--version mod` or `original`): 0-60 and 0-100 mph, the quarter mile and its speed, the top speed, the gear changes, and the values held at the game's own range when the mod has not turned on going beyond it |
| `bench compare` | read | The car as the original has it (A) against the mod's (B), or with `--with <car>` against another car: the numbers side by side with the difference and whether B is better, the rows that change in play, and how many other values differ by group |
| `bench runs` | read | Two recorded runs of the mod side by side (`--run-a`, `--run-b`, B read against A): time, best lap, top and average speed, distance, crashes, how far B's line runs from A's, the sector and lap times, what changed in play and where the runs part. `--prove` also replays both runs at 30, 60, 120 and 200 frames a second with the game and says whether the comparison is identical at each (it needs the game and the runs' inputs) |
| `bench find` | read | Find the broken mod: the mod packs that are on are switched on and off in halves on a temporary stack and tested until one mod, or the smallest group that needs each other, is named. `--problem check` (a mod is refused by the stack's checks; the default), `crash` or `differs` (the test game stops while it plays `--run`, or the run played again is not the recorded one); `--mods <folder>` searches another mods folder. The player's own mods and their order are never changed |
| `dyno show` | read | One car's engine and gearbox as the Dyno page shows them (`--car`, `--steps` for the curve's points): the torque and power curves with the original's beside, the shift points and speeds per gear, every value with the original and the range it may take, and whether the mod opted in to go beyond |
| `dyno set` | edit | One value of a car's engine or gearbox (`--car`, `--field` such as `engine.torque.3` or `gearbox.ratio.2`, `--value` in the field's own unit, a torque point in kN m): one undo step with a request, a diff and `--dry-run`. Held to the range the game's own cars use unless the mod opted in (`error.reason` `bad_value`, the range in `error.detail`) |
| `dyno beyond` | edit | `--state on` or `off`: the mod's opt-in to values beyond the original's limits, one undo step |
| `browser search` | read | Search the region's models and textures as the Browser workspace does: words of the name, a hash or `section:N` (after the command or `--text`), `--kind` all, models or textures, `--category` for models, `--textures` any, in-use, unused, animated or large; needs the game |
| `browser used` | read | Where a model or texture is used: a model's placements, sections and textures, a texture's models and sections; needs the game |
| `browser sounds` | read | List and search the game's sounds (sound bank events) by words of the bank's path or the sound's name, as the Browser's Sounds chip does; needs the game |
| `browser strings` | read | List and search a language file's lines by words, a hash (`0x1A2B3C4D`) or a label, as the Browser's Strings chip does (`--language`, default English, a unique start is enough); needs the game |
| `browser menus` | read | List and search the game's menus (the front end's screens) by name, with their objects, buttons and texts, as the Browser's Menus chip does; needs the game |
| `browser fonts` | read | List and search the front end's bitmap fonts by name, with their glyph counts and line height, as the Browser's Fonts chip does; needs the game |
| `browser animations` | read | List and search the region's world animations (the self-playing ones and the shop doors) by the model they move, with their parts, length and place, as the Browser's Animations chip does; needs the game |
| `browser magazines` | read | List and search the magazine covers with the pictures each picks from, as the Browser's Magazines chip does; needs the game |
| `browser movies` | read | List and search the game's movies with their file, length, size and sound (read from the header only) and the rules the original plays them by, as the Browser's Movies chip does; needs the game |
| `browser speech` | read | List and search the speech banks' lines (the records of each entry, with their keys and size), as the Browser's Speech chip does; needs the game |
| `engine list` | read | The engine recordings, the game's and the mod's (`--mod`), with rpm range, rate, length and the cars that play them, as the Browser's Engine sounds chip lists them; needs the game |
| `engine sweep` | run | The sound bench: an rpm sweep of a recording (`--from`, `--upto`, `--seconds`) through the game's granular player, written as a WAV (`--to`, default the mod's `.editor/reference`) with its loudness over time, peak and clipped samples; needs the game |
| `media list` | read | The mod's sounds, speech lines and movies in open formats (`audio/sounds`, `audio/speech`, `movies`; `--mod`), what each is and whether the game would use it; with the game (`--game`) each place is checked against the game's files |
| `media check` | read | The same listing as a check: every file must play (format, size and length limits) and name a place the game has; exit code 1 when one does not |
| `media add` | run | Add a sound, a speech line or a movie in place of one of the game's (`--file`, `--kind sound\|speech\|movie`, `--bank --slot` / `--bank --entry --record` / `--name`, `--audio` for the soundtrack of an IVF): the file is read and the place checked first |
| `media remove` | run | Take a sound or movie file out of the mod (`--file` as `media list` names it); it moves to `.editor/media-removed`, an IVF's soundtrack file goes with it |
| `media restore` | run | Put back what the last `media remove` took out; refused while the mod has a file at that place |
| `media export` | run | Copy the mod's sound and movie files into a folder (`--to`), keeping their names |
| `engine add` | run | Add a GIN (`--file`, `--name`) to the mod as an engine recording: a new name, or one of the game's to replace it (`audio/engine/recordings`) |
| `engine assign` | run | Give a car type (`--car`, a car of the game or one the mod adds) a recording (`--recording`, `--decel`) at engine levels (`--levels 0,1,2,3`) in the mod's `audio/engine/assign.toml`; without `--recording` back to the game's choice |
| `browser wav` | run | Write a sound's first sample as a WAV (16 bit, one channel) as the Browser's Export does (the sound's name after the command or `--text`, with words of its bank when two share a name; `--to` a folder, else the mod's `.editor/reference/`; never inside the game's folder), marked as from the game files like a model's export; needs the game |
| `browser mesh` | read | A model's geometry in numbers (vertices, triangles, size, its parts), as the Browser's model viewer shows it; needs the game |
| `browser area` | run | Write the area around a point as one glTF 2.0 reference (`--at x,y,z` in the game's metres, Z up, as the camera's place shows; `--radius` 1 to 300, default 60; `--to` a folder, else the mod's `.editor/reference/`), marked and refused as `browser export` is; needs the game |
| `browser export` | run | Write a model as a glTF 2.0 file for an outside 3D program, as the Browser's Export glTF does (the model's name or hash after the command or `--text`; `--to` a folder, else the mod's `.editor/reference/`; never inside the game's folder). The files say `origin = "from-game-files"`, `share = "local-only"`; needs the game |
| `browser watch` | run | Watch a model's exported glTF while you edit it in your own 3D program (`--file`, default the model's export in `.editor/reference/`; `--model`, default the one the file says; `--seconds`, default until stopped; needs `--mod` and the game). Each save that settled is mapped as `browser import` maps it and kept as one undo step (`models.toml`, kept files in `.editor/models/`); a save that cannot be mapped is reported and makes no step. A primitive whose material is not one of the model's parts is a new object of your own: listed with `origin = "own"` and kept in `models/<model>.objects.gltf` (shareable, no game pictures). Gives `model`, `file` and `saves` (each `outcome`, `step`, `triangles`, `own_objects`) |
| `browser import` | run | Bring an edited glTF back as a mod model (`--file`, optional `--model`, default the one the file says it was exported from; needs `--mod` and the game). The file's materials are mapped onto the original model's parts by name; a material that is not a part, a part with no triangles, texture coordinates or (lit models) normals missing, more than 65,535 vertices, or a file for another model is refused with the reason (exit 1). A model made from your game files is kept in the mod's `.editor/models/` and never shared; `--own` says the model is entirely your own work: it goes to `models/` (shared) without the game's pictures, and is refused while the file is still marked from the game's files or the shape is the game's unchanged. The file is read by an isolated worker process (20 s, 3 GB of memory on Linux and macOS, bounded output): a file that crashes or hangs it is refused and nothing else is touched |
| `vcs init` | run | Make the mod's folder ready for git: a `.gitattributes` (text files with line feeds, images and sounds binary) and a `.gitignore` (`.editor/` and the Looks `work/` folder stay on this computer). Also attributes the mod's documents to the per-field merge driver and, in an existing git repository, sets the driver with `git config --local` (no other git command is run); lines already in either file stay, the tool's own block is added once ([Version control](#version-control)) |
| `import check` | read | What the importer that reads `--file` (from another tool) finds in it, before anything is written: its name and a verdict per line (`info`, `warning`, `error`); the exit code says whether the file may be imported |
| `import run` | run | Bring `--file` into the mod when its verdicts have no error (the car importer: a car folder or its `GEOMETRY.BIN`, copied to `cars/<NAME>/` and listed in `cars/added.toml`; the stub importer: `.obstub` files, copied to `imports/`); nothing is written over a file the mod has |
| `vcs status` | read | Where the mod's folder stands for git: whether `.gitattributes` and `.gitignore` are as `vcs init` writes them (`ready`, `needs the lines`, `missing`), and the git repository it is in, if any |
| `vcs merge` | run | Git's merge driver for the mod's files, set up by `vcs init`; git runs it as `overbright-studio-cli vcs merge-driver %O %A %B %P` (`vcs merge-driver` is the same command) (base, ours, theirs, path), you do not. It merges map, record and table files field by field; a field both sides changed stays as ours in the file and becomes a conflict entry, and the exit code is 1 so git stops the merge for you to decide ([Per-field merge](#per-field-merge)) |
| `vcs conflicts` | read | The conflicts a merge left in the mod: for each, the document, the item, the field and the base, ours and theirs values |
| `vcs resolve` | run | Decide one conflict (`--doc`, `--item`, `--field`, `--pick ours`, `theirs` or `value` with `--value` as JSON): each is one step of the mod's history, and the conflict leaves the list |
| `ext show` | run | What an extension adds and exactly what it may read and write: the install dialog's list, for a folder or `.zip` (`--from`) or an installed extension (`--name`). Copies nothing ([Extensions](#extensions)) |
| `ext install` | run | Install an extension (`--from`): its files go into Studio's extensions folder (`--folder` names another), nothing runs. Without `--yes` it shows the list and installs nothing |
| `ext list` | run | The installed extensions, what each adds and whether it is on |
| `ext on` | run | Turn an installed extension on (`--name`) |
| `ext off` | run | Turn an installed extension off (`--name`): what it declares is not offered; its files stay |
| `ext remove` | destructive | Remove an installed extension and its files (`--name`); asks first: give `--yes` |
| `tools list` | read | The external tools the mod's `studio/tools/` and Studio's own folder declare: what each works on, what it may read and write, its command line, and any file that does not read ([Automation](studio-automation.md#external-tools)) |
| `tools run` | run | Run a tool you chose (`--tool`; `--selection` for a tool on a selection): its output is shown, or the documents it declares it writes are taken back as one history step. Never an MCP tool: only a person starts a tool |
| `forms list` | read | The forms the mod and Studio's own folder declare ([Automation](studio-automation.md#forms)) |
| `forms show` | read | One form (`--form`): each field's type, default, limits and help |
| `forms check` | read | Check values (`--values`, a JSON object by field key) against a form as the window's form editor does: every problem, or the values with the defaults put in |
| `forms apply` | edit | Change a record with a form's values (`--form` for a race, `--record` the race's id, `--values`) as one step; only values that differ are changed, each checked by the form first |
| `templates list` | read | The templates (built in, Studio's own folder's, the mod's): what each makes and the values it asks for ([Automation](studio-automation.md#templates)) |
| `templates show` | read | One template (`--template`): its fields with defaults and limits, and how many edits it makes |
| `templates apply` | edit | Make a new race, prop or record from a template (`--template`, `--values`) as one undo step; every value is checked first |
| `rules list` | read | The check rules the mod and Studio's own folder declare, and the measures a rule can use; the rules run with `checks run` ([Automation](studio-automation.md#check-rules)) |
| `script run` | edit | Run a pasted command line (`--line`) on the mod as one step: only an edit runs, only on this mod, a path in it only inside the mod; not an MCP tool ([Automation](studio-automation.md#script-lines)) |
| `agents show` | read | What agents did on the mod: the latest connection (`session`), its tool calls with their results and the history step each made, the suggestions waiting, and what the user lets agents do now (`control`) |
| `agents stop` | run | Stop agents: every tool call of a connected agent is refused until `agents resume` |
| `agents resume` | run | Let agents work again after `agents stop` |
| `agents mode` | run | Limit what connected agents may do (`--mode` `read-only`, `suggest` or `write`), over what their server was started with: it can lower, never raise |
| `suggestions accept` | run | Make an agent's suggested edit now (`--id` as `agents show` lists it, a unique start is enough), as one undo step authored by the agent; an edit the mod has moved away from is refused with the reason and stays listed |
| `suggestions reject` | run | Turn a suggested edit down: it is not made and leaves the list |
| `game find` | read | The game folder the tool uses and where it came from: `--game`, `NFSU2_ROOT` or the launcher's choice (exit 4 when none, or it does not exist) |
| `checks run` | read | Run the map checks on the mod |
| `history show` | read | The mod's kept steps, with their authors; with `--script` each step's command line, the same edit as a command to copy and run again (`script run`; a step made in a panel of the window has none) |
| `schema export` | read | The kinds' and commands' schemas |

Flags every command takes:

| Flag | Meaning |
|---|---|
| `--mod DIR` | The mod's folder (the one holding `map.obmap`). |
| `--game DIR` | The game folder. Without it the tool looks where the editor and the game look: `NFSU2_ROOT` when it is set, else the folder chosen in the launcher. Prop edits and the checks read it. |
| `--region NAME` | The region the mod is edited on (default `L4RA`). |
| `--dry-run` | Show what an edit would change and change nothing. On a command that is not an edit it is a usage error. |
| `--json` | Print one JSON document on stdout. |
| `--wait SECONDS` | How long to wait for Studio's answer when Studio has the mod open (default 10). |
| `--no-inbox` | When another program has the mod open, fail at once instead of asking it. |
| `--help` | The command's help. |

`overbright-studio-cli --version` prints the version line, as the game, the launcher and the editor do.

Values: `--flag value` or `--flag=value`. Numbers as usual; a position as `x,y,z` or a JSON list; a rotation as
nine numbers (its three rows) or a JSON list of rows; a prop's `--heading` in degrees as the Properties panel shows
it (around +z from +x, positive to the left seen from above): a moved prop keeps its tilt (as Heading in
Properties does), an added one stands upright; `--heading` and `--rotation` together are a usage error; a yes/no flag alone means yes (`--ground`), `--ground=false`
no. A prop's `--key` is `added:<id>` for a prop the mod added, or the key as JSON for an original one
(`{"original": {"region": "L4RA", "section": 1407, "solid": "…", "at": [x, y, z]}}`, as `history show` and the
editor's operations files write it). An unknown command or flag, a missing argument or a value of the wrong type is
a usage error (exit 2), never ignored.

## Output

Without `--json` the tool prints a line or a short list for people; errors go to stderr. With `--json` it prints
one JSON document on stdout and nothing on stderr. Every document has `"format": 1` (the document's version; new
fields may be added, existing ones keep their meaning), `command`, `ok` and `exit` (the exit code). A failure adds
`error` with `kind` (the word in the table below), `message` and, for a refused edit, `reason`
(`no_race`, `no_placement`, `id_taken`, `bad_value`, …) and, when the tool can say more about a bad value,
`detail` (`a sprint race runs one lap`, `rotation rows must be unit axes`). A mod whose `map.obmap` does not read
fails every command with the line and the reason; when a safe repair exists the error also holds `repair` (the
command and the `fixes` it makes).

An edit's document holds:

- `request`: the edit as JSON, exactly what the map editor sends for the same change (`{"op": "set_laps",
  "race": "sprint", "laps": 3}`). It can be pasted into an operations file.
- `label`: the step's name, as the editor's Edit ▸ Undo shows it; `change`: what the edit did (the race or point
  it made or moved, the props it added).
- `outcome`: `made` (with `step`, the history step, and `via`: `file` or `inbox`), `unchanged` (the mod already
  was so; nothing is written) or `dry_run`.
- `diff`: `items`, each changed item of the mod (its details, one prop edit, one race) as `added`, `removed` or
  `changed` with its value before and after, and `lines`, the file's changed lines with two lines around each
  (` ` same, `-` removed, `+` added, `@@` lines skipped).

`checks run` gives `errors`, `warnings`, `placement` and `checks`: each with `level` (`error`, `warning`, `info`), `passed`,
`text`, the `race` it is about, the `point` and the place (`at`, x and y) the editor's Show goes to, and the `fix`
the editor offers; the placement findings also have `code` (`prop_floating`, `prop_sunk`, `prop_buried`,
`prop_no_ground`, `prop_odd_height`, `wall_across_road`, `wall_gap`, `wall_odd_height`), `wall` (the drawn wall's id)
or `prop` (the placement's index). `placement` says whether the placement and collision checks ran (`ran`; they
need the game), `complete` (the command line always runs them to the end; the window's cancelled run is PARTIAL),
`checked`, `total`, `more` (findings left out after 200) and `status`. The checks never change the mod. `history show` gives `step` (the current one), `steps` and `undone` (each with `step`,
`author`, `label`, `time_ms`), `versions` and `unsaved`.

`pack create` gives `name`, `folder`, `dir` (the new mod's folder, for `--mod`), `region` and `template`. It never writes over
a mod: a folder in use (`error.reason` `folder_used`) or a name another mod has (`name_used`) fails with exit 1;
no name (`no_name`), a name over 60 characters (`long_name`), a folder name with other characters than a-z, 0-9,
`-` and `_` (`bad_folder`) or a bad `--region` (`bad_region`) is a usage error (exit 2).

`props solids` gives `region`, `count` and `solids` (each `name`, `knock_over`, `placed`, `categories`); `race tracks`
gives `region`, `count` and `tracks` (`number`, `name`, `modes`, `area`); `looks find` gives `region`, `text`, `count` and `textures`
(`texture`, `name`, `hash`, `width`, `height`, `animated`, `materials`, `used`, `used_by` (`model`, `materials`) and `sections` (`section`, `placements`)); `game find` gives `game` and `source` (`--game`, `NFSU2_ROOT` or `launcher`).
The first three read the same lists the window shows (the prop browser, the race panel's tracks, Looks' textures), so
the same words give the same answer. On a near miss (`--filter barier`, `looks find raod`, `--category barier`,
`--region L4RB`, a command or `--template` with a typo) the answer says "Did you mean": plain text on the line after,
`did_you_mean` in the JSON for the lists, and in the message of a usage error. The list commands need no `--mod`.

`browser export` gives `region`, `model`, `gltf`, `bin`, `textures`, `note`, `origin` and `share`; `browser import` gives `region`, `model`, `dir`, `gltf`, `record`, `shared`, `origin`, `vertices`, `triangles` and `parts` (each `name`, `triangles`); a refusal has `error.reasons`, every reason on its own line in the text.

`collision show` gives `region`, `mode`, `label`, `faces_read`, `counts` (each `what` the mode lists and its `count`) and
`all` (`invisible`, `barriers`, `visible`, `floors`, `floors_not_ground`: every kind whatever the mode).

`runs list` gives `count` and `runs` (`run`, `what`: the race's id or `world`, `seed`, `end`, `bytes`, `time_ms`). `runs show` gives
`what`, `seed`, `end`, `span`, `frames`, `cars`, `standings` (`car`, `name`, `place`, `time`, `best`, `laps`, `dnf`) and
`problems`. `runs telemetry` gives `speed` and, when the mod has the run's race, `lateral` (each `samples`, `min`, `max`,
`mean`), the car's `events` and the whole `series` (time, value); a run recorded with the drive channels also has `gear`
(-1 reverse, 0 neutral), `rpm`, `throttle`, `brake` and `steer` (null in a run without them). `runs findings` gives `runs`, `count` and `groups` (`kind`, `checkpoint`, `text`, `runs`, `of`, `fix`, `items`: each `seed`, `car`, `time`, `text`, `at`). `runs ai` gives `car`, `name`, `cars` (every car with records), `actions` and `goals` (each `from`, `to`, `word`), `time` (each `action` and its `seconds`), `target_speed` (time, value) and `aim` (time, x, y, z). `runs perf` gives `frames`, `length_ms`, `frame_ms` (`mean`, `median`, `p95`, `p99`, `worst`, `slow`), `worst` (each `frame`, `at_ms`, `ms`, `work_ms` and its `spans`), `spans` (each `name`, `count`, `total_ms`, `worst_ms`) and `threads`; `runs profile` gives `run`, `file` and `bytes`. `runs diff` gives `run`, `with`, `same`, `tick` (the first tick a record differs), `time`, `parts_at` (that tick or the first differing state hash, whichever is earlier), `hash_tick`, `hash_every`, `whole_world`, `only_in_the_hash`, `changes` (each `part`, `field`, `a`, `b`; at most 40), `more` and `last_tick` (both runs); `runs diffstates` gives `state`, `with`, `same`, `count` and `changes` (each `part`, `field`, `a`, `b`; the first 40). `runs compare` gives
`same`, `hash_tick`, `time` and `apart`. `runs show` also gives `marks` (each `tick`, `time`, `checkpoint`, `is_here`: `x`, `y`, `z`, `heading`, and `should_be_here`, the note or null) and `replay_check` (the kept verdict, or null). `runs replay` gives `run`, `passes`, `rates` and `check` (`result`: `passes` with `ticks`, `differs` with `fps`, `tick`, `time`, `short` with `fps`, `ticks`, `of`); a run that cannot be replayed (no inputs, not complete, the game not started) fails with `error.reason` `cannot_replay`. `runs note` gives `run`, `tick`, `note`; a tick with no mark fails with `error.reason` `no_mark`. `runs check` gives `complete`, `frames`, `first_tick`, `last_tick`, `cars`, `drive`, `hash_every_tick`, `inputs`, `end`, `schema` and `ghost` (`ready`, `reason`: a run that has not passed the replay check is not ready); a run that is not complete fails with `error.reason` `incomplete` and `error.refusals`. A run that is not there fails with `error.reason` `no_run`, a car it does not have with `no_car`. `runs race` is an edit: it gives `request` (the group of `new_race` and `put_race` it ran), `label`, `change` and the diff, as any edit does; a run it cannot make a race of fails with `error.reason` `no_race` (the words say why) and a run that is not there with `no_run`. `runs check` gives `complete`, `frames`, `first_tick`, `last_tick`, `cars`, `drive`, `hash_every_tick`, `end`, `schema` and `ghost` (`ready`, `reason`); a run that is not complete fails with `error.reason` `incomplete` and `error.refusals`. A run that is not there fails with `error.reason` `no_run`, a car it does not have with `no_car`.

`data kinds` gives `kinds` (each `kind`, `rows`, `columns`). `data show` gives `kind`, `total`, `count`, `columns` (`field`,
`label`, `type`, `editable`, and `experimental: true` on a career value whose reaction to an unusual value was not traced,
[career.md](career.md#experimental-values)) and `rows`: each `key` and `cells` by column, each cell `text`, `from` (`original`, `yours` or
`mod <name>`), `yours` and `original` (the original's value when it differs). A cell the format cannot write yet, or a
row another mod owns, is refused by `data set` with `error.reason` `bad_value` and the grid's words in `error.detail`.
`data export` gives `kind`, `file`, `total` and `count`; `data import` refuses with the same `bad_value` and, in `error.detail`,
the first refused cells ("Laps of row docks:sprint: 99 is out of range (1 to 20)"). A file that changes nothing is `unchanged`.
`data show` ends with an `experimental:` line naming such columns, `data kinds` marks them `(experimental)`, and `data set` on one
prints `experimental: <field>: <why>` and gives `experimental` (each `field` and `why`) in its JSON; the edit is written as for any value.

**Strings.** `--kind strings` (needs the game folder) is one row per string of `--language` (default the language the game is set to; `data kinds`, `data show` and `data set` take it): the key is the hash (`strings:0x881F8EFA`), the columns are `label` (read-only) and `text`. `data set --row strings:IND_ALPHA --field text --value "..."` writes the mod's `text/<language>/strings.toml` as one step; a row named by a label the game does not have adds a string of that name, and a text equal to the original's takes the entry away. `data export` and `data import` do not take this kind: the translators' tables are `strings export` and `strings import`, which read and write CSV (`hash`, `label`, `original`, `text`, with a byte-order mark and quotes as a spreadsheet writes them) and PO (`msgctxt` the hash, `msgid` the original's text, `msgstr` the text; `#. label`). Both come back text for text, line breaks and quotes included. `strings import` gives `untranslated` and `fuzzy`, the lines it left out. `strings languages` gives `languages` (each `language`, `key`, `source`, `game_file`, `in_use`, `supported`, `mod_strings`). A language the mod adds (`strings addlanguage`) is read by the game like a pack's.

**Car records.** `--kind car` (needs the game folder: `--game` or `NFSU2_ROOT`) is one row per car type (`car:350Z`) and one column per field of the car record (over 150: mass, tyres, suspension, gearbox, engine curves, brakes, nitrous; `--columns` narrows them). The mod's values are an overlay file in its folder, `records/car.toml` ([format](asset-format/records.md)); `data set` and `data import` write it as one step of the mod's history, with `--dry-run`, and refuse a value outside the field's range (`error.reason` `bad_value`, the range in `error.detail`). A value the original's own cars do not span is accepted and listed in the result's `warnings`. The edit needs the mod not to be open in another program (exit 7, `busy`). With no overlay the game reads its records unchanged.

**Part and preset records.** `--kind part` is one row per performance package (`part:engine-2`: its parts' prices and gains) and `--kind preset` one row per preset ride (`preset:DDAY_PLAYER_CAR`: its performance level, the part in each slot, the performance part flags); they work as `--kind car` does, with their own files `records/part.toml` and `records/preset.toml`.

`browser search` gives `region`, `text`, `count`, `found` (`models` and `textures` the words find at their widest) and `hits`
(a model's `name`, `hash`, `placed`, `shown`, `sections`, `triangles`, `textures`, `used`; a texture's `name`, `texture`
(its Looks id), `width`, `height`, `animated`, `models`, `materials`, `used`). `browser used` gives `found`: those hits with
a model's `placements`, `as_lod`, `section_list` and `texture_list`, or a texture's `model_list` and `section_list`.
`browser menus`, `fonts`, `magazines`, `movies` and `speech` are `browser search` with that `--kind` (no world is loaded
for them; `animations` reads the region's world): each hit has `type`, `name`, `line` and `facts` (`label`, `value`),
and a menu adds `quads` and `texts`, a font `glyphs`, `line_height` and `sheet`, an animation `animation` (`loop` or
`door`), `parts`, `frames` and `stands_at`, a cover `layers`, `cameras` and `environment_maps`, a movie `file`, `opens`,
`seconds`, `frames`, `fps`, `size`, `bytes`, `audio` and `rules` (`rule`, `value`), a speech line `bank`, `entry`,
`selector`, `line_number`, `keys` and `bytes`. `browser sounds` and `browser strings` are `browser search` with `--kind sounds` or `strings` (no world is loaded for
them): a sound hit has `name`, `bank`, `samples`, `rate`, `frames`, `seconds` and `playable`, a string hit `hash`,
`text` and `language`. `browser wav` gives `sound`, `bank`, `wav`, `rate`, `seconds`, `origin` and `share`;
`browser mesh` gives `region`, `model`, `hash`, `vertices`, `triangles`, `lit`, `min`, `max`, `size`, `markers` and
`parts` (`name`, `triangles`, `texture`); `browser area` gives `region`, `gltf`, `bin`, `textures`, `note`, `at`,
`radius`, `placements`, `models`, `skipped`, `origin` and `share`.

`pack export` gives `to`, `files`, `bytes`, `derived` (the textures from the original game's pixels) and
`build`; refused for derived textures, its `error.reason` is `derived` and `derived` lists them.

`modpack export` gives `to`, `id`, `files`, `bytes` and `build`, and refuses derived textures like `pack export`
(`error.reason` is `derived`). `modpack convert` gives the same plus `kind` (`map mod` or `texture pack`) and `skipped`. `modpack report` gives `pack` and `report` (the text).

`looks open` gives `texture`, `name`, `work_file`, `origin` (`game` or `blank`) and `derived`. `looks import`
gives `outcome` (`made` with its `step`, `unchanged`, or `sent` with the inbox `request` when Studio or the map
editor has the mod open: that program makes the step and, when it next saves the mod, writes `looks.toml` and the
texture under `textures/`, as `looks import` does itself when nothing else has the mod open). `looks watch` gives `saves`, one per save taken in, with its `outcome` (or `refused` and the `reason`).
`looks list` gives `textures` (each with `texture`, `name`, `origin`, `derived`, `size`, `image`, `pack_file`)
and `work`.

## MCP server

`overbright-studio-cli mcp --mod DIR` serves Studio's commands as tools for an AI agent over standard input and output
(the Model Context Protocol, JSON-RPC, one message per line). Studio's Agents page ([Studio](studio.md#agents)) shows
the exact command and the JSON an agent client's list of MCP servers takes, for the open mod and the mode you pick.
`--list` prints the tools a setup would offer.

```
overbright-studio-cli mcp --mod maps/docks                 # read-only
overbright-studio-cli mcp --mod maps/docks --suggest       # edits arrive as suggestions you accept
overbright-studio-cli mcp --mod maps/docks --write         # edits are made, each one undo step
overbright-studio-cli mcp --mod maps/docks --write --tools race_set,history_show
```

An agent that runs on your computer has your rights: the server limits what its tools do, not what the agent could
do by another route (a shell, a file editor). Start it read-only unless the agent should edit.

**What is exposed.** One tool per command of the registry, named with underscores (`race set` is `race_set`), with
an input schema made from the command's arguments (the ones `schema export` and the flags use). The schemas are also
resources: `ob://schema/commands`, `ob://schema/kinds` and `ob://schema/studio`.

| Commands | Tool | When |
|---|---|---|
| `read` | yes | always |
| `edit` | yes | with `--suggest` (kept as a suggestion) or `--write` (made) |
| `run` and `destructive` (exports, `pack create`, `looks watch`, `runs delete`, `agents stop`, `suggestions accept`, ...) | no | never: they write outside the mod's documents, cannot be undone or are the user's to decide |

A tool returns the command's own `--json` document, as text and as structured content, with `isError` set when the
command failed. A call is checked against the schema first: an unknown or badly typed argument is refused with the
argument's name. An edit tool called in a read-only server is refused (`error.kind` `write_disabled`) and nothing runs.

**Modes.**
- Read-only (no flag): only the reading tools.
- `--suggest`: an edit is checked as a dry run and kept in the mod's `.editor/suggestions/` instead of made; the tool
  answers with `outcome` `suggested` and the suggestion's id. You accept or reject each in the Agents page or with
  `suggestions accept` / `suggestions reject`. Accepting runs the same call as one undo step authored by the agent;
  an edit the mod has moved away from is refused with the reason (`failed`) and stays listed until rejected. An edit
  the command would refuse is refused at once and not kept.
- `--write`: an edit is made at once, one undo step.

**While an agent runs.** The Agents page (or `agents stop` / `agents resume` / `agents mode`) writes a control file
the server reads before every call: Stop refuses every call until you let agents work again, and a lower mode takes
the edit tools away (a server never goes above the mode it was started with). The tool list follows the mode.

**How to restrict it.**
- Leave out `--suggest` and `--write` for a read-only server. With either, `--tools a,b` offers only those tools.
- The server works on the one mod given with `--mod`; no argument changes it, and a mod inside the game's folder is
  refused at the start. The game folder is `--game`, else `NFSU2_ROOT`, else the launcher's, as for the command line.
- An argument that names a file (`file`, `from`, `to`, `pack`) must name one inside the mod; `..` and links that leave
  it are refused (`error.kind` `outside_mod`). No tool writes into the game's folder or the player's folders.

**Edits are Studio's edits.** A call runs through the same command as the shell does, so it is checked by the same
rules, is one undo step in the mod's history (`history show`, Edit > Undo in Studio) with the author
`overbright-studio (MCP, <the agent's program>)`, and goes through Studio's inbox when Studio has the mod open.
`dry_run` shows an edit's diff and changes nothing.

**The journal.** Every call (and each connection and each decision on a suggestion) adds a line to
`.editor/mcp-session.jsonl`: time, agent, tool, arguments, whether it worked, its outcome and result in a line, and
the history step it made. `agents show` and the Agents page read it; it stays on this computer like the rest of
`.editor/`.

External tools, forms, templates and check rules as data, and any step as a command line, are in
[Studio automation](studio-automation.md): the reads (`tools list`, `forms list`, `forms show`, `forms check`,
`templates list`, `templates show`, `rules list`) are tools, `templates apply` and `forms apply` are edit tools like any
edit, and `tools run` and `script run` are never tools (they run a program, or a line a person pasted). Extensions
([Extensions](#extensions)) add more of the same, as data and as programs that you start.

## Version control

A mod is a folder of text, so it can live in git. `vcs init --mod DIR` writes the `.gitattributes` and `.gitignore`
for it (Studio's Mod page has the same as the Version control row) and `vcs status` says whether they are in place and
whether the folder is in a git repository; then run `git init` yourself. `map.obmap` is written in one fixed order
(the same mod is the same bytes, so an edit changes only its own lines and `git diff` reads like `history show`), the
attributes pin text files to line feeds on every system, and Studio's own folder (`.editor/`: the history, lock,
agents' journal and reference exports made from the game's files) and the Looks `work/` folder are kept out of git.
The history stays on the computer it was made on; what is shared is the files.

### Per-field merge

`vcs init` also attributes the mod's documents (`map.obmap`, `looks.toml`, the HUD layout and the `records/` overlays)
to Studio's merge driver and, when the folder is in a git repository, sets the driver in that repository's own git
configuration (`git config --local merge.overbright-studio.driver`; `vcs status` says `merge driver: ready`). It runs
no other git command, and a repository made later needs `vcs init` once more. Merging two branches then goes field by
field, not line by line:

- Different items changed (two props, two races, two records), or different fields of one item (one branch moved a
  prop, the other turned it; one changed a car's mass, the other its drag): both changes are in the merged file and
  git merges without a stop.
- The **same** field changed two ways: the merged file keeps this side's value, so it always reads (never a conflict
  marker inside it), and the field becomes a **conflict entry** in the mod's `.editor/conflicts.json` with the base,
  ours and theirs values. The driver exits 1, so git reports the file as unmerged and the merge waits for you.
- `vcs conflicts` lists the entries (Studio's Conflicts page, Ctrl+M, shows the same); `vcs resolve` decides one: keep
  ours, take theirs or give a value. Each is one step of the mod's history (Undo takes it back), after which you
  `git add` the file and finish the merge. A document that does not read on both sides is one item: the whole file.
- Two branches that both added the same file are merged the same way, with no common ancestor.

## Extensions

An extension is content other people make for Studio, as a folder or a `.zip` with an `extension.toml` at its root.
It is user content and **data**: no code from an extension runs inside Studio's process, and nothing runs when it is
installed. It declares what it adds and, for every command it declares, exactly what the command may read and write;
a command only starts when you start it, and only ever with the access it declared.

```toml
format = "overbright-extension/1"
name = "slope-tools"            # a-z, 0-9, - and _; names its folder
title = "Slope tools"
version = "1.2.0"
author = "Someone"

[[tool]]                        # an external program you start
name = "slope-report"
summary = "Report the steepest roads"
command = ["python3", "slope.py", "{mod}"]   # a name on the PATH or a file inside the extension; never an absolute path
read = ["mod"]                  # places: mod, game, extension, output
write = ["output"]              # only mod and output may be written

[[form]]                        # forms, templates and rules are data files inside the extension
name = "bridge"
file = "forms/bridge.toml"
# [[template]] and [[rule]] are written the same way; [[mcp]] declares a tool offered to connected agents (a command
# and its access, like a tool; it runs only when you let it)
```

The places are `mod` (the open mod's folder, never its `.editor` folder), `game` (read only), `extension` (its own
folder, read only) and `output` (a folder you name when you start the command). A manifest that asks to write the
game's folder or its own folder, names any other place, has an absolute program path, a link, a name that climbs out
of the extension or a file it does not hold is refused. Whatever it asks, a started command can never write the game's
folder, the player's saves, the extension's folder or the mod's `.editor` folder ((`ob_studio::extensions::Roots::may_write`)).

**Install dialog.** `ext show --from SOURCE` (Studio's Extensions page shows the same list before it copies) says what
the extension adds (each tool with its command line and access, forms, templates, rules, MCP tools), everything it may
read and write, how many files it copies and that nothing runs at install. `ext install --from SOURCE` without `--yes`
only shows it; with `--yes` it copies the files into the extensions folder (`studio-extensions` in Overbright's own
folder), replacing an installed version of the same name and keeping its on or off state. `ext list` lists what is
installed, `ext off` and `ext on` turn one off and on (what it declares is not offered while it is off; its files stay)
and `ext remove` deletes its folder. An extension's tools, forms, templates, rules and MCP tools are listed with the
others of their kind, from the extensions that are on.

The history's steps can be copied as command lines (`history show --script`) and run again (`script run`), which is
how an edit moves between mods or branches without a merge ([Studio automation](studio-automation.md#script-lines)).

## Same as the window

The window's commands and the command line's are the same functions (the Automation page runs `tools run`, `templates apply`, `forms apply` and `script run` themselves): the Runs list, Data grid, Browser index and
collision layer the window draws are read from the code the commands call (the Engine sounds dialogs write through `engine add` and `engine assign`'s own functions) (`ob_studio::runs`, `data`, `browser`,
`collision_view`). A test (`crates/ob-studio-gui/src/studio/parity_tests.rs`) lists the window's workspaces, menu
actions, menu commands and key table and fails when one has neither a counterpart here nor a reason to be
window-only. The same test also fails when a command of the registry is in no workspace's list and not in its short list of script-only commands (`schema export`, `edit group`, `ops apply`, `pack put`, `race put`). The window's Repair, Convert and Edit report buttons run `pack repair`, `modpack convert` and
`modpack report` themselves (`ob_studio::cli::run_for_window`), so their words are the command line's. What stays in the window only: the camera, layout and what is drawn (View, Frame, Reset camera), focus,
areas, places and dialogs, the Test and Drive here buttons that start the game on the open mod (the tool has no
game window), Undo and Redo (a command is one step of the same history, `history show`; an edit is taken back by
the edit that reverses it), Save (a command's step is written at once), opening a mod (a command names `--mod`) and
Studio's settings.

## Exit codes

| Code | Kind | Meaning |
|---|---|---|
| 0 | `ok` | Done. |
| 1 | `failed` | The command failed: an edit refused, a conflict, a file that does not read. |
| 2 | `usage` | The command line is wrong: an unknown command or flag, a missing or bad value, an operations file line that is not an edit. |
| 3 | `checks` | The checks found an error. |
| 4 | `no_game` | The game's data is missing or does not load (give `--game`, set `NFSU2_ROOT`, or choose the game folder in the launcher). |
| 5 | `crashed` | The game, run as a child, crashed (for the commands that run it; none yet). |
| 6 | `timed_out` | The program that has the mod open did not answer within `--wait`. |
| 7 | `busy` | Another program has the mod open and `--no-inbox` was given. |
| 130 | `cancelled` | Cancelled (Ctrl+C). |

## Edits and the history

An edit runs on the mod as the map editor would run it, and the result becomes one step of the mod's history
(`.editor/history.journal`) under the author `overbright-studio (command line)`; the mod's file is written at once.
Studio's history shows the step, and Edit ▸ Undo takes it back like any other.

- **Dry run** (`--dry-run`): the edit is made on a copy and shown; nothing is written, not even the editor folder.
  It reads the mod as its writer has it now, unsaved steps included.
- **Operations file** (`ops apply --file F`): one edit per line, each the JSON of an edit (the `request` the tool
  prints, or a line of the editor's `ops.jsonl`); empty lines and lines starting with `#` are skipped. All of its
  edits are one step, named by `--label` (else after the file); if one is refused, none is made. A line that is
  not an edit is a usage error naming the line.
- **Only files that read**: every edit is checked against the map file's rules before it becomes a step (a sprint
  or drift race runs one lap, a rotation's rows are unit axes, …), and a file is written only when it reads back,
  so no command leaves a mod that no longer opens. A dry run makes the same checks. A mod an older tool left
  unreadable this way is repaired with `pack repair` (one undoable step; `--dry-run` shows it first). The refusal also names the **known writer bug** the file has and the build that wrote it, as the mod recorded it in `.editor/saved-by.json` (`An older build wrote …` when there is no record); `error.repair.writer_bugs` lists each with its `id`, `what` and `written_by`. A new known bug is one more row of the list in `crates/ob-studio/src/writer_bugs.rs`, with its test.
- **Studio has the mod open**: only one program writes a mod at a time. The tool then puts its change into the
  mod's inbox (`.editor/inbox/`); Studio makes it as one step at its next look and answers, and the tool prints
  that answer. A change made against the mod as the tool read it is merged item by item: if Studio changed the same
  item meanwhile, the answer is a conflict (exit 1) and nothing is made. When no answer comes within `--wait`, the
  tool exits 6; the request stays in the inbox and is made when Studio next looks. With `--no-inbox` the tool
  changes nothing and exits 7.

## Checks

`checks run` runs the map checks the editor's Validation tab shows, then the mod's [check rules](studio-automation.md#check-rules) (limits on walls, props, races and record values a mod or Studio's own folder declares; their findings carry the code `rule`): per race, what keeps it from being raced
(errors), what is likely a mistake (warnings) and what is fine. They read the base tracks' road networks from the
game folder (exit 4 when it is not known or does not read; a mod without races needs no game), and the region's
world for the floor under each start line, finish line and grid slot ("has no floor under it", "is N m above the
floor"; [Map editor](map-editor.md)), and the mod's drawn and removed collision, on the region's world with that
collision applied (so a start on drawn ground has a floor). The exit code is 3 when a check finds an error, so a script or a build can
stop on it.

`race point add`, `race point move` and `race put` give a start or finish line or a grid slot the road's height
when the game is known (a point at z = 0 under the road comes up onto it); without the game the height stays as
given and `checks run` with the game reports it.

## For developers

The tool is `crates/ob-studio/src/bin/overbright-studio-cli.rs` over `ob_studio::cli` (no window: it links Studio's
operation layer only). `crates/ob-studio/tests/cli.rs` runs it on mods written in the test and compares each JSON
document with its kept copy in `crates/ob-studio/tests/cli/` (`OB_STUDIO_BLESS=1` rewrites them; review the diff);
it also checks that every registered command is on the command line and documented here (and the window's side: `parity_tests.rs` above), and that every exit code
is in the table above. Every edit the map editor makes goes through its JSON and back before it runs
(`ob_studio::session::through_json`), so a request JSON cannot carry fails the editor's tests.
