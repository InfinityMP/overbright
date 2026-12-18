# Animation

A mod pack can change what moves in the game, one piece at a time and without carrying the game's own files:

| File in the pack | What it changes |
|---|---|
| `world/<REGION>/anim/<any name>.banks.toml` | the animated objects of a region: shop doors, searchlights, trains, cranes, planes |
| `cars/<CAR>/anim/<any name>.banks.toml` | how a car's hood, doors and trunk open |
| `cars/<CAR>/anim/<any name>.pivots.toml` | where they hinge |
| `scenes/<NAME>/anim/<any name>.banks.toml` | the paths of the cars and people of an in-engine scene (shop entry and exit, race starts, endings) |
| `scenes/<NAME>/scene.toml` | the scene's length and its characters: where they stand, which animation they play |
| `scenes/<NAME>/events.toml` | what happens in it and when: doors, flashes, effects, engine sounds |
| `global/anim/<any name>.scene-table.toml` | which scene a race may start or end with |

It works with the original files as they are and with a base set. With no pack nothing changes.

## Change one animation

1. Find it. `anim list` names the regions, cars and scenes; with `--unit` it lists one's files and channels.

   ```sh
   overbright-studio-cli anim list
   overbright-studio-cli anim list --unit scenes/ShopEnter1
   ```

   A channel's name ends in what it moves: `_q` turns, `_t` moves, `_s` is a whole character's pose or a size.

2. Write it to a file of your mod.

   ```sh
   overbright-studio-cli anim export --unit scenes/ShopEnter1 --channel ZPM_Car1_t --to my-pack/scenes/ShopEnter1/anim/path.banks.toml
   ```

3. Edit the rows. Each row is one frame, 30 to a second; a `_t` row is x, y, z in metres, a `_q` row a rotation as
   x, y, z, w. The game blends between rows, so the motion is the same at every frame rate. Keep `slots` as they are.

   ```toml
   schema = "ob.anim-banks/1.0"

   [[object]]
   kind = "bank"
   encoding = "keys"

   [[object.channel]]
   name = "ZPM_Car1_t"
   op = "replace"
   slots = [20, 21, 22]
   frames = 3
   rows = [
     [0.0, 0.0, 0.0],
     [0.0, 0.5, 0.0],
     [0.0, 1.0, 0.0],
   ]
   ```

   `op = "add"` gives a channel the game does not have, `disabled = true` switches one off. Long animations can keep
   their numbers in a file of 32-bit floats beside it: `values = { file = "path.bin", offset = 0, count = 9, layout = "anim_f32" }`
   in place of `rows`.

4. Check it: `anim check --mod my-pack` says for every file what the game takes and what it leaves out, with the reason.
   `my-pack` is the folder of a Studio mod, the one holding `map.obmap`, as for every command with `--mod`.

## Change a scene, a hinge or the scene table

`anim export --unit scenes/ShopEnter1 --file events.toml` prints the game's own file. Keep only what you change, and name
each entry by its place in the game's list, counted from 0:

```toml
schema = "ob.scene-events/1.0"

[[event]]
index = 1
frame = 40

[[event]]
index = 2
disabled = true

[[event]]
op = "add"
frame = 60
kind = "SCREEN_FLASH"
args = [0.5]
```

`scene.toml` works the same with `[[character]]`, `pivots.toml` (`--file pivots.toml`) with `[[pivot]]`, and the scene table
(`--unit global --file scene-table.toml`) with its lists. Events can be added and switched off; the other lists keep their
length. `disabled = true` at the top of a `scene.toml` switches the whole scene off: the game goes on as if its file were
missing.

## Several packs, and mistakes

Packs are read in load order. Two packs that change different channels or entries go together; on the same one the stronger
pack wins. A channel that cannot be used is left out alone; any other file that does not read is left out whole. The log names
the pack, the file and the reason, and the game's own animation stays.

## See it at once

In a test run from Studio, a saved change of a region's animations and of the strings shows in the running game within a
second. A scene, the credits and the save messages are read when they next open; a car's parts when the car next loads.

## Not possible yet

- Channels `anim list` marks "cannot be changed": a few of one region's objects and the scenes' spotlights use an encoding this version does not
  read. The game leaves them still.
- New scenes, new characters and new skeletons.
- glTF export of an animation for a 3D program.

The files in full: [asset-format/animation.md](asset-format/animation.md).
