# Add-on cars (in progress)

A mod pack will be able to add new cars next to the original 46 (#94). This page describes the part that exists now:
**the loader for an added car's files**. The car's record, its place in the car lists, its parts and its save
handling come in later steps (#599, #94) (see "What is not there yet").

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

## Native stays native

With no pack switched on, or none with a car unit, nothing of this runs: no file is read, no layer is mounted,
and every game file read is the one it was before.

The profile the original's save format holds never names an added car. The original knows exactly 46 car types
(its loader fixes up 0x189E0 bytes = 46 × 0x890 at 0x636BF0, and every walk of the table stops there). A save that
names a type it does not have loads, and then crashes on first use: Career → Resume Career faults at 0x50388F,
where Career_LoadRide 0x503880 reads the record that the name lookup 0x610140 did not find. So the writer of a new
profile's stock list (0x516500's rules) takes only the first 46 types, whatever comes after them.

## The test car

`crates/ob-assets/src/car/sample_unit.rs` writes a small car unit made from placeholder geometry of our own: a
box body and a chassis plate (`<NAME>_BODY_A`, `<NAME>_CHASSIS_A`, lit vertices with the car effect's flags) and
one 8 × 8 check texture (`<NAME>_SKIN1`). It holds no original art. The tests mount it from a pack and load it
through the car load's own reader (`UnitFiles::load`): the solids, the texture pack and the collision hull (the
default box, as the original gives a car without a `_CV` volume; traced at 0x5AED76).

## What is not there yet (#94, #599)

The record, the registry and loading an added car in a race come with #599; the rest is tracked in #94.

- **The car's record and the registry.** The game finds a car's handling, wheels and cameras in its car type
  record (GLOBALB), and an added car has none yet. Until the registry exists, an added unit is read but no list
  offers the car.
- **Parts.** A car's body is assembled from the part database (the car's own group, `bin_hash(NAME)`). The parts
  of an added car come with add-on parts.
- **Car lists, garage and saves.** The car lot, Quick Race and the garage, the save sidecar that holds an added
  car, and the fall-back to a native car when the pack is gone.
- **Cars in the open format** (glTF meshes, texture folders): these need the mesh loader of the open asset format.
  For now, a unit is in the original's encoding.

## Tests

- `crates/ob-core/src/game_fs/added/tests.rs`: reads through the layer (by name, by path, case-blind, mapped,
  through the asset cache's reader), base names and folders refused, taken down again.
- `crates/ob-assets/src/mod_packs/tests.rs` `an_added_car_unit_is_read_by_the_car_load`: a pack folder with the
  test car, switched on and off; with the game's data, a unit named PEUGOT is refused and the original file is read.
- `crates/ob-menus/src/frontend/career/native_map/fresh.rs` `the_written_profile_is_the_originals`: the new
  profile is the original's byte for byte, also with an added type after the 46.
