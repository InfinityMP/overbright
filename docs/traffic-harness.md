# Traffic parity harness

Test tooling only: the game's behaviour is unchanged. One command runs seeded headless sessions of
this game and, given a private Wine copy of the original (the maintainer's Wine setup with fastgpu.sh,
`PARITY_WINE`), the same scenario in SPEED2.EXE. Both sides log every traffic car to one table, and one
script computes the same statistics from both and prints them side by side with their spread.

| Part | What |
|---|---|
| `crates/ob-game-dev/src/tests/traffic_harness.rs` | this game's side: the ignored test `tests::traffic_harness::traffic_harness` (dev-harness test binary), the route and the scripted player |
| `tools/parity/trafh_native.py` | the original's side: boot, free roam or Quick Race, memory poll, the same scripted player through keys |
| `tools/parity/trafbot.py` | the scripted player for the original (the same rules as the test's `Bot`) |
| `tools/parity/trafh.py` | `run` (both sides, then the report) and `stats` (any tables) |
| `devprobes` `traffic_walk_lanes --trafh` | the lane columns, from the route file, for both games' tables |
| `scripts/checks/traffic_harness.sh` | this game's side only, as an optional report-only check |

## Running it

Build once: `cargo test --profile gate --features dev-harness -p ob-game-dev --lib --no-run` and
`cargo build --profile gate -p devprobes --bin traffic_walk_lanes` (the scripts find both under
`$CARGO_TARGET_DIR/gate` or `/release`; `TRAFH_LANES` names the probe binary directly).
`NFSU2_ROOT` must name the game files (scripts/local.env).

```
# this game only, 3 seeds x 120 s, free roam standing (about 15 s of wall time)
tools/parity/trafh.py run --out OUT --scen stand --seeds 0-2 --seconds 120
# both games: 3 seeds here, 3 boots of the original (each about 1 min of boot plus the run)
tools/parity/trafh.py run --out OUT --scen bot --seeds 0-2 --seconds 300 --wine <your wine copy> --display 231 --runs 3
# the statistics of any tables (a folder or files; side by side by the `side=` of each header)
tools/parity/trafh.py stats OUT
tools/parity/trafh.py stats --json OUT/ours-stand-s0.tsv
# before / after a change: one column per folder and side
tools/parity/trafh.py stats --by-dir BEFORE AFTER
# the optional check (report-only; not in the fast or full sets)
scripts/checks/traffic_harness.sh OUTDIR
```

Scenarios (`--scen`):

| Scenario | This game | The original |
|---|---|---|
| `stand` | career free roam (stage 1), the player standing at `TRAFH_AT` (default 462.4, −46.2, heading −20.2°, the garage exit) | the stage-1 save's free roam (the same spot), the player standing |
| `bot` | free roam, the scripted player on the route from that spot (`OUT/route.tsv`) | the same route, the same player rules |
| `outrun` | (not yet, #419) | an encounter car's challenge taken from free roam, the throttle held (see below) |
| `qr:circuit`, `qr:sprint`, `qr:drag` | Quick Race of that mode, its first track, traffic level 3, from the green; the player holds the throttle (`TRAFH_DRIVER=auto` the autopilot), in a drag the drag bot | the same through the menus (the mode list position is assumed for sprint and drag; check `OUT/*.nav/menu-*.png`, `--menu` overrides) |
| `career:drag1` | (native only; this game's side is the dev flow `firstdrag`) | the career's first drag (STAGE_1_DRAG_1, Bayview drag 4201) from the harness save (right after the first win): the player put on the event's trigger, the race dialog taken (the drag tutorial skipped), the drag bot from the green; the run ends at `--seconds` or when race status leaves 4 (keep `--seconds` under the player's finish, about 50 s: the results screen's 30 Hz limiter fails the frame-rate guard) |
| `qr:streetx` | Quick Race Street X, no traffic; `TRAFH_TRACK_ID=4602` takes the track the original's harness save opens on (Industrial Park Track 2; this game's fresh profile has it locked) | the same through the menus (Street X is the fifth mode; the run is refused unless race type 0x89E7B0 reads 1, as observed for Street X) |

`--track N` picks a Quick Race's track: N Right presses on the track list (0 the first; with the
harness's save, circuit 1 is 4001 Outer Ring, circuit 0 is 4014; `TRAFH_TRACK` on this game's side). The
original's table header carries `trackpos=N`, this game's `track=<id>`.
`TRAFH_TRACK_ID=<id>` picks a track by id on this game's side (opened if locked), `TRAFH_SAVE=<native
save>` loads that save as the profile instead of a fresh one. A race's tables list the rivals' cars as
`# rival` lines (model, performance rating and class, mass, upgrade state, hull half box), the
original's also the racers' car pointers once (`# ptrs`), which its rivals' target column names.
`tools/parity/racerstats.py` summarises the rivals of race tables (car / wall contact episodes,
AvoidAvoidable episodes, lap times, speed at 1 / 2 / 3 s), rows thinned to one per 0.2 s so both
games' polls count alike.

`run` options: `--seeds` (`0-2`, `0,4,7`; 0 is the default stream, n the traffic seed knob
`NFSU2_TRAFFIC_SEED`; a seed over 0 also seeds the shared generator as a boot of its own, so
the pool's models differ as between boots of the original; `TRAFH_BOOT=0` keeps the default), `--seconds`, `--wine COPY --display N --runs N` (the original's side;
the copy must be your own: native.py refuses the shared one), `--native-only` (keeps this game's
tables, adds boots of the original; `bot` needs this game's `route.tsv` first), `--again`
(re-run boots already there), `--bin` (the test binary). The original seeds its generators from the
clock at boot, so each boot is an independent sample; this game's seeds are fixed streams.
This game's side runs under `scripts/checks/home_mask.sh` (the player's folders hidden); the
original's under fastgpu.sh (private Xvfb display, no sound, stopped by PID at the end), on DXVK
(`--wined3d` only on request: about half the original's rate). The original's side runs with
every frame 1/60 s of game time (`--fixed-fps 60`, the default: the parity cave, free running;
its AI counts frames, and this game's world ticks at 1/60 s, with DXVK's frame cap at 60 holding
it near real time), so the machine's frame rate does not change it; `--fixed-fps 0` runs it in real time (an outrun's default). Each boot is checked
by the frame-rate guard (docs/developing/parity-harness.md "Renderer and frame rate"): a fixed
boot must keep the cave in place and run at least N − 1 world updates per game second, a real-time boot at least 100 fps and 95 % of
real time (`--min-fps` / `--min-rate`); a boot that fails ends with the table line
`# fps … valid 0`, is kept aside as `native-<scen>-r<k>.slow`, not counted, and `run` exits
non-zero. Fixed and real-time tables are reported in separate columns (`native-fixed60`,
`native`). Read that page's "valid native
measurement" rule before quoting a native number.

Output in OUT: `ours-<scen>-s<seed>.tsv`, `native-<scen>-r<k>.tsv` (+ `.log`, `.nav/` screenshots),
`*.ann.tsv` (the lane columns), `route.tsv`, `report.txt`.

## The table

One header line `# trafh 1  side=ours|native  scenario=…  seed=…  level=…  driver=…  routes=…`
(a native table also `fixed=N`, 0 in real time),
then tab-separated rows, one per traffic car per sample, plus a row `P` for the player:

| Column | Meaning |
|---|---|
| `t` | game seconds from the start (free roam: the first logged tick; a race: the green) |
| `car` | the car (this game: its pool slot; the original: its car pointer) |
| `model` | its model (car record name) |
| `mode` | 0 not placed (parked or paused), 2 TrafficMover, 3 MeloMvr, 4 BeltMover; −1 the player |
| `x y z hd speed` | place, heading in degrees, speed (m/s; on the BeltMover the belt's) |
| `lane` | the game's own lane number for the car's walk (each game's numbering; for comparisons use the annotated `nlane`) |
| `action` | 7 Drive Traffic Lane, 2 Avoid Cars, 17 Obey traffic intersections; others as the original's action type |
| `target` | while avoiding: the tracked car (`P` the player, `R<k>` a racer) |
| `stopped active brake` | stopped for good, active (car +0x550), the brake-light flag |
| `ev` | `S` spawn (placed after not being placed, or moved over 40 m since its last row), `D` despawn |
| `note` | the player row: the driver and, for the bot, `state:lead` |

Rows with `mode` −2 are the AI racers. In free roam they are the encounter cars out (`R<k>`, the
original's world list slot): `lane` is the mover (4 the BeltMover, 3 the MeloMvr, 1 physics),
`action` the racer action type (19 the pursuit's "Drive at offset", 1 AvoidAvoidable, 6 JustDrive,
0xB IJustGotHit, 9 GetUnstuck), `target` the car that action tracks and `note` the goal (`goal9` the
pursuit); the statistics read them as `enc_*`. In a Quick Race they are the race's rivals (below).
The traffic statistics leave these rows out.

Lines `# rec T0 KINDS MAX` are the contact census (after a `# contacts` line, which says the census
was on): each car-car contact record that involves a traffic car, written when it ends, with the
time it was first seen, the kinds of its two cars (`P` the player, `R` a racer, `T` traffic) and its
largest summed pushes (record +0x60, the value the traffic's stuck test compares with 30). The
original's side reads the pair list 0x86B490 (pair +0x238 / +0x23C bodies, +0x244 record) each
sample, outside races only; this game's reads its collision field each sample (free roam and races).

In a Quick Race the race's rivals add rows `R<k>` with mode −2: `lane` the drag lane record (controller
+0x360, planner +0x30C), `action` the rival's action type (controller +0x6F8 → +0x204; this game: its
action's type, 7 the drag lane action), `target` its tracked car, `stopped` totaled (car +0x964),
`active` a live contact record (the body's record count, car +0x3C → +0x18, a wall or a car) and the
note `frac=` the road fraction (car +0x8F8; the original also `a780=` controller +0x780, the drag
chooser's type-0x12 test, and `cn=` the record count) and `imp=` the largest summed pushes (record
+0x60, the drag got-hit proposal's 8.33 test) of the rival's live contact records with a racer (the
original: the collision pair list 0x86B490 walked as 0x5A0830 does). The statistics read them separately
(`rival_*`): finish times (this game's note `fin=`; the original's first sample with "Stop driving",
type 0x10, past 0.85 of the road: every racer takes it when the race ends, a finisher at its finish),
the road fraction at 30 s, totals, the share of moving samples
over 1 m off a lane centre, and per contact episode the time back within 0.5 m of a lane centre after
it (10 s at most), the offset 1 s and 3 s after, and the action types in the second after it begins.

This game writes every second 1/60 s tick (30 a second, `TRAFH_EVERY`); the original's poll
reads about 20 samples a second of game clock. The statistics are per sample or per second, so the
rates compare.

`traffic_walk_lanes --trafh` adds, to placed traffic rows and racer rows, `nrec nlane off wrong`: the nearest lane centre line running the
car's way within 8 m (record id, lane 2–9), the signed offset from it (right positive), and whether a
lane running the other way is nearer.

## The statistics

Per run, then per side as `mean [min-max] (runs)`; `*` marks a metric whose ranges do not overlap
(both sides with two or more runs). Placed = `mode > 0`.

| Metric | Meaning |
|---|---|
| `placed`, `within100` | placed cars per sample; share of placed rows within 100 m of the player (density) |
| `mode2/3/4` | share of placed rows per mover |
| `sp_p10/p50/p90/max`, `stopped` | speed distribution of placed cars; share under 0.5 m/s |
| `act_*`, `actions` | share of placed rows per action; `avoid_player` those tracking the player |
| `avoid_player_per_min`, `avoid_player_swerve`, `avoid_player_stop`, `avoid_player_len_p50` | Avoid Cars episodes (≥ 0.5 s) tracking the player per minute; the share that swerve (over 1.5 m off the lane or onto another lane) or stop; their median length |
| `brake_moving/standing` | brake-light share at ≥ / < 0.5 m/s |
| `spawn_per_min`, `despawn_per_min`, `spawn_d_*` | placements and parks per minute (not counting the first sample) and the placements' distance to the player |
| `long_stops`, `long_stop_max` | a placed car under 0.5 m/s for 30 s or more |
| `off_p50/p90`, `off_over1/2`, `wrong_side`, `off_unmatched` | lane offset of placed cars at ≥ 2 m/s (absolute), shares over 1 / 2 m, nearer a lane running the other way, no lane within 8 m |
| `lane_not_own` | share of those samples whose nearest lane is not the game's own lane for the car (both read as 2–5): a lane change under way |
| `lane_changes_per_car_min` | runs on one (record, lane) held ≥ 1 s; a change = the next held run on another lane of the same record within 2 s; per minute of moving car time |
| `lane_change_back_5s` | a lane change and back to the first lane within 5 s (issue #122 item 3) |
| `lane_excursions`, `lane_excursions_near_player`, `lane_excursions_per_car_min` | a short excursion: held ≥ 1 s on a lane, 0.2–5 s on another lane of the same record (not necessarily held), then back on the first and held ≥ 1 s (the near-player count: within 40 m) |
| `lane_changes_near_player_per_car_min` | the same for cars within 40 m of the player |
| `jam_share` | samples with ≥ 3 placed cars under 0.5 m/s within 30 m of each other |
| `jam_episodes`, `jam_cleared`, `jam_permanent` | jam spans ≥ 5 s; permanent = lasting ≥ 60 s to the end of the run |
| `jam_first_s`, `jam_permanent_from_s`, `jam_cleared_mean_s` | time to the first jam, to the permanent one, mean length of the cleared ones |
| `freeze_from_s` | the placer silent (no placement) for ≥ 120 s from then: the run froze |
| `mutual_share`, `headon_stops`, `headon_pairs`, `headon_to_end`, `headon_max_s` | samples with a mutual Avoid pair (each the other's tracked car); such pairs both standing ≥ 5 s, the distinct pairs among them (a stand split by a passing car counts once), those to the end, the longest |
| `player_speed_mean`, `player_km`, `bot_overtakes`, `bot_follow_share` | the player's driving |
| `follow_episodes`, `lead_lane_moved`, `lead_and_back`, `lead_avoids_player` | the bot's follow / overtake episodes per lead car, and the share in which that car's nearest lane changed, changed and came back, or it tracked the player in Avoid Cars, from the episode's start to 5 s after its end |
| `models`, `pool` | model shares over the placements, and over the pool's cars |
| `avoid_racer` | share of placed traffic rows tracking a racer in Avoid Cars |
| `enc_traffic_contacts`, `enc_traffic_hard` | racer–traffic contact records per 5 minutes, and those whose pushes passed 30 (the stuck test's limit); `player_…` and `traffic_…` the same for the player and traffic pairs (needs the census) |
| `stops_for_good` | traffic cars stopped for good (`stopped` 0 → 1 while placed) per 5 minutes |
| `enc_out`, `enc_mode4`, `enc_within100`, `enc_player_d_p50` | racers out per sample, their share on the BeltMover, within 100 m of the player, their median distance from it |
| `enc_act_avoid`, `enc_avoid_traffic`, `enc_act_hit`, `enc_act_unstuck` | racer samples in AvoidAvoidable (of them tracking traffic), IJustGotHit, GetUnstuck |
| `enc_speed_p50/p90`, `enc_traffic_within30`, `enc_m_per_min` | racer speeds off the belt, traffic cars within 30 m of a racer off the belt, metres a racer drives a minute |
| `rival_traffic_touches`, `rival_touches_sameway`, `rival_touches_oncoming`, `rival_sameway_passes` | a Quick Race's rivals and the traffic: touches (the centres under 3 m on the straight line between two consecutive samples, both cars moving; one per pair until it has been apart for 1 s), same-way (headings within 90°) and oncoming, and the rivals' passes of same-way traffic (within 30°: ahead to behind between two samples, under 6 m to the side). The line between samples keeps them independent of the sampling rate: the original's poll reads 3–15 samples a second, and a count of samples under 3 m misses most of its short touches at the lower rates (this game's tables thinned to 3 a second count 2.7 such touches where the line counts 8.4) |
| `game_rate` | the original's game seconds per wall second over the run (`# rate` line); under about 0.98 the original got fewer frames than its own rate (a loaded machine): leave that run out |
| `enc_wrong_side`, `enc_off_over2` | racers nearer a lane running the other way, or over 2 m off a lane (the lane columns) |

## The player bot

The same rules on both sides (`Bot` in the test, `trafbot.py`), binary keys, a decision every 50 ms of
game time: drive the route (a forward traffic lane's line, a point every 5 m, junctions by a fixed
seed, from the start spot) at 22 m/s, steering to a point 8–30 m ahead (6 m + 0.6 s × speed). A car
ahead within 60 m and 2.2 m of the bot's line, not oncoming, is followed (speed = its speed + 0.5 ×
(gap − 10 m)); after 4 s within 15 m the bot overtakes 3.5 m to the left of the route at the car's
speed + 6 m/s (at least 12) until 12 m past it (15 s at most), then returns to the line. Stuck (gas,
under 0.5 m/s for 3 s): 2 s of reverse with the steering mirrored. The drag bot holds the throttle,
shifts up at 1.5, 3.2, 5.3, 8.0 and 11.5 s and taps left (else right) when a car is within 50 m
ahead in its lane and the side lane is free; with `--ram` (`TRAFH_RAM=1`) it also taps toward a rival
beside it (within 6 m along, 1.8–6 m across) every 4 s from 2 s, so the rivals meet contacts to react to;
with `--shove` (`TRAFH_SHOVE=1`) the player's car is put beside a rival at 8, 14, 20 and 26 s (the
rivals still racing in turn, 1.7 m to its right, then its left, with its velocity plus 3 m/s towards it;
the original's car through place.py, the rival's place and velocity read with the game stopped in the
frame of the put: the poll's own reading is up to a sample old and put the player 2–4 m behind the
rival), a contact both games meet alike. The two games' players do not keep the put speed alike:
in the 0.6 s after the put the original's runs about 2.5 m/s slower than the rival, this game's about
1.4 m/s (at the late, fast shoves it keeps pace), so this game's contacts last longer and sum more
pushes; compare the rivals' reactions per contact strength (`imp=`). The original gets the keys through xdotool on its
private display, so its reactions lag this game's by a few milliseconds.

The drag bot's timing in the original: a Quick Race table's t = 0 is the green (the world clock less the race
clock, `[0x890118] + 0x14`, i32 in 1/4000 s, read in one request when the poll sees race status 4; the line
`# green`), as this game's t = 0 is its first update at race clock ≥ 0. The up-shifts come from their own
thread (`ShiftClock`), which reads only the game clock and taps Left Shift when a shift is due. Until
2026-12-21 the original's t = 0 was the poll's first sample after its set-up (0.02–1 s after the green: the
menu's waits can hide the green) and its shifts were sent from the poll (a sample takes 0.1–0.2 s), so they
landed about 0.2 s late; with this bot's early shifts (all graded 0, near 2200 rpm of 6400) every late shift
kept first, second ... gear longer and the original's player looked about 10 % faster from 1.5 s on. Tables
from before then are not comparable on the player's speed after the first shift or on the rivals' times
(see docs/evidence/ai-gaps-420/measurements.txt, "Quick Race drag: the player's acceleration").

In a drag, the player's note is `drag:g=<gear>:r=<shown rpm>:q=<last up-shift grade>:c=<clock>` (car +0x434,
+0x440, drivetrain +0x68; the original with `TRAFH_NAT_GEAR=1`, also `dg=` the drivetrain's gear +0x3C), and
the rivals' notes start with `g=,q=,r=` (this game: `,g=,q=,r=` at the end). Both tables write
`# dragmeta`: the race difficulty (0x89E7F4), the player's shift-window scale (drivetrain +0xE4), the rivals'
clutch factors (+0xE8). `TRAFH_DRAG_SHIFTS=a,b,..` (this game) sets the drag bot's shift clocks.
The original's drag table (with `TRAFH_NAT_GEAR=1`) also writes `# racerinfo` once: per racer info (0x89E810,
0x940 each) its performance object (+0x20): car type, rating (+8), fitted parts (+0x330, 0x44 flags) and
nitrous level (+0x2E8), as the rival match 0x5B7580 left them; this game's `# rival` lines carry the rating.
`TRAFH_NAT_UP=1` (the original, any scenario) writes `# playerup` once: the player's drivetrain (car +0x34 → +0x4C)
rear torque share (+0xEC) and up-shift rpm by gear (+0x84 + 4·gear, neutral at index 1).

## Road entries in the note

For a look at what each traffic car sees (0x6148F0's road entries, docs/formats/ai.md "Road entries"):
`TRAFH_ENT=1` (this game, a dev-harness build) writes each traffic row's note as the entries probe's
line of the car's last think (`L<lane> k=<car>:s:off:across:along:closing:side:step:d:x:lateral …
@<own walk point's place> pt=<record>:<cp>:<metres past it>`, the own entry `*`, players and racers
as negative ids); `TRAFH_NAT_ENT=1` (the original) writes `L<lane> own=s:off:across:along tg=s:off:across:closing
pt=<record>:<cp>:<metres past it>` from the entries the car's last think left (planner at controller
+0x54) — its own entry and the tracked car's, `off` off the planner's lane as 0x402ED0 reads it. The
original's poll then reads about half as many samples a second; the statistics are per sample.
`TRAFH_LANE_FALLBACK=1` (this game, a dev-harness build) writes a line `TRAFH_LANE_FALLBACK <record id>
<cp>:<backward> <lane> -> <lane>` to the run's log each time the lane check finds no lane it may change to and
takes the lane at the car's place (0x428720's fallback, docs/formats/ai.md "Lane request").
`tools/parity/trafh_waitline.py A B …` compares where the head of each queue stands at the free-roam
intersections (Obey traffic intersections, under 0.5 m/s): per approach of A's tables, the median place
along the heading of B's less A's.

In a Quick Race, `TRAFH_NAT_PREGREEN=1` (the original) logs the traffic before the green, from the
menu keys on (the scene and the countdown pass during them), to `<table>.pregreen`: every poll the game
clock, the race status and per car `pointer:mode:speed:brake:+0x210` (the driver's brake input car +0x30
→ +0x214; +0x210 is not known to be the gas). With `TRAFH_NAT_PREGREEN_RACERS=1` it writes instead, every
few ms from the menu keys to 16 s after the green, `R` lines: world clock, status, race clock (s), and the world
list's first four cars (the player and the rivals) as `pointer:speed:gear:shown rpm`. `TRAFH_NAT_PREGREEN_AFTER=s` keeps
the plain `.pregreen` lines s seconds past the green (every 0.02 s there; race status 4 included). The original's table ends with `# torn action reads N`:
samples whose action pointer changed between the pointer and the type read (an action switch; the
freed object's type is not logged, the action column says −1).
`TRAFH_HNODE=1` (this game, in a race) and `TRAFH_NAT_HNODE=1` (the original) add a line per sample `# hn t clock record point coordinate forward-speed x y z vx vy`: the human controller's road node (record id, control point; the original's controller +0x0C), the player's race coordinate (+0x8FC), +0x42C, place and velocity (docs/formats/ai.md "Human controller's branch switch"). In a Quick Race other than drag, `--route FILE` on the original's side has the scripted player drive that route (e.g. this game's autopilot line from the `P` rows) instead of holding the throttle.

`TRAFH_PLAN=1` (this game) writes each traffic row's note as `st=<steering, degrees> la=<the look-ahead
point x,y> v*=<the plan's target speed> p=<the plan's first six points> w=<the walk: record:point/lane …>`,
the driver's view after the car's frame. `TRAFH_NAT_PLAN=1` (the original) writes the same view from each
traffic car's driver (car +0x30) as its last update left it: `st=<+0x1E0, degrees> la=<+0x224, +0x228>
i=<the first point ahead, path +0x1B4> n=<the path's count> p=<its first six points>` (path = driver +0x10:
count byte, points from +0x10, 0x10 bytes each; `tools/parity/trafh_native.py`). In a race both flags also end each rival's note with `,st=<degrees>,la=<x>;<y>,p=<x>;<y>|…` (the wheel angle, the look-ahead point and the driven path's first six points; the same driver fields). `TRAFH_NAT_WORLD=1` (the original) adds comment lines per sample: `# n` the player's place, facing and
road node (controller +0x0C: the point's place and race coordinate +0x08, as the placer 0x42E9F0 reads it),
`# c` each traffic car's race coordinate (+0x8FC) and `# w` the world's tracked count (+0x14), coordinates
(+0xE0 / +0xE4) and places (+0x80 / +0x90) that 0x5F12B0 / 0x5F0FC0 measure from, and the player's +0x8FC.
A placed car's `# c` at its spawn row less the player's is the placement's race-coordinate distance.

## The placer's tries

`TRAFH_PLACER=1` (this game, a dev-harness build) writes a `# try` line for each placer try
(0x42F910): the car's slot, whether it was parked, its race coordinate less the player's, whether it
was placed, the outcome (`ok:<reach measure>`, `jam` / `zone` for 0x42F800's 99999 refusal, `keep`
for 0x42ED4C, `reach`, `walk0`, `walk`, `stay`, `tries`), the player's race coordinate, the spacing and
the start (cursor, number of starts, 0x417D80), and a `# p` line per row set (countdown, cursor,
`slot:parked:race coordinate` per car). In the original, `TRAFH_NAT_WORLD=1` adds a `# p` line per
sample (placer world +0x118: countdown +0, cursor +4; `slot:car:<+0x77C><+0x77D>:<walk +0xC8>` per
traffic car; the start cursor +0x0C; 0x827ACC) and once a `# jn` line (the junctions with +0x0C bit
21, which make 0x40ABB0 park a car near its walk's end: none on 4001 and 4014). `TRAFH_NAT_PLACE=1`
counts the placer's outcomes in place (tools/parity/placecnt.py: 0x42F800 and 0x42E9F0 entries and
each way 0x42E9F0 gives up, stubs after the parity cave) and writes them as `# pc` lines. `TRAFH_NAT_PLACE=drag` counts the drag path
instead (0x42E620 entries, no point 0x42E6CA, the gate 0x418110, its car check 0x411060, placed
0x42E77C). `TRAFH_NAT_TRIED=1` logs each placer try in place (tools/parity/triedlog.py, 0x42F800: the
car, the tick 0x865188 and the spacing table's first three floats) as `# tr` lines `t tick
car:tick:s0:s1:s2 …`. With `TRAFH_NAT_WORLD=1` a `# k` line per sample reads in one batch world +0xE0, the
player's +0x60 place and +0x8FC and each traffic car's `pointer:x:y:+0x8FC`, so coordinate and place
compare without the rows' read skew (~0.17 s). `TRAFH_NAT_REPLAN=1`
logs the racers' re-plan test in place (tools/parity/replanlog.py, hooked at the green): every
0x41BFE0 call of a car that is not traffic with its inputs (OUT-replan.tsv), every lane-record
reset after a road search (0x413860, OUT-reset.tsv), and counts five helper calls (0x40FC40,
both 0x40F6B0 callers, 0x410620, the first action's path 0x42AF0A) in a `counted calls` log line.
`TRAFH_NAT_HELPERS=1` adds the racer-AI helper reads to each rival's note (`gv=` goal vtable,
`wn=` walk count, `lk=` walk points on the driven path's point at the car, `ra=` seconds since
the action's path +0x1C0 stamp, which a path copy also moves, so it is no count of fresh plans:
`TRAFH_NAT_REPLAN` counts those; `lr=` lane record) and `g94=` / `t7a0=` to the first rival;
`TRAFH_HELPERS=1` gives this game's side its `wn` / `lk` / `ra`. The
original's Quick Race menu taps can miss the Traffic Level row (three of ten earlier 4001 runs raced
at Minimum, one with Difficulty set to Easy instead): `trafh_native.py` reads the race's level
(0x89E7A8) at the green and fails a run whose level is not `--level`.

## Screenshots, horns, outruns

- `--shots N` (`run` and `trafh_native.py`): the original's bot takes a screenshot of the car it
  follows (within 15 m), at most N, 20 s apart, into `native-*.nav/follow-*.png` (tail and brake
  lights at night, in rain when it rains).
- `--audio`: the original's sound goes to `native-*.wav` (fastgpu.sh's null sink: nothing is heard)
  and its sound instances to `native-*.events.txt` (native.py's EventWatch).
  `tools/parity/trafhorn.py TABLE [EVENTS]` finds the moments the traced horn test holds in a table
  (CARSFX_TrafficHorn 0x47E6E0 / 0x475B30: an oncoming placed car within 20 m of a player over
  15 m/s), the horns that rule gives (3 s per car, a 0.3 draw or 5 s since the last horn), and with
  EVENTS the horns the original played (ENV_STATIC variants 5–7) and how many fall on such a
  moment.
- Outruns, the original: `trafh_native.py --scen outrun --save <a save with encounter cars>
  --profile <its name>` follows an encounter car out with the throttle held (a key) until the career
  offers the challenge, takes it, chases the rival (throttle held, steering at it) and logs the table with the race type in the player's note
  (`race_type7` while the outrun runs). The parity cave's outrun start (outrun_traffic_p12) died in
  every recording here (three tries, with and without the table poll beside it), so this start
  uses no cave. This game's side has no outrun session; `tools/parity/par2trafh.py OUT
  [native]` turns any parity record with traffic fields into a table (e.g. `parity.py clone`).
- Older native walk logs (trafwalk.py's native-walk.tsv): `tools/parity/walk2trafh.py LOG [scenario]`.

## Limits

- The original's side needs a Wine copy and runs in real time (boot about 1 min); this game's side
  runs about 12 times faster than real time.
- `stand` in the original is the save's resume spot; `TRAFH_AT` moves only this game's player.
  `--at` moves the original's.
- The lane columns need the developer probe; without it the lane metrics are left out.
- Quick Race sprint and drag in the original go through assumed menu positions (check the menu
  screenshots); only the circuit's menu path was checked.
