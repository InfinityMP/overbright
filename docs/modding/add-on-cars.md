# Add-on cars (in progress)

A mod pack can add new cars next to the original 46 (#94). This page describes the parts that exist now: **the loader
for an added car's files**, **the one registry** that gives an added car its record, its type slot, its own
parts and preset rides, and lists the names two packs both add, and **the career**: an added car in the car lot,
the garage and the saves. The rest comes in later steps (#94) (see "What is not there yet").

## Where an added car's files go

An added car is a *car unit*: the same files the original keeps in `CARS/<NAME>/` of the game folder, in the
original's own encoding. A pack holds it as

```
<pack>/
  pack.toml                    contents = ["cars", …]
  cars/<NAME>/GEOMETRY.BIN     the car's models (solid lists, `<NAME>_<part>_<LOD>` solids, the `<NAME>_CV` hull)
  cars/<NAME>/TEXTURES.BIN     its texture pack (a zero-length file is allowed; observed: the 15 traffic units
                               of the reference install hold one, asset-format/cars.md §3.7)
  cars/<NAME>/VINYLS.BIN       optional
  cars/<NAME>/PARTS_ANIMATIONS.BIN   optional
```

When the pack is switched on, the game reads these files exactly where it reads an original car's,
`CARS/<NAME>/…`, through the same readers. Nothing is converted, and the readers cannot tell the difference.

Rules:

- `<NAME>` is the car type's name in the original's spelling: 1 to 31 characters of `A`–`Z`, `0`–`9` and `_`.
- A unit must have `GEOMETRY.BIN` and `TEXTURES.BIN`. Files are matched without regard to case; sub-folders of a
  unit are not part of it.
- **Original cars and files are never replaced.** A unit is refused, and the log says why, when its name is
  an original car type (also one the install has no folder for, such as CIVIC in the European edition), or when the
  game already has a `CARS/<NAME>` folder (cars and the shared part folders such as `WHEELS` or `EXHAUST`).
- A file the unit does not have is "no such file". The game folder is never asked in its place.
- Two packs adding a car of the same name: the stronger pack's unit is used (the first in `order.txt`), and the
  log names the other.
- Folders under `cars/` whose names start with `_` (`cars/_any/`, a pack's car texture images) are not units.

The log lists the cars that were added (`added cars: OBTEST (obtest-car)`) and every unit left out
(`added car … of mod pack … is not used: …`).

## Bringing a car in from the community's tools

Studio's Import dialog reads a car folder of the community's tools (`GEOMETRY.BIN` and `TEXTURES.BIN`, the files
NFS-CarToolkit writes; [community-formats.md](community-formats.md)), copies it unchanged to `cars/<NAME>/` of the mod and
declares it in `cars/added.toml` as a copy of a car the game has, so the registry above gives it its record, slot and
parts ([studio.md](studio.md), "Car importer"). It never touches a save. Observed with our own test unit
(`crates/ob-studio/src/import/car/tests.rs`): the imported mod, mounted, serves `CARS/<NAME>/GEOMETRY.BIN` to the game's
own car load, and unmounted, serves nothing. Whether a real community car looks right depends on its record, which
is a copy; the database edits it comes with (endscripts) are read by the script importer ([studio.md](studio.md)), which changes values of existing cars and adds no car.

## Sharing a pack with a car

A mod made in Studio (the Cars workspace, `cars add`, the Import dialog) leaves as a `.zip` or a `.obpk` with its
`cars/added.toml`, its unit files and its `records/` overlays inside, and an added car makes the pack **affects
play** ([Share your mod as a pack](share-a-pack.md)). A worked pack is the [example](example-pack.md); the
test `the_example_pack_exports_mounts_and_reads` exports it, mounts it and loads its unit through the car load.

## Native stays native

With no pack switched on, or none with a car unit, nothing of this runs: no file is read, no layer is mounted,
and every game file read is the one it was before.

The profile the original's save format holds never names an added car. The original knows exactly 46 car types
(its loader fixes up 0x189E0 bytes = 46 × 0x890 at 0x636BF0, and every walk of the table stops there). A save that
names a type it does not have loads, and then crashes on first use: Career → Resume Career faults at 0x50388F,
where Career_LoadRide 0x503880 reads the record that the name lookup 0x610140 did not find. So the writer of a new
profile's stock list (0x516500's rules) takes only the first 46 types, whatever comes after them.

## The registry: record, slot, parts, presets, clashes

A pack declares each car it adds in `cars/added.toml` (the file Studio's Cars workspace writes):

```toml
[[added]]
name = "OBTEST"            # the new car type (the name of its unit folder, cars/OBTEST/)
copy_of = "PEUGOT"         # the car it starts from: a car the game has, or one added before it
unlock = "STAGE_0_CIRCUIT_1"  # optional: the career event whose win offers the car (a name from `career show`)
engine = "RX7"             # optional: the original car whose engine sound it has
zero_60_factor = 0.95      # optional: its 0–60 and 0–100 mph factors (0.1 to 10)
zero_100_factor = 1.1

[[added.preset]]           # optional: preset rides of the new car
name = "OBTEST_STREET"     # a new preset name
copy_of = "<a preset ride>"  # the preset it is a copy of
```

Every pack, importer and converter writes into one registry (`crates/ob-assets/src/car/registry.rs`); its write API
is `Registry::new` (over the game's records, part database and presets) and `Registry::add` (one car). For each
added car it keeps:

- **A car type record**: the record of `copy_of` as the game file holds it, with the new name (+0x00, +0x20), its
  file paths (+0x40, +0x60; the field holds 31 bytes, so a long name's path is cut; the game finds a car's files by
  its name), its name hash (+0xD0) and its type slot (+0x840). The pack's `records/car.toml` overlay then changes
  its values under the new name, as for any car. An importer may give a whole record instead of the copy.
- **A type slot after the original 46**: the first added car is type 47, the next 48, in the packs' order (the
  strongest pack's first). Slot 46 (0x2E) is never given: the original uses it for "no car" in the owned-part walk
  (0x503B2B). The original's types keep their indices 0–45.
- **Its own parts in a new group, after the last**: a car's own parts are those of the part group
  `bin_hash(NAME)` (0x6101F0). The added car's group is a copy of `copy_of`'s own parts (its exclusions applied),
  appended after the last group, with its parts after the last part and a copy of `copy_of`'s slot overrides. An
  original car's slot walk never meets them, so no owned-part bit of a native save moves (the bit is the part's
  position in its slot's walk, 0x503B10). A part's model is `<NAME><middle><part>_<LOD>`, so the unit holds its
  models under its own name (`OBTEST_KIT00_BODY_A`, `OBTEST_BASE_A`).
- **Preset rides** after the original's, each a copy of a preset ride with the new car and name.
- **The clash list**: of two packs adding one name, the stronger pack's car is used (the same pack whose unit is
  read) and the clash list names the others. A name of an original car, a name that is not a car type name, a
  `copy_of` the game does not have or a full part database (256 groups) leaves the car out with a log line.

The program's tables keyed by type index (engine sound, 0–60 factors; cars.md §5) are read at the index of the car
an added car's copy chain starts from, so a copy of the 206 sounds as the 206, unless the car names its own
([Engine sound and 0–60 factors](#engine-sound-and-060-factors)).

What the game does with them:

- The car loads (`Car::load*`) find an added car's record and slot in the registry, and draw it with the part
  database that holds its group. A car is in force only with its declaration *and* its unit; a declaration without
  a unit, or a unit without a declaration, adds nothing to the lists.
- **Quick Race** offers the added cars after the original's (a Quick Race car is not saved). Customize is not
  offered for one: a customized car becomes a My Cars record of the native save.
- The **career car lot** (the showroom: one screen in UG2) offers them after the original's, under the same rules
  (a stock car; offered once the event its unlock record names is won; a pack's car has none unless its
  declaration names one with `unlock`, so from the start otherwise: the event's name is matched without regard to
  case, and an event the career does not have keeps the car locked, Studio's checks say so). Quick Race follows the
  same rule. See "In the career" below.
- The traffic and every native table read only the original 46; the native save's owned bits are computed on the
  game's own part database.

## Engine sound and 0–60 factors

The original keeps two things about a car inside the program, by its place in the car table, so a record cannot change
them. An added car can have its own of both. Each value is optional; a value left out is the copied car's, and a copy
of an added car starts from that car's values.

- **`engine`** is the name of an original car, matched without regard to case. The added car then uses that car's row of
  the engine table (0x459240, 0x7F2230): the engine recording and banks at each engine level, the shift and turbo
  sounds and the skid sounds, and the sound tracks of the race-start and ending scenes, which the original picks by the same index. It can be any
  of the 31 racers. A traffic car or an unknown name is refused in Studio and on the command line; a pack written by
  hand with such a name keeps the copied car's sound, and the log and Studio's checks say so.
- **`zero_60_factor`** and **`zero_100_factor`** are what the dyno multiplies its computed 0–60 and 0–100 mph times by
  (0x7FC120, 0x7FC1D8). The original cars have 0.81 to 1.344 and 1 to 1.38. They are display values only: they change
  no physics, no AI and no rating bar. The car's real acceleration is in its record (Values in Data).
  The car lot's three bars and the performance class come from the record too and never read these factors.

**A recording of the pack's own.** A pack can bring engine recordings and give them to a car by name
([audio.md](asset-format/audio.md) §3.3); the name can be an added car's. The recording replaces the accelerating (and
decelerating) engine layer, and the rest (banks, shifts, turbo, skids, volumes) stays that of `engine`. On the command
line: `engine add`, then `engine assign --car OBTEST --recording MyCar_V8`. Banks, shift and turbo sounds of a pack's
own are not supported.

Computer-driven cars and other players' cars use the same engine choice at their stock engine level; like every car but
the player's, they play the banks and not an assigned recording.

## In the career: lot, garage and saves

**The car lot's logo box** (the career lot, Quick Race's and Customize's car select) shows the maker logo of the
record's manufacturer (+0xC0, copied from `copy_of`: a copy of the 206 shows Peugeot's lion) and, as the model
badge, `SECONDARY_LOGO_<NAME>` when the game has one. An added car has none, so its shown name (its strings, else
its type name) is drawn as text in the badge's place instead of the game's placeholder (`*`). Every original car
has its badge, so nothing changes without a pack (test `an_added_car_shows_its_name_for_the_badge`).

An added car is bought in the car lot, driven, and kept in a career slot like an original car: it shows in the
garage's Car Select, the shops fit parts to it and it races. The profile file is the original's own format and the
original game can load it, so it **never names an added car**:

- The profile file's slot holds a **stand-in**: the original car the added car's copy chain starts from (a copy of
  the 206 stands in as the 206), written as a new stock car, the record a car lot purchase of that car writes. The
  writer applies this to every write (`Profile::native_view`), so no path can put an added car into the file; My
  Cars records and the main menu's car never hold one (Customize is not offered for it).
- The **save sidecar** (`<data home>/NFS Underground 2 Mods/<name>.toml`, beside the profiles' folder, see
  asset-format/layering.md §8) holds one `[[car]]` entry per such slot: the slot, the added car, the stand-in,
  a digest of the stand-in slot's bytes as written, and the car's parts, upgrades, brands, spend and dyno settings.
- A load puts the added car back in its slot when its pack is on (declared, with its unit) and the slot still holds
  the bytes the entry recorded (or, after a save whose profile write failed, the bytes before it: `check_before`,
  so one lost write does not drop the car). With the pack off, the profile loads with the stand-in in that slot (nothing is
  deleted: a save made then keeps the entry). If the slot was changed since (by the original game, or by a session
  without the pack), the slot keeps its change and the entry is dropped at the next save.

Why (traced in SPEED2.EXE, and observed under Wine): the original's car table has exactly 46 records
(the loader 0x636BF0 fixes up 0x189E0 = 46 × 0x890 bytes and every walk of the table stops there). A career slot
naming another car type loads ("Load complete.") and then crashes on first use: Career → Resume Career faults at
0x50388F, where Career_LoadRide 0x503880 reads the record that the name lookup 0x610140 did not find. The original's
car lot lists the profile's own stock list (0x4DF9C0 over 0x5162D0), which is saved with each car's type index
(0x516500) and built only for a new profile, so it could never show an added car either (traced). Showing added
cars in the lot from the game's car list instead is a choice of Overbright's; with no pack the list is the
original's.

## Builds of an added car

A car build ([car-builds.md](car-builds.md)) can be a build of an added car: its file names the car and the pack
that adds it (`pack = "<pack id>"`; a build of the mod's own car says `pack = "this mod"`, and the `.obpk` export
writes the mod's id there). Studio checks it against the game's own registry, the one the loader above reads (the
mod's `cars/added.toml` and the packs switched on), so a build whose pack is missing says which pack it needs.

- **Into a save.** Only a career slot takes one, the way the car lot does: Studio's save copy holds the **stand-in**
  (the original car the copy chain starts from, a slot holding another car first takes it as the trade-in does), and
  the copy's own save sidecar (`<copy folder>/<name>.toml`) gets the `[[car]]` entry with the build's parts and
  levels and the digest of the slot as written. The profile file never names the added car.
- **Back to the game.** The sidecar travels with the copy: a copy made from a profile takes the profile's sidecar
  from beside the profiles' folder, a duplicate and a profile set keep it, and *Export* (`saves export`,
  `saves sets --action export`) writes it beside the folder it writes the profiles into
  (`<folder>/../NFS Underground 2 Mods/<name>.toml`), where the game reads the sidecars of that folder (a test run's
  data folder holds `NFS Underground 2/` and `NFS Underground 2 Mods/` side by side). An export whose sidecar would
  land in the player's own sidecar folder is refused. A load there puts the added car back with the build's parts
  while the pack is on; with it off the stand-in loads, as for a bought car.
- **In a pack.** The `.obpk` carries `builds/<id>.toml` of every build that reads, so a pack that adds a car can
  bring ready builds of it; `cars` is among its contents once.
- An undo or restore of the copy puts the earlier bytes back but leaves the sidecar: an entry whose slot digest no
  longer matches is dropped at the next apply, and the game drops it at load.

## The test car

`crates/ob-assets/src/car/sample_unit.rs` writes a small car unit made from placeholder geometry of our own: a
box body and a base plate (`<NAME>_KIT00_BODY_A`, `<NAME>_BASE_A`, the models of the stock body and base parts,
lit vertices with the car effect's flags) and one 8 × 8 check texture (`<NAME>_SKIN1`). It holds no original art.
The tests mount it from a pack and load it through the car load's own reader (`UnitFiles::load`): the solids, the
texture pack and the collision hull (the default box, as the original gives a car without a `_CV` volume; traced at 0x5AED76). The
developer probe `added_car_pack <mods folder> [NAME] [COPY_OF] [pack id]` writes it as a pack with its
declaration; `NFSU2_TRY_PACK=<pack id>` turns it on for one run.

## What is not there yet (#94, #97)

The record, the registry and loading an added car in a race are in. What remains is tracked in #94 (add-ons) and
#97 (the open file formats).

- **Engine banks, shift and turbo sounds of a pack's own**: an added car chooses among the original cars' and can have
  its own engine recording, not its own banks.
- **The other lists keyed by type index** (the hatchback and closed-roof lists, the Hummer's headlights; cars.md §5):
  an added car matches none of them.
- **Added cars in the open format** (glTF meshes, texture folders): a unit is still in the original's encoding.
  Original cars already load their solids from glTF; the added car's side is in #97.

Parts added for a car (and for any car) are in [add-on-parts.md](add-on-parts.md).

## Tests

- `crates/ob-core/src/game_fs/added/tests.rs`: reads through the layer (by name, by path, case-blind, mapped,
  through the asset cache's reader), base names and folders refused, taken down again.
- `crates/ob-assets/src/mod_packs/tests.rs` `an_added_car_unit_is_read_by_the_car_load`: a pack folder with the
  test car, switched on and off; with the game's data, a unit named PEUGOT is refused and the original file is read.
- `crates/ob-assets/src/car/registry/tests.rs`: slots from 47, the record's identity fields over the copy, an
  importer's record, copies of copies, clashes (the first source kept, the others listed), refusals, presets, part
  groups appended after the last and a full database.
- `crates/ob-assets/src/mod_packs/tests.rs` `added_cars_go_through_the_one_registry`: with the game's data, two
  packs adding OBTEST: one kept at type 47, one in the clash list; the 46 base types, every base car's walk of every
  slot and the base presets unchanged; the added car walks its source's parts and loads through `Car::load`; all
  gone when the packs are off.
- `crates/ob-assets/src/car/registry/tests.rs` `own_engine_and_factors_are_kept_inherited_and_checked`,
  `the_declared_engine_and_factors_read_and_write_back`: the own values without game data.
- `crates/ob-assets/src/mod_packs/tests.rs` `an_added_car_has_its_own_engine_and_factors`: with the game's data, a car
  with its own values has them, one without has the 206's, and all 46 original cars' are the same with the pack on and off.
- `crates/ob-game-dev/src/tests/own_engine.rs` `an_added_car_drives_with_its_own_engine_and_times`: the running game, at 30, 60,
  120 and 200 fps: the engine, shift, turbo and skid records the car sounds with, and the dyno's times.
- `crates/ob-menus/src/frontend/career/native_map/fresh.rs` `the_written_profile_is_the_originals`: the new
  profile is the original's byte for byte, also with an added type after the 46.
- `crates/ob-menus/src/frontend/career/lists.rs` `added_cars_are_offered_after_the_originals`: the lot and Quick
  Race list an added car after the original's, whose lists are unchanged.
- `crates/ob-menus/src/frontend/career/added.rs` `an_added_car_is_kept_beside_the_profile_and_never_in_it`: with
  the game's data and the test car's pack, the car bought in the lot is kept across a save and a load (Resume
  too); the profile file holds neither its name nor its hash, and its slot is byte for byte the slot of a profile
  that bought the 206 there; with the pack off the save loads with the 206 and a save leaves the file and the
  sidecar as they were; on again, the car is back; a stand-in changed while the pack was off is kept and the
  entry dropped. `the_sidecar_car_records_read_back`: the `[[car]]` entries round trip.
- `crates/ob-studio/src/builds/tests.rs` `a_build_of_an_added_car_is_written_as_stand_in_and_sidecar`: the apply
  writes the stand-in and the copy's sidecar entry; `an_added_cars_build_comes_back_when_the_game_loads_the_copy`
  (with the game's data and the test car's pack): a profile saved by the game, a build of the added car applied to
  its copy, the copy exported as a test run's profile folder, and the game's own profile load there gives the slot
  the added car with the build's part and level; the player's profile and sidecar are unchanged.
- `crates/ob-studio/src/saves/tests.rs` `the_save_sidecar_goes_with_the_copy_and_back_out_beside_it`: the sidecar
  goes into the copy, a duplicate and a set, out beside an export, and never into the player's sidecar folder.
- `crates/ob-assets/src/mod_packs/tests.rs` `a_pack_file_carries_the_mods_car_builds`: the `.obpk` carries the
  builds that read, with the mod's own id for `this mod`; `a_pack_carries_added_cars_and_record_overlays`: one pack
  holds `cars/added.toml` with the unit, `records/` and a build of the added car, with `cars` named once.
