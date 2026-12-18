# Asset format: run files

A run file holds one run of the game's simulation: every car's look, pose, wheels and lights at each 60 Hz tick,
the race's events, the results and a state hash, and, when asked for, each car's gear, engine speed and pedals
(the drive channels) and the state hash of every tick. It is one file for simulations, recordings and replays: the
map editor's Simulate tab plays it (docs/modding/map-editor.md, "Simulation stream"), and Studio's runs and ghosts
read the same file.

## 1. Scope

Overbright's own data; nothing of the original maps here (the original's replays are not files). A run file is
written by the game while it runs (`game … --simulate --stream <file>`, docs/modding/map-editor.md; or, for a
test window the player drives, `game … --record <file>`, 3.4) and read while it grows. It is not part of a pack: packs do not ship runs, and no other kind refers to one. Studio keeps the runs of a mod
in its editor folder (`.editor/runs/`, never exported) and lists them in its Runs workspace
(docs/modding/studio.md, "Runs").

## 2. Files and keys

One file per run, any name; `.obrun` by convention (the example is
[`examples/runs/race.obrun`](examples/runs/race.obrun)). Short name `run` (`run:<file stem>`, in Studio's lists
only). Within a file a car is named by its id: the player's slot 0, opponents 1.., traffic 100.., street racers
200...

## 3. Source form

Text (conventions §3.1: UTF-8, no byte-order mark, no NUL, LF line ends), not TOML: one record per line, the
record's tag first, its fields after it separated by one space, in the order below. The header is the first line,
`END` the last (a run still being written has none yet). Numbers are decimals as Rust writes them (positions to
1 cm, rotations to 1e-4, times to 1 ms); a list is `,`-separated (`-` when empty); a tick's cars are
`|`-separated; a name or the end's reason is the rest of its line.

### 3.1 Records

Generated from the code (crates/ob-asset-format/src/kinds/run.rs, `RUN`):

