# HUD layout

A mod pack can move, resize or hide single objects of the in-game HUD. Without one, the HUD is the original's, drawn
exactly as before: the layout comes from the game's own HUD packages and a pack only adds changes on top.

## Make one

1. In your pack's folder make `frontend/ui/hud-layout.toml`.
2. Name each object you change as `<PACKAGE>/0x<ID>`: the HUD package (`HUD_SingleRace` for free roam and circuit
   races, `HUD_Drag`, `HUD_Drift`, `HUD_Short_Track` for Street X) and the object's id.
3. Give what you change; everything you leave out stays as it was.

```toml
schema = "ob.hud-layout/1.0"

[object."HUD_SingleRace/0x0000AB12"]
dx = 24        # pixels to the right (the HUD canvas is 640 × 480; negative: left)
dy = -10       # pixels down (negative: up)
scale = 1.2    # 20 % bigger, with everything inside it
hidden = false # true: not drawn at all
```

The ids are the package's own. To change more of an object than its place, size and visibility (its colour, picture,
text or animation), see [Menus and fonts](menus.md). Studio's command line writes all of them for you:

```
overbright-studio-cli hud export --to my-pack/frontend/ui/hud-layout.toml
```

The file has every object of the four HUD packages with values that change nothing, and a comment line per object (its
kind, picture, place and size, and whether it is top-level). Keep the objects you change and delete the rest; the file
as written draws the original HUD exactly.

## In Studio

Studio's HUD view (Ctrl+7, [Studio HUD](studio-hud.md)) draws the HUD of each race mode on screens of every shape and
edits a mod's layout: offsets, sizes, visibility and anchors, each change one step of the mod's history, in the file
`frontend/ui/hud-layout.toml` of the mod's folder. A mod exported as a mod pack carries the file.

## Anchors on wide screens

On a screen wider than 4:3 the original's HUD is drawn in its 640 × 480 canvas and Overbright moves each top-level
element toward the edge it sits near; what is in the middle stays in the middle. A layout can say where an element sticks instead, so it keeps its place at 16:9, 21:9 and 32:9 alike:

```toml
[object."HUD_SingleRace/0x0000AB12"]
anchor = "bottom-right"   # left, right, top, bottom, centre, or a pair: top-left, bottom-centre, …
dx = -20                  # offsets count from the anchor, in canvas pixels
```

`anchor` counts on a top-level object and moves the whole element with everything inside it; on a deeper object it is
ignored. A word names one side and leaves the other axis in the middle (`left` is left, middle). At 4:3 nothing moves,
whatever the anchor says. The HUD Layout setting (Centered or Full Width) still decides how far toward the screen's edge
an anchored element goes.

## UI art: textures and fonts

A mod pack can also replace the front end's and the HUD's pictures and fonts, by the game's own names. The original is
the base; the packs that are on are applied in the player's load order, the strongest pack first. A pack with none of
these files changes nothing, and with no pack on the menus and the HUD are the original's, pixel for pixel. Overbright
ships no art of its own: the images are yours, or the player's, made from the game's own textures (the texture editor
and `tex_png`-style exports give the starting files).

| Folder in the pack | Holds |
|---|---|
| `frontend/textures/images/` | Pictures of the front end (menus, icons, glyph pages): PNG or DDS |
| `global/textures/images/ui/` | Pictures of the in-game screens (HUD, pause, post race, custom gauges): PNG or DDS |
| `frontend/ui/fonts/` | Fonts for every language: `<FONT NAME>.bin`, or `<FONT NAME>.toml` with the glyphs that change ([Menus and fonts](menus.md#change-a-font)) |
| `text/<language>/fonts/` | Fonts for one language (read for the game's text language), over the shared ones |

- **A texture** is named by the game's texture name (`MAIN_ICON_CAREER.png`) or its name hash (`0x1A2B3C4D.png`, as
  the texture editor writes it). It takes the place of the texture of that name, at any size (the picture is drawn in
  the same box; the sharper art is sampled as HD UI Art is). A name the game does not have is not used.
- **A whole font** is a font file in the game's own format: the body of the font chunk (`0x30201`) as it is in
  `LANGUAGES/<language>.bin` and `GLOBAL/GLOBALA.BUN`: the name at the start, the glyph page's texture name at +0x100
  and the `FNTF` glyph table at +0x200 ([asset-format/ui.md](asset-format/ui.md) §3.2). `hud fonts --to <folder>` (Studio CLI)
  writes the game's own fonts as such files to start from. The file's name (without `.bin`, any case) is the font's
  name; a file of a name the game has replaces that font, one of another name adds a font a menu package can name. A
  font's glyph page is a texture like any other: replace it by the texture route, under the page's name (the glyph
  table's coordinates stay those of the original page, so a sharper page of the same layout needs no new table). Glyph
  tables for another script are made the same way; the language's own `text/<language>/fonts/` holds them.

Studio shows what a mod replaces: the HUD view and Looks name the number of UI textures, fonts and menu packages in their
sub-line, the HUD view lists each file with what the game does with it (replaces the original, overruled by a stronger pack, not a
texture of the game, does not read), and `hud art` prints the same list.

A file that does not read (not an image, a font with no glyphs, a line height out of range, larger than 1 MB) is left
out and the original, or the weaker pack's file, stays: one line in the game's log with the pack, the file and the
reason, the first time it is met.

## What happens when it is wrong

The HUD never breaks on a bad layout. A file that cannot be read, or has the wrong `schema`, is left out whole; an
entry with a value out of range (offsets within ±4096, scale 0.05 to 20), an unknown field or a key that is not
`<PACKAGE>/0x<ID>` is left out alone; an id the package does not have is not used. Each is one line in the game's log
with the pack's name and the reason, and the HUD keeps its own layout for it.

With several packs on, the stronger pack's entry for an object replaces the weaker pack's entry for it.

The format is in [asset-format/ui.md](asset-format/ui.md) §3.6.
