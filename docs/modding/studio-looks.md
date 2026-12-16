# Studio Looks

> Looks is on the command line (`overbright-studio-cli looks …`, [Studio command-line tool](studio-cli.md))
> and in Studio's window (Ctrl+6, [Studio](studio.md#looks)): the painted textures and the region's search, Open in
> paint program with its watcher, the before / after view, picking a texture by clicking it in World's 3D view,
> Repaint from blank and the warning for textures made from the game's pixels. Changes also lists and resets the
> painted textures ([Studio](studio.md#changes)).

Looks lets you paint the game's textures in your own paint program. Overbright ships no texture art: the textures
you start from are your own game's, read from your game files, and what you paint stays in your mod's folder.
Looks never writes into the game's folder.

## Painting a texture

```
overbright-studio-cli looks open --mod maps/docks --texture world:0x1A2B3C4D
overbright-studio-cli looks watch --mod maps/docks
```

- **`looks open`** writes the texture's *work file*, `work/looks/world/<NAME>.png` in the mod's folder, and prints
  its path: open it in your paint program. It starts from the game's own texture, or from the mod's image when
  the mod already changes it. With `--blank` ("Repaint from blank") it starts from an empty canvas of the
  texture's size instead. A work file that exists is never overwritten: your paint is kept (and `--blank` is
  refused until you remove the file).
- **`looks watch`** watches the work files. Each save is taken in once the file has stopped changing (a program
  still writing it keeps changing it) and reads as a PNG the game takes (each side 1 to 4096): it becomes **one
  step** of the mod's history, named "Paint <NAME>", which undo takes back like any other step. A file that does
  not read yet is left until it changes again. `looks import --texture …` takes one work file in at once.
  When Studio or the map editor has the mod open, the step goes to it through the mod's inbox; it makes the step
  and writes `looks.toml` and the texture under `textures/` when it next saves the mod (about 2 s later, or on
  Ctrl+S). Undo there takes the texture away again.
- **`looks list`** shows the mod's changed textures and its work files.
- **`looks find <words>`** (or `--text 0x1A2B3C4D`) finds the region's world textures by name or hash and says where
  each is used: its id for `looks open`, name, hash, size, the models that draw it and the sections they are in. It
  is the search of Studio's Browser, so the same words give the same answer in both.

No marker file is needed for a program that saves in two steps: a work file is read only after it stopped changing
over one look and only when it reads as a whole PNG, so a half-written file is never taken in (a test tries every
length of a write).

### The guide on a blank canvas

A texture painted from blank shows, in Studio's Changes (the Inspector, beside the original), a faint outline of
the original's layout over your canvas. The guide is made from the original's pixels while the page is drawn and is
never written: not into the work file, the image store or the pack data, so the texture stays clean and stays marked
`blank`.

A texture is named by its domain (`world` or `car`) and the game's hash of its name: `world:0x1A2B3C4D`. The
texture editor in the game (F7, [Texture editor](texture-editor.md)) shows both.

### Where the pixels came from

Each changed texture keeps where its pixels started: `game` (from the game's own texture: the result is
*derived* from the original's pixels) or `blank` (your own). Derived textures are made from the original game's art: they are
fine in your game, and Studio will warn before you share them. You are responsible for what you share; Overbright
never hosts or shares mods.

## In Studio's window

The Looks workspace does what the commands do, with the same code: **Open in paint program** is `looks open` followed
by the system's default image program and `looks watch` (each save is one step; the window says Watching, the last
save taken in and any error), **Repaint from blank** is `looks open --blank`, and the search is `looks find`. The
program is the system's (`xdg-open`, `open`, `start`); Studio never starts one by itself, only on that button. The viewer
shows the original and your picture as one picture with a divider you drag (or move with the arrow keys, Home / End
or the pad); [Studio](studio.md#looks) lists the keys.

## Car textures

A texture is `world:` or `car:` and the game's hash of its name. Car textures are not part of a region: Looks reads
them from the car files (each car's `TEXTURES.BIN`, the shared `CARS/TEXTURES.BIN` and `CARS/WHEELS/TEXTURES.BIN`,
and `GLOBALB.BUN`'s packs), from the open texture items of a graduated base set when it holds them (the pixels of a
DDS stay in the mapped bundle until a picture is made) and from the original files otherwise. The result is the
same either way. The search in Looks lists the car textures the words match after the region's (a few seconds the
first time, on a worker thread); `looks find --cars <words>` lists them on the command line, and
`looks open --texture car:0x1A2B3C4D` opens one. A car texture is named by its hash alone, so the mod's
`textures/car/<HASH>.png` replaces it for every car that uses it. Save, one undo step, the live test game: as for
world textures. Without a game folder car textures cannot be started from (a mod's own image of one still loads).

## Live in the test game

A test run started with `--looks-live <mod>/textures` shows each step in the running game within a second: the
game watches the mod's texture folder as [Reload Packs When Changed](pack-hot-reload.md) does, for that run only,
whatever the setting says, and takes those textures before every other pack. Only a test run (`--map-mod` or
`--map-file`) takes the flag; a normal start loads an enabled mod's textures without watching them (below), and
nothing is written to your options.

Studio's and the map editor's **Test race** and **Drive here** start the game this way: the mod's `textures/`
folder is that run's live folder, so what you painted shows in the test, and a save during it shows within a second.

## One prop's surface: swap or tint

Painting a texture changes every place the game uses it. To change one placed prop only, give it another of the
game's own textures or a tint in the map editor (the **Look** section of the Properties panel, [map-editor.md](map-editor.md) "Texture swap
and tint"; `props swap` and `props tint` on the command line). The mod stores the texture's name and the tint's
three numbers in `map.obmap`, no picture; the live test game shows the change as it shows a moved prop.

## In the player's game

When the mod is on in the launcher (`maps/enabled.txt`), its `textures/` load in a normal start through the same
path as texture packs: in the list's order (the last mod the strongest), before the Overbright packs and the
launcher's texture mods. No mod on, or none with textures: nothing is read, the native path. The launcher's mod
row says how many textures a mod changes ("1 race · 51 prop edits · 5 textures").
Rendered check: `scripts/checks/map_mod_looks_shot.sh GAME OUTDIR` takes the free-roam shot with a mod that paints
every city texture magenta, on, present but off, and with no maps folder; "off" and "none" must be the plain shot
exactly.

## Sharing

Studio's Mod page, the map editor's **File ▸ Export…** and the launcher's **Export…** write the same shared copy:
`map.obmap`, `looks.toml`, `textures/` and `provenance.toml`, never `work/` or `.editor/`. Each import (Studio, the
map editor, the launcher) brings the textures back. Before a mod with derived textures is exported, each asks
first ("Made from the original game"); a pack file `looks.toml` does not list as `blank` counts as derived.

Measured headless on the reference desktop (`crates/ob-studio/tests/looks_live.rs`, a stand-in paint program, the
watcher ticked by the game's frames at 60 fps): about 0.2 to 0.4 s from the save to the frame that draws it.

## The mod's files

| Path in the mod's folder | What it is |
|---|---|
| `looks.toml` | The changed textures: per texture its id, name, `origin` (`game` or `blank`), image (by content) and size. A document of the mod's history; two programs changing two different textures both keep their change. |
| `textures/world/<HASH>.png`, `textures/car/<HASH>.png` | The pack data the game reads, written from `looks.toml`: what the list says and nothing else. |
| `work/looks/…` | Your work files. Never part of the mod you share. |
| `.editor/looks/<content>.png` | Every image a step named, by its content, so undo gets the image back. Never exported. |
| `.editor/looks-work.toml` | Which work file is which texture and where it started. |
