# Add-on parts

A mod pack can add parts for any car of the part database, an original car or a car another pack adds (#94). A part
appears in the part shops, can be bought and fitted, and is kept with the profile, without the original's save file
ever naming it.

## What a pack declares

`cars/parts.toml` (the pack lists `cars` in its contents):

```toml
[[part]]
car = "PEUGOT"                 # a car of the part database (original or added), or "*" for every car
slot = 9                       # the slot the part fills (0..0xAA; the spoiler slot is 9)
name = "OB TEST SPOILER"       # what the shop shows, 1 to 40 plain characters
copy_of = "0x1A2B3C4D"         # a part of the database it starts from: its hash, or its name (hashed)
level = 2                      # optional, 1 to 3; the source's by default
solids = ["OBTEST_WING_A"]     # optional: its solids by name, one per LOD (A first); the source's by default
```

An added part is a new variant of an existing one: it takes the source's kind, attributes and (unless `solids` names
others) models. Its price, points and unlock are those of its slot's cost category at its level, so it costs what a
part of that category and level costs. Its hash is made from the pack's id and the part's name, so it is the same in
every session. `solids` may name solids of an added car's unit (`cars/<NAME>/GEOMETRY.BIN`); an original car's unit
cannot be replaced, so a part for an original car draws solids that car or the shared parts already have.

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
  the sidecar until the pack is back. The sidecar is also what records the packs; a pack with parts counts as one that
  affects play, so a save loaded without it says so in the log. The same file holds the `[[car]]` entries of
  [added cars](add-on-cars.md); each kind reads only its own tables, so an added car with add-on parts fitted keeps
  both, and a file written with one kind still reads.

## In Studio

The Cars workspace lists the open mod's parts under "This mod's parts" (name, car, slot, level), marked by their
checks (an unknown car, a bad level, a name that is too long or declared twice).

## Tests

- `crates/ob-assets/src/car/addon_parts/tests.rs`: the file reads, an added part sits last in its car's walk and no
  other walk moves, a part for every car, refusals, solids by name, the sidecar text.
- `crates/ob-assets/src/mod_packs/tests.rs` `added_parts_sit_last_in_every_walk`: with the game's data, every car's
  walk of every slot is the original's with the added parts after it; found by hash, named, drawn with its source's
  solids; gone with the pack off.
- `crates/ob-menus/src/frontend/career/added_parts.rs`: bought, fitted, the native save equal to the save without
  the part, restored from the sidecar, not given to another car, kept while the pack is off.
- `crates/ob-assets/src/mod_packs/tests.rs` `a_sidecar_with_an_added_car_and_an_added_part_reads_back`: one sidecar
  with packs, an added car's slot and add-on parts reads back each kind; files with one kind still read.
