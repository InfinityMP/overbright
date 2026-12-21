# Re-simulating a run: the verifier library (`ob-verify`)

A run on a board is there because it was driven, not because a number was sent. The crate `crates/ob-verify` takes a
run file (docs/modding/asset-format/runs.md) and the operator's own game data, re-simulates the run headless from its
recorded inputs on the world crate (`ob-world`) and returns a verdict. It never trusts what the run says about
itself: the result it reports (finish time, place, laps) and the root hash are the re-simulation's own. The game's
test runs, Studio and the server's verify worker ([verify-worker.md](verify-worker.md)) use the same library.

## Where it sits

`ob-verify` is a package directly above `ob-world` (`scripts/checks/crate-layers.txt`): it depends on `ob-core`,
`ob-map` (the run format), `ob-sim` and `ob-world`, and has no window, GPU, audio or pad crate in its tree (`forbid`
line). The game names it; nothing below it does. Building the world a run starts in needs the game's data and the
mods in force, so the library asks a **world source** for it (below); the game has one
(`crates/ob-game/src/enh/verify.rs`, for test races), and a server builds its own from the operator's copy of the game (`ob_operator::OperatorSource`, docs/developing/operator-data.md, #729).

## The API

```rust
pub fn verify(bytes: &[u8], here: &Here, source: &mut dyn WorldSource, limits: &Limits) -> Report;

pub struct Here { build: String, math: u32, data: u64, settings: String }   // Here::this_build(data, settings)
pub trait WorldSource { fn start(&mut self, run: &RunFile) -> Result<Start, String>; }
pub struct Start { world: ob_world::World, kb_steer: Option<(f32, f32)>, hydraulics: u8 }
pub struct Report { verdict: Verdict, ticks: u64, outcome: Option<Outcome>, root: Option<u64> }
pub enum Verdict { Identical, Differs { tick, what }, Refused(Refusal), GhostOnly(GhostOnly) }
```

`Verdict::words()` gives the plain message, `Verdict::code()` a stable word (`identical`, `differs`, `refused`,
`ghost-only`) for logs and a server's records.

| Verdict | When |
|---|---|
| `Identical` | Every line the run claims came out the same in the re-simulation. `outcome` holds the re-simulation's result (finished or not, the player's time, place, best lap and lap times); `root` the xxh3 of the world's state file body after the last tick. |
| `Differs { tick, what }` | The first line where run and re-simulation part. `what` names it: a car's position, rotation, speed, lap/checkpoint/place, wheels or drive fields (both values), the state hash, an event, a result row (finish time, place, best lap, laps), the tick's length, or a run that goes on after the re-simulation ended (or ends before it). |
| `Refused(…)` | Not re-simulated: not a complete run (`NotARun`), past a limit (`Limit`), another build, math, gameplay data or settings (`Build`, `Math`, `Data`, `Settings`), an input the game does not make (`Input { tick }`), a run this source or the world alone cannot start (`CannotHere`), or the world stopped with a panic (`Stopped`: a bug, the run is not judged). |
| `GhostOnly(…)` | The run has no inputs (`NoInputs`), or is an earlier release's (`EarlierRelease`: no `math=` or no `build=`). It plays as a ghost everywhere and is never re-simulated. |

## Reading

`RunFile::read` refuses before it parses anything when the file is larger than `max_bytes`, has more than
`max_lines` lines or a line longer than `max_line`, is not UTF-8 or does not start with `OBSIM`. Then every line is
parsed once; any tick number at or above `max_ticks` refuses the file; the `I` records must count from tick 0, one
after the other; the file must be complete (`ob_map::tools::map::sim::complete`, runs.md 3.4) with one `I` per tick;
a state hash interval other than every tick or every 60 is refused. Each input is checked to be one the game makes:
a tick longer than 0 and at most the frame clock's 3/60 s cap, throttle, brake and handbrake in 0..1, steering in
-1..1, a wheel range in 0..3600 degrees, only the four press bits. Refusal messages quote at most 300 characters
of the file.

The header's portable-run keys (`build=`, `data=`, `settings=`, `rules=`, `inputs=`, runs.md "Portable runs", #706)
are read from its words with the format's rules; a malformed one refuses the file. Then, in this order: no
`inputs=1` or no `I` records → ghost only; `math=` below this game's or no `build=` → ghost only (an earlier
release); another math, build, `data=` or `settings=` than `Here` → refused, naming which.

## Re-simulation