<!-- generated:records run -->
| Record | Field | Type | Req. | Meaning |
|---|---|---|---|---|
| `OBSIM`: The header, the file's first line: its version, then `key=value` pairs. | `version` | u32 | yes | The major version (`VER.2` when unknown). |
|  | `schema=` | schema id | no | `ob.run/1.<minor>`; streams written before the kind had none (read as 1.0). |
|  | `mode=` | enum | no | A custom race, or free roam from a spot. |
|  | `seed=` | u64 | no | The run's random seed. |
|  | `race=` | race id | no | The custom race's id (`-` in free roam). |
|  | `track=` | u16 | no | The base track. |
|  | `laps=` | u32 | no | The race's laps. |
|  | `checkpoints=` | u32 | no | The race's checkpoints. |
|  | `hash=` | u32 | no | How often `H` is written, in ticks (60 when absent; 1: every tick). |
|  | `car=` | name | no | The test car the run was asked with (`--map-car`); absent: the save's or the first Quick Race car, which the run's `garage=` then carries. |
|  | `clock=` | f32 s | no | The world clock the run was asked to start at (`--map-clock`). |
|  | `at=` | x,y,z,heading | no | Free roam's start: the spot (world m) and heading (degrees around +z from +x). |
|  | `sound=` | u8 | no | 1: the run had sound (the tick's sounds draw on the game's random numbers; a replay runs them too). |
|  | `math=` | u32 | no | 1: recorded with the same-everywhere math (0.11 on); absent: an earlier release's run, which plays as a ghost but no longer re-simulates. |
|  | `build=` | text | no | The simulation build (the release's version) that recorded the run; a run re-simulates only on the same build. Absent: an earlier release's run (ghost only). |
|  | `data=` | hex u64 | no | A hash of the gameplay data the run was recorded with (handling, collision, roads and gameplay mods, never a looks-only mod such as a texture pack); absent: the game's own data. A run re-simulates only with the same. |
|  | `settings=` | words (`+`) | no | The gameplay settings that were not native (`traffic-more`, `traffic-dense`, `free-purge`, `outrun-gap`, `kb-steer-1`, `kb-steer-2`); absent: all native. A run re-simulates only with the same. |
|  | `garage=` | text | no | The player's car as it was raced, when the run did not name one with `car=`: `1;CAR;slot.hash,...;id,...` (the version, the car, its fitted parts as hexadecimal slot and part hash, its performance upgrades). A replay starts that car instead of the local profile's. |
|  | `rules=` | u8 | no | 1: recorded under a verified session's rules (a replay runs under them too). |
|  | `inputs=` | u8 | no | 1: the run carries its inputs (`I` records), so it can be re-simulated; without it the run is ghost only. |
| `C`: A car's first appearance. | `id` | u32 | yes | The car. |
|  | `kind` | enum | yes | Its role. |
|  | `name` | text | no | Its name (the rest of the line). |
| `L`: A car's look: before its first tick and again when it changes (a traffic slot taking another car). | `id` | u32 | yes | The car. |
|  | `model` | name | yes | The model's folder (`CARS/<model>`). |
|  | `camber` | f32 rad | yes | The front wheels' x-turn. |
|  | `parts` | list (`,`; `-` none) | yes | The fitted visual parts: slot and part hash in hex, in slot order. |
| `I`: The player's inputs of the tick after it (the inputs channel, 1.2): before each `F`, every number exact (the shortest decimal that reads back to the same bits), so the run is replayed from them. | `tick` | u64 | yes | The tick its `F` has. |
|  | `dt` | f32 s | yes | The tick's length as the tick clock gave it. |
|  | `throttle` | f32 | yes | The driving controls the tick handed the car, 0..1. |
|  | `brake` | f32 | yes |  |
|  | `handbrake` | f32 | yes |  |
|  | `steer` | f32 | yes | -1 (left) .. 1 (right). |
|  | `wheel` | f32 or `-` | yes | A driving wheel's range (`-`: keys and pads). |
|  | `nitrous` | u8 | yes | 1 while the nitrous key is held. |
|  | `held` | hex u64 | yes | The actions held (the hydraulics read them). |
|  | `acts` | u8 | yes | What the tick's presses did: 1 shift up, 2 shift down, 4 reset, 8 camera. |
| `F`: One tick (the game's 60 Hz update) and every car in it. | `tick` | u64 | yes | The tick, from 0. |
|  | `time` | f32 s | yes | The race clock (negative before the green), or since the start in free roam. |
|  | `cars` | list (`|`) | no | Each car (the rest of the line), its fields as below. |
| `E`: An event of the tick before it. | `tick` | u64 | yes | The tick. |
|  | `time` | f32 s | yes | Its time. |
|  | `kind` | word | yes | `start`, `checkpoint`, `lap`, `finish`, `crash`, `stuck`, `wrong-way`, `mark` (a problem mark the player dropped, 1.2); a reader skips an event of a word it does not know. |
|  | `car` | u32 | yes | The car. |
|  | `checkpoint` | u32 | yes | The checkpoint passed, or for a problem the next one (1-based; 0 none). |
|  | `value` | f32 | yes | A lap's or the finish's time (s), the speed a crash lost (m/s), how long stuck (s). |
| `A`: What an AI car did in the tick before it (the AI channel, `--run-channels ai`): written when its action or goal changes and every sixth tick. | `tick` | u64 | yes | The tick. |
|  | `car` | u32 | yes | The car. |
|  | `action` | word | yes | The running action: `just-drive`, `pass`, `block`, `got-hit`, `avoid`, `recover`, `pursuit`, `drag-lane`, `drag-wall`, `drag-hit`; a reader shows a word it does not know as it is. |
|  | `goal` | word | yes | The goal the action belongs to: `race`, `pursuit`. |
|  | `speed` | f32 m/s | yes | The target speed. |
|  | `ax` | f32 m | no | The farthest point of the path the car drove (none when the think made no path). |
|  | `ay` | f32 m | no |  |
|  | `az` | f32 m | no |  |
| `H`: The state hash, every 60 ticks and after the last tick: the same seed gives the same hashes, so a replay or a second run shows the tick where it parted. | `tick` | u64 | yes | The last tick it covers. |
|  | `hash` | hex u64 | yes | FNV-1a 64 over every tick so far: per car its id and the exact bits of its position, rotation, velocity and spin (runs.md 3.2). |
|  | `root` | hex u64 | no | The root hash over every part of the world (written with the hash channel, every tick). From 1.5 the one state hash of the game and the world crate (`ob_world::state_hash`: xxh3 over the sub-hashes of world, player, race, rivals, traffic and encounters); in a 1.4 file the game's 0.11 developer hash, comparable only with another 1.4 file's. |
| `R`: A racer's result at the end. | `car` | u32 | yes | The racer. |
|  | `place` | u32 | yes | 1-based; 0 did not finish. |
|  | `time` | f32 s or `-` | yes | The race time. |
|  | `best` | f32 s or `-` | yes | The best lap. |
|  | `laps` | list (`,`; `-` none) | no | Each lap's time. |
| `END`: The end, the file's last line. | `why` | text | yes | `finish`, `quit`, `limit` or `error <why>` (the rest of the line). |
| a car of `F` | `id` | u32 | yes | The car: the player's slot 0, opponents 1.., traffic 100.., street racers 200.. |
|  | `kind` | enum | yes | Player's slot, racer, traffic, street racer. |
|  | `x` | f32 m | yes | Position (world metres, to 1 cm). |
|  | `y` | f32 m | yes |  |
|  | `z` | f32 m | yes |  |
|  | `qx` | f32 | yes | Rotation, a unit quaternion (to 1e-4). |
|  | `qy` | f32 | yes |  |
|  | `qz` | f32 | yes |  |
|  | `qw` | f32 | yes |  |
|  | `speed` | f32 m/s | yes | Speed. |
|  | `lap` | i32 | yes | The lap under way, from 0. |
|  | `checkpoint` | u32 | yes | The race's checkpoints passed in this lap. |
|  | `place` | u32 | yes | 1-based; 0 outside a race. |
|  | `steer0` | f32 rad | no | The front wheels' steer, left and right (the wheels and lights follow together). |
|  | `steer1` | f32 rad | no |  |
|  | `roll0` | f32 rad | no | Each wheel's roll about its axle, 0..2π, table order. |
|  | `roll1` | f32 rad | no |  |
|  | `roll2` | f32 rad | no |  |
|  | `roll3` | f32 rad | no |  |
|  | `lift0` | f32 m | no | Each wheel's lift: the hub's offset from rest. |
|  | `lift1` | f32 m | no |  |
|  | `lift2` | f32 m | no |  |
|  | `lift3` | f32 m | no |  |
|  | `lights` | u8 | no | Bit 1 headlights, bit 2 brake lights. |
|  | `gear` | i32 | no | The drive channels: -1 reverse, 0 neutral, 1.. the gear. |
|  | `rpm` | f32 | no | The shown engine speed. |
|  | `throttle` | f32 | no | The pedals as the car took them, 0..1. |
|  | `brake` | f32 | no |  |
|  | `handbrake` | f32 | no |  |
|  | `steerin` | f32 | no | The steering input, -1 (left) .. 1 (right). |
|  | `nitrous` | u8 | no | 1 while the nitrous key is held. |
<!-- /generated -->

`schemas/run.schema.json` describes one line read as an object of its named fields, with `record` its tag (the
car fields of `F` as objects in `cars`). The check is `ob_asset_format::kinds::run::check_run`.

### 3.2 The state hash

`H` carries FNV-1a 64 (offset basis `cbf29ce484222325`, prime `100000001b3`) over the bytes of every tick so
far: for each car of the tick, in the tick's order, its id (u32) and the exact bits of its position (3 × f32),
rotation (x, y, z, w), velocity (3 × f32) and spin (3 × f32), all little-endian, then the tick (u64). It is
written every 60 ticks and after the last tick, before the results. The written poses are rounded; the hash is
not, so two runs whose files look the same but whose cars differ in the last bit still differ in their hashes.
The same seed gives the same file byte for byte, hashes included; a replay or a second run that parts from the
first shows it at the first `H` that differs.

### 3.3 Channels and recording

Besides the poses, a run file has four opt-in channels, asked for with `--run-channels drive,hash,inputs,ai` (a
simulation's or a recording's; no flag, and the file is as it was, `ob.run/1.0`, byte for byte):

- `drive`: each car's gear (-1 reverse, 0 neutral, 1..), shown engine speed (rpm), throttle, brake, handbrake,
  steering input and nitrous key, as trailing fields of the car in `F` (after the lights). They are what the car
  took in its last update, so the player's own inputs in a recording and the AI's in a simulation.
- `hash`: the state hash every tick instead of every 60 (the header says `hash=1`), so a second run's first
  difference is the tick it parted at.
- `inputs`: before each tick's `F`, an `I` line with what the tick took from the player (3.9): the tick's length,
  the driving controls handed to the car, a driving wheel's range, the nitrous key, the actions held and what the
  tick's presses did (shift up or down, reset, camera), every number as the shortest decimal that reads back to the
  same bits; and the header's `car=`, `clock=` and `at=` (the test's car, world clock and free-roam spot) and `sound=` (1
  when the run had sound: the tick's sounds draw on the game's random numbers, so a replay runs them too, on a
  mixer with no device), so a replay starts the same test. Such a header is written with the first frame. A file with it says `schema=ob.run/1.2`. In a simulation (the AI drives) the lines
  hold the player's empty input.
- `ai`: what each AI racer was doing, as `A` records after the tick's `F` line: the tick, the car, the running
  action (`just-drive`, `pass`, `block`, `got-hit`, `avoid`, `recover`, `pursuit`, `drag-lane`, `drag-wall`,
  `drag-hit`), the goal (`race`, `pursuit`), the target speed (m/s) and the farthest point of the path the car drove
  (x y z, left out when the think made none). A car gets a record when its action or goal changes and every sixth tick,
  so a reader holds the last one until the next. The player's slot has them in a simulation (the AI drives it) and
  the racers in any run; your own car in a recording, traffic and street racers have none. The values are the AI's
  own, read after each update (`AiView` in the game: the target speed and the path's last point its think made); they
  are never written back.

A file with `hash` says `schema=ob.run/1.5`: its `H` lines end with the root hash, a second 16-digit hex number: the one state hash of the world after the tick, the same definition in the game, in the world crate (a headless run, a restored state file, a re-simulation) and in the checks (`ob_world::state_hash`). Each part of the world (the shared generator with the world clock's tick and the scene's frame; the player's car and camera; the race: its clock, every racer's progress and generator, the replay's playback; the rivals; the traffic; free roam's encounters and outrun) is hashed by the exact bits of its state (xxh3-64), and the root is xxh3-64 over those six sub-hashes in that order. What only the window holds (HUD, front end, effects, visuals, audio) is not in it: the developer columns hash those (`docs/developing/checks.md`). A 0.11 file says `schema=ob.run/1.4`: its root column is that release's developer hash over the window's parts as well; it still reads and plays, and its root compares only with another 1.4 file's (the difference report says so and compares the cars-only hash instead). A reader of 1.3 or older skips the column, and a run file without it plays as before. A file with `drive` says `schema=ob.run/1.1`; one with `inputs`, `ob.run/1.2`; one with `ai`, `ob.run/1.3`. A
reader of 1.0 skips the trailing fields, a reader of 1.1 the `I` lines, the new header keys and the `mark` event, and a
reader of 1.2 the `A` records, and reads the rest (§9). The example `examples/runs/ai.obrun` has the `A` records. The channels are read from the car after each update and never written back: the run is the same with them
on or off (the same seed gives the same poses and the same `H` lines at the ticks both write).

`--record <file>` makes the window's test run (`--map-file … --map-race <id>` or `--map-at …`, docs/modding/map-editor.md)
write the same file as the player drives: one `F` per update, whatever the frame rate, in a race and in free roam;
a pause writes nothing; the file ends `finish` when the race does, `quit` when the window is closed and `restart`
when Studio's link starts the run over. The header's `seed=` is the game's own boot seed (the rivals' and the traffic's draws follow
it; a replay seeds the game with it). Studio's Drive to record starts this and keeps the file as a run
(docs/modding/studio.md, "Runs").

### 3.4 A complete run

A run is read whole by a ghost, by `runs check` and by anything that replays it, so a file that stopped early or
lost a line is refused with its reasons in words, not played half-way (`ob_map::tools::map::sim::complete`,
`check_complete`). A run is complete when it has:

- its header (`OBSIM`, a version this reader knows, a `schema=` of `ob.run/1.x`) and no second one;
- every line readable, and no record after `END`;
- its `END` line (a run still being written, or one whose game stopped, has none) that does not say `error`;
- at least one tick, the player's car (0) in it, and the ticks one after the other (a missing tick is named);
- for each car in a tick its `C` name line and its `L` look line before its first tick, and a pose of finite
  numbers with a unit rotation;
- every channel the file says it has: the state hash at the header's `hash=` interval (60 when absent; every tick
  when 1) and after the last tick, when it carries hashes at all (`ob.run/1.1` and `1.2` must); the drive fields in
  every car of every tick or in none; the inputs (`I`) before every tick's `F`, when it carries them at all
  (`ob.run/1.2` must).

