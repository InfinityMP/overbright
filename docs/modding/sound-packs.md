# Sound packs

Overbright plays the car and world sounds from the same files as the 2004 game, in the `SOUND` folder of your game
folder. A sound pack made for the original works in two ways, and Overbright follows both.

## Packs that replace files

Most packs replace sound files in the game folder:

| Files | What they hold |
|---|---|
| `SOUND/ENGINE/CAR_xx_ENG_MB_EE.abk` | Your car's engine sound bank (`xx` is the engine's sound number) |
| `SOUND/ENGINE/CAR_xx_ENG_MB_SPU.abk` | The same engine for the other cars in a race |
| `SOUND/ENGINE/*.gin` | The engine recordings (accelerating, and `_DCL` decelerating) |
| `SOUND/ENGINE/SWTN_CAR_xx_MB.abk` | The shift and sputter sweeteners |
| `SOUND/TURBO/*.abk`, `SOUND/SHIFTING/*.abk`, `SOUND/NOS/*.abk` | Turbo whine and blow-off, gear changes, nitrous |
| `SOUND/IG_GLOBAL/*.abk` | Road, wind, rain, collisions, traffic |

Copy the pack's files over the ones in the game folder as its readme says (keep a backup of the originals) and
start Overbright as usual. Nothing else is needed: Overbright has no separate sound cache, and each start reads
these files again.

If you made **your own copy** of the game in the launcher (Game data › Make copy), the game reads its files from
that copy. Files you change or add in the game folder afterwards still win: at each start Overbright compares the
game folder with the copy and reads every changed or new file from the game folder. The log
lists them (`asset layer: … changed in the game folder since your own copy was made, read from the folder`).

## Packs built on the Car Sound Tuner

Many engine sound packs (for example the "engine sound pack" kind that gives each car its real engine) do more than
replace banks: they need the community's **NFSU2 Car Sound Tuner**. That tuner is an ASI plugin
(`scripts/NFSU2CarSoundTuner.asi`, loaded by an ASI loader such as `dinput8.dll`) that tells the original game,
from text files in `scripts/CarSoundData`, which engine bank, recording, shift, sweetener and turbo sounds each car
plays at each engine level. The packs then add new recordings and banks that only those files name.

Overbright does not run ASI plugins or other EXE patches. It can read the tuner's files itself:

1. Install the tuner and the pack into the game folder as their readmes say.
2. In the launcher, open **Mods** and turn on **Car Sound Tuner sounds** (the line shows once the tuner is in the
   game folder).
3. Start the game.

Off (the default) the game plays the 2004 car sounds, even when a tuner install is in the game folder. On, it reads
`scripts/CarSoundData` the way the plugin does:

- `CarTypeMapping/<CAR>.ini` (`[CarTypeMapping] CarDataMapping=`) picks a car's mapping row, by the car's name
  (`RX7.ini`, `MUSTANGGT.ini`); a car without a file keeps its original row.
- `CarDataMapping/<nn>.ini` gives each row's engine record, shift pattern and turbo record for Stock, Street, Pro and
  Extreme.
- `EngineData`, `DualGinsu`, `ShiftPatterns`, `SweetnerDataSet`, `TurboDataSet` and `AccelFromIdle` (`<nn>.ini`, 00
  to 99) hold the records themselves: bank and recording file names, volumes, rpm ranges and timings.
- A record without a file is the original's record of that number (counted round from the start past the
  original's last one), and a key a file leaves out keeps the original's value, as in the plugin.
- `scripts/NFSU2CarSoundTunerSettings.ini` with `EnableCarSoundTuner = 0` turns it off, as for the original.

The log says what was taken: `car sounds: Car Sound Tuner data from scripts/CarSoundData (N files; M car types
mapped)` and, with `RUST_LOG=info`, one line per car that plays another row. A key the plugin does not know (a typo) is named and left
out; `DualGinsu`'s `Unk0` is not used by Overbright and is named when a file sets it.

## Importing a pack into a mod

Studio's import dialog reads a tuner pack's folder and brings its engine recordings and the choice of recording per
car type into a mod, so the mod plays them without the tuner's folder or the **Car Sound Tuner sounds** setting
([studio.md](studio.md), "Sound importer"). Banks, volumes, rpm ranges, shift patterns, turbos and sweeteners are not
carried by a mod; the dialog names them.

## The pack's engine off the throttle

Many tuner records play one recording (`GinsuAccel`, `UseDualGinsu= 0`) over the bank layers of another of the
game's engines (`MainRAMBankName`, for example `CAR_02_ENG_MB_EE.abk`). On the throttle the recording leads
(`AEMSMix…` / `GinsuMix…`); off the throttle the game takes the record's fixed gains, `UnkFloat1` for the bank and
`UnkFloat2` for the recording, and low-passes the recording at the record's `Unk2` (in Hz; with full throttle it
opens to 24000 Hz). With `Unk2= 500` the pack's engine is muffled while the revs fall, as in the 2004 game with the
same pack (measured side by side: `docs/evidence/tuner-lift`). Earlier Overbright versions did not apply this filter,
so the bright recording stayed over the bank and the car sounded doubled when lifting off.

## When a pack is not heard

Look in the game's log file (`logs/game-<time>.log` in the app folder, [where the files are](../playing/platform-dirs.md#the-log-file-qollog_file)) for these lines:

| Line | Meaning |
|---|---|
| `sound bank SOUND/…: …; its sounds are silent` | A bank that is missing or not in a format Overbright reads. |
| `engine sound: SOUND/ENGINE/<name> cannot be read as an engine recording` | A recording a record names that is missing (check the name and the folder) or not a recording Overbright reads. |
| `car sounds: a Car Sound Tuner install is in the game folder; the 2004 car sounds are used` | The pack needs the tuner: turn on **Car Sound Tuner sounds** in the launcher's Mods page. |
| `car sounds: …/<file>: [<section>] <key> is not a Car Sound Tuner field` | A key in a tuner file that the tuner does not read either. |

Packs that come only as an installer, an `.asi` plugin other than the Car Sound Tuner, or an EXE patch change the
original program, not its files; Overbright cannot use those parts. Mod packs added in the launcher cannot hold
sounds yet.

## Engine sounds in a mod pack

A mod pack (or a Studio mod) can also bring engine recordings and say which car plays which, without touching the
game folder: `audio/engine/recordings/<name>.toml` with the GIN next to it, and `audio/engine/assign.toml`
(docs/modding/asset-format/audio.md §3.3). Studio writes both (Browser › Engine sounds, `engine add`, `engine
assign`). With no such pack switched on, the game plays exactly the recordings the 2004 game picks.