The source builds the world the run started in (the game's: the header's seed, the start-up's draws, the map mod's
race on its base event's set-up, then `Game::run_world` hands the race to an `ob_world::World`). For each `I`
record, in order:

1. **The tick's length.** The native frame clock (`ob_core::frame_clock::FrameClock`) gives every tick its length
   from the world's rate before the tick (`World::tick_rate`: a start scene's 1/30 s, else 1/60 s), whatever the
   display's frame rate was. The clock's carry runs on from the game's start, so the verifier starts with every
   carry the clock can reach and keeps those that give the recorded length; when none is left the run differs at
   that tick ("the tick's length"). A run made to tick longer or shorter (a slowed or hurried clock) is caught.
2. **The inputs.** `World::replay_tick` puts the tick back as the game's input phase does with a run's feed: the
   presses first (one a tick: the camera, a gear shift, the reset under its gate; `World::press`), then the
   recorded controls through Keyboard Steering's ramp and the hydraulics, the look-back let go, and the world's step.
3. **The file.** The world crate's run file writer (`ob_world::stream::Streamer`, with the run's channels) writes
   the tick, and each line is compared with the run's next line as it is written; only the line being written is
   held. The run's header, its `I` records (they are what was put back) and its problem marks (`E … mark`, the
   player's notes) are not compared; a state hash is compared without its root column (the recording game's root
   covers parts of the game the world does not hold; the cars' exact-bits hash is compared every tick it is
   written).

The re-simulation ends when the race ends by itself (its results and `END finish` are compared with the run's) or
when the inputs run out (the run's own end word is written, so a claimed finish with result rows the
re-simulation never reached differs there). A line the run has beyond the re-simulation's last differs too.

The same run re-simulates the same at any display rate: the ticks are the run's, their lengths the frame clock's,
not the display's (`the_same_run_at_any_display_rate_is_the_same_file_and_verifies`).

## Runs with sound

A run recorded with sound (`sound=1`) is re-simulated as any other. With sound the game's tick makes the audio
objects' random draws (`Game::audio_sounds`: turbo, stitch layers, stereo, horns, bottom-out, EA Trax's pick), and
natively those draws are on the shared generator (the original's 0x7EA624, `World::rng`; docs/original/rng.md). The
world crate has no sound, so it does not make them. That does not matter for what a run compares: during play the
shared generator's readers are the camera director, the weather's gusts and lens drops and the hull support's visit
stamp, and none of them reaches a car, an event or a result line. The cars, the AI, the traffic and the drivetrain
draw on the race's world generator. So a run recorded with sound and the same run without it have the same lines;
only the H records' root column differs (it covers the game's whole state, the shared generator included), and the
root column is not compared.

Two tests hold this. If either fails, a gameplay read was wired to the shared generator and runs with sound must be
refused again:

- `ob-world` `the_shared_generator_reaches_nothing_a_run_compares` (no game files): the public check's car on the
  flat world, the shared generator changed before every tick, writes the same run file line for line at 30, 60,
  120 and 200 fps, compared as a re-simulation compares (the root column left out). The root column covers the
  shared generator (the `world` part of the state hash, as the game's own hash does) and moves with nothing else:
  with the generator held aside every part of the root is the same every tick.
  `a_whole_race_is_the_same_file_whatever_the_shared_generator_holds` (needs `NFSU2_ROOT`) does the same for a
  whole race (start scene, countdown, race and results).
- The game's `runs_recorded_with_sound_re_simulate_on_the_world_alone` (needs `NFSU2_ROOT`): a map test race
  recorded with sound and without it has every line but the root column the same, rules off and verified, at 30,
  60, 120 and 200 fps, and the run with sound verifies `identical` on the world alone.

### The sound's own generator under the verified rules

With the rules off the number of sound draws depends on things outside the run: when the device reaches a song's
end (the EA Trax pick that follows), the playlist settings and the own-music option, which stream files exist, and
the audio's history when a race loads. So with the rules off the root column, and at a race load even the world
seed and the start scene's pick, follow the sound. Under a verified session's rules (`SessionRules::verified`, never
on in single player) the game makes every sound draw on a generator of the sound's own (`Game::sound_rng`, the
audio's `session_rng`, a fixed seed and no draw from the shared generator):

- the tick's sounds (`Game::audio_sounds`' window: turbo, stitch layers, stereo, horns, bottom-out, EA Trax's
  pick, the boot's first pick included);
- the speech library's seeds (the audio start 0x4866F0 and MixMap_Select 0x486A2C);
- the in-game audio load's draws (0x464217, 0x45CADE × 3), early or late, CARSFX_Stereo's rolls (0x4765F5 × 9) and
  SfxCtlEngine's (0x46F5AB / 0x46F5BC × 4), made while a race loads.

The main menu car's draw (0x6383A5) then comes right after the start-up's draws, as without sound. The mixer's
posted voices are left out of the root under the rules (their resampling step follows the device's rate). So a
verified run is the same file, root included, with sound on, off, no mixer at all, a 44.1 kHz mixer or a song that
ends early, and its shared generator is the one the run has without sound
(`a_verified_run_is_the_same_file_whatever_the_sound_does`, `a_verified_run_has_the_same_hashes_with_sound_on_off_or_no_device`).
With the rules off every one of these draws stays on the shared generator at the original's sites and in its order
(`driven_record_with(OFF, true) == driven_record(..)`, `tests/rng.rs`, the gate's parity).

## Limits

| Limit | Default | What it bounds |
|---|---|---|
| `max_bytes` | 64 MiB | The file (a four-racer race with traffic is about 3.3 MB; runs.md 11). |
| `max_line` | 64 KiB | One line, so one frame's cars. |
| `max_lines` | 2,000,000 | The lines. |
| `max_ticks` | 108,000 (30 min) | Every tick number in the file, so the re-simulation's work. |
| `max_seconds` | 120 s | Wall-clock time of the re-simulation, checked every tick. |

The budget (#727): a three-minute run (10,800 ticks) re-simulates in 20 s or less on the reference CPU named in the
performance budget page. `scripts/checks/verify_budget.sh` measures it ([the time check](checks.md#the-re-simulation-time-verify_budgetsh-727-run-by-hand-on-a-quiet-machine)),
on a quiet machine, as two numbers: the check's car on the flat world and a time trial of the game's own track on the
operator's copy through the real worker.

Memory is the file, one `Input` per tick (about 60 bytes) and the world; the comparison holds one line. A panic
inside the world is caught and refused (`Stopped`), so a hostile file cannot take the verifier down; the server's
worker runs it in a locked-down process of its own ([verify-worker.md](verify-worker.md)).

## Tests

- `crates/ob-verify/src/tests.rs` (no game files): runs recorded on the world alone with the public determinism
  check's synthetic car on a flat world (`ob_world::public_check`). A recorded run verifies (with its outcome and
  root); the same run recorded at 30, 60, 120, 144 and 200 fps is the same file and verifies; one changed input is
  caught at its tick; a forged pose, state hash, tick length or claimed finish is caught at its tick; another build,
  math, data or settings is refused in words; a run without inputs or from an earlier release is a ghost only; a
  run with sound verifies; one the source cannot start or one whose source panics is refused; an input the game does not
  make is refused at its tick; each limit refuses; 600 damaged files (cut anywhere, bits flipped, blocks deleted or
  doubled, garbage and huge lines) return, never panic, and those that are not runs are refused without a tick
  re-simulated, each under 500 ms.
- `crates/ob-game/src/enh/sim_stream.rs` (needs `NFSU2_ROOT`): a race the game recorded re-simulates on the world alone,
  with sound or without it ("Runs with sound").
- `crates/ob-world/src/shared_rng_tests.rs` and `setup_tests.rs`: the shared generator reaches nothing a run
  compares ("Runs with sound").
- `fuzz/targets.rs` `run_verify`: the reader under the mutation engine and libFuzzer (docs/developing/fuzzing.md).

## Open points

- **The root column.** It is not compared: with the rules off it depends on whether the recording had sound
  ("Runs with sound"). Under the rules it no longer does; comparing it for `rules=1` runs from the same build, and a
  verified race started through the menus with sound open before the load, are open (#733).
- **Free-roam runs.** Free roam's traffic and street racers are the game's (`sim::session`), not the world
  crate's, so the game's source refuses a free-roam run (#689).
- **Keyboard Steering.** The ramp changes what the car gets from the recorded controls; it is not one of the
  `settings=` words (#706), so a run driven with it re-simulates only on a source that sets the same ramp.
- **The game's trials against the operator's source.** Proven (#734): a time trial the window game records at 30, 60, 120
  and 200 fps verifies `Identical` on `ob_operator::OperatorSource` (`crates/ob-game-dev/src/tests/trial_parity.rs`).
