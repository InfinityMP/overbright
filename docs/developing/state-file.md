# The world state file (`ob.state`)

A world state file holds everything the world crate's tick reads at one moment, so a run can stop, go to another
process or another PC, and continue there bit for bit. The code is `crates/ob-world/src/replay/state_file.rs`
(`StateFile`) and `crates/ob-world/src/replay/snapshot.rs` (`WorldSnapshot`, what `World::snapshot` takes and
`World::restore` puts back).

## What it holds

`World::snapshot` takes a `WorldSnapshot`:

| Part | Field | What |
|---|---|---|
| Setup | `setup` | The region, the player's car and, in a race, the event (or the test run), its laps and direction, the rivals' cars and the traffic's models, and in free roam the traffic's and the encounter racers' models (`SetupKey`, `RoamKey`). A state restores only into a world with the same key; any other is refused with what differs. |
| Race frame | `race` | The race state the replay keeps (`RaceSnapshot`: the original's DUMMY_SNAPSHOT content): the player's car, chase camera and run, every rival's car, run, route, speed target, driver, controls, random numbers, unstuck, actions, drag lane, drift scoring, refill, hold and belt mover, the traffic's cars and placer (`TrafficSnapshot`), the shared collision state and its random numbers, the knock-over props, the player's style, drift and misc scoring, the drift board, the race order, the drag controller, the autopilot, the human's line-speed mean, the road entries' last velocities, the human controller's road, the race's counters and the world time. |
| Drive | `drive` | The rest of the player's drive (`DriveSnapshot`): car state, chase camera, camera, field of view offset, world clock and tick, props, the sky cycle, the rain, the screen flash, the hydraulics, the keyboard-steering ramp, the event camera mover, road entry counts, the last stamped placement, free roam's saved places and the impact shake. |
| Race extras | `race_extra` | What a native replay does not restore but a continued run needs (`RaceExtra`): the race clocks, the event cameras, the knockout record, the lap reference, the event's field, the start-scene flags, the traffic's whole car field, placer tries, fill and pause flags (`TrafficExtra`), each rival's last think's view and the replay's recording so far. |
| Free roam | `roam` | Free roam's state (`RoamSnapshot`, from `World::roam`): the traffic's cars, placer and whole car field (`TrafficSnapshot` and `TrafficExtra`, as in a race), the career's encounters and outrun (`EncounterSnapshot`: the manager's and the career's states and timers, every encounter racer's car, route, speed target, driver, controls, controller, unstuck, belt mover and pursuit side, their collision field, the challenge, the outrun running and the one just ended, the result message and the opt-in Outrun Variety and Road Gap state), the free-roam racer's style manager and the event cameras. None outside free roam. |
| Random numbers | `rng` | The world's shared generator. |
| Options | `settings` | The options a race's tick reads (`RaceSettings`: Lap Info, camera, field of view, nitrous purge). |
| Race end | `outcome` | How the race ended, once it has (`RaceOutcome`). |
| Collision stamps | `stamps` | Where the world's two stamp counters stood (`World::stamps`, pairs then records): every collision pair is stamped when it is made (the pair list's order, which decides between contacts at the same time) and every contact record gets an identity. The counters belong to the world, so a world's stamps are the same whatever other worlds run in the process; a restore puts them back as written, and a pair made after it is newer than every pair the state holds, as in the uninterrupted run. |

The file adds the run loop's frame-to-tick clock (`clock`, `ob_core::frame_clock::TickClock`) when the writer ran
the world by drawn frames (`World::advance_frame`). With it, the frames after a restore are cut into the same ticks
as the uninterrupted run's at any display rate.

Not held, by design:

- **The loaded assets and what the setup derives from them**: the region, the cars and their acceleration curves,
  the routes, the AI tables, the route triggers. A restore needs a world built from the same setup; the state's
  `setup` names it.
- **Scenes and replays being watched**: a world with a shop or start scene running, its crowd, or a replay playing
  has no snapshot (`World::snapshot` returns none).
- **Car loads running**: free roam while the encounter racers' cars (or an Outrun Variety car) are still loading on
  their threads has no snapshot; the next ticks join the load.
- **The career's side of free roam**: what `RoamEnv::career` keeps (the profile, the inbox, the bank) is the game's,
  not the world's.
- **Drawn-only state**: the knocked props' poses (rebuilt from the props on restore) and the world animations'
  poses.
- **The prop grid**: a lookup built from the region's props. The file keeps only whether it was built; a world
  read back scans every prop until its next car sweep rebuilds the grid, which finds the same props in the same
  order.

Process-wide counters that the tick only writes and never reads (the junction cache's overflow count, diagnostic
probes) are not state.

## Layout

All numbers are little endian.

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | Magic `OBSTATE\0` |
| 8 | 4 | Format version (`u32`, `state_file::VERSION`, now 3) |
| 12 | 8 | Body length in bytes (`u64`) |
| 20 | 8 | Body checksum, xxh3-64 (`u64`) |
| 28 | n | Body |

