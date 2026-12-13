# Car builds

A car build is a car with its fitted parts, paint, vinyls and performance upgrades, kept as one small versioned file,
`builds/<id>.toml`, in a mod's folder. It travels with the mod's export (the Mod page's zip carries every file of
the folder, and the `.obpk` pack file carries `builds/<id>.toml` for each build that reads, with `cars` among its
contents), and it loads on any install of the game.

## The file

```toml
format = "overbright-car-build"
version = 1
name = "Harbour Peugot"
car = "PEUGOT"                 # the car type's name
type_hash = "0x...."           # its bin hash, to catch a rename
pack = "obtest-car"            # only for a car a pack adds: the pack that adds it
base = "PEUGOT"                # only for an added car: the game car whose parts the build holds
upgrade = [ ...37 numbers ]    # the car record's upgrade state (levels, flags, fitted performance parts)

[parts]
"0x09" = "0xE6430012"          # part slot = the part's hash (paint 0x3F, vinyls 0x40..0x43, colours 0x4D..0x5C)
```

Parts are named by their own hash, which is the same on every install of the game. A file written by a newer
Overbright (a higher `version`) is refused with that reason; so is a `type_hash` that is not the car's hash.

## Where it is in the window

- **Saves, Cars part, Car build row** (needs an open mod): Previous and Next step through the mod's builds, *Put in
  the draft* fits the shown build into the car's slot, *Save as a build* keeps the car as it is in the copy.
  The draft is the Saves page's own: Apply writes it into the save copy with its backup, Discard drops it.
- **Cars workspace, Car builds**: each build with what it needs (a build whose pack is not installed says
  which), Remove, and on each added car *Save as a build*, which keeps the car's first build (the stock car it starts
  from).
- **Mod page, Ready to share**: every build must read; a build of a pack's car lists that pack (the other
  computer needs it).

A build is a file of the mod, not a step of its history: Remove deletes the file.

## What applying does

- A slot that holds the build's car takes the build's parts (a part the car does not take there is skipped and named)
  and, for a career slot, owns them (the shop shows them as bought).
- A career slot that holds another car first takes the build's car as the car lot's trade-in does; apply that draft,
  then put the build in again for its parts. A My Cars or ranked slot of another car is refused.
- The upgrade state is written as **experimental** fields (`upgrade.<place>.<k>`): the game loads them as written, but
  the shops that write them with prices and brands were not traced (`saves fields`). *Status: choice* (a build carries
  what the record holds).
- A build of a car a pack adds goes into a **career slot** the way buying the car does ([add-on-cars.md](add-on-cars.md),
  "In the career"): the save copy's slot holds the **stand-in**, the original car the added car's copy chain starts
  from (a slot that holds another car first takes it, as above), and the copy's save sidecar
  (`<copy folder>/<name>.toml`, `[[car]]`) keeps the added car with the parts the slot's record holds (those that
  differ from the stand-in's stock parts, owned) and the ten category levels. The apply writes both; the copy's file
  never names the added car, so the original loads it. A My Cars or ranked slot takes no added car, and a car whose
  copy chain reaches no game car has no stand-in: both are refused with that reason. The sidecar's slot digest is
  the slot as written, so a later change to the slot by another program drops the entry as it does for a bought car.
  The performance flags and fitted performance parts of the upgrade state are written into the stand-in's record
  as experimental fields; the sidecar carries only the levels for them (the shops that write the rest were not traced).
  *Status: traced* for the stand-in (Career_LoadRide 0x503880 reads the record the name lookup 0x610140 did not
  find), *choice* for what the sidecar keeps.
- The copy's sidecar comes back to the game with the copy: *Export* writes it beside the profiles it writes, where
  the game reads it, and a load there puts the added car back in its slot ([add-on-cars.md](add-on-cars.md),
  "Builds of an added car").
- The cars a build is checked against come from the game's own registry (the one the add-on loader reads: the mod's
  list, the packs switched on), not from a list Studio keeps; without the game folder a stand-in list of the
  installed packs' cars answers.

## Native stays native

With no `builds/` folder nothing here runs. Nothing writes a profile: a plan only fills the draft, and the save copy
is written by Apply as for every other edit. The game's files and the game itself are unchanged.
