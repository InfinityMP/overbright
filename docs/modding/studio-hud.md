# Studio HUD

> The HUD view is in Studio's window (Ctrl+7, [Studio](studio.md#hud)) and on the command line
> (`overbright-studio-cli hud …`, [Studio command-line tool](studio-cli.md)): the in-game HUD of each race mode drawn
> on screens of every common shape, with the mod's HUD layout applied, and the edits that change it.

A mod can move, resize, hide and anchor the objects of the in-game HUD ([HUD layout](hud-layout.md)). The HUD view
shows what that does on a 4:3, 16:10, 16:9, 21:9 and 32:9 screen at once, so a layout is made for all of them, not only
for the screen it was made on. The mod's layout is the file `frontend/ui/hud-layout.toml` in its folder; it is a document
of the mod's history, so every change is one step that Undo takes back, and a mod exported as a mod pack carries it
([Share a pack](share-a-pack.md)).

## The view

```
overbright-studio-cli hud show --mod maps/docks
overbright-studio-cli hud start --mod maps/docks
overbright-studio-cli hud set --mod maps/docks --package HUD_SingleRace --object 0x0000AB12 --anchor bottom-right --dx -20
```

The big picture is one screen: the dashed frame is the 4:3 canvas the HUD is laid out on, each box is a top-level
element of the HUD, and a dot on the screen's edge marks the side the element sticks to (larger and joined to the box
when the mod's layout anchors it, in the accent colour). A hidden element is dashed. Under it, every size of the
matrix in small: 640 × 480, 960 × 600, 1280 × 800, 1366 × 768, 1920 × 1080, 2560 × 1080, 3840 × 1080 and 3840 × 2160;
click one to make it the big picture. The pictures are outlines: the game's textures are not drawn, so nothing of the
original's art is shown or saved. The elements are the objects of the game's HUD packages as the race shows them,
named by their picture (a plain box by its size and place); the minimap's many small markers are left out, and the
gauges the game draws from its own code are not objects a layout can change, so they are not listed.

The list on the left has the race mode (free roam and circuits, drag, drift, Street X: each has its own HUD package),
the screen size, *Start from the native layout* and the elements of the HUD as the chosen race shows it. A dot at the
end of a row means the layout changes that element.

## Changing an element

Pick an element in the list or by clicking it in the picture; its fields are on the right:

| Field | Does | `hud set` |
|---|---|---|
| Move right | Canvas pixels to the right (negative: left) | `--dx` |
| Move down | Canvas pixels down | `--dy` |
| Size | Factor, 0.05 to 20, with everything inside it | `--scale` |
| Shown | No: the element is not drawn | `--hidden` |
| Sticks to | The side of a wide screen it keeps: left, right, top, bottom, centre or a pair; *The original's rule* leaves it to Overbright | `--anchor` (`none` takes it back) |
| Reset | Takes the element's entry out: the original's values again | `--reset` |

Each change is one step of the mod's history ("Move a HUD element", "Anchor a HUD element", …). With the keys: ↑ ↓ move
over the rows, Enter opens the fields of the element, ↑ ↓ choose a field and ← → change it (Shift: ten at a time), Esc
goes back to the list. The pad: D-pad, A and B do the same. Anchors count on top-level elements; the picture shows them
only for those. At 4:3 nothing moves, whatever the anchor says.

The sub-line names the mod's UI textures, fonts and [changed menu packages](menus.md), and the list under the fields shows each file and what the game does
with it ([HUD layout](hud-layout.md), "UI art"; `hud art` prints it). The pictures stay outlines; a replaced texture shows in the game.

*Start from the native layout* writes the layout with every object of the four HUD packages and nothing changed (as
`hud export` prints it, [HUD layout](hud-layout.md)); it is never written over a layout the mod already has. Later edits
rewrite the file without the starting comments.