The body is the `StateFile` (`written_by`, the build's version; `world`, the `WorldSnapshot`; `clock`) in
[postcard](https://docs.rs/postcard), serde's compact binary form. Its layout follows the Rust types field by field
in declaration order: integers as varints, floats as their raw bits (a read gives back the exact bits, NaN payloads
included), options as a tag byte, sequences with a length first. Maps are written as their entries in key order, so
the same state always gives the same file.

## Versions

A build reads only its own format version. A file with an older or a newer version is refused with a message that
says which: an older file was written by an older Overbright and cannot be read; a newer file needs a newer
Overbright. A file that is cut short, too long or fails its checksum is refused as well.

Every change to a type the snapshot holds changes the body's layout and must bump `VERSION`.
[`state-file-fields.txt`](state-file-fields.txt) lists every field path the test worlds hold (array items as `[]`);
the test `every_part_of_the_world_round_trips_through_the_state_file_and_runs_on_identically`
(`crates/ob-world/src/state_tests.rs`) fails when the list changes. After bumping the version,
`OB_STATE_FIELDS_WRITE=1` with that test rewrites the list.

## Reading one

`StateFile::dump` prints every field in nesting order as pretty JSON (a float that is not finite shows as `null`),
under a line that names the format version and the build that wrote it:

```
cargo run --release -p ob-world --example state_dump -- path/to/ob.state
```

## The snapshot gate

`scripts/checks/snapshot.sh OUTDIR` (a step of `checks.sh`, fast and full) proves the state file across processes: a
state written in one process and restored in a new one runs on bit for bit, as on another PC. It runs the ignored
test `restore_tests::a_state_file_restores_in_a_new_process_bit_for_bit` (`crates/ob-world/src/restore_tests.rs`),
which starts its own test binary once per run, so every world lives in a process of its own.

For every flow of the rate gate that runs a world, at each of its display schedules (30, 60, 120, 200 fps and a
jittered one: frames of 4 to 40 ms and a 120 ms stall every 4 to 6 s):

1. One process builds the flow's world, runs it by drawn frames (`World::advance_frame`), writes the state file with
   the run loop's clock and runs on for 4 s: the uninterrupted run.
2. A fresh process builds a world of the same setup, reads the file and restores it. The restored world must hold
   the state exactly as written, the collision stamps' counters included. It runs on with the same frames.
3. Every tick after the write must have the same hashes in both (the world's state hash and a hash of every field of
   its snapshot), and the state at the end must be the same file, byte for byte.

| Gate flow | Rate gate flow | World | Written after |
|---|---|---|---|
| firstrace | firstrace | A sprint with three rivals, the player's car on the AI racer controller | 12 s |
| firstdrag | firstdrag | A drag race, the throttle held | 8 s |
| postrace | postrace | The sprint run to its end, the results standing | 1 s after the end |
| racing | racing | A city sprint with rivals, traffic and the replay's recording | 12 s |
| explore | explore | Free roam, the throttle held | 8 s |
| outrun | outrun | Career free roam with traffic and the encounter racers, an outrun started against one of them, the throttle held | 4 s |
| drift | (none) | A drift race with its board | 12 s |

The rate gate's other flows have no world state of their own and are named as n/a: menus and garage (the front end),
scenes (a scene running has no snapshot) and replay (a replay being watched has none; the recording is part of
racing's state).

Each run's line reads `snapshot FLOW SCHEDULE: N ticks after the write equal, and the end`, or `FAIL: snapshot ...`
with the first tick that differs (and which hash) or the fields that differ at the end. The last line is
`SNAPSHOT: PASS (...)` or `SNAPSHOT: FAIL (...)`. OUTDIR keeps the state files, the per-tick tables and each run's log.
`OB_SNAPSHOT_GATE_JOBS` sets the runs side by side (default 4) and `OB_SNAPSHOT_GATE_FLOWS` a subset.

## Tests

`crates/ob-world/src/state_tests.rs`, with the player's own game files:

- Five worlds with every part filled (a city sprint with rivals, traffic and its recording, a drift race with its
  board, a drag race, a race run to its end, free roam) go through the file and back with every field equal; restored into a new world of the
  same setup that was first run another way, the world holds every field of the state and runs on 300 ticks exactly
  as the uninterrupted world.
- A race run by drawn frames at 30, 60, 120 and 200 fps, written after 12 s with its run-loop clock, restored and
  continued for 4 s: every frame's state hash equals the uninterrupted run's, and every field is equal at the end.
- A state goes only into a world of its own setup.
- Every field is compared as it is, the collision stamps too: each world numbers its pairs and records from its own
  counters, so the tests that run in the same process do not move them. Two worlds stepped in turn in one process
  hold the stamps, the state and the hashes of each world stepped alone.
- `crates/ob-world/src/replay/state_file.rs`: older and newer versions, no state file, a short and a damaged one are
  refused with their messages.
