# Same result on any PC

Overbright's simulation (the cars, the physics, the traffic, the race rules) is built so that a tick gives the same
bits on every PC. This page says what that means, what has been checked and how, and what is still open. For the
rules and tools behind it see [Determinism checks for the simulation](../developing/determinism.md) and
[the checks](../developing/checks.md).

## What "re-simulates on any PC" means

A run file holds what the player did: the controls for every frame, plus a header with the setup. Feed the same
controls to the same simulation from the same start and you get the same race, tick for tick, down to the last bit of
every position and speed. "Re-simulates on any PC" means that holds on a different computer, a different operating
system and a different C library, not only on the machine that recorded the run.

It does not mean the pictures are identical. Graphics, sound and frame pacing differ between machines; only the
simulation is held to the same bits. The frame rate you play at does not matter either: the simulation steps on its
own clock, and a run gives the same result at 30, 60, 120 and 200 frames per second.

Since 0.11 the simulation uses its own math functions (`sin`, `cos`, `atan2`, `pow` and so on) in place of the ones
that come with the system, because those differ in the last bit between systems. Runs recorded by an earlier release
used the system's math: they still play as ghosts but do not re-simulate (see below).

## What is checked, and how

Each check below runs automatically; none of them replaces the others.

| Check | What it shows | Needs the game files? |
|---|---|---|
| Snapshot gate | The world's state can be written to a state file and restored in a brand-new process, and the restored world then runs on bit for bit like the one that kept going: the same hash on every tick and the same state at the end. Run for every kind of race and free roam at 30, 60, 120 and 200 fps and with an uneven frame schedule. | Yes |
| Cross-build gate | The same runs, built three ways, give the same hashes on every tick: for glibc (the usual Linux C library), for musl (another Linux C library) and for Windows, with the Windows build run under Wine. It also reads the compiled Linux build and fails if simulation code calls a system math function whose last bit differs between libraries. | Yes |
| Public check | A small check anyone can run from a clean copy of the source, with no game files: the math functions on two million inputs each, and a made-up car driven for 20 seconds on a generated flat floor, one hash per tick. The digests are fixed in the source. It runs on Linux and, with Wine, on the Windows build; it has not run on real Windows yet (see "Still open"). | No |
| Environment and order checks | Settings of the PC that could change a result are pinned or checked: the floating-point mode, the Rust toolchain, the order of hash maps and of folder listings, and any use of the wall clock in the simulation. | No |

A change to the simulation or to the world code makes the checks run the cross-build gate automatically.

## Portable run files

A run re-simulates on another PC only when everything the simulation reads is the same as when it was recorded. The
run's header says what that was: the simulation build (the release's version), whether the same-everywhere math was
used, a hash of the gameplay data (handling, collision, roads and gameplay mods; never a texture pack or other
looks-only mod), the gameplay settings that were not native (more or denser traffic, free purge, the outrun gap), the car it
was driven with and whether the run carries its controls.

When the game finds a difference it does not re-simulate, and the message names what differs: the build, the math,
the gameplay data or the settings. A replay without a window stops with that message; a test run taken over in the
window shows the run as a ghost instead.

A run is **ghost only** when:

- it was recorded without its controls (`inputs=` missing), so there is nothing to feed a simulation;
- it was recorded by a release before 0.11 (no build in the header, and the older math);
- its car is not in it: a run records the car it was driven with (a test car by its name; your garage's car with its fitted parts and performance upgrades), and a replay starts that car, not the one in the garage of the PC playing it. Only runs from development builds before that have no car in them;
- its car, or one of the car's parts, is not on the PC playing it (an added car or part from a pack that PC lacks): the game says which and shows the run as a ghost;
- it was driven with Keyboard Steering at another level than the PC playing it uses;
- the build, the gameplay data or the gameplay settings of the PC playing it differ from the recording's.

Studio's Runs page shows "re-simulates on any PC" or "ghost only" on each run's row; with gameplay mods in force it
reads "re-simulates on any PC (mods)", meaning the same mods are needed. The header fields are listed in
[Runs](../modding/asset-format/runs.md).

## Still open

- **Real Windows.** The Windows build is checked under Wine, which runs Windows code on Wine's own C runtime and
  system calls. Wine is not Windows: a pass shows the Windows build agrees with Linux under Wine, not on a real
  Windows PC. A workflow for a Windows runner is written but not turned on, and no run on real Windows has happened yet:
  tracked in [#691](https://github.com/j0braun/overbright/issues/691).
- **Other machines.** The checks cover glibc, musl and Windows-under-Wine builds on x86-64. Other processor types
  are not tested.
- **Runs across releases.** A run re-simulates only on the build that recorded it; the next release's run files
  need that release's build.
