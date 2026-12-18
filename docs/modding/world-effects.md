# Fog, effects and visible sections

Four files of a mod pack change what stands in a region besides its scenery. Each is `world/<REGION>/<file>` in the pack
(`L4RA` is Bayview), holds only the entries and fields that change, and goes together with other packs that change other
entries. With no such file a region is the original's.

| File | What it changes |
|---|---|
| `horizon.toml` | the horizon fog: the coloured glow over the skyline, from a few points of the map |
| `emitters.toml` | the placed effects: smoke, steam, the rings, icons and smoke of the shops' markers |
| `effects.toml` | the effects themselves: how many particles, how long they live, their colour, size and texture |
| `visibility.toml` | which sections are drawn from where |

## Change one entry

1. See what the region has:

   ```
   overbright-studio-cli world files --region L4RA          # how many entries each file has
   overbright-studio-cli world files --region L4RA --file emitters
   ```

2. Write one entry as the file to start from:

   ```
   overbright-studio-cli world files --region L4RA --file horizon --item 0 --to my-pack/world/L4RA/horizon.toml
   ```

3. Keep what names the entry (`index`, for an emitter also the pack's `section`, for an effect its `name`) and the fields
   you change, delete the rest.

```toml
# world/L4RA/horizon.toml: one source glows orange and starts nearer
schema = "ob.horizon/1.0"

[[source]]
index = 0
colour = [255.0, 120.0, 30.0]   # red, green, blue, 0 to 255
start_m = 100.0                 # nearer than this it does not show, from full_m on it shows in full
```

```toml
# world/L4RA/emitters.toml: one emitter hidden, a new one added
schema = "ob.emitters/1.0"

[[pack]]
section = 226

[[pack.emitter]]
index = 0
disabled = true

[[pack.emitter]]
op = "add"
effect = "XE_IP_Smelt_SmokeA_01"         # an effect every region has or one of this region's
position = [-212.0, -1035.0, 146.0]      # metres, as Studio's World view shows them
```

```toml
# world/L4RA/effects.toml: twice the particles of one effect, in this region
schema = "ob.effects/1.0"

[[effect]]
name = "XEE_Event_BODYSHOP_IconA_01"
rate = [4.0, 0.0]
```

```toml
# world/L4RA/visibility.toml: one more section drawn from section 1407
schema = "ob.visibility/1.0"

[[list]]
section = 1407
add_sections = [1512]
```

## Good to know

- `index` counts the original's entries. Hiding or adding one shifts nothing, so packs stay compatible.
- An emitter with a `switch` runs only while the game holds that switch: the shops' markers show in free roam only.
- The fog is a faint glow in the sky around its source, drawn behind the scenery: look at a change from farther away
  than `start_m`, with a free view of the source.
- An effect's colour and size over a particle's life are curves (`colour`, `size`): four rows, for the third, second and
  first power of the age and a constant. For one constant colour, set the first three rows to zeros and the last to
  `[red, green, blue, alpha]`. The `key_` fields say what the curves were made from.
- A visible list holds at most 72 sections. An outline decides which section a car is in, and so which ground it
  stands on: change outlines with care. A pack with a `visibility.toml` counts as a gameplay change in run files.
- An entry that is wrong is left out alone; the game's log names the pack, the file and the reason.
- A test run from Studio takes a saved file at once, without a restart. The game itself reads the files when it loads the
  region.
- The fields one by one: [world.md](asset-format/world.md) §3.3, §3.4.6, §3.7, §3.8 and §4.5.