The refusal names each reason (up to eight), with the line when it concerns one. `studio runs check` (studio-cli.md)
gives the same answer for a run of a mod and says what channels it has.

### 3.5 Ghosts

Studio offers a run as a ghost only when it passes the cross-rate replay check (3.9); `runs check` says so too. The
game's `--ghost` itself takes any complete run, as below.

A ghost (`game … --ghost <file>`, docs/modding/map-editor.md) is a complete run's player car drawn in a test race.
It follows the race clock: at each 60 Hz update the ghost is at the recorded tick whose time is that clock (the
frames before the clock was set back when the grid loaded are left out); in free roam it is the update count. A
ghost is not shown before its run began or after its last tick. A frame between two updates blends the two poses
by the frame's share, so the ghost is at the same place at 30, 60, 120 and 200 frames a second. It reads the run
and writes nothing into the game's: no contact, no effect on a rival or the traffic, no change of the state hash. It
is refused when the run is not complete, when its header's race is not the test's race, or when its track is not
the test's track. It is drawn by the car renderer with the screen-door share the traffic's fade uses, at 45 %
(`enh::ghost::SHARE`). The ghost's car is built from the run's `L` look (model, parts, camber).

### 3.6 Live telemetry

`--telemetry <port>` (a simulation's, `--simulate`, or the window's test run) sends the player's car of each tick
as one JSON line in one UDP datagram to `127.0.0.1:<port>`, as the tick is written. `<address>:<port>` is taken when
the address is this computer's own (127.0.0.0/8, `::1`, `localhost`); any other address is refused when the flag is
read, and the sender refuses one again. Off unless asked; a send that fails (nobody listening) is dropped, so the
run never waits on it. Studio's Send telemetry sets it for its test runs (docs/modding/studio.md, "Runs").

