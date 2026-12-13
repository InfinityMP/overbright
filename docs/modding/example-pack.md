# Example mod pack

`examples/mod-pack/garage-example/` in the source is a small mod that uses the 0.10 modding features together. It
holds only content made for it: no art and no data of the original game. Use it to see how the pieces fit, or copy
it as the start of your own mod.

## What is in it

| File | What it does | Page |
|---|---|---|
| `cars/added.toml` | Adds the car `OBGARAGE` as a copy of the PEUGOT (its record, type slot and parts) and a preset ride `OBGARAGE_STREET`, a copy of `DDAY_PLAYER_CAR` | [Add-on cars](add-on-cars.md) |
| `cars/OBGARAGE/GEOMETRY.BIN`, `TEXTURES.BIN` | The car's unit: a box body, a base plate and an 8 x 8 check texture, written by the test car generator | [Add-on cars](add-on-cars.md#the-test-car) |
| `records/car.toml` | More grip on the new car's front and rear tyres (`tyre.front.grip`, `tyre.rear.grip`) | [Record overlays](asset-format/records.md) |
| `records/event.toml` | The purse of the career event `S2_CIRCUIT_3` is 450 (the original's is 300), with the original's value as the guard | [Career values](career.md) |
| `map.obmap` | The mod's name, author and description (a mod with no props or races) | [Studio](studio.md#the-mod-page) |

## Look at it

With your game folder set up in Studio, from a shell (each command takes `--mod <folder>`):

```sh
overbright-studio-cli cars show --mod garage-example
overbright-studio-cli checks run --mod garage-example
overbright-studio-cli data show --mod garage-example --kind event --search S2_CIRCUIT_3
```

`cars show` lists OBGARAGE as a copy of the PEUGOT in type slot 47 and says that its unit is there; `checks run` has
nothing to say; `data show` shows the purse with the original's value and yours. In Studio the same pages are
**Cars** (Ctrl+9), **Checks** and **Data**, and **Changes** (Ctrl+D) lists every value the mod gives.

## Export it and play it

1. Export the pack: `overbright-studio-cli modpack export --mod garage-example --to <folder> --licence CC0-1.0`. The
   file is `garage-example-1.0.0.obpk`. It holds the car unit, `cars/added.toml` and both `records/` files.
2. In the launcher, **Mods**, **Mod packs**, **Import…** the file and switch it on, or choose **Try it once** to start
   the game with it for one run.
3. In the career, the car lot offers OBGARAGE after the original cars, as a plain box. A Quick Race offers it too. The
   career save does not hold it: the profile file names the PEUGOT in its place, and the added car is kept in a small
   file of Overbright's own ([Add-on cars](add-on-cars.md#in-the-career-lot-garage-and-saves)).
4. Switch the pack off and the game is the original's again.

The test `the_example_pack_exports_mounts_and_reads` (`crates/ob-assets/src/mod_packs/tests.rs`) exports the folder,
imports and mounts the pack, reads the car unit through the game's own car loader and reads both overlay files.

## How it was made

Everything was done with Studio's command line, one undo step per command:

```sh
overbright-studio-cli pack create --name "Garage example" --folder garage-example --maps <mods folder>
overbright-studio-cli cars add --mod <folder> --name OBGARAGE --from PEUGOT
overbright-studio-cli data set --mod <folder> --kind event --row event:S2_CIRCUIT_3 --field purse --value 450
overbright-studio-cli data set --mod <folder> --kind car --row car:OBGARAGE --field tyre.front.grip --value 1.6
```

One file was written by hand: the preset ride in `cars/added.toml`. The new car's own values go into
`records/car.toml` with `data set --kind car --row car:OBGARAGE ...` (or on the Data page): an added car is a copy of
its source car, so its record is listed and edited like any car's. The car unit comes from
`cargo run -p devprobes --bin added_car_pack <folder> OBGARAGE PEUGOT <id>`.

## Make your own from it

- Change the name `OBGARAGE` in `cars/added.toml`, the unit's folder and `records/car.toml` together. A name is 1 to
  31 capital letters, digits or `_`, and not one the game or another pack has.
- Use a car of your own: in Studio's Import dialog, read a car folder of the community's tools
  ([Community formats](community-formats.md)); it replaces the unit and keeps the declaration.
- Give the pack a name and your licence on the Mod page before you share it ([Share your mod](share-a-pack.md)).
- Add-on parts are not in this example; they are tracked in #603.

## Check that the game uses the values

`modpack report --pack garage-example-1.0.0.obpk` lists what the pack changes: the added car, and for each record
overlay how many values it sets on how many records ("Changes 1 added car, 2 values on 1 car record, 1 value on 1
event record"); it affects play. The developer build shows the values the running game holds:
`NFSU2_BENCH_RECORDS=1 NFSU2_BENCH_CAR=OBGARAGE game --bench drive 60` prints the player's tyre grip and every event's
purse. With the pack on, OBGARAGE has grip 1.6 (the PEUGOT's is 1.45 and 1.425) and `S2_CIRCUIT_3` pays 450 (300
without the pack); the lines are in `docs/evidence/example-pack/records-in-game.txt`.
