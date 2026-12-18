# Menus and fonts

The game's menus and HUDs are *packages*: each screen is a list of objects (pictures, texts, groups) with a place, a
size, a colour and small scripts that fade, move and flash them. A mod pack can change any of it, one object at a time:
the pack holds only the fields that change, so it carries nothing of the original and goes together with other packs
that change other things. With no such file the menus and the HUD are the original's, pixel for pixel.

To move, resize or hide HUD objects only, the [HUD layout](hud-layout.md) is the shorter way and Studio edits it with
the mouse. Pictures and whole fonts are on the same page ("UI art").

## Change one object

1. Find the package: `overbright-studio-cli hud packages` lists them all (`UI_Main` is the main menu,
   `HUD_SingleRace` the HUD of free roam and circuit races). The Browser's Menus view in Studio draws each one and lists
   its objects.
2. Print it, or one object of it, as a file to start from:

   ```
   overbright-studio-cli hud packages --package HUD_SingleRace
   overbright-studio-cli hud packages --package HUD_SingleRace --object 12 --to my-pack/frontend/ui/packages/HUD_SingleRace.toml
   ```

3. Keep the `id` and the fields you change, delete the rest. The file is `frontend/ui/packages/<NAME>.toml` in the pack:

```toml
schema = "ob.fe-package/1.1"
name = "HUD_SingleRace.fng"

[[object]]
id = 12

[object.state]
color_bgra = [0, 160, 255, 255]     # blue, green, red, alpha: orange
position = [0.0, -12.0, 0.0]        # pixels of the 640 x 480 canvas, from the group it hangs in

[[object]]
id = 40
disabled = true                     # not drawn, with everything under it
```

Everything you leave out stays as it was. `hud art` lists what the mod changes and names every entry the game would
leave out, with the reason.

## What can be changed

| Part of the file | What it does |
|---|---|
| `[object.state]` | `color_bgra`, `position`, `size`, `pivot`, `rotation` (x, y, z, w), `uv` (the part of the picture), `corner_colors_bgra` |
| `[object.text]` | `text`, `label_hash` or `label` (the string shown), `justify`, `leading`, `wrap_width`. A text with a label shows the label's string: change that one in the [strings](translations.md) |
| `resource` | The picture or font: the name of one the package lists, or of one you add with `[[resource]]` |
| `[[object.script]]` | The animation of a name (`INIT`, `FADEIN`, `HIGHLIGHT`, …): `length_ms`, `flags`, `chain`, `events`, and its `[[object.script.track]]` entries, each named by `param` and `target_word` |
| `responses` | What the object does when a message reaches it, each named by its `message` |
| `disabled = true` | On an object: not drawn. On a script, a track or a response: as if it were not there |
| `op = "add"` | A new object (give it an `id` from `0x80000000` up), script or track; new objects are drawn over the package's own |
| `op = "replace"` | The entry stands for the whole object, script or track, so all of its fields are needed |

Many objects are placed and shown by Overbright's code while a menu runs. What the code sets it sets
over the package's value: a number the HUD writes every frame keeps its new text whatever `text` says, and a script
that moves an object moves it from its `base`. If a change does not show, look for a script of the object that drives the
same words (`target_word` 0 is the colour, 7 the position, 14 the size).

A complete file that makes the main menu's title orange:

```toml
schema = "ob.fe-package/1.1"
name = "UI_Main.fng"

[[object]]
id = 906444

[object.state]
color_bgra = [0, 140, 255, 255]
```

Two things to look for when an object does not change:

- A script sets the value again: then the change goes into the script's track (`[[object.script]]` with its `name`, and
  `[[object.script.track]]` with `param`, `target_word` and the new `base`).
- The object is not the one on the screen. Some packages hold objects that are never shown, such as the player's name in
  `UI_Main`: the name at the bottom of the main menu belongs to `UI_PC_Help_Bar`.

A new picture is an image of the pack in `frontend/textures/images/`, see "UI art" in [HUD layout](hud-layout.md).

## Change a font

`frontend/ui/fonts/<name>.toml` (every language) or `text/<language>/fonts/<name>.toml` (one language) changes a font the
same way, by character:

```toml
schema = "ob.font/1.0"
name = "conduitmditc_tt21i"
line_height_px = 28

glyph = [
  { code = 0x0041, advance_px = 14 },                  # A: a little wider
  { code = 0x20AC, op = "add", x_px = 200, y_px = 180, width_px = 12, height_px = 18, advance_px = 13 },
]
```

`hud fonts --to <folder> --format toml` writes the game's own fonts in this form. `op = "add"` at the top makes a font of
a new name. A font file in the game's own format (`.bin`) works as before and takes the font's place.

## See it while you work

In a [test run from Studio](studio.md#the-game-link) a saved package, font or HUD layout file is in the running game
within about a second: no restart, the car stays where it is. A file that does not read leaves the game as it was and
Studio's status bar says why.

## Several packs, and mistakes

Packs apply in the player's load order. Two packs that change different fields of one object both count; where they change
the same field the stronger pack wins. An entry that is wrong (an id the package does not have, a script driving words
the object does not have, a wrong type) is left out alone; a file that cannot be read is not used at all. The game's log
says each once, with the pack, the file and the place.

The format, with every field: [asset-format/ui.md](asset-format/ui.md) §3 and §4. The game's own menus in this form
are part of a base set ([Open files](open-files.md)).
