# Map editor and map mods

> **Preview.** The map editor ships as a preview: it works, but not every part is finished and its
> files may still change between versions. Keep a copy of map mods you care about.

The map editor is the World and Races workspaces of Overbright Studio ([Studio](studio.md)): World brings the prop
tools forward, Races the race tools. There is no separate editor program. In Studio Ctrl+D opens Studio's Changes page
(Duplicate stays in the Edit menu and the prop menu) and Ctrl+N opens Studio's New mod dialog.

With the map editor you can:

- move, delete and add props in the city (signs, barriers, trees, street furniture);
- build races of your own on the game's roads, checked as you go;
- test a race in the game with one key, or simulate it without a window and watch the replay;
- share your work as a `.zip`.

The editor is part of Studio, `overbright-studio`, next to the game and the launcher. Everything it saves is
a **map mod** in Overbright's own data folder, applied on top of the original data when a world loads. The
game's files and your career save are never written.

If no map mod is on, none of this runs: worlds and races are the original's.

## Snap modes

One mode for every tool that places or moves (**K** cycles it; the Snap submenu of the Edit menu or the toolbar's **Snap** button sets it; the hint line under the view names the mode in force):

- **To surface**: props move in steps (0.25 m and 15° unless changed with a right-click on **Snap**) and land on the ground where they are put down; race points snap to the road; collision corners snap to existing corners.
- **Keep height** (the start): the same steps with the prop's height kept, as the editor always snapped.
- **Free**: nothing snaps: moves and turns are exact and a point lands where the mouse is.

Alt no longer changes snapping: **Alt + drag** an arrow copies the selection, as Shift + drag does. Esc during either puts everything back.

## Select street

**Edit ▸ Select street** selects the props along the street the first selected prop stands on, up to the junction at each end (a junction is where the road branches into more than one way on), within 14 m of the road's centre line. Duplicate, Move and Delete then work on the whole street. What is read from the game's road data and what is guessed: the connections between road pieces and the end each one enters are read from the road records (the same ones the game's route search follows), and were checked against the real Bayview roads (five streets between junctions, a dead-end road and a loop). That a junction is a place where more than one way meets, and that a prop within 14 m of the street belongs to it, are our own reading. Where the game's road records give no connections (the free roam overview) the street is the single road piece the prop stands on.

## Typed values

In the Properties panel, numbers you type (position, heading) wait: **Enter** or the **Apply** button uses them as one undo step; leaving the field or **Esc** puts them back. Dragging a number moves the prop as you drag and is one undo step when released; Esc during that drag puts it back.

## Opening it

- From the launcher: **Mods** page, **Map mods**: choose a mod and press **Open in Studio**. Studio opens on that
  mod in its World workspace. Press **Open Studio (preview)** on the **Dev** page to start on Studio's Home and make a
  new mod or open another one there. Only one Studio runs from the launcher at a time; the launcher reads the mods
  again when it closes. The button is greyed, with the reason, when Studio is not beside the launcher.
- From a terminal: `overbright-studio [--mod <folder>] [--workspace world|races] [--region <code>] [--maps <dir>]`.
  The game folder is taken from `NFSU2_ROOT` or Overbright's saved game folder, as the game does; `--maps` names
  another map mods folder; `--mod` also takes the path of a mod's folder.
- Inside Studio: Home's list of mods and the Mod menu open a mod; the File menu's New mod… makes one. World and Races show
  the mod that is open.

Studio edits one map mod on one region (the city, `L4RA`, for nearly everything) at a time. With no mod open, Studio
shows its Home: **New mod**, the recent mods and the map mods folder; **File ▸ Import…** takes a mod folder, a
`map.obmap` or a `.zip`.

## The window

There are no modes: one tree, one toolbar, and the tools follow what is selected.

- **Toolbar**: the same buttons in the same order in every state. At the left **Select** (Q), **Move** (W),
  **Rotate** (E) and **Snap** (right-click it for the steps; with a race tool armed it snaps race points to the
  road); then the race tools in their own slot: **Checkpoint** (C), **Start** (S), **Finish** (X),
  **Grid** (G) and **AI line** (A); then **Undo**, **Redo** and **Save**; at the right **Simulate**, **Drive here** and
  **Test race**. A button that cannot act is greyed out and says why when hovered (the race tools until
  a race exists). On narrower windows the labels get shorter (no key hints, "Drive" for Drive here); nothing
  moves or disappears.
- **Tools**: with **Select** a click selects a prop or a race point and never adds anything. **Move** and
  **Rotate** drag the selected props' handles. A race tool is armed by its button or key and adds to the
  selected race on every click on the road until **Esc** (back to Select) or another tool. **Race ▸ New race**
  arms Start, and the start line placed arms Checkpoint. Picking a prop disarms a race tool.
- **Left: the tree.** On top the **Mod card** (name, author, how many races and prop edits; a click opens
  **Mod details**), then **Races** (each race with its start grid, start line, checkpoints and finish line, an
  error badge when it cannot be raced and a **tested** badge when it finished a test as it is now, and **New
  race…**), then **Props** (the moved, deleted and added props; each with **Reset to original** and **Delete**).
  A click on a row selects it. Below 1400 points of window width the tree starts folded to a narrow rail that
  names its three parts; a click on the rail opens it, the button at the tree's top folds it again.
- **Centre: the view.** The 3D view, drawn by the game's own renderer, or the top-down overview (T) with the road
  network (**View ▸ Roads**, on by default: the drivable sections' outlines, the roads a race's base track allows (bright, the
  rest dim, and the base track's own route faint under them),
  the closed race barriers in red, the camera as an arrow, the pointer's x, y; a double-click flies to the place). The
  selection and its handles are drawn on top, and in both views the races: the selected race bright with its
  start and finish lines, grid and checkpoints, the others' routes dim. The buttons at the view's top right pick
  the look: **Auto** (street near the ground, whole map from above), **Street** (what the game draws on the
  street, with fog), **Whole map** (every section of the region, no fog), **Top** (the top-down overview, T) and
  **Haze**; and the light: **Work light** (the default) brightens the dark parts of the picture for editing, so
  the region at its night time stays readable from above; **Game look** shows the picture exactly as the game
  draws it. The work light is a pass of the editor alone, between the finished picture and the window: it
  measures the picture's average brightness, raises the darks by up to 32 times along a curve that keeps white
  white and each colour's hue, and lifts black slightly. The game, its renderer and its options are not changed.
- **Hint line** (under the view): the tool in force, what a click does with it, **Esc** back to Select while a
  race tool is armed, and how to fly (over the top view: right-drag pans, the wheel zooms, Home fits, a double-click flies there). **hide** at its right; **View ▸ Hint line** shows it again.
- **Right: Properties** of the selection (below). Its button folds it to a rail.
- **Bottom tabs**: **Prop browser**, **Race**, **Validation**, **Streaming**, **Simulate** and **Log**. The button at the right of the
  tabs folds them to the tab strip. The side and bottom panels are resized by dragging their edge; their sizes
  are kept with the mod.
- **Menu bar**: the menus below, and the mod's name and region at the right with a dot while there are
  unsaved changes.
- **Status bar**: saved or unsaved (and why the last save failed, if it did), the last message, the camera, the warning and
  error counts, and a test run's state and result.

## Menus

A menu item that cannot act now is greyed out and says why when hovered (Duplicate with no prop selected). Every item does something; a test checks that each one has a taker.

| Menu | Items |
|---|---|
| File | **File ▸ New map mod…** (Ctrl+N; Studio's File menu says **New mod…**: its dialog asks a name, its folder and the region), **File ▸ Open map mod…** (Ctrl+O; Studio picks the mod with its Mod menu, Home and the Browser instead), the five most recent mods (Studio's Home lists them), **File ▸ Save** (Ctrl+S), **File ▸ Mod details…** (name, author, description), **File ▸ Import…** (a mod folder, a `map.obmap` or a `.zip`), **File ▸ Export…** (a `.zip` or a folder: the map and the mod's textures, `looks.toml` and `textures/`, never `work/` or `.editor/`; textures from the original game's pixels are warned about first; it proposes `<folder>.zip` in the `exports` folder of Overbright's data folder, made on the first export, and the status line says where the file went), **File ▸ Export as mod pack…** (a `.obpk` file for the launcher's Mods page: the placements, races and textures as the asset format's own files; it proposes `<folder>-1.0.0.obpk` in the `exports` folder), **File ▸ Quit** (Ctrl+Q; saves first, and asks only when that fails) |
| Edit | **Edit ▸ Undo** and **Edit ▸ Redo**, named by the step they undo or redo (256 steps), **Edit ▸ Duplicate**, **Edit ▸ Delete**, **Edit ▸ Select all of this solid**, **Edit ▸ Drop to ground**, **Edit ▸ Revert look**, **Edit ▸ Rotate 90°**, **Edit ▸ Face camera**, **Edit ▸ Select street** (see Select street), **Edit ▸ Build collision from mesh** (see Collision from a mesh), **Edit ▸ Snap ▸ To surface**, **Edit ▸ Snap ▸ Keep height**, **Edit ▸ Snap ▸ Free** (see Snap modes), **Edit ▸ Collision ▸ Draw wall**, **Edit ▸ Collision ▸ Draw ground** and **Edit ▸ Collision ▸ Remove wall** (see Removed and drawn collision), **Edit ▸ Add road** (see Roads and lanes) |
| View | **View ▸ Roads** (the road network over the top view), **View ▸ Edit roads** (see Roads and lanes), **View ▸ Show nearest road**, **View ▸ Frame selection** (F), **View ▸ Reset camera** (the region's overview), **View ▸ Top view** (T), **View ▸ Isometric view**, **View ▸ Go to…**, **View ▸ Views ▸ Save view…** and the Views menu's **Delete view** submenu (see Hiding props, views and Go to), **View ▸ Collision ▸ Off**, **View ▸ Collision ▸ Invisible barriers** and **View ▸ Collision ▸ All collision**, **View ▸ Collision ▸ By kind** and **View ▸ Collision ▸ By surface** (see Collision), the Kinds submenu of View ▸ Collision (**View ▸ Collision ▸ Kinds ▸ Invisible walls**, **View ▸ Collision ▸ Kinds ▸ Barriers**, **View ▸ Collision ▸ Kinds ▸ Walls behind scenery**, **View ▸ Collision ▸ Kinds ▸ Road floors**, **View ▸ Collision ▸ Kinds ▸ Floors that are not ground**, **View ▸ Collision ▸ Kinds ▸ Added props'**, **View ▸ Collision ▸ Kinds ▸ Moved props'**, **View ▸ Collision ▸ Kinds ▸ Drawn by this mod**, **View ▸ Collision ▸ Kinds ▸ Show every kind**), the Opacity submenu (**View ▸ Collision ▸ Opacity ▸ 25 %**, **View ▸ Collision ▸ Opacity ▸ 50 %**, **View ▸ Collision ▸ Opacity ▸ 75 %**, **View ▸ Collision ▸ Opacity ▸ 100 %**), **View ▸ Collision ▸ Wireframe** and **View ▸ Collision ▸ Full-height walls** (see Collision), **View ▸ Collision ▸ Show race barriers** (only in Studio's World: the other races' barriers, off by default), **View ▸ Hide selected** (H), **View ▸ Isolate selected** (Shift+H), **View ▸ Show all** (Alt+H), **View ▸ This mod's changes only** (see Hiding props), **View ▸ Hint line** |
| Race | **Race ▸ New race**, **Race ▸ Test race**, **Race ▸ Test again** (F5), **Race ▸ Drive here** (Shift+F5), **Race ▸ Restart race** (Ctrl+F5), **Race ▸ Drive to record**, **Race ▸ Test without selected props**, **Race ▸ What the game loaded**, **Race ▸ Open game log**, **Race ▸ Save game support file**, **Race ▸ Test car and clock…** |
| Help | **Help ▸ Controls**: every key, made from the editor's key table |

## Controls

**Help ▸ Controls** lists the same keys as this table; both are made from the editor's key table (a test checks
that this table matches it). Tab is not the editor's: it moves the keyboard focus between fields. Single keys
do nothing while a text field has the keyboard.

In Studio most of these keys can be changed: Settings ▸ Keys and pads lists the tools, Frame the selection, the top
view and its fit, Hide, Isolate and Show all, the collision layer, the snap mode, Draw wall and Draw ground, Drop to the
ground, Delete, the previous and next checkpoint and Play / pause, with the same change, clear, reset and clash rules as
the other commands (docs/modding/studio.md, "Keys and pads"). The keys that hold the mouse, Esc, Enter, Backspace, the
arrows, the file keys, undo and redo, the test keys and Ctrl+D stay as they are. **Help ▸ Controls**, the menus, the
tools' tooltips and the hint line show the keys as set; the table below is the defaults.

| Keys | Does |
|---|---|
| `Q` | Select tool: a click selects a prop or a race point, never adds |
| `W` | Move tool: drag an arrow to move the selected props |
| `E` | Rotate tool: drag the ring to turn the selected props (the snap mode Free: turn freely) |
| `C` | Checkpoint tool: a click on the road adds a checkpoint |
| `S` | Start tool: a click on the road puts the start line |
| `X` | Finish tool: a click on the road puts the finish line |
| `G` | Grid tool: a click on the road adds a grid slot |
| `A` | AI line tool: a click adds a point to the racing line the opponents drive |
| `Esc` | Back to Select (a race tool armed); else clear the selection |
| `RMB + W A S D` | Fly |
| `RMB + Q / E  (F / R)` | Fly down / up |
| `RMB + wheel` | Fly speed |
| `Shift / Ctrl while flying` | Fast / slow |
| `Wheel` | Dolly; in the overview: zoom |
| `F` | Frame the selection |
| `T` | Top-down overview on / off |
| `Home` | Fit the overview to the region |
| `P` | Places layer: shops, garage, car lots, event starts, cash pickups, tips (drag the shops, garage, car lots and event starts to move them; click one to open its Data row) |
| `L` | Collision layer: off / invisible barriers / all collision |
| `H` | Hide the selected props (this view only) |
| `Shift+H` | Show only the selected props |
| `Alt+H` | Show every prop again |
| `LMB / Ctrl+LMB` | Select / add to the selection |
| `Shift or Alt + drag an arrow` | Copy the selection and move the copy (Esc cancels it) |
| `K` | Snap mode: To surface / Keep height / Free (every placing and moving tool follows it) |
| `Shift + click on the route` | Insert a checkpoint there |
| `[ / ]` | Previous / next checkpoint |
| `Ctrl+D` | Duplicate |
| `Del` | Delete |
| `B / Shift+B` | Draw wall / Draw ground (Enter or the first corner finishes the outline) |
| `Esc, Backspace` | In a drawing tool: Esc drops the shape, again puts the tool down; Backspace the last corner |
| `End` | Drop to the ground |
| `RMB on a prop / Shift+F10` | The prop menu: Rotate 90°, Rotate…, Face camera |
| `Ctrl+Z, Ctrl+Y (Ctrl+Shift+Z)` | Undo, redo |
| `Ctrl+N, Ctrl+O` | New map mod, open a map mod |
| `Ctrl+S` | Save |
| `Ctrl+Q` | Quit |
| `Enter` | Confirm a dialog |
| `F5 / Shift+F5` | Test again (the last test target) / Drive here |
| `Ctrl+F5` | Restart race (the open test game) |
| `Space` | Play / pause the simulation (its timeline under the view) |
| `Left / Right, Shift+Left / Right` | The simulation a recorded frame back / on, a second with Shift |
| `Up / Down` | Show the line above / below in What went wrong (Simulate tab) |

While the right mouse button is held the tool keys fly the camera instead (W A S D, Q / E).

## Districts

World's **View ▸ Districts** draws the thirteen district records of Bayview's free roam as outlines with the game's names: twelve
carry a name of the game's table (Jackson Heights, Pigeon Park, Beacon Hill East and West, Hotels, Finance, Fort Union, South
Market, Stadium, Airport, Coal Harbour East and West) and one carries none (shown as UNNAMED; the table's thirteenth name, El
Norte, has no record). The game shows a district's name on the screen when you drive in, and from career stage 2 it may start
Rachel's line for that neighbourhood. Nothing else reads a district, so no edit of one can lock the career
([asset-format/career.md §12.6](asset-format/career.md#126-edited-districts-the-district-overlay)).

A click on a district's name selects it, and the tree's **Districts** branch lists them with a Show button that flies the
view there. The layer shows only on free roam's region (L4RA).

### Editing a district

The selected district shows a round handle on every corner and a small one on the middle of every edge. Drag a corner to move it;
drag a middle to add a corner there. Esc puts it back, and letting go is one step of the mod's history that writes
`records/district.toml`, so Ctrl+Z takes it back. An outline has 3 to 16 corners, as many as the game's record holds.

The **District** panel in the Properties column has the same by numbers: the **Name** (one of the game's thirteen, or none), each
corner's position with **+** (a corner halfway to the next one) and **-** (remove it), **Back to the game's own** and **Open its
row in Data** (the Data page's **World** tab). The command line has `districts show`, `name`, `move`, `insert`, `delete` and
`reset` ([studio-cli.md](studio-cli.md)).

The panel says what is worth knowing about your edit while you drag, and the Problems list (and `checks run`) has it too, with the
place on the map. These are warnings; none of them stops a test or an export:

* the outline crosses itself (the game leaves the part between out) or encloses no ground;
* two districts share ground they did not share before (the game takes the one listed first) or one lies wholly under others;
* ground that was in the district is in none now (the name shown last stays);
* an entry that names no district of this install, or whose original value differs here.

A test drive that is running takes a changed district at once. The Changes page has a row per edited district with its name and its
outline as one value, and says when another mod's outline wins; a mod pack exports the file with the rest.

**How the layer is checked.** `ob_studio::districts` reads the real route data (thirteen records with an outline each, and the
layer's test agrees with the game's own zone lookup) and checks the edits and every finding on drawn squares; `studio::world_tests`
draws World with the layer on at the six review sizes for the mouse, keys and pad (both names inside the view, the panel with a
seeded edit), takes a click on a name and drags a corner and an edge's middle (one step each, Esc, undo). In the game,
`tests::districts` drives into a renamed and a reshaped district at 30, 60, 120 and 200 frames a second and compares a
career save with the mod, without it and after it is removed (only the name of the neighbourhood last entered differs while the mod is
on, and the game clears it when it loads). Shots: `--workspace world --districts [--district N]
--view top`.

## Places

World's **View ▸ Places** (P) draws the game's places over the view: the shops, the garage, the car lots,
the event starts, the hidden cash pickups and the engage tips of Bayview's free roam, each as a lettered marker (S, G,
C, E, $, T) where the game puts its icon (the centre of the route trigger's ground box, as the minimap and the World
Map do; [asset-format/career.md §12](asset-format/career.md#12-place-markers-shops-garage-car-lots-race-starts)). A
name shows under the pointer, on the selected place, on the place that starts the event selected on the Career board,
and on every place in the overview when it is zoomed in (under 1.2 m per point). Events that share one start are one
place, named after the first with `+n`. The layer shows only on free roam's region (L4RA).

The cash pickups and the tips have no overlay that moves them: a click on a pickup selects it and opens its row in
the Data page, a click on a tip says so under the view. The tree's **Places** branch lists every place by name in a
group per kind; Tab and the D-pad reach the rows, Enter (A) takes one like a click, and its Show button flies the view
there. The layer is view state: it is never in the mod.

### Moving a place

The shops, the garage, the car lots and the event starts can be moved (the game side:
[asset-format/career.md §12.5](asset-format/career.md#125-moved-places-the-place-overlay)). Press on one and drag: the icon
follows the pointer over the ground (in the overview, or where the camera's ray meets the place's height), Esc puts it back,
and letting go is one step of the mod's history that writes `records/place.toml`, so Ctrl+Z takes it back and Ctrl+Y does
it again. A click without a drag only selects the place. A place the mod moved shows a thin ring where the game puts it.
Events that share one start move together.

The **Place** panel in the Properties column shows the selected place: how far it was moved, its fields (position x and y,
and for the experimental ones below, one step each), **Back to where the game puts it** and, for a place with a Data row,
**Open its row in Data** (an event start's event). **Open its position in Data** goes to the place's own row (the Data page's
**World** tab). **Height, heading of the car's scene and the GPS point** are labelled **Experimental**: the game
moves a place's trigger, ground box, marker, emitters and GPS point together (traced), but what it does with an unusual
height, heading or GPS point was not traced, so those fields change the mod only and say so. Nothing is moved outside
`records/place.toml`; with no entry in it the game's places are the original's, bit for bit. Places can be moved, not added or taken away: a save knows
shops and events by name, so the list stays the game's. The command line has `places show`, `places move` and `places reset`. A
running test drive takes a moved place the next time it starts.

For an event start the panel answers **Why is this locked** for each event that starts there: whether it opens in some
play-through, and for every lock the rule it breaks by name and the limit's number
([career.md](career.md), "Reachability check"). The same lines are on the Career board's cards.

**How the layer is checked.** `studio::world_tests` draws World with the layer on at the six review sizes for the
mouse, keys and pad (every place's marker inside the view, the selected place's name drawn) takes a click on a
place with and without a Data row, drags a place (one step, Esc, undo, redo) and draws the Place panel with its
Experimental labels and a lock's rule; `ob_studio::places` reads the real career with the game's files (23 shops with a
trigger, 116 event starts for 222 events, 59 cash pickups).

## Hiding props, views and Go to

These only change what the view shows. None of it is a step in the undo list, none of it is written to the map, and a
mod saved with props hidden is byte for byte the mod saved without.

- **Hiding props.** **H** hides the selected props, **Shift+H** isolates them (only they are drawn) and **Alt+H**
  draws everything again; the same three are in the View menu (**Hide selected**, **Isolate selected**, **Show all**).
  A hidden prop is not drawn and not picked in the 3D view; the collision layer still shows its walls.
  **This mod's changes only** draws just the props the mod moved, deleted or added, so you see your own work on its
  own; the Show all item leaves that filter alone, switch it off with its own item. Going to a hidden prop shows it
  again. An undo that removes added props forgets their hiding.
- **Camera presets.** **Top view** (T) is the top-down overview, **Isometric view** looks at the selection, or at what
  the camera looks at, from a corner at 45 degrees, and **Frame selection** (F) flies to the selected props.
- **Go to…** opens a box that takes coordinates (`x, y`, in the world's metres), a prop's name (part of the name is
  enough; with several matches the one nearest the camera is taken, and it is selected) or a race point of the
  selected race: `start`, `finish`, `checkpoint 3` or `grid 2`, counted from 1. When it finds nothing it says so
  in the box and stays open.
- **Views.** **View ▸ Views ▸ Save view…** keeps the camera and the layers (the collision layer, the race barriers,
  3D view or Map, and the changes-only filter) under a name; the same name again replaces that view. Saved views
  are listed in the same menu, a click brings one back, and the Views menu's **Delete view** submenu removes one. They are
  kept per mod in `editor.toml` next to the camera, not in the mod, so they are not exported or shared with it.

## Props

- **Select** a prop with a click in the view or in the tree; Ctrl+click adds to the selection. **Edit ▸ Select
  all of this solid** selects every placement of the same model.
- **Move** shows an arrow per axis, **Rotate** (E) a ring around the vertical. The handles keep their size on
  screen, in the 3D view and in Top, and so does the reach of a race point's grab in Top (12 points at any zoom). Moves snap to 0.25 m and turns to 15° unless the snap mode is Free (see Snap modes; right-click **Snap** for other steps). Shift or Alt while dragging an arrow moves a copy. A
  drag moves the world as you drag and is one undo step when released; **Esc** during a drag puts everything back exactly as it was (a copy is taken back too) and leaves no undo step, for a race point as well. The hint line names the snap mode in force. With a prop selected the hint line names
  the Rotate key and the prop menu.
- **The prop menu**: right-click a prop in the view (a click, not a flight: the camera must not move between
  press and release), or press Shift+F10 with props selected. It selects the prop when it is not selected yet and
  offers **Rotate 90°** (a quarter turn to the left, seen from above), **Rotate…** (turn by a typed angle, or by
  −90°, 180°, −15°, +15°), **Face camera**, **Drop to ground**, **Duplicate** and **Delete**, each one undo step.
  Several props turn about their centre. **Edit ▸ Rotate 90°** and **Edit ▸ Face camera** do the same.
- **A prop's front** is its local −y side: the side the game's signs show their face on (their readable side
  looks along their local −y axis). A small arrow marked "front" at the foot of each selected prop shows it;
  **Face camera** turns the front towards the camera, and a prop dropped from the browser lands with its front
  towards the camera. The **Heading** in Properties is where the local x axis points, so the front looks 90°
  clockwise of it (a heading of 90° faces the front along +x).
- **Prop browser** (bottom tab): the region's placeable models as tiles with a picture of each, a search, the
  filters **Knock-over**, **Barriers**, **Signs**, **Street furniture**, **Trees** and **All in region**, and how
  many of each are placed. A search looks in every filter: it switches to **All in region** (clearing it brings
  the filter back) and each filter's button counts its matches. A long name is cut on its tile; the tooltip and
  the line under the tiles name it in full with its filters, kind and count. The tiles are buttons: Tab reaches
  them and Enter chooses one. Drag a tile into the view (it lands on the ground under the pointer, its front
  towards the camera), or choose one and press Ctrl+D with nothing selected to place it at the pointer.
- **The browser's pictures** are drawn by the game's own renderer from your game files, the first time a region's
  browser shows (a dozen a frame; the tile shows a symbol until its picture is ready and the line under the tiles
  says how many are still being drawn), each seen from its front, a little to the side and above. They are kept
  in the asset cache (`prop-thumbs/` in the cache folder, about 10 KB each, named by a hash of the model and its
  textures) and read from there after that; nothing of the game's art ships with the editor. Deleting the folder
  only makes them be drawn again.
- **Properties**: the model's name and where it comes from (an original placement, added by this mod, or added
  by another mod, which this mod cannot change), the position (typed values are one step on Enter), the heading
  and tilt with **Upright** (stand it straight, heading kept) and the ground under it, **Reset to original**,
  **Duplicate**, **Delete**, and what happens to its collision (see Limits). With several props selected, moves
  and turns apply to all, around their centre.

## Texture swap and tint

A selected prop can have another of the region's textures on one of its surfaces, and a tint. It changes that
prop only (not every prop of the same model), is off unless you use it, and ships no art: the mod stores the
name of the texture and three numbers.

- The **Look** section of the Properties panel lists the textures the prop's model draws with. Each has a list of the region's own
  textures (from your install; type to narrow it); choosing one swaps it, **As the game has it** takes the swap
  back. The list offers only textures with the same cut-out and blend setting as the one replaced, so the prop keeps its
  transparent edges and its mapping (the model's UV coordinates are not touched). Elsewhere (the CLI, a hand-made
  file) a swap that would change the edges is refused or, in a file, left out with a log line.
- **Tint** is three numbers (R, G, B, 0 to 2) beside a swatch of the colour they make. The prop's colours are
  multiplied by it: 1 leaves them, 0 takes a colour out; values above 1 brighten until white. Leaving a number
  (or Enter) applies it; the picture in the viewport and in a running test follows.
- **Edit ▸ Revert look** (and the Revert look button) takes every swap and the tint off the selected props.
- Each change is one undo step ("Swap texture NAME", "Tint NAME", "Revert look NAME"). With several props
  selected the change goes to each of them (a swap to those whose model has that texture). A copy of a prop
  made with Duplicate has the same look; an added prop taken out takes its look with it.
- Keyboard and pad: the lists, the three numbers and the buttons are ordinary controls reached with Tab (D-pad),
  Enter (A) opens a list, the arrows choose, Enter takes it; **Edit ▸ Revert look** is the menu route.

How it is drawn: the prop is drawn with a copy of its model whose texture list names the swapped textures and
whose baked vertex colours are multiplied by the tint, so it uses the same material and shader as every other
scenery (no new effect, nothing in the frame changes for props without a look). Props with the same look share one
copy. The same edit is `props swap`, `props tint` and `props look reset` in the command-line tool.

## Races

- **Race ▸ New race** (or **New race…** in the tree) makes a sprint on the selected race's base track, else on the race
  track whose roads come nearest to where the camera looks, and arms Start: click the road for the start line, then for the checkpoints (the Checkpoint tool is armed for you),
  finish last for a sprint. The race tools work the same in the 3D view, in **Top** and on the **Map**: a click
  places the point, a drag moves it, each one undo step. Points snap to the base track's nearest road unless the snap mode
  is Free; in Top and on the Map a point takes its height from the road under it, never from
  the camera. The selected race's base-track roads are drawn faint green over the 3D view (near the camera), in
  Top and on the map: a race may only use those roads. On the Map, a drag that does not start on a race point
  pans as before.
- With **Select**, a click on a race point selects it, a drag moves it, Del removes it, `[` / `]` step through the
  checkpoints. With Checkpoint armed, Shift+click on the route inserts a checkpoint into that leg. Grid adds a
  slot (8 at most; with a slot selected, a click moves it). AI line adds a point to the AI line (see "AI line").
- **Properties** of a race: name, mode (circuit, sprint, street X, drift), laps, **Base track** (which race track
  lends the road network, barriers, AI lanes, traffic and opponents; the list names each track's race modes and
  neighbourhood), **Direction** (forward or backward),
  length, status, **Delete race**; of a race point its position.
- **Race** (bottom tab): the selected race as one strip, S · 1 · 2 · … · F, with the length of each leg's road and
  whether a road leads through it (a leg without one is dashed red, with **Show** and its fix); a circuit ends with
  the way back to the first checkpoint. A stop selects that point; the **+** between two checkpoints puts a new one
  into that leg, in the middle of its road (one undo step, the same edit as `race point add --index`). Under the
  name stands the race's badge: can't race, not tested or tested. Tab and the arrows move between the stops and the
  buttons, Enter takes one (A on the pad).
- **Streaming** (bottom tab, World): what loads and draws from the camera's spot, and whether the props the mod added or moved pop in, leave a collision gap or push a spot past the original's streaming pool, with **Show** and, for an addition, **Stream with section N** (one undo step); see [Studio, Streaming check](studio.md#streaming-check).
- **Validation** (bottom tab): every problem of every race, each with **Show** and, where one exists, a
  one-click fix (**Try base track N**, **Snap grid to road**, **Snap start to road**, **Snap finish to route**,
  **Turn start along route**, **Set laps to N**, **Rename to …**). A start line facing more than 45° off the
  route's direction there is a warning (the cars would start across the road or against the race). A race with
  an error (a leg with no road, fewer than 2 checkpoints, a start line or grid slot with no floor under it) cannot
  be tested or simulated. Warnings from the last simulation are listed here too.
- **Heights of race points**: a start or finish line or a grid slot takes its height from the road when it is
  placed, moved or written by any program: the highest floor at or below it + 1 m, else the highest floor at its
  x/y (one placed under the road comes up onto it), as the game puts its own start-grid markers. Where there is
  no floor at all (off the map) the height stays as given, and Validation reports "has no floor under it" (an
  error for the start and the grid, where the cars would fall through the world; a warning for the finish) or
  "is N m above the floor" (a warning).
- **Checks of drawn and removed collision** (all warnings): a drawn wall that crosses a race's route (Show goes to
  the crossing); a drawn wall standing more than 2 m above the floor, or with no floor, under one end (cars drive
  under it); a removed wall the region's collision does not have (removing it does nothing); a drawn wall or ground
  partly outside the region's collision area (the game leaves that part out). `overbright-studio-cli checks run`
  runs them too, on the region's world with the mod's drawn collision applied, so a race start on drawn ground has
  a floor. In the Validation tab, **Show** on an entry about a drawn wall or ground selects it (and switches the
  collision layer on if it was off).
- **Placement and collision checks** (Validation; they only report and never change the mod): the props the mod
  added or moved, against the ground collision under them, and the walls it drew, against the region's roads and
  each other. Each finding has **Show**, which selects the prop or wall and frames it, and a level:
  - a drawn wall **across a road** where cars drive, tall enough to stop one: an error when a race of the mod
    runs on that road, else a warning (Show goes to the crossing);
  - **a gap** of up to 6 m between the free ends of two drawn walls (a car fits through from 2.2 m; narrower
    looks like a broken barrier), warning;
  - a prop **floating** more than 1.5 m above the ground, **sunk** into it by more than a metre (or half its
    height), or **buried** (the ground above its top), warnings; a prop with **no ground** under it at all is
    information;
  - an **odd height**: a prop more than 100 m above or below the region's ground, a prop with no position, a
    wall under 0.5 m or over 30 m tall.

  The check works a few objects a frame, so the editor stays alive: the tab shows how far it is with **Cancel**.
  A run that was cancelled (or whose mod changed under it) says **PARTIAL: N of M placed or drawn objects
  checked** and never "all clear"; **Check again** starts over. A finished run says "all clear" or counts its
  findings; at most 200 are listed. Barrier ends of the original's own collision are not compared (only the
  walls the mod draws). Keyboard: Tab to **Cancel**, **Show** and **Check again**, Enter takes one (A on the pad).
- **View ▸ Show nearest road** marks the road nearest the selected race point or prop (with none selected, the
  camera) in the roads the view shows, draws a line to it and takes the camera there; the status bar says how far
  it is. The mark stays until the next use or until Roads is turned off. It is a way of looking at the view, so
  the command line has no counterpart; `checks run` reports how far a checkpoint is from the roads.

## Saving

Every step (each edit, undo and redo) is written to the mod's history, `.editor/history.journal`, before it
counts, so a crash or a killed editor loses at most the step being made. `map.obmap` itself is saved at quiet
points: 2 seconds after the last step, and at the latest 30 seconds after the first unsaved one while editing goes
on. **Save** (Ctrl+S) saves at once. Each save writes `map.obmap` through a temporary file and a rename, so a
failed write leaves the old file in place. Test race, Drive here and Simulate play a copy (below).

When you open a mod whose history holds steps `map.obmap` does not have yet (the editor stopped before it saved
them), the editor asks **Restore unsaved changes?**: **Restore** keeps them, **Discard them** goes back to the file
as one step that Undo takes back. Undo and redo reach back over earlier sessions: the history keeps the last 256
steps. Quitting or opening another mod saves first; only when that save fails does the editor ask, and the steps
then stay in the history for the next opening.

One program writes a mod at a time. A mod already open in another editor (or another program of Overbright
Studio) opens read-only, with a strip over the view saying which program has it; edits are not kept, the view
follows the other program's steps, and **Try again** opens the mod for writing once the other program has let go.
When another program writes a file of the mod while the mod is open (`map.obmap`, `looks.toml`, a texture file), each change becomes one step, "Outside change: <file>", that Undo takes back ([The game link](studio.md#the-game-link)).

An older editor wrote unsaved changes to `.editor/map.obmap.autosave`. When that file is newer than the mod,
opening the mod offers it once through the same prompt; the editor removes it after the answer and never writes
it again.

The editor's own files live in the mod's `.editor/` folder. They are never exported:

| File | Holds |
|---|---|
| `editor.toml` | the view: region, camera, the saved views, the widths of the tree and the properties and the height of the bottom tabs (written on save, when another mod is opened and when the window closes) |
| `history.journal` | every step, with its author and the last saves (the history) |
| `saved-by.json` | the build that last wrote the mod's files and each file's hash then, written on every save, so a later build can repair what an older one wrote wrong (checked by `every_save_records_the_build_that_wrote_it`) |
| `studio.lock`, `studio-owner.toml` | the write lock while a program has the mod open, and which program it is (removed when it closes the mod; one left by a program that died is ignored) |
| `inbox/` | changes other programs send to the program that has the mod open |
| `map.obmap.autosave` | an older editor's unsaved changes (offered once, then removed) |
| `tested.txt` | the tested marks |
| `test-result.txt` | the last test's result line |
| `run/map.obmap` | the run copy the game plays for Test race, Drive here and Simulate |

An older editor kept these files beside `map.obmap`; opening the mod moves them into `.editor/` once (a file
already in `.editor/` stays, and the old one is then left where it was).

## Testing a race

There are three ways to try a mod. They differ in who drives and where it shows:

| Button | Who drives | What it does |
|---|---|---|
| **Simulate** | the AI | The game races the selected race with the AI in every car, without a window. You watch it in the **Simulate** tab and see where cars got stuck. With no race selected, it shows the traffic around the camera. |
| **Test race** | you | You race the selected race in the game window. Finishing it marks the race tested. F5 tests it again. |
| **Drive here** (Shift+F5) | you | You drive freely in the game window, with this mod loaded, from the ground the camera looks at. |

Each button says this when hovered, and the **Simulate** tab says it at its top.
**Help ▸ How to test your race** puts it on one page with a good order: Simulate to find the spots where the AI
has trouble, Test race to drive it yourself, Drive here to look around. While Test race or Drive here has the game window open, a
strip over the view says so; `Esc` in the game ends the run, and you can keep editing.

**The test target.** F5 (**Race ▸ Test again**) tests what you last chose to test: the race **Test race** was used on, the
spot **Drive here** was used at, with the car and world clock **Race ▸ Test car and clock…** names, until you choose
something else; a race selected since does not change it. With nothing chosen yet, F5 tests the selected race and
chooses it. The target is kept in the mod's `.editor/editor.toml` (not in the mod). In Studio it works from every
workspace and the status bar names it ([Studio](studio.md#the-test-target)).

**Test race** writes the mod as it is in the editor, unsaved changes included, to its run copy
`<mod folder>/.editor/run/map.obmap` (through a temporary file, so the game never reads half a file) and starts
the game next to the editor on that copy:

```
game --map-file <mod folder>/.editor/run/map.obmap --map-race <id> --map-result <mod folder>/.editor/test-result.txt
```

The test game stays open and takes your edits. Studio starts it with `--studio-link <mod folder>/.editor/link`: two
small files in that folder (`command.txt` from Studio, `game.txt` from the game), each written through a temporary file;
nothing listens on a network, and it is the same on Windows and Linux. Without the flag the game never looks at the
folder. About ten times a second, between two frames (never inside a simulation step, so play is the same at any
frame rate), the game reads `command.txt`; a new command reads the mod's run copy again. Moved, deleted and added props and drawn or removed collision go into the
running world in place, within a moment and without a loading screen: a linked run keeps the region's original
placements beside the modded state, so each edit derives the placements again from original and mod (the same world a
fresh load of the edited mod makes), the renderer's instances and the scenery collision follow, the car stays where it is
and the clock keeps running. An added or removed prop makes the world renderer again (a pause of a moment, no load). What
cannot go in place (the run's own race, a new aim, car or clock) starts the run over behind the loading screen, and the
status bar says "reloaded" with the reason. **Race ▸ Restart race** (Ctrl+F5) only starts over. F5 or Shift+F5 while the game is
open send the new race or spot instead of refusing. Free roam goes on from where the car is after a reload. A run that
cannot start (the race was deleted, no road at the spot) stays as it was and the status bar says why. The game writes its own state about twice
a second; the status bar shows "Game connected", "Game applying changes", "Game reloading the world" (the run's own race
changed: the run starts over), and then what the game did ("Game: applied live", "Game: reloaded: the race under test changed"),
"Game not answering" or "Game not connected". Studio also sends a probe every few seconds while the game is idle (a
command the game answers at once, so a game that beats but does not read the command file shows as not answering; a
probe never goes over a command the game has not read). At most four game runs (test windows and simulations, of every
mod and window of the data folder) are open at once; a fifth waits ("4 game runs are open already") and a place that
nothing touched for 15 seconds counts as free. `--map-car <name>` and `--map-clock <seconds>` start the run with a car of
the game and a world clock (the time of day and weather as the game's cycle has them that long after a load; 1 to 3600);
Studio sends its test focus (car, clock) at the start and with the next command when it changes, which starts the run
over; **Race ▸ Test car and clock…** sets it (a car's name in the game, like 240SX, and a clock of 1 to 3600 seconds; each
empty means the game's own, and the game refuses a car it does not have and keeps the run as it was). Studio starts its runs with `--map-mem-cap 8192`: a run whose resident memory passes that many MiB (Linux; it is not measured elsewhere) stops itself and says so over the link, so one runaway run cannot take the machine down with the others. A simulation (`--simulate`) takes `--studio-link` as well: it answers a probe and ends on a stop command, and is
not started over (it says so).

The run copy is the mod's one unsaved-work layer: every run of the mod (the test window and the simulations) reads that
single file, Studio writes it only when its content changes, and removes it when the last run of the data folder has
ended, so no stale unsaved copy stays behind. **Race ▸ Test without selected props** starts a test with the selected
props' edits (moved, deleted or added) left out of the layer for that one run: the original is there instead, the mod and
`map.obmap` are not changed, the status bar says how many were left out, and the next test is whole again.
While such a run is open, **File ▸ Export…** and **File ▸ Export as mod pack…** ask first ("N props are left out of the running test. They stay in what you share.", Share or Cancel); what is shared is always the whole mod.
**Race ▸ Open game log** and **Race ▸ Save game support file** are the two buttons of the notice a stopped test game leaves ([the game link](studio.md#the-game-link)); the log opens only after a stop, the support file can be saved at any time.

**Race ▸ What the game loaded** asks the open test game for an opt-in answer (`op=loaded` over the link, the game writes
`loaded.txt` next to `game.txt`): the mod and the file it was read from, how many props were moved, deleted and added,
the races and collision edits, and the texture folders with their file counts. The game writes it only when asked.

Test race does not save `map.obmap` itself; the status bar adds "(testing unsaved changes)" while the mod
has steps not yet saved. `--map-file <path>` reads the mod from that file; in the run the mod is known by
its folder's name (for a run copy, the mod's folder; for any other file, the folder holding it, or `map-file`
when that name is not a folder name). `--map-mod <folder>` takes the saved mod from the maps folder instead. With
these flags the game:

- applies only that mod for this run (whatever `enabled.txt` lists; nothing is written to it);
- skips the boot screens and menus and loads straight onto the race's start grid. The race uses its base
  track's career event of the same mode for its set-up (opponents, traffic) and runs outside the career: no
  progress and no reward;
- drives the car of the career save that is loaded (with its parts), or the Quick Race car select's first car
  when there is no save. The save is then let go, so nothing in the run writes it;
- ends after the results have been shown for 8 seconds (or at once on Enter), on Esc (the pause menu), or when
  the window is closed, and writes one line to the result file: `finished=yes place=1 of=4 time=83.412 laps=2`,
  or `finished=no laps=2`.

The editor keeps working while the game runs; only a second test waits. When the game has ended, the status bar
shows the result, and a finished race gets its **tested** badge until it changes. The mark is the race's content
(its base track, direction, mode, laps, checkpoints, grid, start and finish, not its name), so it holds when the
tested race is saved unchanged and goes with any change that makes it drive differently. A race the game cannot
start (an unknown id, no route, no career event of its mode on its base track) makes the game exit with the
reason in its log and no result line, which the editor reports.

**Drive here** (Shift+F5) does the same with `--map-at x,y,z,heading` (heading in degrees around +z from +x) in
place of `--map-race`: free roam with only this mod, from the camera's spot on the ground. While the pointer is on the **Drive here** button the view marks the spot (the car's footprint with its nose
along the heading); the spot is moved out of the way of any prop this mod added, so the car never starts inside one. Esc ends the run
(`drove=yes`). A spot with no floor of the game's collision under it at any height (past a road's edge) ends the
start with "no ground at x, y" in the log, as a race that cannot be raced does; `--simulate-world` ends its stream
with that reason, which the Simulate tab shows.

None of these flags change anything when they are not given. A flag without its value, a malformed spot,
`--map-race` together with `--map-at`, `--map-mod` together with `--map-file`, or either without `--map-race` or
`--map-at` is a usage error (exit code 2). A `--map-file` the game cannot read as a map mod ends the start with
the reason and exit code 2.

## Simulating a race

**Simulate** (the toolbar: the selected race while a race or race point is selected, else the world around the
camera; or **Simulate race** / **Simulate world** in the **Simulate** tab) writes the run copy as Test race does
and runs the game next to the editor with no window and no sound, the AI driving every car:

```
game --map-file <run copy> --map-race <id> --simulate --stream - --sim-seed <n>
game --map-file <run copy> --map-at x,y,z,heading --simulate-world --stream - --sim-seed <n>
```

(`--map-mod <folder>` in place of `--map-file` simulates the saved mod.)

- `--simulate` races the custom race as Test race would set it up, but the player's slot is driven from the
  grid by the AI racer controller. `--simulate-world` runs free roam from the spot (traffic, street racers); the
  player's car stays parked.
- No window, no graphics device and no audio device are opened; nothing is saved.
- Each update (the 60 Hz tick) is written as one line to `--stream <file>` (`-` or no flag: standard output),
  with the race's events (below). The same seed gives the same stream, byte for byte.
- The run ends at the race's end (every racer through), after `--sim-seconds` (default 900 for a race, 120 in
  free roam), or when standard input reads `quit` (the editor's **Stop**).
- `--run-channels drive,hash,ai` adds the opt-in channels to the file: each car's gear, rpm and pedals, the
  state hash of every tick instead of every 60, and what each AI racer is doing (its action, goal, target speed and
  aim; docs/modding/asset-format/runs.md, 3.3). Without it the file is as it was. Reading the channels changes
  nothing in the run.
- `--stream`, `--sim-seed` and `--sim-seconds` without `--simulate` / `--simulate-world`, `--simulate` without
  `--map-race`, or `--simulate-world` without `--map-at` are usage errors.

`--record <file>` (with `--map-file` or `--map-mod` and `--map-race` or `--map-at`, not with `--simulate`) makes the
test window write the same run file as you drive it, one frame per update at any frame rate, until the race ends,
the window closes or the run is started over by the link; `--run-channels` applies to it too. Studio's **Drive to
record** starts the game this way (docs/modding/studio.md, "Runs"). Without the flag nothing is written.

`--telemetry <port>` (with `--simulate`, `--simulate-world` or the test window) sends each update's player car, its
gear, rpm, pedals and the state hash as one JSON line over UDP to `127.0.0.1:<port>`; the address may be given
(`127.0.0.1:9000`, `[::1]:9000`, `localhost:9000`) but only this computer's own is taken, any other is a usage error.
Off without the flag, and the run, its file and its state hash are the same with it
(docs/modding/asset-format/runs.md, 3.6). Studio's **Send telemetry** in Runs sets it for its test runs.

`--ghost <file>` (with `--map-file` or `--map-mod` and `--map-race` or `--map-at`, not with `--simulate`) shows the
player's car of a recorded run as a see-through car in the test window, where it was at each tick of the race clock
(of the update count in free roam), at any frame rate. The ghost only reads the file: it has no contact with any car
or the traffic, and the run's own state hash is the same with it and without it. The file must be complete and of
the same race (docs/modding/asset-format/runs.md, 3.5); a run that is not is refused at start with every reason,
and the game does not open. Without the flag there is no ghost. Studio's **Race against it** in Runs starts the
game this way.

The editor reads the stream while it arrives and never waits for the game. A run shown has a **timeline** under
the 3D view or the top view (it reads only the recorded run, so it serves a saved one too): a track over everything recorded
so far that a click or drag moves along (always to a recorded frame), **<** / **>** a recorded frame back / on
(Left / Right; Shift: a second), **Play** / **Pause** (Space), the speed (0.25x to 4x), the time, and the camera:
**Free camera** (fly it yourself), **Follow** (behind and above the car chosen beside it) or **Chase** (the game's
own chase camera, its Far view, riding with that car: the car's camera settings from the game files, the car's
moves from the recording; it does not push off walls as in the game, and without game data it follows). The time
shown after the same real time is the same at any display rate, and a camera's view at a time does not depend on
how the playback got there. On the track a marker stands at each thing **What went wrong** found in the run
shown (a colour per kind, named at the right of the row: stuck and start trouble amber, crashes red, wrong way
blue, missed checkpoints light, off the roads grey); hovering one names it, a click shows it as its What went
wrong line does. Over the view's top right the **Positions** board lists each racer's place at the time shown,
its car and its lap or finish time; a click follows that car. The Simulate tab keeps **Lines** (each racer's
driven line). In the 3D view the cars are the game's own cars: each car's
model with its paint, body parts, vinyls, rims and lights as the run built it (the stream's look records, below),
drawn by the game's car renderer with the world's lighting, its wheels steering, rolling and riding the
suspension, every car's headlight pool on the road, and its head and brake light flares as the game's glow pass
builds them (the brake lights lit while the run had them on); they move smoothly between the game's 60 Hz updates at
any playback speed. Traffic is drawn the same way. A car shows as a coloured box while its model loads (on its
own thread; the view keeps drawing) or when it cannot be built (no game data, a stream written before the looks);
**Car models** (on by default, before the colour key) switches every car to boxes. On the map the cars are
arrows (the player's slot and the followed car lime, opponents light, traffic grey, street racers amber), with
each racer's place; a key in the Simulate tab names the colours. Below are the results (place, car, time, best lap,
laps done) in finishing order: finished racers by
time, then the rest by their place on the road (no places before the green light); a racer without a finish when
the run ended is last, as "did not finish"; a racer still on the road shows "racing". The player's slot, which
the AI drives here, is "Your slot (AI)", marked "AI-driven, not your time", with a note over the table: its place
and time are the AI's, and Test race gives your own. The tab says how the run ended (every racer through, the
time limit, or stopped) and how many problems it added to Validation, with **Show Validation**. The same seed
runs the same race again; another seed changes the AI's and the traffic's choices.
The Simulate tab shows one of three lists (the row above it switches): **Results** (above), **What
went wrong** and **Events** (green light, laps, finishes, crashes, stuck, wrong way, each with **Show**). A racer
that stood still for 4 s after the green, drove against the race's direction for 2 s, or lost 6 m/s or more in
one tick becomes a warning in the Validation tab, named by the checkpoint it was heading for: "Simulation: AI got
stuck before checkpoint 3".

**Runs** (next to **Seed**, 1 to 10) simulates the race that many times, one seed after the other (Seed, Seed + 1,
…); the tab says which run is going. **What went wrong** opens by itself when the runs end with a problem. It
reads only what the runs recorded (no second simulation) and lists one line per problem and place, worst first,
with each time it happened under it:

- **Cars in trouble at the start**: stuck or crashed within 6 s of the green and 40 m of their grid spot, the
  sign of a start line or grid facing the wrong way;
- **Stuck** before a checkpoint, with how long the car stood (or that it never moved again);
- **Crashed into prop** *solid (id)*: a hard hit within 6 m of one of the mod's added or moved props;
  **into another car** (within 5.5 m, named); otherwise **into a wall or the scenery**;
- **Drove the wrong way** before a checkpoint;
- **Route driven against the base track's direction**: at least half of the racers drove the wrong way in one run;
  the line names the race's direction (Forward or Backward) and has a button, **Switch to Backward** (or **Switch
  to Forward**), that turns the race around as one undo step (Ctrl+Z takes it back); the cars' own wrong-way lines
  stay under it. Showing the line jumps to the first car's wrong-way spot. The findings never change the mod; only
  that button does;
- **Missed checkpoint** *n*: a racer passed over it in one jump, or did not finish and never reached it;
- **Left the base track's roads**: a racer more than 25 m from the base track's roads (as Validation measures a
  checkpoint) for 2 s or more, at its farthest spot;
- **Finish spread** (information): first to last finish, and who did not finish.

With one run a line counts the cars ("Stuck before checkpoint 3: 2 cars"); with several it counts the runs
("Stuck before checkpoint 3: 3 of 5 runs, 4 times") and each occurrence names its seed. A click on a line, or on
Enter, Tab or Up / Down onto it, shows it: that run's replay (another seed's run is swapped in), paused at the
time, following the car, the 3D camera and the Map on the spot. Space on a focused line does not start the
playback. Eight occurrences per line are listed, the rest counted.
The same findings are on the command line: `overbright-studio runs findings --runs a,b` (docs/modding/studio-cli.md)
lists them for one or several runs with the same code and the same words (without the game files it does not check
the base track's roads). They do not depend on the frame rate the runs were recorded at: a stream written at 30,
60, 120 or 200 updates a second gives the same findings, with places within one frame's travel.

For pictures of these screens without a window, `overbright-studio --shot` also takes `--hover
simulate|drive-here|test-race` (the button's tooltip) and `--dialog how-to-test|controls` (a help page).

### Simulation stream

The asset format's run file, `ob.run` (docs/modding/asset-format/runs.md, which has every field): plain text, one
record per line; readers skip records they do not know.

| Record | Fields |
|---|---|
| `OBSIM 1 schema=ob.run/1.0 mode=race seed=7 race=<id> track=<n> laps=<n> checkpoints=<n>` | the header (version 1; `schema=` names the run file's minor version) |
| `C <id> <P\|R\|T\|X> <name>` | a car's first appearance: player slot, opponent, traffic, street racer |
| `L <id> <model> <camber> <slot:hash,…\|->` | a car's look: its model (`CARS/<model>`), the front wheels' x-turn (radians) and its fitted visual parts (slot and part hash in hex, the performance packages' visual parts included); before the car's first update and again when it changes (a traffic slot taking another car) |
| `F <tick> <time> <car>\|<car>…` | one update; each car `id kind x y z qx qy qz qw speed lap checkpoint place`, then `steer0 steer1 roll0..3 lift0..3 lights` |
| `E <tick> <time> <kind> <car> <checkpoint> <value>` | `start`, `checkpoint`, `lap` / `finish` (value: time), `crash` (m/s lost), `stuck`, `wrong-way` |
| `H <tick> <hash>` | the state hash over every tick so far (16 hex digits), every 60 ticks and after the last tick |
| `R <car> <place> <time> <best> <lap,lap…>` | a racer's result (`-`: none; place 0: did not finish) |
| `END <finish\|quit\|limit\|error …>` | the end |

Times are seconds on the race clock (negative before the green; the start scene sets it back once) or since the
start in free roam; positions in world metres, the rotation a unit quaternion, speed in m/s. Ids: the player's
slot 0, opponents 1.., traffic 100.., street racers 200... A car's wheels and lights: the front wheels' steer
(radians), each wheel's roll about its axle (radians, 0..2π, table order) and lift (the hub's offset, m), and the
lights (1 headlights, which every car has on in game; 2 brake lights, the racers' flag held 0.5 s as the game
holds it). The state hash covers each car's exact position, rotation, velocity and spin, not the rounded values
written: a second run of the seed, or a replay, that parts from this one shows it at the first `H` that differs.
The same seed still gives the same stream byte for byte, hashes included. A reader skips records and trailing fields
it does not know, so a stream from before the looks and wheels still plays (as boxes), and the version stays 1.
The editor rebuilds each look with the game's own car loader (`Car::load_with` on the model and parts) and draws
its flares with the game's own flare sprites and glow pass. Not yet drawn from the stream (#419): the spinners' own turn.

## The game's free camera

Started with `--editor`, the game has a free camera in free roam (F8). The world is paused under it, W A S D /
R / F fly, the mouse looks around, Z / X change the field of view, H hides the hint strip, G puts the car at the
aim point, and Esc or F8 returns to driving. It does not edit anything. Without `--editor`, F8 does nothing.

## What a custom race is

A custom race runs on a **base track**: one of the game's race tracks in the region. The base track provides the
road network (`TRACKS/ROUTES<region>/Paths<track>.bin`: the roads around that track's own race, not the whole
region, so a custom race stays within its base track's area), its race barriers (the roads closed for it), the
AI racing lanes (the base track's `Routes<track><F|B>.bin`: the racing line of the base track's own race, not of
the custom route; see docs/original/tracing/ai-lanes.md), traffic, the opponents, and the race set-up of a career event on
that track with the same race mode. The mod provides the checkpoints, the start grid (8 slots behind the start
line when none are placed), the start and finish lines, the mode and the laps. The route is built through the
checkpoints on the road network exactly as the game builds a track's own route (`RoadNet::route`, 0x5E5BC0). A
leg with no road through the open network (a closed barrier in the way), a checkpoint away from the base track's
roads, or a leg its roads do not join is reported in Validation; the summary line of a race that builds gives the
size of that area. A circuit closes back to its first checkpoint. A sprint ends at its finish line, or else at its
last checkpoint. Checkpoints taken from a track's own route build that track's road (test
`a_custom_race_on_native_checkpoints_is_the_native_road`).

Custom races are raced through Test race. They do not appear in the career or the Quick Race lists, and their
results do not count toward the career.

## AI line

A custom race's opponents drive the base track's own racing line. That line follows the base race's course, so where
your checkpoints leave it the opponents still head the base course's way. The **AI line** tool draws the racing line
the opponents drive instead: click points along the course in driving order (a click adds after the selected AI line
point, else at the end; a drag moves a point, Del removes it, each one undo step; the same edits are `race point
add|move|delete --part ai_line` in the command line). The line is drawn amber over the view, a smooth curve through
its numbered points; a circuit closes it back to its first point. A line needs 2 points and has at most 256. With
no AI line the race drives the base track's own line, as before.

In the game the race set-up takes the base track's own racing line away from the opponents (its points stop being start
points) and adds one record made from your line, sampled every 10 m with the road 16 m wide, and for a circuit adds a race link from its end back to its start
(the junction type the shipped race files use at a lap's end); a sprint's line runs 60 m past its last point. The
racing-line speeds are then made for it at the race's load, from its curvature and the class of the field, as for
any race. Every other record, the traffic roads included, stays as the base track's. Roads and traffic lanes are edited
with [Roads and lanes](#roads-and-lanes). A race whose course leaves the base race's roads by more than 25 m and has no
AI line gets a line along the middle of its own course, so its opponents follow it there too.
The racers' start search uses the line's points as the start points, so the grid should be on or near the line.

In a mod pack the line is the race file's `ai_line` (`ob.race/1.1`, [roads-ai.md](asset-format/roads-ai.md) 3.7): export and import carry it,
and Studio's Changes page shows it as an "AI line" row of the race. A race without a line is written as `ob.race/1.0`,
byte for byte as before, so an older Overbright still reads it. A pack with a line: Overbright 0.11 and older read
the race and **ignore the line without a message**, so the opponents drive the base track's line there (the race
itself, the checkpoints and the grid are as made); 0.12 and newer drive your line. A race file of a schema newer than
the game knows (`ob.race/1.2`) is refused with a message that names a newer Overbright. A map mod's `[race]` section
with an `ai` line is different: 0.11 and older refuse that file as a whole.

## Collision

The Collision submenu of the View menu draws the game's collision over the 3D view, the top overview and the
Map: the original's, with the mod's moved scenery, removed walls and drawn walls and ground (see "Removed and
drawn collision"). It is drawn again whenever an edit, undo or redo changes the collision.

- **View ▸ Collision ▸ Off** (the default) draws nothing.
- **View ▸ Collision ▸ Invisible barriers** draws the walls a player cannot see: in red the invisible walls,
  in amber the race and career barriers.
- **View ▸ Collision ▸ All collision** adds, in grey, the walls that stand behind scenery and, in the 3D view,
  the floors near the camera: road floors in the road colour, floors the wheels do not count as ground in lime.

The L key steps through the three.

- **View ▸ Collision ▸ By kind** (the default) colours the walls and floors as above.
- **View ▸ Collision ▸ By surface** colours every wall, barrier and floor by the surface id its face carries in the
  pack (grip and sound; the same id always has the same colour), and the key lists the most common ids with their
  counts. Ids have no names.

The mod's own collision is set apart from the original's in every mode, in thicker lines, and shows in Invisible
barriers too: an added prop's collision in blue, a moved prop's at its new place in lime, the walls and ground the
mod drew in green; the key counts each. It is a view only: nothing is written to the mod.

Which kinds are drawn, and how, is the window's own view setting:

- The Kinds submenu (View ▸ Collision) shows or hides each kind the key lists (the invisible walls, the barriers, the walls
  behind scenery, the road floors, the floors that are not ground, and the mod's own added, moved and drawn
  collision); **Show every kind** brings them all back. Under **By surface** the key's surface rows switch single
  surface ids. A click on a row of the key does the same as the menu item.
- The Opacity submenu draws the layer at 25, 50, 75 or 100 % of its strength.
- **View ▸ Collision ▸ Wireframe** draws outlines only, without the see-through fill.
- **View ▸ Collision ▸ Full-height walls** draws a wall the game makes reach from -2048 m to 2048 m that tall,
  not only beside the floors.
- With the layer shown, a click on a wall (3D view, top view and Map) names its surface id and what it belongs to
  in the status line and the Properties panel: its barrier group, the nearest prop of the original's scenery, or the
  mod. With all collision shown, a click on a floor names its surface and kind in the status line.

None of this is written to the mod: saved before and after, the mod is byte-identical. The menu is the keyboard and
pad way to every switch.

A key at the view's bottom right names the colours and counts each kind in the region. In the 3D view a wall is
a see-through panel with its outline; in the top overview and on the Map it is a line along its foot.

What is drawn:

- The faces come from the region's collision packs as the game loads them with the mod
  (docs/modding/asset-format/collision.md); a face stored in several packs is drawn once.
- **Race and career barriers** are the walls of a barrier group other than 0 (`BARRIERS_<n>`,
  `PLAYER_BARRIERS_<n>`, `BARRIERS_CAREER<n>`). The game switches them on per race or per career stage; the
  editor draws them all, whichever are on.
- **Invisible walls** are the walls of group 0 (always there) with no drawn scenery standing at them. The editor
  decides this itself: a wall is cut into 2 m pieces, and a piece counts as hidden by scenery when a steep
  triangle of the original's placements (free roam, no panorama, no race-only pieces) comes within 1 m of it,
  2 m above its foot. A piece with none is drawn as invisible. The game has no such flag; this is the editor's
  reading, so a wall behind a thin or far-off model can show as invisible.
- A wall the game makes reach from −2048 m to 2048 m (flag 0x04) is drawn from the floors beside it to 4 m
  above them.
- In the 3D view walls are drawn up to a few hundred metres from the camera (farther from higher up) and floors
  up to 120 m.

Studio reads the collision the way the game does: from your own copy's open files when the region is graduated
(the base set's `collision` items, docs/modding/asset-format/collision.md §5.1), else from the game folder. Both
give the same picture, pixel for pixel (`NFSU2_BASE=off` keeps the game folder).

## Removed and drawn collision

With the collision layer shown, a click on a wall in the 3D view selects it (outlined in lime; a click inside a
drawn ground selects that), and the Properties panel names it and its size.

- **Edit ▸ Collision ▸ Remove wall** (Del, or the Properties panel's button) takes the selected wall out of the game's collision: an invisible wall, a wall behind
  scenery, or a drawn wall or ground (named **Delete** for those). It is one undo step ("Remove wall",
  "Remove wall-1"); the scenery standing there stays. Race and career barriers cannot be removed (the game
  switches them per race). Only static collision is touched: knock-over props keep their own.
- **Edit ▸ Collision ▸ Draw wall** (B): two clicks on the ground make a wall between them, of the Properties panel's height
  (0.5 to 50 m, default 2 m), standing on the ground's height at each end. A drawn wall is a closed box 0.5 m
  thick reaching 0.5 m below the ground, so a car meets it from either side at any frame rate. The tool stays
  armed for the next wall.
- **Edit ▸ Collision ▸ Draw ground** (Shift+B): clicks on the ground make an outline (3 to 32 corners, not crossing itself), ended
  with Enter or a click on its first corner: a floor over it, at its corners' heights. Drawn ground goes first
  in its cells and competes by height with the other floors there (flag 0x01), so it carries a car that drives
  onto it without taking the ground from a road above or below it.
- Picking and drawing work in the 3D view, in Top and on the Map alike: in Top and on the Map the point is the
  mouse's x/y at the road's or floor's height there (as for race points), and a click picks a wall by its foot.
  Drawn points snap to existing collision corners and to the ends of your own drawn walls and outlines within
  10 points on the screen; a ring shows the corner a click takes, and the snap mode Free places the point where the mouse is.
  Enter, Esc and Del work as in the 3D view.
- Each drawn wall and ground has a surface id (grip and sound): by default that of the floor under its first
  point; the Properties panel sets another.
- With Show off, drawing switches the layer to Invisible barriers so the new wall shows.

One grammar for the collision tools (draw wall, draw ground, remove wall; moving scenery takes its collision along
by itself and has no tool of its own):

- **One menu group**: the three tools are the Collision group of the Edit menu, with their keys on the items. The
  layer's own settings stay in the Collision group of the View menu.
- **One selection**: a click on a wall (or inside a drawn ground) selects it, one piece at a time, and clears the
  prop selection; picking a prop clears the wall. A tool armed does not pick.
- **One set of keys**: a click places or picks, the snap mode Free places without snapping, Enter confirms what is begun (an
  outline), Del removes the selected piece (also from the menu). Esc steps back one level at a time: the shape
  being drawn is dropped (the tool stays armed), the next Esc puts the tool down, the next clears the selected
  wall. Backspace takes back an outline's last corner.
- **One undo granularity**: every finished wall, every finished ground and every removal is one undo step named
  after it ("Draw wall", "Draw ground", "Remove wall", "Remove wall-1"); a half-drawn shape is not a step. Moved
  scenery's collision is part of the move's step.
- **One status**: the hint line under the view names the tool ("Draw wall", "Draw ground"), what the next click
  does and what Esc does; the same words head the Properties panel; the status bar reports each finished step.
- Keyboard and pad reach all of it: the menu group opens like any other menu, and the keys above are the ones the
  Controls dialog lists.

What is written to the mod does not depend on how an edit was made (menu, key, or the command line): a recorded
sequence of draws and removals writes the same file bytes (test
`a_recorded_collision_sequence_writes_the_same_mod`).

In the file these are `[collision.remove]`, `[collision.wall]` and `[collision.ground]` sections (see File
format); the game's load and the editor's world write them as they write moved scenery's walls (below), so Test
race, Drive here and Simulate collide with them as the editor shows. A removed face the region does not have is
counted in the log ("removed collision face(s) … are not in its collision") and does nothing. Without such
sections nothing changes.

## Pop-in and models of added and moved props

The game draws a prop only while the road section under the camera lists the prop's section (the region's visible
lists) and the prop is big enough on screen (the scenery size cull; docs/notes/graphics/pop-in.md). An added prop
takes the section of the nearest placement, a moved one keeps its own. Validation therefore warns, with **Show** to
the prop's place:

- **would pop in**: an added or moved prop that some road section within sight of it (its cull radius: about 135 m
  for an ordinary prop, at most 400 m) does not draw its section for. A moved prop is reported only for the road
  sections it is newly out of: the ones that already did not draw it at its old place are the original's own.
- **cannot be loaded**: an added prop none of whose drawn sections (the road sections that draw the prop's
  section, with their lists) has a placement of its model is an error, one some of them lack a warning. This is
  inferred from the region's placements; the game's loader itself is not consulted. An added prop whose model has
  no triangles is an error.

At most 25 of each are listed, the rest counted. The checks only read the world; nothing is written to the mod.

## Collision from a mesh

An object of your own gets walls and floors from its mesh. In Studio (World workspace), select a prop this mod added
and choose Edit ▸ Build collision from mesh (also in the prop's right-click menu, and the button in Properties ▸
Collision; the menu is reachable with the keyboard and the pad like every menu): the walls and floors appear in the
collision layer (which is turned on if it was off, the mod's own faces marked as an added prop's), as one undo step.
Build again to rebuild: the same prop at the same place changes no byte; after a move or turn, Properties says "moved
since built" and a rebuild takes the old faces out and puts the new ones in; Remove there takes the collision away. The command line twin is `collision mesh` ([studio-cli.md](studio-cli.md)). The faces are the
object's record, kept in the mod's `[collision.mesh]` section next to the prop (the section holds the 32-byte face
records, so the game needs neither the model nor the builder at load); the game and the editor write them into the
loaded packs like the mod's drawn walls, after them, and the original's packs are not changed. Deleting the prop
takes its record with it. Faces the region already has (an original barrier) are left out of the record and told in
the result. The build warns, in Properties and the status bar, about an open mesh (an edge with one triangle only),
a mesh that is not a clean solid, and a mesh thinner than 0.5 m with walls (a car can cross it at speed); it builds
anyway. Only a prop this mod added gets the action: an original's collision goes with it already. The library
part: `world::faces_from_mesh` turns the object's triangles, at its placement, into faces of the open collision
format; `world::apply_mesh_collision` writes them into the region's packs (`crates/ob-assets/src/world/mesh_collision.rs`).

- **Walls and floors in one step.** A triangle whose normal is within 50 degrees of straight up is a floor (an ordinary
  one, which the height query takes at once, so a car on the object's top is carried by it; the option `levels` gives it
  flag 0x01 instead, to compete by height with roads that carry it too, as an overpass, but then a plain road under it
  wins); a steeper one that does not
  face down is a wall (flag 0x02); one facing down is left out. Meshes wind outward (counter-clockwise from outside);
  `flip_winding` takes a clockwise mesh, and a mirrored placement is handled. Every face has the one surface id given
  (default 16). Faces are stored as the packs store them (1/8 m in x and y, 1/256 m in z).
- **Same mesh, same bytes.** The faces are sorted by their 32-byte records and without repeats, so triangle order does
  not matter, and the cells and sub-cell masks follow the rule of "Collision of edited scenery" (floors before the
  cell's own faces, walls after them).
- **Idempotent.** The call returns the object's record: the face records it owns. A second call with the same mesh and
  placement, with or without that record, changes no byte of any pack. A moved object is the same call with its new
  placement and its record: the old faces leave the packs (the face list is compacted, nothing is left behind) and the
  new ones come in; moving it back gives the first bytes again. Two placements of one model have their own records and
  never touch each other's faces.
- **No doubling.** A face the pack already has, byte for byte, or a wall with the same corners as one of the pack's
  (an original barrier of any group), is not written again and does not belong to the record; only exact repeats are
  caught, a barrier that merely lies near the mesh's wall stays. Faces outside every pack's grid are counted
  (`outside`) and not written; a pack that would pass the format's face limit is refused with its section.
- The result passes the `COL.*` checks of docs/modding/asset-format/collision.md before it is returned, and the ground
  query and the contact gather find it (tests `a_built_pack_passes_the_checks_and_the_ground_query_sees_it` and the
  others in `mesh_collision/tests.rs`). Nothing changes without a call: no mod, no change.
- Not done here: making thin or open meshes solid (Studio warns; a wall one triangle thick can be driven through at speed, so draw closed solids),
  merging triangles into quads, and the raw `hull` of knock-over props.

## Light of added and moved props

The original lights its scenery once, when the city was made: every lamp pool, the moon and the shade are baked
into the colours of each model's corners (the game copies them to the graphics card as they are and draws
`texture × colour × 2`; nothing lights scenery while the game runs, docs/formats/world.md "Solids"). A model
therefore carries the light of the place it was made for, and a copy put in a brighter or darker street would
stand out at night. So an added or moved prop takes the light of its new neighbours:

- The light around a place is the mean baked colour of the original scenery within reach of it (the prop's half
  size plus 6 m, 8 to 40 m): each opaque surface at its point nearest to the place, weighted by its area (at most
  4 m² a surface) and falling off smoothly to the edge of the reach. Only models the region places once count: a
  model placed many times (a street light, a bin, a fence) has the same colours at every place, made for none of
  them. Surfaces more than twice or less than a third as bright as the neighbourhood's median (a sign painted
  near white, a black opening) are left out, and so are blended surfaces (glass, glows) and the prop's own model.
- The prop's colours are multiplied by the light at its new place divided by the light its model was made for:
  for a moved prop the light where it stood; for an added one the mean light around the (up to 8) original
  placements of its model nearest to it, or the model's own mean colour when the region places it nowhere. Red,
  green and blue are each scaled, so a prop moved under a sodium lamp turns orange like the road there.
- The scale is at most 4 and at least ¼, in steps of 1/64; as it is the new neighbours' light over the light the
  model was made for, a prop never ends brighter against its neighbours than it was against its old ones (over 4 the
  three channels are scaled down together, so the light keeps its colour);
  a prop in light like its own (moved a little, or added beside its model's original) keeps its colours.
- It goes on the prop's own copy of its model, like a tint (see "Texture swap and tint"), and multiplies with a
  tint the mod gives it. The original scenery keeps its baked light; nothing of it is baked again. The neighbours
  are the original placements as loaded, so the result does not depend on the mod's other edits, and the game,
  a test run and the editor's viewport (Game look) make the same one.
- A mod with no added or moved props, and the game with no map mod, draw exactly as before.

Code: `crates/ob-assets/src/world/ambient.rs` (`World::baked_light_at`, `World::neighbour_light`), applied in
`World::apply_looks`; tests there. `cargo run --release -p devprobes --bin neighbour_light [REGION]` measures it on
the region's own scenery. On Bayview: a surface of a model placed once is predicted from its neighbours' light with
a median error of ×1.33 in brightness (×1.62 from the region's mean level); a placed-once model put at another
one's place stands to its new neighbours as the region's own models stand to theirs within ×1.57 (median) with the
tint and ×1.80 without, ×1.59 against ×2.13 where the two places' light differs by more than ×1.65. The baked
colours also hold the art's own shading, which no neighbour predicts, so the match is close, not exact.

## Roads and lanes

The cars of the city drive on a road network that is not drawn: a line down the middle of each road with its width and
its lanes, and the places where one road leads into another. Opponents, traffic and the GPS arrow follow it. A map mod
can change it. The mod stores only the changes, as one list over the original's roads; with no such mod the game reads
the original's files byte for byte.

Roads are where cars *want* to drive. They move no asphalt and no wall: a road through a building sends cars into the
building. Draw ground, take out walls and place props with the other tools.

### In the window

**View ▸ Edit roads** (or **Roads** in the World tree, or **Edit roads** in the Properties column) draws every road over
the 3D view and the overview. Roads the mod changed have their own colour.

- **Select**: click a road. Its points, its edges and its lanes show, with small arrows for the way each lane is driven.
- **Move**: drag a point. It stands on the ground where you let go; that is one undo step.
- **Add road** (also **Edit ▸ Add road**): click the points along the way, then Enter, or click the last point again. An
  end put on another road is joined to it. Esc takes the last point back.
- **Add point**: click the place on the selected road. **Delete point** (Del) takes the selected point out.
- **Split here** cuts an original road in two at the selected point. The parts stay joined, and each has its own lanes.
- **Join** and a click on another road joins the two where they meet. The panel lists the joins of the mod, each with
  a button that takes it away.
- **Delete road** removes an added road. An original road is taken out of the network: no traffic, and no way leads
  over it; the street still stands. **Reset road** and **Reset point** bring the original back.
- **Lanes**: the number of lanes each way, the traffic's speed, and whether opponents that choose their own way may turn
  in. **Width** is the half width left and right, for the whole road or the selected point.

What is wrong with a road shows in the panel while you edit and in **Validation**: a dead end, an end too far from the
road it joins, a road nothing leads to, points off the ground, a lane beside the road, a road that turns back on itself.
A click on the finding shows the place.

**Changes** lists each road and each field with Reset, like every other change. A test game that is running starts over
when roads change, because its cars are already on their way.

### What follows the roads

- **Traffic** drives the lanes of added roads and turns in at their joins.
- **Opponents that choose their own way** (outruns, the city's racers) turn into an added road when its **Opponents may
  turn in** is on.
- **The GPS** finds its way over added roads and no longer over removed ones.
- **Custom races** may run over added roads: put checkpoints on them. The opponents of a race whose course leaves
  the base race's roads follow the course itself, unless you drew an [AI line](#ai-line).
- **Original races** keep their course. Moved points and lanes count there too; added and removed roads do not.

Two mods that change different things add up. Where both change the same point, lanes or road, the one higher in the
list is used, and the game's log and the launcher say which.

### On the command line

```
overbright-studio-cli roads show --near -1200,450               # the roads there, with their numbers
overbright-studio-cli roads show --road 469                     # its points and lanes
overbright-studio-cli roads put --id by-pass --points "[[-1210,450,13.5],[-1150,480,13.5]]" --start 469 --end 12
overbright-studio-cli roads lanes --road 469 --forward "[3.5]" --backward "[]"
overbright-studio-cli roads point move --road 469 --point 3 --position -1178,424,13.25
```

The others are `roads point add`, `roads point delete`, `roads split`, `roads join`, `roads separate`, `roads delete`
and `roads reset` ([studio-cli.md](studio-cli.md)). Points count from 0 on the command line and in files, from 1 in the
window.

A mod pack carries the edits as `world/<REGION>/routes/edits.toml` (`ob.route-edits`,
[roads-ai.md](asset-format/roads-ai.md) 3.8). Overbright 0.11 and older refuse a map mod with roads.

Code: the engine `crates/ob-formats/src/formats/route_edit`, the mod's side `crates/ob-map/src/tools/map/roads.rs`, the
live problems `crates/ob-studio/src/roads.rs`, the window `crates/ob-studio-gui/src/editor/road_edit.rs`.

## Placed lamps

A map mod can place a **lamp**: a new point light at a place you choose, with a colour, a reach and a strength. It is
off unless a mod holds one, and it is the original's own kind of light, the record the original's street lamps are
(docs/modding/asset-format/world.md "Light pack": kind 2, on, colour, position, outer and inner radius), made as one
more record of the light pack of the section the lamp stands in. The mod stores only the numbers; no art.

What a lamp lights, and what it does not:

- **Cars.** The game lights a car from the light records near it (docs/formats/cars-1.md "Light packs"; weight 1
  inside the inner radius, falling straight to 0 at the outer radius). A placed lamp is such a record, so a car
  driving past it is lit by it as by any street lamp, in the game, in a test run and in the editor's car views. The
  game's car light does not read the record's strength field (traced: the weight and colour formula of 0x48E3D0 /
  0x4893A0, docs/formats/cars-1.md "Light packs"), so the strength is folded into the colour (up to white) and the
  record keeps strength 1. The colour bytes are red, green, blue as in the original's records (inferred: the shipped
  records' values, Bayview's (110, 110, 125), and the layout of docs/formats/cars-1.md fit that order, and a test
  checks a red lamp lights a car red; the order was not separately read out of SPEED2.EXE). That a car is lit by a
  placed record in the running game is inferred from the same path; it was not observed in the original, which has
  no such record.
- **Props the mod added or moved.** The original has no light for scenery at run time (see the section above), so a
  lamp lights a prop the same way a neighbour does: the prop's own copy of its model has the lamp's pool put on its
  vertex colours, corner by corner, with the game's own weight for the distance. A corner with weight *w* and a pool
  of *a* (the lamp's colour, 0 to 1 a channel, times its strength, times *w*, times 0.75 as the game's car light
  takes of a record's colour, summed over the lamps, at most 2) becomes *v + a x (v + 32)*, so a white lamp of
  strength 1 at full weight adds three quarters of a surface's colour and also lifts a dark one. The surface's own
  colour multiplies it as always: a red lamp on a blue machine adds little, on a grey wall it adds red.
  The pool comes on top of the neighbours' light (see "Light of added and moved props"). The vertex has no normal,
  so a pool does not depend on which way a surface faces, and nothing casts a shadow from it.
- **Not the original scenery.** The baked light of the original is never re-baked: a wall, a road or a sign the
  mod did not add or move keeps its colours, with or without the lamp. A lamp beside original scenery lights
  cars and your added props, not the road. The original's own lamps need no extra step for an added prop: their pools are
  baked into the neighbouring scenery, which "Light of added and moved props" already takes.
- The lamp has no glow sprite and no model; it is a light only. Put a street light prop beside it (Add) to see
  where it is.

A lamp has an **id** (a-z 0-9 - _, unique in the mod), a **position**, a **colour** (red, green, blue, 0 to 255),
a **radius** (its reach, 1 to 200 m; the original's street lamps have 30), an **inner** radius (full strength inside
it, 0 to the reach; a third of the reach when left out) and a **strength** (0 to 4; 1 takes the colour as it is). The original's street lamps have colours near (110, 110, 125) at 30 m: for a pool that fits the city, use a colour of 255 at about 0.45 (the default lamp is orange at 0.5); larger values are brighter than the game's own lamps.
Place a lamp where a car or a prop is at most its reach away, and in a section the world has a light pack for: a lamp
outside every light pack's box lights props only (logged).

In the command-line tool and in an operations file (see [studio-cli.md](studio-cli.md)):

```
overbright-studio-cli lamps put --id corner --position 120,-40,6 --colour 255,190,110 --radius 30
overbright-studio-cli lamps put --id corner --colour 120,160,255 --intensity 1.5   # changes the same lamp
overbright-studio-cli lamps remove --id corner
```

Each is one undo step ("Place lamp corner", "Change lamp corner", "Remove lamp corner"); what a change leaves out
keeps its value, and a longer reach keeps the inner radius in proportion. In the window the same edits are made with the mouse (next section), and the editor's viewport (Game look) and a test
run show a lamp as the game does.

### Lamps in the window

In World, with nothing selected, the Properties panel has a **Lamps** section: **Place lamp** arms the tool (the view
says so; **Esc** stops), the next click in the 3D view or the overview puts a lamp on the ground there with its head
5 m up, as one undo step, and selects it. Every lamp of the mod is drawn as a coloured dot; a click on a dot selects
the lamp and draws its **reach** (lime ring) and **inner radius** (grey ring) on the ground below it. The section also
lists the mod's lamps.

A selected lamp's panel has its position (three numbers, drag or type), **Red / Green / Blue**, **Reach**, **Inner** and
**Strength** sliders, and **Remove lamp** (also **Del**). While a slider is dragged the view lights again as you drag
(the picture follows a moment after each change); letting go makes one undo step, "Change lamp ID", from the values
before the drag, and **Esc** during the drag puts them back. The Strength slider goes to 2 so that a default lamp
(orange at 0.5, the original lamps' brightness) is never far from the city's own light; the file and the command line
accept up to 4. The night itself is the region's own: use **Game look** at the view's top right to see it as the game
draws it (the default Work light lifts the darks for editing).

### The shared-model warning

Selecting a prop this mod added or moved whose model is also used by other placements shows a warning at the top of
the panel. Plainly: the original has no light for scenery at night, the light is part of each model's own colours, made
for the place it was built for. So the light of an added or moved prop, from its neighbours and from any lamp, is made
on a copy of its model for that prop alone. The other placements keep the model and the light it has: lighting or moving
this prop does not change them, and each prop lit like this adds one model copy. The count is the number of other
visible placements of the same model, original or yours (`World::model_sharers`).

How others do it, and why this way: engines with baked scenery (the Quake family's light tools, GTA's vertex-lit
maps) bake a lamp's pool into the map at build time; the original here did the same, and its baked part is not
touched. Engines that light *objects* (the Source engine's props, GTA's vehicles) take the nearest lights at the
object's place instead of baking; this is that, for the props a mod adds or moves, with the original's own falloff.
Code: `crates/ob-assets/src/world/lamps.rs` (`World::apply_lamps`, `pool_at`), `LightPack::add_light`
(`crates/ob-formats/src/formats/lights.rs`), the file format below, the edits `put_lamp` and `remove_lamp`. Tests in
those files and `crates/ob-studio/src/session_tests.rs`.

## Collision of edited scenery

The game bakes the collision of its static scenery into each stream section's collision pack; nothing in a pack
names the placement a face came from. A map mod's scenery gets the collision the original gives the same solid:

- **Knock-over props** (cones, road barriers, fences, barrels, …) are knock-over props wherever they stand: an
  added copy knocks over like the original (choice: format rule; the original's layout is in docs/formats/), a moved one is hit where it now stands, a deleted one is gone.
  The box in which a car meets the prop goes with it (the solid's bounds at its new place, as far off them as the
  original's stored box), and a copy of a prop the mod deleted is a knock-over prop too. This holds in the game with
  the mod and in Studio's test drive, also for edits applied live.
- **Static solids** (street lights, walls, …): a solid's collision is the walls standing inside the box of one
  of its original placements, taken into the solid's own space. Walls of a barrier group (race barriers) and walls
  reaching ±2048 m (invisible walls) are never taken. Where the solid's placements differ, the shape most of them
  share is used. An added placement gets that shape at its place; a moved original takes its own walls to its new
  place and leaves none behind; a deleted one leaves none.
- **A solid's floors** (a wagon's deck, a patio) go with it by the same rules. A floor is the solid's own when it
  stands inside the boxes of at least half of its original placements (two or more) at the same place in the
  solid's space (each corner within 0.2 m); the ground under a placement is another from one copy to the next,
  so it is never taken, and nothing of a solid placed once is (the road and the terrain are such solids: nothing
  in the packs tells their floors from the ground). Each floor keeps its surface and flags. On L4RA 3,731 solids
  have floors inside a placement's box (most of them ground under the panorama and terrain solids, placed
  once); 118 of them are placed two or more times, five have a floor at the same place in two copies, and two
  of those in half of them: the flatbed wagon's deck (3 faces) and the shop patio (44). The other three (a park lamp,
  a fence, a grain wagon) are ground that a few copies happen to stand on alike, and are left out. A deleted
  wagon leaves no deck (a car falls through where it was), a moved one carries it, an added one has it.
- New walls and floors are written into every pack whose grid covers them (as the original lists a face on a
  section edge in each section's pack): walls after each cell's own faces, floors before them (the height query
  stops at a cell's first wall and takes the first plain floor under a wheel, so a floor listed after the
  ground would never carry a car; the original lists floors first), with cells and sub-cell masks by the rule the shipped
  packs follow (L4RA: the same faces in 14,547 of 14,550 cells; the rest touch only a cell's edge).
- Without a map mod, or with one that edits only knock-over props and solids without collision, the packs are
  the original's, unchanged.
- The game's log says how many faces the mods took out and wrote ("static collision: … out, … in").
- The editor's world follows each edit, undo and redo at once: a moved solid stops cars and shows in the collision
  layer where it now stands, with the same faces in the same order as the game's load of the mod gives; taking
  the edits back leaves the original's collision, bit for bit. Test race, Drive here and Simulate load the run
  copy and so get the same collision.

Code: `src/world/prop_collision.rs` (the shape, the floors, the cells, the editor's re-apply), `TrackGround::edit_pack` in
`src/ground.rs`; tests in `crates/ob-sim/src/world/prop_collision/tests.rs` (a car at 70 m/s into an added, a moved and an
editor-moved street light at 30, 60, 120 and 200 steps a second; a car on a deleted, a moved and an added flatbed wagon's deck; the editor's world against a load, step by step)
and `crates/ob-game/src/enh/sim_stream.rs` (a simulated sprint whose racers stop at a row of moved street lights).
Open: the original's own pack build is not traced (the cell rule is read from the shipped packs).

## Limits

- A solid the original gives no collision (benches, most signs) has none when added. The road, the terrain and other ground are not scenery: they are placed once in
  the original and take no floor with them; the floors of a solid placed two or
  more times go with it (see "Collision of edited scenery").
- Overlays (route, checkpoints, handles, collision) are drawn over the world without depth.
- Drawn ground is flat between its corners.
- A texture swap takes a texture of the region the mod is made for, with the edges of the one it replaces (the
  same cut-out and blend); the swap is by the model's texture, so it reaches every part of that prop drawn with it. A
  tint multiplies the colours baked into the model, so a prop lit mostly by the game's lights shows it less than a
  bright one. At most 8 swaps on a prop and 50 000 props with a look in a mod. A prop with a look makes a copy of its
  model in memory (props with the same look share it): a thousand different looks cost a thousand draws. Measured
  in free roam with 100 props near the car, every one with its own tint (a third also with a swapped texture): 254
  model copies, 367 more draws in a frame of 63 648, and the same frame time as with no look (0.62 to 0.65 ms
  against 0.63 to 0.65 ms, the headless explore bench).
- Shops and event markers cannot be edited yet. Roads and traffic lanes can (see "Roads and lanes"), but not the traffic
  lights' crossings. Drag races are not offered (their lanes are fixed to the drag tracks).
- Copy and paste in text fields use the system's clipboard through the system's own tools (see Studio's
  "Settings and accessibility"); if none is installed they work only inside the editor. The editor's window is Studio's, which is read by screen
  readers.
- Tested on Linux; on Windows only under Wine.

## Where map mods live

| | |
|---|---|
| Mods | `<Overbright data>/maps/<folder>/map.obmap` |
| Mods in use | `<Overbright data>/maps/enabled.txt`, one folder name a line, applied in that order |
| Editor files | `<Overbright data>/maps/<folder>/.editor/` (see Saving; never exported) |
| Recent mods | `editor-recent.txt` in Overbright's settings folder |

`<Overbright data>` is the folder from the README's "Where your files go" (`data/` in portable mode). If a mod
cannot be read, it is skipped with the reason in the log, and the others still apply. The game reads the list and
the mods at the first world load of a run. An enabled mod's painted textures (`<folder>/textures/world/<HASH>.png`,
`…/car/…`, written by [Studio Looks](studio-looks.md)) load with it, in the list's order (the last mod the
strongest), before every texture pack. To share a mod, use **File ▸ Export…** or the launcher's Export… (a
`.zip` with the map, `looks.toml`, `textures/` and `provenance.toml`; every export shares the same copy,
`tools::map::share`). To import one, use **File ▸ Import…**, the launcher's Import a map mod… ("Add a mod…" takes a map mod
too), or copy the folder into `maps/` and add its name to `enabled.txt`. An import is validated before anything is
written and never goes over an existing folder.

## File format (`map.obmap`, version 1)

UTF-8 text, at most 8 MiB. The first line that is not blank or a `#` comment is `overbright-map 1`. Then
`key = value` lines: first the header keys, then sections, each starting with a `[name]` line. Values run to
the end of the line; numbers are decimal (written in their shortest exact form, so a file read and written
again is the same); angles are degrees around +z from +x; coordinates are the game's world coordinates (Z up),
within ±100 000.

Header: `name`, `author`, `description` (optional, at most 200 characters each).

| Section | Keys |
|---|---|
| `[prop.move]` | `region`, `section`, `solid`, `at`, `nth` — the original placement; `position` (x y z), `rotation` (9 numbers: the local x, y, z axes as rows) |
| `[prop.delete]` | `region`, `section`, `solid`, `at`, `nth` |
| `[prop.add]` | `id`, `region`, `solid`, `position`, `rotation`, optional `section` (the stream section it loads and draws with) |
| `[look]` | `region`; the prop: `section`, `solid`, `at`, `nth` (an original placement, as `[prop.move]` names it) or `id` (a prop this mod added, with no other key but `region`); `swap` (two texture names: the texture the model has, the texture it gets; repeated, at most 8, each `from` once), `tint` (three numbers, 0 to 2: red, green, blue). At least one of `swap` and `tint`; one `[look]` per prop |
| `[lamp]` | `id`, `region`, `position` (x y z), `colour` (r g b, 0 to 255), optional `radius` (m, default 30), `inner` (m, default a third of the radius), `intensity` (0 to 4, default 1): a placed lamp, see "Placed lamps"; at most 2000, one id once. Written after the other sections; a file without one reads and writes as before |
| `[collision.remove]` | `region`, `corner` (x y z, 3 or 4 times: an original face's corners as its pack stores them) |
| `[collision.wall]` | `id` (a-z 0-9 - _, unique among the drawn walls and ground), `region`, `from`, `to` (x y z: the wall's ends on the ground, 0.5 to 500 m apart), `height` (0.5 to 50 m), `surface` (0 to 255) |
| `[collision.ground]` | `id`, `region`, `point` (x y z, 3 to 32 times, an outline that does not cross itself, at most 500 m across), `surface` |
| `[collision.mesh]` | `id`, `region`, `object` (the id of an added prop), `surface`, `levels` and `flip` (yes or no: how it was built), `face` (64 hex digits, 1 to 8,192 times: the 32-byte face records the build wrote, the object's record) |
| `[road.add]` | `id`, `region`, `point` (x y z left right: the road's middle and its half widths, 2 to 1,000 times), optional `start`, `end` (the roads its ends join: a number or an id), `forward`, `backward` (lane middles, metres right of the road's middle, at most 4 each), `speed` (m/s), `racers` (yes or no) |
| `[road.point]` | `region`, `road` (an original road's number), `point` (from 0), `at` (x y: where the original has it); at least one of `position` (x y z), `width` (left right) and `remove = yes` |
| `[road.insert]` | `id`, `region`, `road`, `after`, `at`, `position`, `width`: a new point after point `after` |
| `[road.split]` | `id` (the later part's), `region`, `road`, `point`, `at` |
| `[road.lanes]` | `region`, `road`, `at`, `forward`, `backward`, `speed`, `racers` |
| `[road.remove]` | `region`, `road`, `at` |
| `[road.join]` | `id`, `region`, `a`, `b`, `at` |
| `[race]` | `id` (a-z 0-9 - _, unique), `name`, `track` (base track number), `backward` (yes/no: the base track's backward barriers and lanes), `mode` (circuit, sprint, streetx, drift), `laps` (1–20; 1 for sprint and drift), `checkpoint` (x y, repeated, in order, at most 64), `grid` (x y z heading, repeated, at most 8, pole first), `start` / `finish` (x y z heading), `ai` (x y, repeated, in driving order, at most 256: the AI line; written only when the race has one, so a file without it reads and writes as before; an older Overbright refuses a file with it) |

Every heading is in degrees around +z from +x and is the way the cars face: a grid slot's car, the cars behind
a start line, the cars crossing a finish line. The game turns a line's heading into its own line markers'
convention (a quarter turn less) when it races the mod.

Overbright 0.5.0 placed a custom race's start scene a quarter turn off the start line's heading, so the cars
stood across the road. A race whose start was turned by hand to make up for it now starts across the road
again; its Validation (and `overbright-studio-cli checks run`) says the start line faces about 90° right of the
route's direction, and **Turn start along route** puts it back (in the file: the start's heading plus 90).

An original placement is named by where the original data has it: its region (`L4RA`), streaming section, solid
name and position; the placement matched is the nearest of that section and solid within 5 cm. Where the original
has several placements of one section and solid at exactly the same place, `nth` says which (0 for the first in
the original's order, the default; written only when larger). An added placement's `id` (a-z 0-9 - _, unique
among the mod's adds) names it within the mod; it defaults to `a<n>` for the mod's n-th add and is written only
when it differs, so files without these keys read and write byte for byte as before. Each original placement may
be changed by one edit per mod. Rotation rows must be unit axes (a mirrored placement, as the race barriers have,
is allowed); added placements take their lower LODs, view flags and section from the nearest placement of the
same solid (or the nearest placement for the section).

A `[look]` changes one prop's surface (see Texture swap and tint): it stays valid beside a move of the same prop,
it is not a placement edit, and a file with no `[look]` reads and writes byte for byte as before. The texture names
are the names the game's files give (as the Browser shows them); the file holds names and numbers, no picture.

A file is refused as a whole, with its line, when the first line is wrong, its version is newer than the build
reads, a section or key is unknown, a key is missing or given twice, a number does not parse or is out of
range, a rotation is not one, a race id or an add id repeats, or a placement is changed twice. A race with
fewer than 2 checkpoints is kept (a race being made) but cannot be raced. An edit naming a placement or solid
the region does not have is skipped and counted in the log (the tree marks it: "this edit does nothing").

## Shots without a window

`overbright-studio --shot out.png --workspace world|races --mod <folder>` draws the whole window off-screen into a PNG
and exits; no window opens ([Studio](studio.md) lists every option). It takes `--size WxH` (default 1600x900),
`--scale F` (the display scale), `--region`, `--maps`, `--tool <name>` (a toolbar tool), `--view
3d|street|whole|top`, `--light work|game`, `--tab browser|validation|race|simulate|log`, `--select N` (a placement by
number), `--sim <stream file>[,<stream file>…][@seconds[:car[:chase]]]` (a saved
simulation at that time, following that car, with `:chase` on the game's chase camera; several files are several runs, What went wrong over all of them, the
last one shown), `--collision off|invisible|all` (the collision layer) and `--camera x,y,z[,yaw,pitch]`
(the 3D camera, metres and degrees). A shot runs on a fixed clock, so the same arguments draw the same
picture. scripts/checks/studio_shots.sh runs it at every size of the resolution matrix (docs/developing/checks.md).

## How it works (for developers)

- `crates/ob-map/` (the map data, below the game library, which re-exports it at `tools::map::…`): the format
  (`format.rs`), the folders, archives and the editor's files' places (`store.rs`: `editor_dir`, `run_file`, the
  run copy's atomic write, `move_old_sidecars`), the custom race's route (`race.rs`, on the original's race tracks
  and routes, `frontend/career/`), the edits as data (`ops.rs`) and the simulation stream (`sim/`). No world,
  window or GPU.
- The collision layer: `crates/ob-map/src/tools/map/collision.rs` sorts the faces into walls and floors, tests
  each wall piece against the scenery and keeps a 64 m index for drawing; `crates/ob-studio-gui/src/editor/collision.rs`
  builds it the first time it is shown for a region and draws it, with a reference image test
  (`crates/ob-studio-gui/tests/reference/collision-layer.png`, `OB_BLESS=1` writes it again).
- The simulation's cars: the game writes each car's look and wheels into the stream
  (`crates/ob-game/src/enh/sim_stream.rs`; a car keeps the visual parts it was built with, `Car::look_parts`);
  `crates/ob-studio/src/runs/record.rs` keeps the looks by time and blends each car between the two
  updates around the time shown (`Recording::cars_at`), and `editor/sim/cars.rs` builds each look once with the
  game's car loader (on up to four threads; a shot waits for them), gives each car its own car renderer and
  draws them right after the world, through `ob_assets::car` and `ob_render::render::car`.
- `crates/ob-assets/src/tools/map/` (the asset crate; `assets.rs` is in `crates/ob-menus/src/tools/map/`): the game data the editor reads (`assets.rs`: `MapAssets`, the race tracks
  and their road networks), and the edits on a loaded world (`edit.rs`). `tools::map::set_only` makes one mod the only one
  for a run: `Only::Folder` (`--map-mod`) or `Only::File` (`--map-file`). `sim/` holds the stream format and the
  problem detection, which the game writes the stream with and the editor reads it with.
- Edits as data: `ops.rs` (in `crates/ob-map/`) has `Op`, one edit of a mod (move, delete, reset, add, duplicate or drop a prop; make,
  change or delete a race and its points; the mod's details; a `Group` of ops under one name), with props named
  by `PropKey` (`Original` with the mod file's region, section, solid, place and `nth`, or `Added` with the add's
  id), races by id, never by an index in a loaded world. Ops read and write JSON (one per line in an
  `ops.jsonl`; vectors as arrays, rotations as their three rows) and round-trip exactly. `crates/ob-studio/src/session.rs` (Studio without a window) has
  `MapSession` (the mod, the original and edited world, the undo history, no window): `run(op)` makes an op as
  one undo step named by `Op::label` (the names Edit ▸ Undo shows), and a refused op or group changes nothing.
  An edit re-applies only the placements it changes. The shapes of `Op`, `PropKey`, `RacePoint` and `Change`,
  their JSON and the step names are fixed; new ops and refusal reasons may be added. `Op` is matched in full by the
  session and its tests, so a new op is handled there at once.
- `src/world/map_overlay.rs`: applies the edits to a loaded world. The game loads worlds through
  `tools::map::load_world` (`World::load`, then the mods for the region).
- `crates/ob-studio-gui/`: Studio's window with the map editor, a crate of its own on the game library, so the game's dependency tree
  has no egui. `src/editor/` there is its library: `app.rs` (the editor's panels, dialogs, shot options), `menu.rs`
  (menus, toolbar, the key table `KEYS`, `Command::ALL`), `tree*.rs`, `props.rs`, `browser.rs`, `thumbs.rs` (the
  browser's pictures), `races.rs`, `validate.rs`, `viewport.rs` and `worklight.rs`, `mapview.rs`, `sim/`, and `testplay.rs` (the test hand-off:
  it writes the run copy, starts the game — `game` beside the editor, `OB_GAME_EXE` names another — polls it,
  reads the result line and keeps the tested marks). `src/bin/overbright-studio.rs` is the window that hosts it (`src/studio/world.rs`). Its tests run
  with the workspace's (`cargo test -p ob-studio-gui` alone); `docs_tests.rs` checks this page against the key
  table and the menus.
- The game: `crates/ob-game/src/shell/cli.rs` (`MapTest`: the flags, the end watch, the result line),
  `flow/race_setup.rs` (`start_map_test`, `map_race_event`), `Game::map_race_route`, which `drive_to_grid` asks
  before reading a track's own route, and `enh/sim_stream.rs` (the simulation runs).
- The launcher: the Mods page's Map mods section (`launcher/screens.rs`), `Env::start_studio` with the World
  workspace (`--workspace world`) and `dirs::studio_exe` (docs/launcher.md).
- Tests: `crates/ob-menus/src/tools/map/tests.rs` (round trip, refusals, store, the run copy and `.editor/`, world and route with
  the game's files), `crates/ob-studio/src/session_tests.rs` (every op through JSON, step names, all-or-nothing groups,
  replay), `crates/ob-studio/tests/map_overlay.rs` (the live re-apply after every op is a full apply), `crates/ob-studio-gui/src/editor/` (every menu command taken, every key in the key table, the toolbar at
  every width, the hand-off with a stand-in game: unsaved changes tested from the run copy, `map.obmap` untouched,
  the tested mark), `shell/cli.rs` (the flags and the run's end), `flow/race_setup.rs` (a test run on a custom
  race and from a spot, with the game's files), and `launcher/tests.rs`.