A line has `tick`, `time` (3 decimals), `car` (0), `x`, `y`, `z` (2), `speed` (2), `lap`, `checkpoint`, `place`, and
the drive channels `gear`, `rpm` (0 decimals), `throttle`, `brake`, `handbrake`, `steer` (3) and `nitrous` (0 or 1),
then `hash`: the state hash after the tick (3.2) as 16 hex digits, the `H` line's value for that tick. The values
are the run file's, rounded the same way, so a recording written with `--run-channels drive,hash` and the lines
received agree tick for tick, one line per `F` line of the player's car. The drive channels are read for the lines
whether or not the file asks for them; the file is written as it would be without telemetry (same bytes), and the
simulation is the same (the state hash and the player's car bit for bit, at any display rate).

### 3.7 A race from a line

Studio's Make a race and `runs race` turn a complete run's player line into a custom race
(`ob_map::tools::map::sim::to_race`): the line is the player's poses from the first tick whose clock is 0 or more
to the last tick the car moved above 1 m/s, thinned to points a metre apart. Under 100 m is no race. The race has the
run's base track (its header; a free-roam run needs one given), the track's side of the source race when the mod has
it, a start at the first point facing the line's first 10 m, and a default grid behind it. A run that ends within
40 m of where it began (and over 400 m long) is a circuit with the run's laps and no finish; any other is a sprint
with a finish at the last point facing the line's last 10 m; the mode can be given. Checkpoints start at the start,
then (junction mode) at each junction of the base track's road that the line passes within 15 m (a segment end with
two exits or more, inferred as the road's branching: not a native rule), no two closer than 50 m and none within 50 m
of the finish (a circuit's last checkpoint stays 50 m short of the start), with extra ones evenly spaced so no gap
exceeds 400 m; or every N m (50 to 2000). A sprint's last checkpoint is the finish. With the road at hand the race
must build on it (`race::check`) and every driven point must be within 25 m of the route; otherwise the race is
refused. The race goes in as one group step: a new race, then the whole race put in place.

### 3.8 Problem marks

In a test run that is recorded with the inputs channel, the mark key (F6; no other key of a test run's) or, on a pad, both sticks pressed together (L3 + R3, the raw
buttons: the same with any layout and map; once, then again after both are let go) drops a
problem mark: an `E` line of the tick, `mark`, car 0, the checkpoint the car heads for (0 in free roam) and value 0,
after the tick's `F`, so "is here" is the car's pose at that tick. The HUD line says "PROBLEM MARKED (n)" for 3 s.
Elsewhere (no recording, a menu) the key does nothing. What should be there is typed afterwards in Studio and kept
beside the run (`<run>.notes.json`: the replay check's verdict and the marks' notes by tick; Studio's own file, not
part of the run file).

### 3.9 Replay and the cross-rate check

A run with its inputs (3.3) is replayed from them: `game --map-file <mod> --map-race <id>` (or `--map-at` the
header's spot, with its `--map-car` and `--map-clock`) `--replay <run> --replay-fps <n> --stream <file>` seeds the
game with the header's seed, starts the test as the run started (the start-up's draws, the test, then the
recording), and runs it headless on the world crate alone (`ob_world::world_loop::replay`; a run recorded with
sound has the sound's part of each tick beside it, on a mixer with no device) at `n` frames a second: each frame is cut by the tick clock as a window of that
rate cuts it, and at each tick the run's inputs take the place of the keys, pads and wheel: its presses first, then
its controls and actions held, the tick as long as it was recorded. Nothing else of the run is read back. The
replay writes its own run file with every channel, and ends with the run's end word after the run's last tick (or
by itself, when the race ends first). Studio's Replay check and `studio runs replay` replay the run at 30, 60,
120 and 200 frames a second and compare every tick's state hash (3.2) with the run's: the run passes when every
replay has every tick with the same hashes; otherwise the first rate and tick where it differs is named. A run
without inputs (older files, a simulation's) reads as before and is not replayed.

Since 0.11 the simulation computes with the same-everywhere math (`ob_core::detmath`), so a run re-simulates to the
same bits on any PC, and the game writes `math=1` in the header. A run recorded by an earlier release (no `math=`)
was computed with the system's own math library: it still reads, shows in Studio and plays as a ghost from its
recorded positions (a verdict it got from the check before keeps it raceable), but it no longer re-simulates, so
the check and `studio runs replay` refuse it with that reason; record it again to replay it.

The re-simulation library `ob-verify` (docs/developing/verify.md) checks a run the same way without the game's
window or update: the run's inputs are put back on the world crate alone and every line the run claims is compared
as it is re-simulated, with a verdict (identical, differs at a tick and where, refused, ghost only) and the result
the re-simulation reached, never the run's own.

**Portable runs.** A run re-simulates on another PC only when everything the simulation reads matches what it was
recorded with. The header records it: `build=` (the simulation build: the release's version), `math=`, `data=` (a
hash of the gameplay data: record overlays such as handling, engine tables, races, added cars, road and collision
data of the packs on and of a Studio test run's mod, and a map mod's props, collision and races; never a looks-only
mod such as a texture pack, the HUD, sound, strings, meshes, a map mod's looks or lamps; absent when only the game's
own data is in force), `settings=` (the gameplay settings that were not native: `traffic-more` or `traffic-dense`,
`free-purge`, `outrun-gap`, `kb-steer-1` or `kb-steer-2` (Keyboard Steering, which shapes the steer after the inputs are taken); absent when all are native), `rules=1` (recorded under a verified session's rules; a
replay then runs under them) and `inputs=1` (the run carries its inputs). `--replay` compares them with the game it
runs in and, when one differs, does not re-simulate: a headless replay stops with a message that names it (the
build, the math, the gameplay data or the settings), and `--take-over` opens the window's test run with the run
shown as a ghost (3.5) and the same message in the log. A run without `inputs=`, or without `build=` (before 0.11),
is ghost only on every PC, and so is a run with neither `car=` nor `garage=` (an earlier release's run, or a
development build's from before `garage=`: the garage car's parts and tuning are not in the run), shown with the message "recorded with your garage's car; its parts and tuning are not in the run".
A run that did not name its car carries the one it was raced with in `garage=` (`1;CAR;slot.hash,...;id,...`: the version, the car, its fitted parts
as hexadecimal slot and part hash, its performance upgrades), and a replay or take-over starts that car, not the local profile's. A recorded
run has the profile let go, so its tuning sliders and hydraulics are the defaults and there is nothing more to carry. A car or part this game does not have
(a pack or mod this PC lacks) refuses in words and the run plays as a ghost. A run with `car=` starts that car (a replay or take-over takes it from the run, not from the command line or the profile). Studio's Runs workspace shows "Re-simulates on any PC" (followed by "(mods)"
when `data=` is there: it needs the same gameplay mods) or "Ghost only" on each run's row. With no mod, no gameplay setting and the same
build, a run re-simulates as before.

`--replay <run> --take-over <tick>` is the window's test run taken over at a tick (Studio's Take over here): the
game replays the run's first `tick` ticks before its window opens (as fast as they compute), then the player
drives; with `--record` the new run holds the replayed ticks and the player's after them. Without `--replay` the
game reads its devices as always: the game without a recording or a replay is unchanged.

### 3.10 Example

[`examples/runs/race.obrun`](examples/runs/race.obrun): a two-car race's first two ticks;
[`examples/runs/drive.obrun`](examples/runs/drive.obrun): a recorded drive's first ticks with the drive channels
and the hash of every tick (`ob.run/1.1`);
[`examples/runs/ai.obrun`](examples/runs/ai.obrun): the first ticks of a race with the AI channel (`ob.run/1.3`).
[`examples/runs/replay.obrun`](examples/runs/replay.obrun): a recorded drive's first ticks with the inputs channel and
a problem mark (`ob.run/1.2`).

## 4. Layering

None: run files are not pack content.

## 5. Import

None: nothing of the original maps here.

## 6. Equality and verification

The writer and the reader are the map data's (`ob_map::tools::map::sim::format`); its tests write every record
and check it against `RUN`, and read the example and write it back byte for byte. The game's test
`a_simulated_race_streams_every_car_and_repeats_for_its_seed` runs a race twice with one seed and compares the
two files byte for byte. With no `--stream`, nothing is written and nothing is hashed: the game's own run is
unchanged.

## 7. Cooked form

None: read as written.

## 8. Errors

A run file is refused with the conventions' rules: `CONV.3` when the first line is not the header or its
`schema=` is malformed, `CONV.5` for a missing field, `CONV.6` for a value of the wrong type or range (and a second
header, or a record after `END`), `CONV.8` for a malformed name, part or hash, `CONV.12` for a list over its
limit. `VER.2` refuses an unknown major (the header's version, or `schema=ob.run/<major>.x`). The refusal names
the line and the field.

## 9. Versioning and extension

The header says `schema=ob.run/1.<minor>`; a stream from before the kind has no `schema=` and reads as 1.0. Unlike
a TOML kind (`VER.1`), a newer minor is read: a reader skips a record of a tag it does not know, the words after
the fields it knows (a car's too), an event word it does not know and an unknown `key=value` of the header. So a
minor version adds records, trailing fields and event words; a change in what a known field means is a new major.

## 10. Open points

- A replay puts back the player's inputs at the car (the controls the tick handed it, the actions held, the
  presses), not the raw devices (the key or the wheel): it replays what the run took, on this computer's settings
  (a changed Transmission option, say, makes it differ).
- A ghost is the player's car (0); another car of the run cannot be chosen yet, and a ghost is not drawn in the
  game's still pictures.

- Telemetry lines carry the player's car only, and no pedal is sent when a car has none (null); there is no
  receiver in the game and no resend of a lost datagram.
- The spinners' own turn is not in a run yet.
- More events (a car's crash with another, the nitrous, the police in free roam) come as a minor version.

## 11. Sizes and timing

A custom race of four racers with traffic, run to its finish, is about 3.3 MB (one `F` line per tick, most of
the file); the inputs channel adds one `I` line of about 60 bytes a tick.
