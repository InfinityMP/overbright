# Add-on parts

A mod pack can add parts for any car of the part database, an original car or a car another pack adds (#94). A part
appears in the part shops, can be bought and fitted, and is kept with the profile, without the original's save file
ever naming it.

## What a pack declares

`cars/parts.toml` (the pack lists `cars` in its contents):

```toml
[[part]]
car = "PEUGOT"                 # a car of the part database (original or added), or "*" for every car
slot = 12                      # the slot the part fills (0..0xAA): 12 (0x0C) the spoiler, 9 the hood
name = "OB TEST SPOILER"       # what the shop shows (not the source's name), 1 to 40 plain characters
copy_of = "0x1A2B3C4D"         # a part of the database it starts from: its hash, or its name (hashed)
level = 2                      # optional, 1 to 3; the source's by default
solids = ["OBTEST_WING_A"]     # optional: its solids by name, one per LOD (A first); the source's by default
```

An added part is a new variant of an existing one: it takes the source's kind, attributes and (unless `solids` names
others) models. Its price, points and unlock are those of its slot's cost category at its level, so it costs what a
part of that category and level costs. Its hash is made from the pack's id and the part's name, so it is the same in
every session. `solids` may name solids of an added car's unit (`cars/<NAME>/GEOMETRY.BIN`); an original car's unit
cannot be replaced, so a part for an original car draws solids that car or the shared parts already have.

**When the shop lists it.** An added part is listed as every part of its slot and level is: in a career shop when
it is owned, or when its slot's cost category is unlocked at its level (0x5449D0, 0x515360); in the garage only when
owned; in main-menu Customize by the same rules as an original part. At the start of a career no hood beyond the
stock one is unlocked (the Body Shop shows **Hoods** locked), so an added level 2 hood shows only once the career
has unlocked level 2 hoods. A hood whose source is of the hood kind 5 is never listed, as the original lists none of those
(traced, 0x5449D0). Studio's Cars workspace and the game's log (`add-on parts: <name> (<pack>)`) say a part was taken; the
shop's list is the career's.

A declaration is left out, with a log line, when the car, the source part or the slot is unknown, the level is not 1
to 3 (0 is the stock part, 4 a unique one), the name is invalid or declared twice, or the hash is a part the game
has. The other declarations still count. Of two packs declaring one part, the stronger pack's stays.

## Native stays native

With no pack declaring a part, nothing here runs and every walk, list and save is the original's.

- **A part sits last in its walk.** One pack's parts for one car are a new part group after the last, and a slot's walk
  meets that group after its own two. The owned-part bit of an original part is its position in the walk (0x503B10), so
  no bit of a native save moves (a test compares every original car's walk of every slot with and without a pack).
- **The save never names one.** The native writer gets the profile without its add-on parts: the slot keeps the part it
  had in the file. The native context's part database holds none, so the owned bits are computed on the game's own
  database.
- **The sidecar carries them.** The profile's sidecar (`<data home>/NFS Underground 2 Mods/<NAME>.toml`, layering.md
  section 8) gets one `[[added_part]]` table per car with an add-on part fitted or owned:

  ```toml
  [[added_part]]
  at = "career:0"            # or "mycar:<id>" for a My Cars record
  car = "PEUGOT"
  installed = [[9, 123456]]  # [slot, part hash]
  owned = [[9, 123456]]
  ```

  A load puts them back on the car of that name in that place. A part whose pack is off is not applied, and stays in
  the sidecar until the pack is back, as long as that car stays in that place: a save made after the car was sold
  (its place empty or holding another car) drops the entry, so the same car type bought there later starts without
  the parts. The sidecar is also what records the packs; a pack with parts counts as one that
  affects play, so a save loaded without it says so in the log. The same file holds the `[[car]]` entries of
  [added cars](add-on-cars.md); each kind reads only its own tables, so an added car with add-on parts fitted keeps
  both, and a file written with one kind still reads.

## In Studio

The Cars workspace (Ctrl+9) has a **This mod's parts** section for the open mod. Its form is the Make a car form's
shape: **Part for** (the car, stepped with Previous and Next through the game's cars, the mod's own and `*` for every
car), **Slot** (a number, or hex such as `0x0C`; 9 the hood, 12 the spoiler), **Name** (what the shop shows),
**Starts from** (the source part's hash or name) and **Level** (the source's own, or 1 to 3), then **Add the part**.
The declaration is checked with the loader's own reader and check, so it is refused with the loader's words (an
unknown car, a slot out of range, a level that is not 1 to 3, a name over 40 characters or declared twice), and
otherwise written to the end of `cars/parts.toml` as one step of the mod's history: Undo takes it back and Changes
lists it. Declarations and comments already in the file stay as they are. Each added part is listed with its checks
and a **Remove** chip, also one step. Editing a part is Remove and Add again. Whether the source part exists for that
slot is judged when the game loads the pack (the log names it), because the form does not read the game's part
tables.

The command line has the same: `cars part add` and `cars part remove` (`--car`, `--slot`, `--name`, `--copy_of`,
`--level`), and `cars show` lists the parts ([Studio command line](studio-cli.md)). A test keeps the window and the
commands in step.

## Tests

- `crates/ob-studio/src/cars/parts/tests.rs`: Studio's write path (an added part reads back through the loader's
  reader, other entries and comments stay, a part is removed with its own comment, the loader's refusals).
- `crates/ob-studio-gui/src/studio/cars_tests.rs`: the form writes one step and Undo takes it back; the same step by
  the command.
- `crates/ob-assets/src/car/addon_parts/tests.rs`: the file reads, an added part sits last in its car's walk and no
  other walk moves, a part for every car, refusals, solids by name, the sidecar text.
- `crates/ob-assets/src/mod_packs/tests.rs` `added_parts_sit_last_in_every_walk`: with the game's data, every car's
  walk of every slot is the original's with the added parts after it; found by hash, named, drawn with its source's
  solids; gone with the pack off.
- `crates/ob-assets/src/mod_packs/tests.rs` `an_added_part_sits_last_beside_an_added_car`: one pack with an added car
  and a hood for an original car (the example pack's shape); the hood sits last and is told apart as an add-on part,
  so the shop names it by its own name (its attributes, shared with its source, would name the source).
- `crates/ob-assets/src/mod_packs/tests.rs` `a_pack_carries_add_on_parts_and_strings`: an export carries
  `cars/parts.toml`.
- `crates/ob-menus/src/frontend/career/added_parts.rs`: bought, fitted, the native save equal to the save without
  the part, restored from the sidecar, not given to another car, kept while the pack is off.
- `crates/ob-assets/src/mod_packs/tests.rs` `a_sidecar_with_an_added_car_and_an_added_part_reads_back`: one sidecar
  with packs, an added car's slot and add-on parts reads back each kind; files with one kind still read.
