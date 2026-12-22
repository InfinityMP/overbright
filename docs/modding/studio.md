# Overbright Studio

> **Preview.** Studio's window, `overbright-studio`, is the shell the map editor and the later workspaces move
> into. This version has the shell, Home, the map editor as the World and Races workspaces, the Looks and Browser workspaces, Runs, the
> Changes and Data pages and the Mod page.
> The map editor ([Map editor](map-editor.md)) lives here only: there is no separate editor program. For starting
> Studio and what this preview leaves out, see [Getting started with Studio](studio-start.md).

```
overbright-studio [--mod <name|folder>] [--region <code>] [--maps <dir>]
overbright-studio --shot out.png [--size WxH] [--scale F] [--mod <folder>] [--maps <dir>]
                  [--workspace home|world|races|looks|browser|runs|hud|bench|cars|career|mod|settings|changes|data|agents|automation|conflicts|extensions|saves|live] [--input mouse|keyboard|xbox|playstation|deck]
                  [--focus rail|address|toolbar|left|view|right|bottom] [--drawer] [--access high-contrast,reduced-motion,perf,ui=150] [--files] [--warning] [--open-row]
                  [--find] [--address] [--select N] [--preview N] [--row N] [--places] [--keys N [--keys-clash]] [--job WORDS]
                  [--right-tab inspector|history|help|browser|agents] [--bottom-tab agents] [--install-from PATH] [--live-fixture FILE] [--live-servers FILE] [--live-view servers|add-local|add-ssh|add-key] [--live-tab overview|players|cases|audit] [--live-case N] [--live-panel kick|mute|unmute|ban[:N]] [--saves-profiles DIR] [--saves-work DIR] [--saves-open NAME] [--saves-section career|cars|unlocks|stats|settings|compare] [--saves-edit FIELD=VALUE] [--saves-against profile|backup|NAME] [--saves-apply] [--saves-last] [--editor-tab telemetry|performance|difference] [--tool select|move|rotate|checkpoint|start|finish|grid] [--view 3d|street|whole|top] [--light work|game] [--tab browser|validation|race|simulate|log] [--lamp ID] [--added ID] [--sim stream.txt[,more.txt…][@seconds[:car[:chase]]]] [--hover simulate|drive-here|test-race] [--dialog how-to-test|controls] [--camera x,y,z[,yaw,pitch]] [--new-mod NAME] [--import FILE] [--add-language NAME] [--add-string LABEL] [--engine-use RECORDING [--engine-car CAR]] [--engine-add FILE] [--media-add FILE [--media-kind sound|speech|movie] [--media-place PARTS]] [--tutorial N] [--race-tutorial N]
                  [--collision off|invisible|all] [--districts] [--district N] [--roads] [--road KEY]
                  [--shading game|textured|unlit|vertex|wire] [--popout runs|log|browser|view]
                  [--search WORDS] [--kind models|textures|sounds|strings|menus|fonts|animations|magazines|movies|speech]
                  [--run FILE] [--compare FILE] [--car N] [--at FRAME] [--dyno CAR] [--bench-view turntable|launch|dyno|compare|runs|find] [--bench-car CAR] [--bench-with CAR] [--bench-go prove|find]
overbright-studio --version
```

`--shot` draws the whole window off-screen into a PNG (no window opens) and prints `studio layout: fits …` or
`studio layout: clipped: …`; in World and Races it also prints `editor layout: toolbar fits …` or `editor layout: toolbar clipped: …` for the map editor's toolbar. The mods are the map editor's (`--maps`, default the map mods folder); `--mod` takes a
mod's folder name there or the path of any mod's folder ([Getting started](studio-start.md#starting-it)). `--region <code>` opens the mod on that region (the one on the map mod's own settings when it is left out). `--select N`
selects placement N in World (on Changes: focuses value row N); `--roads` shows the roads to edit, `--road KEY` with one selected (its number or an added road's id); `--preview N` shows Changes row N in World or Races with its
change drawn against the original; `--import FILE` shows the Import dialog with FILE typed; `--new-mod NAME` shows the New mod dialog with NAME
typed; `--add-language NAME` and `--add-string LABEL` show the Strings tab's Add language and Add string dialogs with it typed; `--engine-use RECORDING` (with `--engine-car CAR` typed) and `--engine-add FILE` show the Engine sounds dialogs, `--media-add FILE` the Mod media one. `--files` folds the Mod page's Files open, `--warning` shows its "Made from the original game" question.
`--tutorial N` shows *Your first mod* at step N (1 to 5; 6 is the last card), `--race-tutorial N` *Make your first
race* at step N (1 to 6; 7 is the last card). `--row N` focuses the focused
area's N-th control, `--places` opens the places under ← (after World and Mod), `--job WORDS` shows a running
job, `--right-tab` picks the right dock's tab, `--bottom-tab agents` the bottom dock's Agents tab, `--install-from` the Extensions page with the install dialog for a folder or .zip, `--saves-profiles`, `--saves-work`, `--saves-open`, `--saves-section`, `--saves-against`, `--saves-edit`, `--saves-apply` and `--saves-last` the Saves page (a folder of profiles to read, a folder for copies, the profile to open a copy of, the part shown, what Compare uses, and edits typed as `field=value`), `--editor-tab` Runs' bottom tab (telemetry, performance or difference). `--collision` sets World's collision layer. In World and Races the map editor's own shot options apply: `--tool` (a toolbar tool), `--view` (the 3D view's look or the top view), `--light` (work or game), `--tab` (the editor's bottom tab), `--sim` (a saved simulation at that time, following that car), `--hover` (a toolbar button's tooltip), `--dialog` (a help page) and `--camera` (the 3D camera, metres and degrees). On Browser, `--search` types
job, `--right-tab` picks the right dock's tab, `--editor-tab` Runs' bottom tab (telemetry, performance or difference). `--access` lists the accessibility choices drawn into the picture (`high-contrast`, `reduced-motion`, `perf`, `ui=100|125|150|200`) without touching the saved settings. `--collision` sets World's collision layer. On Browser, `--search` types
words into the field, `--kind` picks the chip and `--select N` focuses the N-th result. On Cars, `--select N` focuses the N-th row. On Runs, `--run` opens a run
file of the mod's runs folder, `--compare` compares it with another, `--car` picks the telemetry car and `--at` seeks
to a frame. The game folder is
`NFSU2_ROOT`, else the one the launcher kept.

## The window

| Part | What it is |
|---|---|
| Menu bar | File, Edit, View, Go (every place, Changes and Data included), Test, Mod, Help; back and forward (← →); the address bar; Find; the open mod's name with its lamp. Under 1100 points wide, Test and Mod sit in Go and File. |
| Rail | Home at the top, then the workspaces that make things (MAKE) in the order they shipped, then Mod (SHARE), Live (RUN) and Settings at the bottom. Saves (Ctrl+F, the save editor) is the last MAKE entry: a tool for the player's own profiles, not a mod's. With names and Ctrl+number at 860 or more points high, icons only below (the name shows on hover). The entries share the rail's height when it is shorter than their full size (never under 47 points with names, 33 with icons only; the three lines of a short entry keep their proportions, and under 53 points they sit closer and a point smaller); `studio::access_tests` checks that no entry meets another at any standard size. A workspace never moves and its Ctrl+number is never given to another. Changes (Ctrl+D), Data (Ctrl+G), Agents (Ctrl+J), Automation (Ctrl+U), Conflicts (Ctrl+M) and Extensions (Ctrl+H) are pages, not rail entries (Changes and Data open over World, the others under Mod): the Go menu, Home's list of places and Find open them. |
| Left panel | The workspace's own (World: the Mod tree). 270 points (230 under 1400 wide), dragged between 180 and 40 % of the width; folds to a 28-point strip under 1400 wide. |
| Right dock | Inspector, History, Help, Browser (the Mod page's dock holds the Browser only, open from 1400 wide, a drawer under that). 320 points (300 under 1400 wide), 260 to 40 %; under 1180 wide a 28-point strip that opens a 340-point drawer over the view (Esc or B closes it). |
| Bottom dock | Problems, Log, Jobs, then the workspace's tabs. 20 % of the height (120 to 240); folded to its tab strip under 700 points high (Runs: open at any height, 36 % of it, for its graphs). It spans the view's width only. |
| View | A tool workspace's 3D view, at least 480 × 270: when the docks would squeeze it, the right dock becomes a drawer first, then the left panel folds. On Home, Mod and Settings: the page, on a slab at most 1320 points wide. |
| Legend row | The keys or buttons that matter in the focused area, right-aligned, as the launcher shows them. Hidden while the mouse is used; it comes back with the first key that moves focus or any pad button. |
| Status bar | Left: whether the work is saved ("Saved automatically" once the files have every step, "Saving…" for the moment before, "Saving is behind", a disk problem in red) and the last step to undo. Right: what the checks found ("Problems 0 · 1 warning": the map editor's checks in World and Races, else the Mod page's ready list with the map checks; a click shows them), the busy line of a running job (a test in the game, a simulation with its run "2 of 5"; the Jobs tab and Home list them), and whether the mod is on in your game. Beside them, the test target F5 tests ("F5: Test race 'Docks sprint'", "F5: Drive here (120, -40)", then the car and the world clock when they are set; see [The test target](#the-test-target)). The counts, the busy line and the car and clock drop first on narrow windows. |

The window is at least 960 × 600 points; below that it shows one line, "Studio needs at least 960 × 600". The UI
scale grows with the window: 1.25 from 1000 lines, 1.5 from 1400, 2 from 2000 (times the system's own scale),
never so far that the window falls under its smallest size. The Steam Deck's 1280 × 800 is the smallest size every
walkthrough is checked at. The docks' inner edges are dragged to size them (in the ranges above). Panel sizes and
folds are kept per workspace in the mod's editor folder
(`.editor/studio-layout.toml`, never exported); View ▸ Reset layout forgets them.

Colours, faces, lamps and the shared words are the launcher's (`crates/ob-look`, [STYLE](../STYLE.md)). Where a
value comes from is marked by a shape as well as a colour: a grey ring is the original's, a lime disc is yours, a
pink diamond is another mod's that wins in your game.

## World and Races

Both are the map editor ([Map editor](map-editor.md)) on the open mod:
its toolbar in the toolbar row, the Mod tree in the left panel, the selection's properties in the Inspector, its
tabs (Prop browser, Race, Validation, Simulate) after Problems, Log and Jobs, the hint line under the view, and the 3D
view or the map drawn in the window by the game's own renderer. The two show different parts of it:

- **World** is the props: the left panel lists the Props branch, the toolbar has Select, Move, Rotate, Snap and Drive
  here (no race tools, Test race or Simulate), the Inspector is the selected prop's, the bottom tabs are Prop
  browser and Validation, the collision layer can be switched on, and the race route is not drawn.
- **Races** is the races: the left panel lists the mod's races (with New race), the toolbar adds the race tools
  (Checkpoint, Start, Finish, Grid), Test race and Simulate, the Inspector is the selected race's or race point's,
  the bottom tabs are Race (the race as a strip of its stops and legs), Validation and Simulate, the route is drawn over the props, which are dimmed, and the
  collision layer is off.

In the game a race's barriers (`BARRIERS_<track>`, `PLAYER_BARRIERS_<track>`) are on only during a race on that base
track, so the collision layer follows the workspace: World draws the permanent walls and free roam's own barriers
(`BARRIERS_4000`, the career stages'), the races' barriers only with View > Collision > Show race barriers; Races
draws the selected race's barriers over the permanent walls, dimmed.

Each keeps its own selection, camera, view and layers while the other shows. The editor's menu items join Studio's menus (Edit, View, Test: New race, Test race, Drive here). Problems
lists the mod's warnings and errors; Log is the editor's log.

The editor's keys work as in its own window (Q W E tools, Ctrl+Z / Ctrl+Y, F5 Test again, Shift+F5 Drive here,
RMB + WASD to fly). While the view, the tree or the bottom dock has focus, Enter, Esc, Tab and the arrows are the
editor's; F6 and the pad's triggers still move between areas. The pad's L4 / R4 (Deck) undo and redo, the Menu
button tests again (the test target, below). Studio keeps a few keys for itself: Ctrl+D opens Changes (the editor's Duplicate is in Edit
and the prop menu), Ctrl+G opens Data and Ctrl+N opens Studio's New mod dialog.

**How World's and Races' output is checked.** `studio::world_tests` draws both with the map editor at the six matrix sizes for the mouse, keys and pad (clip and overlap check, the editor's toolbar check, its view inside Studio's), and walks into and out of World by keyboard and pad; Test race runs the race in the game.

## The test target

F5 tests what you last chose to test, until you choose something else, from any workspace (Home, World, Races, Browser,
Runs, Mod, Settings, Changes and Data). Three things choose it:

- **Test race** (the toolbar's button, Test ▸ Test race) tests the race selected in Races, and that race becomes the
  target.
- **Drive here** (Shift+F5) starts the game at the spot the World camera looks at, and that spot becomes the target.
- **Test ▸ Test car and clock…** sets the car and the world clock the game starts with; they go with the target.

**Test again** (F5; the Menu button on the pad; Test ▸ Test again; the Test button of the pages) starts the target. A
race selected since does not change it: Races shows which race is selected, the status bar shows what F5 tests. With
nothing chosen yet, F5 in Races tests the selected race (and chooses it); elsewhere it says "Nothing to test yet".
Choosing a new target replaces the old one. While a test game is open, F5 sends it the target instead of starting
another game.

The target is kept per mod, in the mod's `.editor/editor.toml` with the camera and the panel sizes (view state: never
in the mod, never shared), so it is still there after Studio is closed and opened again. The status bar names it in
every workspace. The command line has no counterpart: it starts no game window (`parity_tests` says so).

## Home

The open mod's name; a card that says how it stands, with the next steps (Go to World, Make a race); and rows for
its changes, whether it is in your game, how it is saved and whether this window may change it (another program
that has the mod open keeps it; Studio then only looks). Beside them: your mods and something new to start. All of
it is read from the mod's history, as the program that writes it has it. Under the rows, **What each place does**
lists every place (World, Races, Browser, Runs, HUD, Bench, Data, Changes, Mod, Settings) with its Ctrl+number and one line each,
as many as the window has room for (one line each when the tall rows do not fit); a row goes there. A mod whose file
does not read gets a card of its own that says why, with **Repair** when there is a safe one and **Show its folder** when
there is none (see [The Mod page](#the-mod-page)); its rows then say that its changes are not known. The changes row
counts everything the mod changes: props, races, roads, textures, cars, data, texts. Over your mods,
**Start here** has the two tutorials, *Your first mod* and *Make your first race*. Rows that do not fit the window
are left out (the Mod menu lists all your mods).

Under **Start something new** are **Empty map mod** and two templates, **Sprint race** (one sprint along the
docks: a start, nine checkpoints and a finish) and **Circuit race** (three laps downtown). A template opens the
New mod dialog, which says what the mod starts with; Create makes the mod with that race in it, ready to change.
Under **Sample** is the **Sample race pack**: three races (a sprint along the docks, a circuit downtown and a hill
sprint past the observatory) with start gates of water barrels, crash barrels at the finishes, curve signs and
road barriers at the sharp corners. It opens your own copy, made the first time (folder `sample-race-pack`);
what you change in it stays yours. `overbright-studio-cli pack create --template sprint|circuit|sample` makes the
same mods.

**Empty map mod** under "Start something new", **New mod…** on the card when no mod is open, **File ▸ New mod…**
and Ctrl+N open the New mod dialog: a name, and the folder made from it (or typed: a-z, 0-9, `-` and `_`). It
says as you type where the mod goes, or why it cannot be made: no name, a name over 60 characters, a name another
of your mods has, a folder in use or a bad folder name; nothing is ever written over a mod. Create makes it the
way the map editor's New map mod… and `overbright-studio-cli pack create` do, opens it and goes to Home, which
says "Your new mod is ready". An accented letter goes into the folder as its plain one ("Müller Straße" is
`mueller-strasse`). Tab and the arrows (the D-pad) move between Name, Folder, Create and Cancel; Enter
(A) creates, or cancels on Cancel; Esc (B) cancels. On Home itself ↑ ↓ (the D-pad) move between the card's
buttons, the places, Start here, your mods, Empty map mod, the templates and the sample, and Enter (A) takes the one
with the lime ring.

### Undo

A mod has one history. Ctrl+Z takes back the step the status bar names ("Undo: …") and Ctrl+Y makes it again, on every
page: in World and Races through the map editor, elsewhere on the mod itself, with the page read again after it. The status bar,
the Edit menu, Home, the History tab and Changes name the same step, and a load order changed on Changes is taken back in its turn.
Two pages change something that is not a mod: on **Saves** the keys do nothing to the mod and the page says that
**Undo the last apply** brings a save back, and on **Live** that an action has its own Undo chip. A few actions write files
beside the history (removing a car build, adding media or engine sound files): Ctrl+Z does not reach those.

### Typed text

Text typed into a field of the Mod page or a cell of the Data page is kept as Enter keeps it when you go to another page, open
another mod or close the window; a value that is refused stays in its field, and the message says where the text waits. Text that
Studio cannot keep by itself (a name on Cars, a dialog, a draft on Saves) holds the window open: **Close and lose what is
typed?** names where it is, with **Keep editing** (Esc, B) and **Close anyway**.

A message under the address goes by itself after some seconds, or with the next key or click.

### The tutorials

*Your first mod* walks through five real steps: **Make a mod** (the New mod dialog, with "My first mod" typed in),
**Go to a street** (World, the camera taken down to street level in the city), **Place a prop** (drag one from the
Prop browser, or let Studio place a crash barrel where you look: the editor's own add, one step to undo), **Drive it**
(Drive here: the game starts at that spot with the mod) and **Share it** (the Mod page and its Export). Each step
ticks by itself when the mod shows it done, however it was done; only the mod the tutorial made counts, so a mod
you had before is never changed by it. The card with the step is Home's card while Home is open and sits over the
view's lower right corner elsewhere; its button does the step and **End tutorial** closes it. Start it from Home's
Start here, Help ▸ Tutorial or F1; F1 also does the current step. With a pad, the step's button is on Home's card
(LB to Home, A). The last card's **Go to Races** goes on to making a race.

*Make your first race* walks through six: **Make a mod** ("My first race"), **Choose a base track** (Go to the
docks: Races, the camera over the dock road in Coal Harbor, and the editor's New race, which takes the base track
whose roads are nearest), **Place the start** (the Start tool's click on the road: the line sits on the road at
the road's height, and the cars line up behind it facing down the road), **Add race points** (click the road with
the Checkpoint and Finish tools, or let Studio add four checkpoints and the finish along the base track's roads
ahead of the start, each one step to undo; the step ticks when the race has no error left), **Test the race**
(Test race; F5 tests it again) and **Share it**. While a race is selected, its base track's roads are drawn faint green over the
view and the map, so you can see where race points may go. The last card's **Open the sample** opens the sample
race pack. **Go to the docks** always takes the base track that passes the spot the tutorial builds on. Start it from Home's Start here or Help ▸ Make your first race. While either tutorial runs, F1 does
its current step.

**How Home's output is checked.** `studio::tests` draws it at the six matrix sizes for the mouse, keys and pad with the clip and overlap check, `studio::inside_tests` tabs round every control, and `studio::guide_tests` walks it by keyboard and pad from Start here to an exported pack.

## Changes

Ctrl+D (or `ob://<mod id>/@changes`) opens the Changes page over World; Esc goes back to where it was opened. It
lists every value the open mod gives, grouped by item, each with where the value in your game comes from, drawn
as a mark: a ring for the original game's, a lime dot for yours, a pink diamond for another enabled mod's that is
above yours in your game (the mods apply in their enabled order; a mod that is off is shown as if turned on, on
top). Beside each value is the original. A value another mod beats also shows yours and why it is not used, and
Take theirs and Keep yours in place of Reset; its Stack chip shows it in Clashes.

- **This mod** (`@changes`): your game without the mod → with it. *Show* picks **Everything this mod changes**,
  **Only what loses**, **Only edited** (what differs from the original: an item the mod only restates is left out)
  or **All values** (every value of the items the mod changes). The inspector's **Touches** line says what the
  focused item touches: its region and stream section, the neighbouring sections that draw that section (from the
  city's section lists, when World has them loaded) and whether it **affects play** (props and races do; textures
  are looks only). **Return to original** gives the whole object back as one history step (a moved prop stands
  where it did, a hidden one is shown, an added prop or a race is gone); Ctrl+Z takes it back.
- **History step** (`@changes?step=<n>`): what one step of the mod's history changed, before → after.
- **Compare versions** (`@changes?version=<name>`): a kept version → now.
- **Clashes** (`@changes?mode=clashes`): the values another mod gives too, as the stack in your game's order with
  the winner last.

**The Stack chip.** Next to a value this mod changes that another enabled mod changes too, a chip says how many mods
change it ("2 mods", "3 mods": yours included). It is on the Changes rows, on the Data page's cells and on the
Inspector's Position, Rotation and Hidden of a selected prop. A click opens the value on the Changes page in
Clashes: its row focused, and the stack with the original, yours, each other mod's value and who wins, where Take
theirs and Keep yours are. From the keyboard and the pad, the focused row's, cell's or prop's menu (Shift+F10, X) has
**Show the stack**, which is off (and says why) where no other mod changes the focused value. A value only one mod
changes has no chip.

A mode is only shown when it has something to show. *Reset* (in This mod and Clashes) gives one value back: a moved
prop's position goes back to its original place; a heading (whose original is in the game's files) or a hidden prop
takes the edit out. For an added prop or a race the button is *Remove*. ↑ ↓ (the D-pad) move between rows; Shift+↓ or Enter (A) picks several, and Reset in the
row's menu (Shift+F10, X) takes them back in one step. Every Reset is a step of the mod's history: Ctrl+Z takes it
back.

A value of yours that another enabled mod beats (it is below that mod in the load order) has two more actions, in the
row and in the row's menu (Shift+F10, X): *Take theirs* takes this mod's edit of the whole item out, as one step of the
mod's history, so the other mod's value is the one in the game; *Keep yours* moves this mod just above the winner in the
load order (`enabled.txt`), so its values win; that changes the load order for every value the two share, and the note
says so. Both are one undo step: Ctrl+Z puts the history, or the load order file, back byte for byte, Ctrl+Y does it
again. They are offered while the mod is on; looking at the page never changes a mod.

**The change in 3D.** *Show in World* and *Show in Races* on a row that differs from the original (the button, or the
row's menu on Shift+F10 / X, which the keys and the pad reach) open the item's place with its change drawn over the
view, in the colours of the three marks: a moved prop's box where it stood (the original, dim ring colour) beside the
box where it is now (yours, lime), a hidden prop's box where it stood, an added prop's box alone (it has no
original), and where another enabled mod's value wins in your game, its version in the pink of the diamond. A race
shows its route as lines through the checkpoints: the original's against yours (a race of your own has no original
route). A strip over the view says what is drawn and has **Hide**; the drawing is the editor's own selection box and
route line, in the same view, and it is redrawn from the mod as it is now, so Ctrl+Z in the view takes a moved
prop's ghost away and Ctrl+Y brings it back. A row that changes nothing against the original (an item the mod only
restates), and a texture, show nothing. A ghost keeps the heading the prop has now: a prop's original heading is in
the game's files, which Changes does not read.

The selected row's details show the step that last changed it, with *Show in History*; *Show in World* and
*Show in Races* go to the item's address. The rows are the asset format's layering
answer (`ob_studio::changes`): each prop edit is a placement item, each race a race item, merged through the
enabled mods with the pack of every field.

**Looks rows.** Each texture the mod paints ([Studio Looks](studio-looks.md)) has a row of its own: the texture's
name, its thumbnail beside the original's (the game's own texture shows once World has loaded a region that uses
it; until then its ring), and, when another enabled mod paints the same texture and is above yours, that mod's
paint with yours under it as not used; the texture is then on Clashes too. *Reset* takes the texture out of the
mod's texture list, so the game draws its own again (one step; Ctrl+Z brings the paint back, and the pack files
follow). *Show in History* opens the step that last painted it. `ob://<mod id>/texture/world:0x1A2B3C4D` opens
Changes on that texture's row. A history step or a version compare lists the textures it painted.

## HUD

Ctrl+7 (MAKE ▸ HUD, `ob://<mod id>/@hud`) draws the in-game HUD of a race mode on screens of every common shape with
the open mod's HUD layout applied, and edits it: moving, resizing, hiding and anchoring each top-level element, every
change one step of the mod's history ([Studio HUD](studio-hud.md)).

## Bench

Ctrl+8 (MAKE ▸ Bench, `ob://<mod id>/@bench`) tests one car as the game has it and as the open mod makes it. Six views, chosen with ← → on the first row: **Turntable**, **Launch test**, **Dyno**, **Compare**, **Run compare** and **Find the broken mod**; in the first four the second row picks the car (← → step through the game's cars). Without a mod the Bench shows the game's own cars.

- **Turntable.** The car's own model from your game files, textured and lit as the garage lights a car, turning on the stage: it is drawn by the game's car renderer from the player's copy, as the Browser and Looks read it, and nothing of it is kept or shipped. Drag on the picture to turn the car and raise the camera, scroll to zoom; the rows below the car do the same with ← → (Turn, Zoom; Enter turns or holds it, Enter on Zoom resets it). **Show dimensions** (also a row in Compare) draws the record's body box, wheels and centre of mass over the car, and the original's in grey behind them when the mod changes them. The line under the picture gives the car's length, width, height, wheelbase and track. The model is the stock one: a record does not name parts or paint, so none are applied. Without a graphics card for the picture (or while the model loads) the dimensions alone are drawn. Space turns or holds the car; the reduced-motion setting starts it held.
- **Launch test.** The garage's own standing start, shown as speed over time for the original (grey) and the mod (lime), with a dot at each gear change, and the numbers under it: 0-60 and 0-100 mph, the quarter mile and its speed, and the top speed, with the difference. The figures are the game's: the standing-start loop of the garage's performance figures (1/60 s steps from a standstill at full throttle, the game's own gear changes), the same one the race belt reads, not a new model. **Run the launch test** (Enter, or R) plays the curves from the start; it plays three times faster than real time. Nothing in the figures depends on how often the window draws: the loop has fixed steps and the run is shown for the time since it was started, so 30, 60, 120 and 200 frames a second, irregular frames and stalls all show the same step at the same time and end on the same numbers. The curve takes the same per-car factors as the 0-60 and 0-100 figures, so it crosses the 60 and 100 mph lines at the times in the table (between the two lines the mix of the two factors is Studio's own). Where the original's loop hands a gear change a step with no push, the curve joins the steps that were pushed.
- **Dyno.** The Dyno of the Data page's Cars table, the same view and the same edits (one undo step each, the shaded range, **Beyond the original's limits**, **Test drive**), hosted here. Enter on **Edit the values** goes into its list, where ↑ ↓ change the focused value (Shift: big steps), ← → choose a value (past the ends, the car before or after) and Enter types one; Esc goes back. A value stays inside the range the game's own cars use unless the mod turned on **Beyond the original's limits**.
- **Compare.** Two cars side by side: A on the left, B on the right, the game's models drawn at the same scale and the same angle (the turn, raise and zoom are shared; a car and its mod look alike unless the mod changes the model's files), then **What changed in play** (the rows a driver feels: 0-60, 0-100, the quarter mile, the top speed, the performance class, where the first gear ends, the weight, the peak power; each with how far it moved and what it was, green when B is better, red when it is worse), the count of other values that differ by group (body, wheels, tyres, suspension, aero, driving), and the full table of numbers with the difference. B is read against A. The third row picks what A is compared with: *Its original* (A is the car as the game has it, B the same car with the mod's values) or another car (A is the car with the mod's values, B the other car as the mod has it). The rows of the table are rows of the focus, so the keys scroll to the last one.

- **Run compare.** Two recorded runs of the open mod (the runs of the Runs workspace; the second row picks run A and the third run B, the two newest at first) side by side, B read against A. The page shows the speed of each run over the race clock (A grey, B lime) and the line each drove seen from above, then **What changed in play**: the time, best lap, top and average speed, crashes and how far B's line runs from A's, each only when it differs, with the sectors (the time between one checkpoint and the next) that differ and the tick the runs part at, and under it the table of every figure and every sector with the difference (green when B is better, red when worse). Everything is read from the runs' records by tick and race time, never by how often anything was drawn, so a comparison does not depend on the frame rate. **Check at every frame rate** (P) proves it: the game replays both runs from their inputs at 30, 60, 120 and 200 frames a second, headless, and the page says whether each pair compares exactly as the recorded pair does, or at which rate it does not and what differs; Esc or the same row stops it. It needs the game, the mod's map and runs that carry their inputs. A second run is needed to compare; with fewer the page says what to record.
- **Find the broken mod.** For a problem that shows with your mods on: **Problem** picks what to look for (*A check fails*: a mod pack that is on is refused by the stack's checks; *The test game crashes* and *A run differs*: the test game, started headless on the stack, stops while it plays the run chosen on the **With run** row, or plays it differently from how it was recorded). **Find the broken mod** (F) then switches the mod packs that are on off and on in halves on a temporary stack of its own, tests each stack with the same check or the same test game, and names the one mod that causes the problem; when it only shows with two mods together, both are named, and when it does not show with every mod on, or shows with none on, the page says the problem does not come from your mods. The progress view lists each trial (which mods were on and whether the problem showed), how many there are likely to be (about twice the number of halvings) and the result; **Cancel the search** (the same row, Esc or F) stops it between two trials. The search never touches your mods or their order: each trial builds a folder of its own with the packs in it, which is removed when the search ends.

The mod's car values are held to the range the game's own cars use unless the mod turned on *Beyond the original's limits*; a value outside it is shown at the range's end and the Launch test lists which ones were held, so a launch is never shown for a car the Dyno would have refused. The numbers of a car with a turbo include the turbo curve, as the game's set-up adds it. Keys: ← → ↑ ↓, Enter, Esc; R runs the launch test, P checks two runs at every frame rate, F finds the broken mod, Space turns or holds the car (all are in Settings ▸ Keys and pads). The pad: D-pad, A and B. The command line has the numbers: `bench launch`, `bench compare`, `bench runs` and `bench find`, with `dyno show`, `dyno set` and `dyno beyond` for the Dyno ([studio-cli.md](studio-cli.md)).

**How the Bench is checked.** `ob_studio::bench` tests the figures against the garage's own loop (every car of the game, with the game's files), the range rule and the playback at 30, 60, 120 and 200 frames a second, with irregular frames and with stalls; `studio::bench::tests` draws every view at the window sizes, walks the rows with keys, plays the launch at the same schedules and edits through the hosted Dyno; the run compare and the search are tested without a game (`ob_studio::bench_runs` and `ob_studio::bisect`: a comparison made at the four rates against stand-in games, a search over eight packs for one mod and for two that need each other, with the player's folder checked unchanged) and, with the game's files and the built game program, on the real game: `studio::bench::game_tests` has the game record two runs headless from a driver's inputs, then starts the Bench's rate check on them (both replayed at 30, 60, 120 and 200 frames a second) and requires the identical verdict, and a record with one position edited to be told apart at the first rate (a picture of the view with that data is in `docs/evidence/bench-run-compare/`); `tests/cli.rs` holds the command line's output.

## Cars

Ctrl+9 (MAKE ▸ Cars, `ob://<mod id>/@cars`) makes a new car from a copy of one the game has. The page is built like Saves and Extensions: rows walked with ↑ ↓, chips chosen with ← → and taken with Enter, a typed name in a text field.

* **Make a car**: *Copy of* steps (Previous, Next) through the game's cars and the ones this mod added; *Name* takes the new car's name (capital letters, digits and `_`, up to 31 characters; a typed name is tidied to that form); *Unlocked by* takes a career event (a name from the Career board, matched without regard to case; an event the career lacks is refused; empty is from the start), and a made car's *Use the unlock* row changes it later as one undo step; *Engine sound of* steps through the original cars whose engine sound the car can have, and *0–60 factor* and *0–100 factor* take a number (empty or *The copied car's*: those of the car it is a copy of; [what they do](add-on-cars.md#engine-sound-and-060-factors)), and a made car's *Use the engine and times* gives it the form's three values as one undo step; *Make the copy* writes it into the mod as one undo step. A name the game, another pack or this mod already uses is refused with the reason.
* **This mod's cars**: each added car with *Preview on the Bench* (the added car with its own values and its own 0–60 factors; the picture is the model of the car it is a copy of), *Values in Data* (opens the Cars table) and *Remove* (takes the car and the cars copied from it out, one undo step).
* **This mod's vinyls**: a read-only list of the mod's add-on vinyls with the cars each has pictures for and the checks ([add-on vinyls](add-on-vinyls.md#in-studio)).
* **This mod's parts**: the form of *Part for*, *Slot*, *Name*, *Starts from*, *Level* and *Add the part* writes a part into `cars/parts.toml` as one undo step, checked as the game's loader checks it; each added part has *Remove*. The command line has `cars part add` and `cars part remove` ([add-on parts](add-on-parts.md#in-studio)).
* **Checks**: what is wrong with each added car, worst first, from the one car registry the game's add-on loader reads (the game's cars, this mod's list as its history holds it and the cars other packs add): a name clash, a missing car unit, the type slot and parts the car takes. Without the game folder a stand-in answers from the mod's file alone (naming rules only).

The mod keeps the list in `cars/added.toml` (`[[added]]` entries with `name`, `copy_of` and the optional `unlock`, `engine`, `zero_60_factor` and `zero_100_factor`), a document of its history, so Changes lists the cars and undo takes them back. A mod without that file adds no car and the game is unchanged. The command line has the same: `cars show`, `cars add`, `cars unlock`, `cars engine`, `cars times`, `cars remove` ([Studio command line](studio-cli.md)).

## Career board

Ctrl+W (MAKE ▸ Career, `ob://<mod id>/@career`) shows the career as the game has it: one column per stage (the start of the career, then stages 1 to 5), one card per event. A card has the event's name as the career data gives it (`S2_CIRCUIT_3`), its type (Circuit, Sprint, Street X, Drag, Drift or Special), its track and laps, its kind (plain, sponsor, URL, scripted or SUV) and what winning it pays. Lamps on a card say that the event has links: needs (what opens it), gives (what winning it adds) and ends (it closes its stage). The board reads the career the game reads (`GLOBAL/GlobalB.lzc`) and changes nothing; it needs the game folder, and without one it says so. With no mod open it shows the game's career all the same.

* **Keys and pad**: ← → move between stages (the row is held to a shorter stage's last card), ↑ ↓ between cards, Home and End to the first and last card of the column. Enter (A) on a card opens its list under the columns: *Rows in Data*, then each link. Enter on a link that names an event goes to that event's card, Esc (B) goes back to the cards. A click on a card selects it, a click on a line of the list takes it. The pad's D-pad moves as the arrows do.
* **The links** are read from the career data: the wins a URL race asks for in its stage (*needs*, traced: the tier and requirement fields of the event record, 0x513510), the event stage 5's last race follows (*needs*, with a jump to that event), always-open and SUV events (*needs*), the cars, magazines and DVDs winning the event frees (*gives*, traced: the car unlock table 0x34A1F matched by the event's unlock hash, and the milestones offered when it is won, 0x5337E0), the stage's last event (*ends*) and a place to reach instead of a race (*goal*, named by the shop table's +0x38 hash as "the car lot CC_CAR_LOT_1" or by the race start's trigger name `EV_nn` / `EVENT_LOCATOR_nn`; a hash no table answers to stays as its hash).
* **Rows in Data** opens the event's row in the Data grid. The grid shows the career's rows when the mod's open files hold the career kind (#607); until it has that table the page says so under the title and stays where it is.
* **Fed through a small interface.** The page draws a `ob_studio::career_board::Board` and knows nothing else: `GameCareer` makes it from the career data the game reads today, and another `CareerSource` (the career kind of the open files) takes its place without the page changing.
* **Check and why it is locked.** The board's last column, *Check*, lists what the reachability check finds (events that can never open, stages that can never end, the original's table limits, each with the number of its limit) and what it does not check; Enter on a line goes to the event. Each event's list also says what opens it and, marked *Locked*, what keeps it shut. The rules are in [Career values](career.md#reachability-check).
* **Find** lists the board with the other workspaces. The command line has the same: `career show`, `career check` (read-only, [Studio command line](studio-cli.md)).

**How the board is checked.** `studio::career_tests` draws the board at the matrix sizes with the mouse, keys and pad and requires every card and list line inside the view, walks it with keys and the pad, takes a click on a card, and with the game's files reads the real career: every stage has its column, every link that names an event names one that is on the board, and the stage-ending events and the unlocks are there. `studio::access_tests` labels every control of the page and walks the focus through it; `studio::parity_tests` requires the command line counterpart.

## Looks

Ctrl+6 (MAKE ▸ Looks, `ob://<mod id>/@looks`) is where the textures of the game are painted in your own paint
program ([Studio Looks](studio-looks.md)). The list shows the textures the open mod paints first, each with its
thumbnail, where its pixels came from (*Derived* for the game's own, *Your own* for a blank canvas) and how many
models use it. Type words of a name or a hash and the region's textures follow under them: the Browser's search, so
the same words give the same answer, with where each is used (its materials, models and sections) in the viewer.

The viewer shows the texture **before and after** as one picture with a divider: the game's original on the left of
it, the mod's version on the right (the mod's side says *Not painted yet* until a save is taken in, and a texture
painted from blank shows the original's layout as a faint guide that is never saved). Both halves are cut from the
same picture, so they have one pixel scale and one filter, and a mod picture of another size is stretched to the
original's shape. Drag the divider with the mouse (a press anywhere on the picture puts it there), or move it with
← → (one step is a twentieth of the picture, Shift a quarter), Home and End (all of the mod / all of the original), and
◀ ▶ or the left stick on the pad. The arrows and Home / End belong to the search field while it has words in it; with
Ctrl they always move the divider. Ctrl+R (or *Swap sides* under the picture) puts the mod on the left and the original
on the right; Ctrl+T (or *Side by side* / *Slider*) shows the two versions beside each other instead. Three buttons,
each also a key:

- **Open in paint program** (Enter, A): writes the work file, `work/looks/world/<NAME>.png` in the mod's folder (the
  command line's `looks open`; a work file that exists is kept), opens it with the system's default image program
  (`xdg-open`, `open` or `start`) and watches the work files as `looks watch` does: each save, once it has stopped
  changing and reads as a PNG, is one step of the mod's history, "Paint <NAME>", which Ctrl+Z takes back. The strip
  under the page says **Watching**, the last save taken in, and what went wrong with a save that was not.
- **Repaint from blank** (Ctrl+B): the same from an empty canvas of the texture's size; refused over a work file that
  holds your paint, as on the command line.
- **Pick in the 3D view** (Ctrl+P): goes to World; the next click on a surface there opens that surface's texture in
  Looks (the click selects nothing; Esc cancels). A click on nothing says so.

A texture made from the game's pixels says so in its row and viewer: *Made from the original game's pixels*, and the
Mod page warns before such a mod is exported. Looks never writes into the game's folder; the work files stay in the
mod's `work/looks` and are never shared. On the pad ◀ ▶ (or the left stick) move the divider and X chooses the button A presses; ↑ ↓ and Tab move over the rows.
`looks open`, `looks watch`, `looks import`, `looks list` and `looks find` do the same from the command line.

**How Looks is checked.** `studio::looks_tests` draws the page at the six matrix sizes for the mouse, keys and pad (in
both layouts), checks the divider by mouse, keys, pad and stick, that each half's pixels come from the right picture
(also for a non-square, mip-levelled texture),
opens a texture with a stand-in program (a real one is never started), and `looks::tests` takes a save in through the
window's watcher.

## Browser

The Browser is also a tab of the right dock in World, Races and Runs, and the only tab of the Mod page's dock: the
same search, chips and results, without the title line, so searching needs no page switch. F6 (RT) to the right dock,
← → to the **Browser** tab, Enter (A) puts the keys and the pad into it (↑ ↓ and Enter as on the page, the typed
letters in the search); Esc (B) goes back to the tabs. A click in it does the same. The dock and the page share one
search.

Ctrl+4 (MAKE ▸ Browser, `ob://<mod id>/@browser`) searches the game's assets of the region the open mod is edited
on: its models (the solids the region draws) and its textures, by name across both kinds. Type words of a name (all
must be in it), a hash (`0x1A2B3C4D`) or `section:1407` (what is placed or seen in that streaming section). The chips
under the field pick the kind (All, Models, Textures, Sounds, Strings, Menus, Fonts, Animations, Magazines, Movies, Speech, Engine sounds, Mod media, each with how many the words find; the chips run on to a second line when they do not fit one) and that kind's filter:
models by category (the prop browser's), textures by use (In use, Unused, Animated, Large).

Every result says where it is used, worked out once from the loaded region and kept while it stays the same: a
model, how many placements stand it, in which sections, how many are hidden by a mod, and which textures its
materials draw; a texture, how many materials in how many models draw it, and in which sections they are seen. A
name in those lists is a link: it shows that result. The viewer beside the list (under it on a narrow window) shows
a model's picture, drawn by the prop browser's renderer and kept in the same cache, or the texture's pixels as
Looks reads them.

Browser only reads. Enter (A) or the button takes a result to where it is worked on: a model to World, selecting
its first placement (and choosing it in the prop browser, so Ctrl+D places another; a model with no placement says
so); a texture to Looks, with its row focused (the Open in Looks button).
Export glTF (Ctrl+E, X on the pad) writes the model as a glTF 2.0 file for an outside 3D program (Blender, any glTF
viewer): `<name>.gltf`, `<name>.bin` and its textures as PNG, in the mod's `.editor/reference/` folder, which the
mod's shared copy leaves out. It is a read-only reference: the pictures and shapes are your own game files, so the
file says `origin = "from-game-files"`, `share = "local-only"` (its `asset.extras` and a `LOCAL-ONLY.txt` beside it)
and Studio never writes into the game's folder. The game's +Z up is turned to glTF's +Y up by a root node. Bring back
(Ctrl+I) takes the exported file, edited in your 3D program, back as a mod model: its materials are mapped onto the
model's parts by name (the names the export gave them), the model keeps the game's texture list, flags and
markers, and anything that cannot be mapped is refused with the reason in the verdict line (a material that is
not a part, a part with no triangles, no texture coordinates, over 65,535 vertices, a file for another model).
The mod model is kept in `.editor/models/` with a record (`<name>.model.toml`): made from your game files, it is
local-only and a shared copy leaves it out. The file is read by a worker process of its own with a time and
memory limit, so a file that crashes the reader cannot take Studio down. `browser export` and `browser import`
do the same from the command line (`--own` there says a model is entirely your own work).
Watch edits (Ctrl+Shift+W, `browser watch` on the command line) closes the loop: the exported file is watched while
you edit it in your own 3D program, and each save that settled is mapped the same way and kept as one undo step of
the mod's history (undo takes back one save, and its files with it). A material in the file that is not one of the
model's parts is a new object of your own: it is marked as your own and kept apart in `models/`, which a shared copy
holds, while the model made from your game files stays local-only. A save that cannot be mapped is shown with the
reason and changes nothing.
The model viewer also gives the mesh in numbers: vertices, triangles, whether it is lit, its size in metres (Z up)
and its parts with their triangles (`browser mesh` prints the same lines). Export area (the button at the top right,
Ctrl+Shift+E, X on the pad while a chip line has the focus) writes the area of 60 metres around the World camera as
one glTF reference, `area-<region>.gltf`: each model once as a mesh, each placement a node with its place, shown
placements only, at most 12,000 of them (a smaller radius is the way out, `browser area --radius`). It is marked and
kept like a model's export: from the game files, local-only, in `.editor/reference/`, never into the game's folder.

The Sounds chip lists the game's sound banks by event (`FX_TURBO_01`, with its bank, length and rate); Strings lists
a language file's lines by their hash, with the language chips under the kind chips (English unless another is
chosen), and finds a line by words, by `0x` hash or by its label. Both are read from the game folder the first time
the chip is chosen and kept; they are searched by the same field. Enter (A) on a sound plays it on the audio output:
the output is opened by that first click and never before, and nothing plays by itself. Export WAV (Ctrl+E, X)
writes the sound as a 16-bit mono WAV into `.editor/reference/`, marked as from the game files like a glTF; only the
banks' own codec is decoded, the others are listed and say so. `browser sounds`, `browser strings` and `browser wav`
do the same from the command line, and `browser area` the area export.

The other six chips are viewers of what the game ships besides models, textures, sounds and strings. Each is read from
the game folder the first time its chip is chosen, kept, and searched by the same field (all words must be in the
name or the line under it); each has a `browser` command that lists the same things.

- Menus: the front end's screens (the FEng packages, `UI_Main`, `HUD_Drag` …) by name, with their objects, buttons,
  scripts and the texts they show. The preview is the screen as its scripts start it, 1.5 seconds in, laid out the way
  the game lays it out (back to front, 4:3, fonts included); a picture that is not read yet leaves its place faint
  until the next frame. `browser menus`.
- Fonts: the front end's bitmap fonts. The viewer shows the glyph sheet with each glyph's cell outlined and one sample
  line set the way the game sets a string (each glyph's advance, and the kerning after the character before it).
  `browser fonts`.
- Animations: the region's world animations (the ones that play by themselves, such as searchlights, cranes, planes
  and trains, and the shop doors), named by the model they move, with their parts, length and place. Enter (A) or Play
  in World takes the camera to the animation and plays it in the World view, the parts moving as their placements;
  Stop, Esc or Enter again puts every part back where it stood. Nothing of the region changes and nothing is saved.
  A door opens and closes again; one that the track does not load says so. `browser animations`.
- Magazines: the magazine covers the front end builds from (one setup each): the backgrounds, mastheads, models and
  extras a cover picks from, as the pictures themselves, with its cameras and environment maps. `browser magazines`.
- Movies: the movies the game asks for, with the file this game opens, its length, size and sound (read from the
  file's header; nothing is decoded) and the rules the original plays it by: when it asks for it, which file name it
  builds and what it does when that file is missing (it plays nothing), that Enter or Start skips it once the screen
  has run half a second and Back does nothing, and that this edition shows no subtitles. A movie the folder lacks is
  listed and says so. `browser movies`.
- Speech: the speech banks' lines (the records of each entry of `UG2_Speech` and `nisaudio` in `SDATA/sdat.viv`)
  with their keys and size; the viewer measures the line it shows. Enter (A) or Play plays it through the same player
  as a sound, opened by that click and never before. `browser speech`.

### Engine sounds

The Engine sounds chip lists the engine recordings: the game's (`SOUND/ENGINE/*.gin`) and the open mod's
(`audio/engine/recordings/`, docs/modding/asset-format/audio.md §3.3), each with its rpm range, sample rate, length,
cycles and the cars that play it at which engine level as the executable picks it (the car-type switch 0x459240, the
mapping rows 0x7F2230 and the engine records 0x7F0DE0), and the cars the mod gives it to. Search by a recording's
name or by a car that plays it. The viewer draws the recording's rpm table: the place in the recording the game's
granular player reads at each rpm, the curve the bench sweeps along.

- **The sound bench.** Play sweep (Enter, A) plays an rpm sweep of the recording, from its lowest rpm to its highest
  and back over 6 seconds, rendered by the game's own granular player at the recording's rate (the 60 ms rpm glide
  of the game's engine voice; the volume chain, the bank layers and the mix are not in it). The output is opened by
  that click and never before. Export WAV (Ctrl+E, X) writes the sweep as a 16-bit mono WAV into
  `.editor/reference/`, marked as from the game files when it is the game's recording. `engine sweep` does the same
  from the command line (`--from`, `--upto`, `--seconds`) and prints the sweep's loudness over time, its peak and its
  clipped samples, so a recording can be checked without listening to it.
- **Assignment.** Use for the Bench car gives the car chosen on the Bench this recording at every engine level, in
  the mod's `audio/engine/assign.toml` (`ob.engine-assignment`): the player's car then plays it as its engine's accel
  layer; the car's engine banks, shifts and turbo stay its own. `engine assign --car RX7 --recording GIN_Hummer
  [--levels 2,3] [--decel …]` gives other levels and the decel layer; without `--recording` the car plays the
  game's choice again.
- **Use for a car… / Add a recording….** Use for a car (Ctrl+Shift+U, the pad's X menu) opens a dialog: the car type (typed, or stepped with the ‹ › chips and ← → / D-pad), the engine levels (every level, or one) and Use, which is `engine assign`. Add a recording (Ctrl+Shift+A, the X menu) takes the path of a GIN file and an optional name, shows what it holds before anything is written, and Add is `engine add`.
- **New recordings.** `engine add --file <GIN>` adds a GIN (the format the community's engine-sound tools write) to
  the mod as a recording: a new name, or one of the game's names to replace that recording. Each is checked against
  its file (`AUD.5`). A FLAC recording (16-bit mono, with its tables in the TOML file, audio.md §3.3) written by
  hand is listed and swept the same way. A pack exported from the mod carries the recordings and the assignment.
- `engine list` prints the list with the same words.

### Mod media

The Mod media chip lists the open mod's own sound and movie files in open formats (`audio/sounds`, `audio/speech`,
`movies`; [Sounds in a mod pack](pack-sounds.md), [Replacement movies](replacement-movies.md)): each file's place (the
bank and sound, the speech line, the movie), what it holds (format, rate, length; an AV1 movie's size, frame rate and
sound) and a check. The check reads the file the way the game reads it and looks the place up in the game's own files,
so a file the game would ignore says why (a broken file, a bank the game does not have, a number past the bank's last
sound). Search by place or file name.

- **Add a file….** (Ctrl+Shift+M, the buttons, the pad's X menu) opens a dialog: what it replaces (a sound, a speech line
  or a movie; ← → or the chips), the file, and the place (bank and sound number; bank, entry and line; the movie's name
  and, for an IVF, its soundtrack file). The line under the fields reads the file as you type and says what it is or why
  it is refused; Add is `media add`, and nothing is written before it.
- **Take out / Put back.** Take out (Ctrl+Shift+T on a file, or the button) moves the file, and an IVF movie's soundtrack file
  with it, to `.editor/media-removed/`; Put back (Ctrl+Shift+R) returns the last removal, and again for the one before.
  They are `media remove --file …` and `media restore`. Nothing is deleted.
- **Export all.** (Ctrl+E) writes every media file of the mod, with its folders, to `.editor/reference/media/`; it is
  `media export --to <folder>`.
- `media list` and `media check` print the list and the checks with the same words; `--shot` shows the dialog with
  `--media-add FILE` (and `--media-kind`, `--media-place`).


↑ ↓ and Tab move over the chips and results, ← → change a chip (in the results they move in the search field), Esc
(B) goes back. Cars and regions the mod is not edited on are not indexed yet.

**How the Browser's output is checked.** `studio::browser_tests` draws the models, sounds, strings, menus, fonts, animations, magazines, movies, speech and engine sound kinds at the six matrix sizes for the mouse, keys and pad (every part inside its slab, none over the viewer), reads the index against the world, checks that the command line prints the viewer's numbers, and checks that a missing game folder is said instead of listing nothing.

## Runs

Ctrl+5 (MAKE ▸ Runs, `ob://<mod id>/@runs`) is where a mod's recorded runs are read. It is the map editor's own
view, timeline and cameras (the same playback as the Simulate tab; there is no second player) with the list of the
mod's run files in the left panel and a Telemetry tab in the bottom dock. Both are open at any window size the view
leaves room for.

- The list. Every run file in the mod's editor folder (`.editor/runs/*.obrun`, never exported) is a row: its name,
  the race (or "free roam"), the seed, how it ended and how big it is. A simulation that ends (Simulate in the
  toolbar) is kept there by itself as `sim-<race>-seed<n>`; a run file put in that folder shows up too. Enter (A)
  opens the row in the view, paused at the start: scrub, play, step, change the speed and ride with a car as for any
  run, at any display rate. Under the row the cursor is on: Open, Compare, Replay check, Take over here, Race against it, Make a race, Rename and Delete (Enter, C, R, T, G, M, F2, Delete). Rename
  never replaces another run; each row's last line says "Re-simulates on any PC" (with "(mods)" after it when the run was recorded with gameplay mods) or "Ghost only" (no recorded inputs, or recorded before 0.11); the game re-simulates a run only with the same build, gameplay data and gameplay settings and shows it as a ghost otherwise (asset-format/runs.md, 3.9). Delete asks first (Enter deletes, Esc keeps). The pad's D-pad moves over the rows, A
  opens, X's menu has the rest.
- Telemetry. For the car chosen (the one followed, else the first racer): its speed over the run's time, and how
  far it is from the racing line, left of its way positive (the race's start, checkpoints and finish in the open
  mod; a circuit closes the loop), with a tick for each event of the car and a line at the time shown. A click or a
  drag on a graph moves the playback. The values are the run file's, frame by frame. A run recorded with the drive
  channels (Drive to record, below, or `--run-channels drive`) also has the car's gear, throttle, brake and steering
  input as graphs, and the gear in the readout; a channel the file does not carry is not drawn (an older run has
  none of them), and the lateral graph says so when the run's race is not in the open mod.
- AI view. For a racer of a run recorded with the AI channel (Drive to record has it on; `--run-channels ai`):
  under the graphs, two tracks over the run's time, the action it was running (drive the line, pass, block, avoid,
  recover, got hit, pursue, drag lane) and the goal it belonged to, each stretch in its own colour with its word, and the
  speed it aimed for over the speed it drove in the Speed graph. The racer is the one chosen for Telemetry. In the
  view, the AI marks tick box (shown for a run with the channel) puts a marker where the racer changed its action,
  with its word, up to the time shown, and a line from the car to the point of its path it aims at, with the action and
  the target speed; in the Map the same. A click or drag on a track moves the playback. A run recorded without the
  channel says so under the graphs; a car the AI does not drive (your own car in a recording, traffic) has no tracks.
  `runs ai` prints the same numbers.
- Performance. The Performance tab (after Telemetry) shows a test run's frame times and the game's profiler spans. Turn
  on Profile test runs under Drive to record (off every time Studio starts): the game then also writes its Chrome trace
  beside the run it keeps (`<run>.trace.json`: one `frame` span per frame drawn, and the spans of the loads and the
  rest, each with its thread). The tab gives the number of frames and their mean, median, 95th and 99th percentile and
  worst time, the frame times as a graph over the run (each column the longest frame of its stretch; frames over
  1.5 times the median in the warning colour, over 3 times in the error colour), the eight worst frames with the spans
  that ran in each, and Export for profiler. The trace is the game's own Chrome trace format (the JSON array of
  events, `ph` `X`); the file the game writes is never closed, which the format allows, and Export for profiler writes
  it whole next to the run (`<run>-profile.json`), which these open: Perfetto (ui.perfetto.dev), chrome://tracing in a
  Chromium-based browser, Speedscope (speedscope.app) and the Firefox Profiler (profiler.firefox.com). A run
  renamed or deleted takes its trace with it. Profiling reads the game's clock and changes nothing in the run.
  `runs perf` and `runs profile` do the same on the command line.
- Compare. Compare on a second run draws its racers as ghost outlines in the view (and arrows in the Map) on the
  same race clock, a row of its events under the timeline's track, its graphs in the Telemetry tab, and where it
  parts from the first: the first state hash that differs (the tick itself when both runs carry the hash of every
  tick, as a recording does; within the 60 ticks before it otherwise), or its car a metre from the first's at the
  same time. Compare again on the same row stops it.
- Difference. With a second run compared, the Difference tab (after Performance) says where the two part ways: the
  first tick where any record differs (the player's inputs, every car's position, rotation, speed, lap, checkpoint,
  place, wheels and drive channels, the events and what the AI cars did), its time, and each value that differs at it
  in a table (the run shown left, the second run right; at most 40 values, with a count of the rest). Go to it
  moves the timeline there. Two runs that match say so. The run file's state hash covers the whole world: when it
  differs at a tick where no record does (or before one does), the tab says the change is in a part of the world the
  run file does not record, and since when. Under it, two world state files (`ob.state`) can be compared: every field
  that differs, with its part of the world and path. `runs diff` and `runs diffstates` give the same on the command
  line.
- Drive to record. The button above the list (also Test ▸ Drive to record) starts the game on the race chosen in
  Races, or from the camera's spot when none is, in its window as Test race does, and the run you drive is kept
  as a run (`drive-<race>`, `-2`, `-3` when taken). The game writes the run file as you drive (one frame per
  update, whatever the display rate, with the drive channels, the state hash of every tick and the inputs, so it
  can be replayed), so it can be
  opened in the list while the game still runs; it ends when the race does, when the game window is closed, or
  when Studio starts the run over (an edit that reaches the game does that: the recording stops where it was and
  keeps what it has). Recording reads the game and never changes it: the run is the same with it on or off. A
  test that is already open stays as it is; close its window first. A command line has no game window, so there
  is no `runs` command for it (`game … --record <file>` is the game's own flag, docs/modding/asset-format/runs.md).

- Problem marks. While you drive a recorded run (Drive to record, Take over here), F6 (on a pad: both sticks pressed together, L3 + R3) drops a problem mark into the
  run at that tick ("PROBLEM MARKED" on the HUD line for 3 s); nothing outside a recorded test run. Under the
  cursor row its marks are listed, each with where your car was ("is here": the time and the spot) and a "Should
  be here" note you type afterwards (click or Enter on it, type, Enter keeps it, Esc leaves it; an empty note
  removes it); Go to moves the shown run's timeline to the mark. The notes are kept beside the run
  (`<run>.notes.json`, renamed and deleted with it). `runs show` lists the marks with their notes, and `runs note
  --run <name> --tick <n> --text <what>` writes one.
- Replay check. The button under the row (R; X's menu on the pad) replays the run from its own inputs in the game,
  headless, at 30, 60, 120 and 200 frames a second, and compares each replay's state hash with the run's tick for
  tick (docs/modding/asset-format/runs.md, 3.9). The row then says "passes the replay check", or at which rate and
  from which tick (and time) it first differs, or that a replay stopped early; while it runs the row says which rate
  it is at. The check takes the mod as it is now (its run copy, unsaved changes included): an edit since the run
  was recorded can make it differ. A run recorded before runs carried their inputs (or a simulation) cannot be
  replayed and says so. The verdict is kept beside the run for the run as it is. `runs replay --run <name>`
  does the same on the command line.
- Take over here. The button under the row (T; X's menu on the pad) starts the game at the point of the shown
  run's timeline: the game replays the run's ticks up to there before its window opens, so the cars, the traffic
  and the clock are exactly as they were at that tick, and from there you drive. The drive is recorded as a new
  run (`takeover-<run>`), whose ticks before the point are the run's own. Open the run in the view and move its
  timeline first; a run without inputs is refused. The game's own flags are `game … --replay <file> --take-over
  <tick>`.

- Race against it. The button under the row (G; X's menu on the pad) starts the game on the run's own race (a
  free-roam run from the spot Drive here takes) with the run as a ghost: its player's car, see-through, where it was
  at each tick of the race clock, at any display rate. The ghost has no contact with any car and changes nothing in
  the race: the race's state hash is the same with it and without it. The ghost is offered only for a run that
  passes the replay check (the button is greyed until then, and says why); a run that is not complete (a file cut
  off, a tick or a channel missing) or of a race the mod does not have is refused here with every reason, as `runs
  check` gives them. A test that is already open stays as it is; close its window first. On the command line
  `runs check` says whether a run is complete and can be raced against; the game's own flag is
  `game … --ghost <file>` (docs/modding/map-editor.md).

- Make a race. The button under the row (M; X's menu on the pad) turns the line the run drove into a race of the
  open mod, as one step (Ctrl+Z takes it back) that opens in Races: the start where the run began, the finish where it
  ended (a run that came back to its start is a circuit that runs on from it, with the run's laps), and checkpoints
  along the line at the road's junctions the line passes (at least 50 m apart, one at least every 400 m), in the
  direction the run went. A run of a race takes that race's track and side; a free-roam run has no track, so the
  command line's `--track` names one. It is an ordinary race: move, add or delete its points in Races as for any
  other. With the game's road at hand the race is checked to build on it and to follow the line (a driven point
  more than 25 m from its route is refused, "not on this track's road"); without the road (the game's files not
  found) the checkpoints are every 200 m. A run that is not complete, is shorter than 100 m, or whose line the
  base track's road does not carry is refused with the reason. `runs race` does the same on the command line, and
  takes `--every <m>` for a checkpoint every so many metres instead of at junctions.
- Send telemetry. The tick box and port under Drive to record (off every time Studio starts; port 9000 first) make
  the game of the next test run send, each 60 Hz tick, one JSON line over UDP to that port on this computer, so a
  dashboard, a logger or a script can read the drive live: `tick`, `time`, `x`, `y`, `z`, `speed`, `lap`,
  `checkpoint`, `place`, `gear`, `rpm`, `throttle`, `brake`, `handbrake`, `steer`, `nitrous` and `hash` (the state
  hash after the tick, as the run file's `H` line has it), rounded as the run file rounds them
  (docs/modding/asset-format/runs.md, 3.6). Nothing leaves the computer: the game takes only 127.0.0.0/8, `::1` and
  `localhost` and refuses any other address. The game's own flag is `game … --telemetry <port>`; telemetry
  reads the run and changes nothing in it (the state hash is the same with and without it, at any display rate).

Runs only reads the files (and keeps, renames or deletes them, with their notes), and makes a race of a line.

**How Runs' output is checked.** `studio::runs_tests` draws the page at the six matrix sizes for the mouse, keys and pad, opens and compares runs in the editor's playback, checks that a run that is cut off or has not passed the replay check is refused as a ghost and one that passes starts the game with it, that Replay check and Take over here ask the game for the run, that a problem mark's note is kept, checks the telemetry against the run file, makes a race from a run's line in one undo step (its checkpoints and route follow the line, a run that is too short or off the road is refused), and keeps the list honest after a rename or delete; a run recorded in the game is the same with recording on or off (the frame-rate and parity checks), a recorded drive replays from its inputs with every state hash at 30, 60, 120 and 200 fps, and taking over at a tick starts at that tick's state (`enh::sim_stream` tests). The AI tracks and marks, the target-speed line and the Performance tab are drawn with the page at the same sizes; a run without the AI channel or without a trace says so.

## The game link

Studio's test game (`game --studio-link <mod folder>/.editor/link`; the protocol and the status words are in the map
editor's [test window section](map-editor.md#testing-a-race)) takes in everything a mod holds while it runs. The
rule: an edit goes into the running world in place where the game can do that without changing play; where it cannot,
the run starts over behind the loading screen and the status bar says why ("Game: reloaded: the race under test
changed"). Nothing happens without the link: a game started without the flag never looks at the folder.

| What the mod holds | When it changes in a linked run | Status bar |
|---|---|---|
| Props (moved, deleted, added) | Applied live: the world's placements are derived again from original and mod; the renderer, the knock-over props and the lamps' emitters follow. An added or removed prop makes the world renderer again (no load). | "Game: applied live" |
| Collision (removed faces, drawn walls and ground) | Applied live, by the writer a load uses. | "Game: applied live" |
| Roads and lanes | Reload: the cars' ways and the GPS are made at the start. | "Game: reloaded: the roads changed" |
| Races: a race that is not the run's own, or any race in a free-roam run | Applied live: the other races are not part of the world. | "Game: applied live" |
| Races: the run's own race (start, route, grid) | Reload: the run starts over with the edited race. | "Game: reloaded: the race under test changed" |
| Textures (`looks.toml`, `textures/world`, `textures/car`) | Applied live by the pack watcher a Studio test run always has (`--looks-live`): a new, changed or removed file shows within a second, no reload ([limits](pack-hot-reload.md#limits-open)). | none (the pictures change) |
| The test car and clock (Race ▸ Test car and clock…) | Reload: the car and the world clock are made at the start. | "Game: reloaded: the car or clock changed" |
| A new aim (Test race, Drive here, F5) | Reload with the new race or spot. | "Game: reloaded: a new start was asked" |
| Mod name, author, description | Nothing to do: they are not part of play. | "Game: nothing changed in the world" |
| Packs of the player (texture packs, the HUD mod) | Not part of the mod. With Reload Packs When Changed on they apply live ([Reload Packs When Changed](pack-hot-reload.md)); with it off they are read when the world or the car loads. | none |
| Sounds | A mod cannot hold them yet (their asset layers are not built, see the [asset format](asset-format/README.md)), so there is nothing to reload. | none |
| Cars, parts and presets (`records/car.toml`, `part.toml`, `preset.toml`) | Applied live: the test run counts the mod's own `records/*.toml` as its strongest pack from the start, and when one of them changes (a Data cell, the Dyno, an outside editor) the game reads the overlays again within about a second. The car list, the car records, the preset rides and the shops' performance packages follow, and the car being driven takes its new values at the next tick: it stays where it is, with its speed. Cars made after the edit (traffic, rivals, the next start) are made from the new values. A file that does not read leaves the run as it was and the status bar says why. | "Game: applied live" |
| Menus, fonts and the HUD layout (`frontend/ui/packages/*.toml`, `frontend/ui/fonts/`, `text/<language>/fonts/`, `frontend/ui/hud-layout.toml`) | Applied live the same way: the packages and fonts are read again and the next frame draws them ([Menus and fonts](menus.md)). | "Game: applied live" |
| Engine tables (the mod's `tables/*.toml`) | Applied live the same way: the tables are read again and put in use; what reads a table at each tick has the new values at the next one, what copied a table when the run was made keeps its copy until the run starts again. | "Game: applied live" |

A change the game cannot take (a file that does not read, a car it does not have) leaves the run as it was and the
status bar says why.

**When the game stops.** A linked test game that ends with an error (a panic, a native crash, a start it could not
finish: its exit status is not success) gets a notice window in Studio: the crash message, the last lines of the
game's log (the call stack left out) and two buttons, **Open log** (the game's log file, in the system's program for
text) and **Save support file** (runs `game --support-file <mod>/.editor` and says the file's path in the status bar;
the same file as [troubleshooting](../troubleshooting.md#making-the-support-file), given up after a minute). The status
bar says "The game stopped: <message>". A linked run writes a game log like a plain run (the newest five are kept
with the player's). Studio reads the log only after the process has ended, so a game that dies never holds the link:
the test closes at once and the notice follows. A game that was closed normally (exit code 0) shows no notice, and
the notice goes when the next test starts. The developer harness's `NFSU2_LINK_PANIC=<turns>` makes a linked game
panic on purpose at that turn of its loop; the editor's `a_crashed_test_game_reports_its_message_and_last_log_lines`,
`a_game_that_closed_normally_leaves_no_notice` and `the_support_file_job_reads_the_path_and_gives_up_at_the_limit`
check the notice with stand-in games.

**Changes made outside Studio.** Studio looks at the mod's files about once a second while the mod is open (a poll, no
extra process), so a program that writes them is noticed whether Studio has focus or not: another editor writing
`map.obmap` or `looks.toml`, a paint program saving `textures/world/<HASH>.png`, `git checkout` or a sync. Each file
that changed becomes one step of the mod's history, "Outside change: map.obmap", which the status bar shows and Undo
takes back; a change to the same item that Studio has not saved yet keeps the file's version and Undo brings yours
back. A texture file taken in this way is kept by its content and named in `looks.toml`; one that Studio did not know
counts as made from the game's pixels (so Studio warns before you share it); a half-written or broken picture is left
until it changes again, and a removed file removes its entry. The step reaches the running game like any other: the map
goes over the link, the texture files are seen by the pack watcher. Undo writes the earlier texture back. A mod open in
another program of Studio is read-only here and follows that program's steps.

**Values.** The link carries the mod's car, part, preset and engine table files as files: Studio looks at `records/` and
`tables/` of the open mod a few times a second while a test runs and, when one differs from what the game was last
given, sends the same apply an edit of the map sends; the game reads the files itself, so an edit made outside Studio
reaches it too. This is only so in a linked run (`--studio-link`); every other run reads the packs that are mounted, as
before. Not covered: the career's car and part name lists and cars already driving in the world keep the values they
were made with until they are made again.

**How the link is checked.** `live_apply` (a linked headless run: a car value edited in `records/car.toml` reaches the
running car, which stays where it is, matches a fresh read, and is the original's again when the file goes; a file that
does not read changes nothing; `car::record::tests` for the overlay cache; the editor's
`a_value_file_written_while_testing_goes_to_the_game_as_an_apply`; an edit applied in place is the fresh load of the
edited mod; the races apply in place or start the run over with the reason; after a start over the run is the fresh
start's at 30, 60, 120 and 200 fps), `history::tests` and `looks::tests` (each outside file one step, undone alone) and
the editor's `an_outside_write_is_an_undoable_step` and `an_outside_texture_file_is_an_undoable_step`.

## Data

Ctrl+G (or `ob://<mod id>/@data`) opens the Data page over World; Esc goes back. It shows one kind of record at a
time as a table: **Props** (the props the mod moves, hides or adds) or **Races**. The columns are the kind's
schema (`ob_studio::data`: the same fields the file check and the inspector use); the rows are the Changes rows, so
each cell carries the same mark (ring: the original game's, lime dot: yours, pink diamond: another mod's) and a
value of yours shows "was" and the original beside it. A mod's value is an overlay on the original's: the table
holds only what the mod gives.

**Cars.** The game's car records are a third kind (**Cars**, the kind `car`): a row per car type, a column per field of its record. A value you change is saved in the mod's own `records/car.toml` ([asset-format/records.md](asset-format/records.md)); the game applies it over the record when it loads, packs in their load order, and a field you do not change keeps the original's bytes. A value outside what the record's layout allows is refused with the range; a value beyond what any original car has is accepted in the table with a note (the [Dyno](#dyno) holds values to that range unless you turn it off). Two more kinds of the game's own records work the same way: **Parts** (the kind `part`: the performance packages the shops sell, a row per package such as `engine-2`, its parts' prices and gains; `records/part.toml`) and **Preset cars** (the kind `preset`: the named cars races and the front end start from, their performance level and the part in each slot; `records/preset.toml`). The tabs read the game folder Studio knows; with none set, an edit says so. The command line has the same (`data show --kind car|part|preset`, [studio-cli.md](studio-cli.md)).

**World.** The **World** tab has free roam's own records, with a second row of tabs: **Places** (the kind `place`: where each shop, the garage, the car lots and the race starts stand; `records/place.toml`) and **Districts** (the kind `district`: each neighbourhood's name and corners; `records/district.toml`). They are the values World's Places and Districts layers edit ([map-editor.md](map-editor.md#districts)), and the Changes page lists them, a district's outline as one value.

**Strings.** The game's own texts are the sixth kind (**Strings**, the kind `strings`): a row per string of the language the game is set to, with its label (`IND_GRAPHICS_BODY`, read-only) and its Text. A text you change is saved in the mod's own `text/<language>/strings.toml` ([asset-format/text.md](asset-format/text.md) §3.2): the game puts it over the string of that hash when it loads, packs in their load order, and a string you do not change is the game's own text. A cell says as the others do whether the text is the original's, yours or another mod's, and shows the original beside yours. Enter edits the text; a text equal to the original's takes your entry away again; an empty text blanks the string. Each edit is one undo step ("English IND_ALPHA"), Ctrl+Z takes it back, and a text with a NUL or over 4,096 bytes is refused. The Export table and Import table buttons of this kind write and read the translators' tables, not the grid's CSV: both `strings-<language>.csv` and `strings-<language>.po` in `.editor/reference/` of the mod, every string with the original's text beside yours; Import brings back the newer of the two, one undo step ("Import table Strings (12)"). A string with no text in the table is untranslated and left out; a PO entry marked fuzzy too. **Add language** and **Add string** (buttons beside the table buttons, Ctrl+Shift+L and Ctrl+Shift+N, Edit menu, and X's menu on the pad) open a dialog made like New mod: Tab or the arrows (D-pad) move between its controls, Enter (A) takes the focused one, Esc (B) cancels. Add language asks for a name (letters, digits and `_`, starting with a letter; a language the game has, or the mod has added, is refused with the reason) and writes `text/<name>/language.toml` as one step ("Add language Klingon"), the same file and the same checks as `strings addlanguage`; the language starts on the English strings. Add string asks for a label (or a `0x` hash) and, for the language chosen in the row of languages (← → on the row, or a click), the text; every language with a text typed is written, all together, as one step ("Add string MY_LABEL"). A string the game does not have needs its label, as on the command line (`data set --kind strings --row strings:MY_LABEL`). Ctrl+Z takes either step back. [translations.md](translations.md) has the workflow.

- **Sort.** Click a header, or ↑ to the header, ← → to a column and Enter (A): up, then down, then off.
- **Search** narrows the rows to those with the words in any cell.
- **Edit.** ↑ ↓ ← → (the D-pad) move between cells. Enter (A) or a double click edits a cell, Enter keeps it, Esc (B) leaves
  it; a click on another cell keeps what was typed first. A number is edited as it is shown (six digits), and one that was not
  touched keeps its exact value. A
  yes / no cell flips at once. Each edit is one undo step of the mod's history, named as the editor names it
  ("Laps 4"), and Ctrl+Z takes it back; the same op runs from the editor, the command line and agents. A value the
  format refuses leaves the mod as it was, says why in the error colour and stays in the open cell.
- **Select.** Shift+↑ ↓ ← → (or Shift and a click) grows the selection from the focused cell, Ctrl+A selects every shown
  cell, Esc ends it. On the pad, View starts and ends selecting: the D-pad then grows the selection.
- **Fill.** With several cells selected, Enter (A) edits the focused one and Enter keeps the value in every selected
  cell, as one undo step ("Fill 4 cells"). A cell that cannot be written (a read-only column, another mod's row)
  or a value it refuses leaves the whole fill undone and says which cell and why.
- **Copy and paste.** Ctrl+C puts the selection on the clipboard as tab-separated text. Ctrl+V pastes tab-separated
  or comma-separated text: one value goes into every selected cell, a block starts at the focused cell and has to fit
  the table. Every cell is checked by the same rules as a single edit, a block is all or none, and it is one undo
  step ("Paste 6 cells").
- **Table file.** Export table (Ctrl+E) writes the shown table as CSV to `.editor/reference/<kind>.csv` in the mod's
  folder (never the game's folder): a `row` column with each row's key, then the columns by field name. Edit the file
  in a spreadsheet and Import table (Ctrl+I) brings it back: only the cells that differ become edits, each checked as a
  single edit is, all as one undo step ("Import table 3 cells"). A file that changes nothing changes nothing. The
  command line takes any path: `data export --to`, `data import --from`.
- **Long tables.** Only the rows in view are drawn, so tables of tens of thousands of rows scroll smoothly; the wheel,
  the arrows and the scroll bar at the right move through them.
- **In Changes** on the focused row opens that row's entry on the Changes page.

Races can be edited at any time (Name, Race type, Base track, Laps, Backward); a race's checkpoints are shown by
their count and a prop's Object is shown only: those columns cannot be written here yet. A prop's Position, Heading
and Hidden are edited while World has the mod open (they need the city loaded); without it the page says so.

**How Data's output is checked.** `studio::data_tests` draws the Props, Races and Strings tables, and the Add language and Add string dialogs, at the six matrix sizes for the mouse, keys and pad, and each edit, added language and added string is checked in the mod's file and as one undo step.

### Dyno

On **Cars**, the **Dyno** button (or Enter, A on a car's name: ← from the first value, or a click on it) shows one car's engine and gearbox as curves; **Table** (or Esc, B) goes back. It edits the same values as the table, so every change is one undo step of the mod's history and shows in the table.

- **The chart.** Torque (lime, N m, left scale) and power (blue, hp, right scale) over rpm, from idle to maximum rpm. The original car's curves are the grey base line behind yours. The game reads the nine torque points as a line through nine evenly spaced values, and the chart draws them the same way. The orange line is the redline; the game shifts up 100 rpm under it (the top gear at maximum rpm + 500), and the chart says where.
- **Change a value.** Drag a torque point up or down, or the redline sideways: the curve follows while you drag, and letting go is one step. Or use the list at the right, which has every value (torque points, idle, redline and maximum rpm, the gears' ratios, the final drives) with "was" beside a changed one, and for each gear its shift rpm and speed in mph. ↑ ↓ (D-pad) change the focused value by one step (torque 1 N m, rpm 50, ratios 0.01); Shift (View on the pad) makes it ten steps. ← → (D-pad) move to the next value, and past the last one to the next car; Page Up and Page Down (or ◀ ▶) change the car. Enter (A, or a double click) types a value over the focused one in the unit shown.
- **Limits.** By default every value stays inside the range the game's own cars use: for each field, the smallest and largest value any original car record has. The shaded band behind the curve is that range at each torque point. A drag stops at its edge, a key step says "Already at the limit", and a typed value outside it is refused with the range. **Beyond the original's limits** (the box under the chart) is a separate choice for this mod, kept in `records/car.toml` as `beyond_limits = true`, and it is one undo step too. While it is on, the page says so in orange and values may go past every original car, up to ten times the largest of the game's own and never below zero. A mod that has values beyond the range without the choice is shown with "beyond" marks in `dyno show` and in the Dyno list (orange).
- **Test drive** starts the game on this mod (the same target as F5) so the change can be driven at once.

The command line has the same page: `dyno show` (the curves, shift points, speeds and each value's range), `dyno set` and `dyno beyond` ([studio-cli.md](studio-cli.md)).

**How Dyno is checked.** `studio::dyno::tests` draws it at the six matrix sizes for the mouse, keys and pad, checks the keys, the range and the opt-in, and (with the game's files) the edits in the mod's history; `ob_studio::dyno` tests the curve and the shift points against the game's own functions (`Curve::at`, `shift_points`).

## Agents

Ctrl+J (or `ob://<mod id>/@agents`; the Mod page's Agents row, Go ▸ Agents, Home's list of places and Find) opens
the Agents page for the open mod. It is the window's side of the MCP server (`overbright-studio-cli mcp`,
[Studio command-line tool](studio-cli.md#mcp-server)), which lets an AI agent work with Studio's commands.

- **Agents may**: Read only (the default), Suggest edits or Edit directly. Enter or ← → changes it. It sets the
  command shown below and, once changed, the most a connected agent may do right now: a server never goes above
  the mode it was started with, and this row can lower it while it runs.
- **Connect an agent**: the exact command to paste into your agent client's list of MCP servers, and **Copy
  command** / **Copy as JSON** (the entry for a client's `mcpServers`). The page says plainly that an agent on your
  computer has your rights: Studio limits what the agent's tools do in this mod (never outside it, never the game's
  folder), not what the agent can do another way.
- **Stop agents**: every call of a connected agent is refused until **Let agents work again**.
- **Suggestions**: in Suggest edits an agent's edit is checked and kept here instead of made. Each shows what it
  changes and has **Accept** and **Reject** (← → choose, Enter does it, or click). Accept makes the same edit as one
  step of the history, authored by the agent (Ctrl+Z takes it back); an edit the mod has moved away from is refused
  with the reason and stays until rejected.
- **This session**: what the latest connected agent did: each tool call with its result and, for an edit, the
  history step it made, and your decisions on its suggestions. The page reads the mod's `.editor/` folder every second. A call or decision that made a
  step is a row of its own (↑ ↓): **Enter** (the pad's A, or a click) shows what that step changed, on the Changes
  page at the step (`ob://<mod id>/@changes?step=N`), where each item has its Show in World or Races. That is the
  highlight of what an agent just changed. Reads make no step and are not rows.

The command line has the same: `agents show`, `agents stop`, `agents resume`, `agents mode`, `suggestions accept`
and `suggestions reject`.

**Agents as a dock tab.** The same page is the **Agents** tab of the right dock in World, Races and Runs and of the
bottom dock (the fourth tab, after Problems, Log and Jobs): it can sit where it is least in the way, beside the
view you are editing, without leaving it. Enter on the tab goes into its rows (↑ ↓, ← →, Enter as on the page; Esc or
B comes back to the tabs); a click in it puts the keys there. It shows the same data as the page and as
`agents show`.

**How the Agents page's output is checked.** `studio::agents_tests` draws it at the matrix sizes for the mouse,
keys and pad, and makes a suggestion's accept, a reject, Stop, the mode and a call's Show as the page does.

## Conflicts

Ctrl+M (or `ob://<mod id>/@conflicts`; the Go menu, and the Mod page's Version control row says when conflicts wait) lists what a git merge
of the mod's files could not decide ([Per-field merge](studio-cli.md#per-field-merge)). The merge settles every item
and field only one side changed; where both sides changed the same field it keeps this side's value in the file (so
the file always reads, with no conflict marker inside it) and writes a conflict entry. Each entry shows the document
and field, the base, ours and theirs values, and three buttons (← → choose, Enter does it, or click):

- **Keep ours**: the file stays as it is; the decision is a step of the history, and the entry goes.
- **Take theirs**: the field gets the other side's value, as one step.
- **Edit**: a text field opens with ours; type the value (JSON, as shown), Enter makes it one step, Esc leaves it.

Every decision is one step (Ctrl+Z takes it back); when the list is empty, `git add` the files and finish the merge.
The command line has the same: `vcs conflicts` and `vcs resolve`. The page reads the mod's `.editor/` folder every
second.

**How the Conflicts page's output is checked.** `studio::lists_tests` draws it at the matrix sizes for the mouse,
keys and pad and decides conflicts by key, pad and typed value; `crates/ob-studio/tests/vcs.rs` makes the conflicts
with real git repositories.

## Extensions

Ctrl+H (or `ob://<mod id>/@extensions`; the Go menu) installs and keeps
extensions: content others make for Studio as a folder or `.zip` with an `extension.toml`
([Extensions](studio-cli.md#extensions) says what a manifest declares). Extensions are the same for every mod.

- **Install from**: type the folder or `.zip`, Enter keeps it. **Show what it adds** (Enter) is the install dialog:
  it lists, before anything is copied, what the extension adds (external tools with their command lines, forms,
  templates, check rules, MCP tools), exactly what its commands may read and write (the open mod's folder, the game's
  folder read only, its own folder, a folder you choose when you start one; never your saves, never the game's
  folder for writing), and how many files it copies. **Install** copies them; **Cancel** (or Esc) leaves nothing
  behind. Nothing runs when it is installed; no code of an extension runs inside Studio, and a command starts only
  when you start it.
- **Installed**: each extension with its version, what it adds and On or Off. **Turn off** (Enter) makes the loaders
  skip it (its files stay), **Turn on** brings it back, **Remove** (← then Enter, Enter again to confirm) deletes it.

The command line has the same: `ext show`, `ext install`, `ext list`, `ext on`, `ext off` and `ext remove`.

**How the Extensions page's output is checked.** `studio::lists_tests` draws it at the matrix sizes and installs, turns
off and removes by key; `crates/ob-studio/tests/extensions.rs` checks the list, that nothing runs at install, the
refusals and the access rules.
## Saves

Ctrl+F (or `ob://<mod id>/@saves`; the Go menu) opens a profile of the game as a **working copy** and shows it: career
progress, money, cars with their parts and vinyls, unlocks, statistics and settings. It is built from the same rows and
chips as Conflicts and Extensions, so keys, pad and scrolling are the same.

- **The profile is never changed.** The game's profiles are only read. **Make a copy** puts one in Studio's own folder
  (`studio-saves`); every edit is written into that copy, never into a profile the game uses. Putting a copy back as a
  profile is the launcher's Saves page (import and restore).
- **Show**: Career (stage, money, races entered, what is completed), Cars (each car with its type, parts, paint and
  vinyl layers; the career slots' lock and money spent; the parts picker and Set a part), Unlocks (the eight stage records' completed
  flag with their wins, the visit table, cash pickups, World Map groups, messages), Compare (against the profile or the last backup), Statistics (driving time, each
  record's reputation and outruns, the record book) and Settings (difficulty, autosave, save prompts, volumes).
- **Draft, Apply, Discard.** An edit (Enter types a new value; on and off fields switch with Enter) is a draft: the
  row shows the new value beside the old one, and the Draft row lists every change as before and after. **Apply**
  writes the draft into the copy after keeping the copy's earlier bytes as a backup (`backups/0001-NAME`, `0002-NAME` ...)
  and reading the written copy back; **Discard** drops it; **Undo the last apply** (the Last apply row) puts the
  copy back. Esc with a draft asks once, Esc again closes the copy and drops the draft.
- **Career warnings.** When a draft could break the career (a jump ahead over stages that are not completed, a stage
  taken back, a completed stage reopened while the career is past it, every career slot locked, a car swap that clears
  what the old car owned, or anything the check on open would newly flag) the lines appear under the draft in red; the
  first **Apply** writes nothing and says so, the second writes, and Undo brings the copy back. `saves set` prints the
  same lines as warnings.
- **Names.** Cars shows each car as the game names it (make and model from the language table, "Peugeot 206"), its
  paint, vinyls and parts by the game's part names under each slot's name ("Hood: COBRA"). **Parts shown** picks
  what is listed: **Changed from stock** (the default; the rest counted), **All parts**, or **Raw values** (the
  record's slot values as hashes). Without the game folder only the raw values can be shown.
- **Parts.** On Cars each car has a **Part slot** row (Previous, Next: the slots the car can change, with the part it
  has) and a **Part** row (Previous, Next through that slot's parts, with the level and whether it is fitted or owned;
  **Fit** puts it on the car, **Owned on or off** marks it bought, career cars only), so keys and pad pick parts
  without typing; **Set a part** takes `slot=part` typed (a name such as `0x09=COBRA` or a hash). Only parts the game's
  own reader finds for that car in that slot are taken, from the game's part tables; without the game folder parts
  are shown but not written. Owning a part sets the bit the game sets when it is bought; parts that share the bit are
  owned together, as in the game, and the Draft row says so.
- **Change the car.** On Cars each career slot with a car has a **Change the car** row (Previous, Next through the
  game's stock cars the car lot can offer, **Change the car** puts one in the draft). Applying it does what the car
  lot's trade-in does: the slot's car record is rebuilt as the stock car of the new type (the game's own builder, so every
  part slot holds its stock part, the paint and vinyl colours are the stock ones and the dyno settings are 100), and the
  slot's owned parts, performance bits, brand list and money spent are cleared. The car's parts are edited after the
  apply, against the new car; the career's unlock state is not asked (every stock car is offered). On the command line:
  `saves cars` lists the cars and `saves set --field slot.1.car --value 240SX`.
- **Experimental.** Money, the stage, a stage record's completed flag, a career slot's locked flag, a slot's car, a car's parts and
  its owned parts were traced in the original and loaded there from an edited copy; they carry no label. The other fields are written where the file keeps them, but what the game does
  with an unusual value is not traced: their rows and their lines in the summary say **Experimental**. They change the
  copy only. Values outside what the game's own saves hold (money over 999,999,999, a stage past 6, a volume over 1) are
  refused.
- **Check on open.** Opening a copy runs the game reader's own checks (size, magic, header checksum, block type; a
  wrong section checksum is only noted, the game loads it) and lists what looks odd (a stage past the career's end,
  more stages completed than reached, a car slot with no car type, a difficulty that is not Easy, Normal or Hard).
- **Read only, and why.** Each part ends with the fields Studio shows but does not write, each with its reason: the
  visit table and the event states, the stage records' wins and covers, the brand lists, paint ownership, the fitted
  performance parts and so on. The reasons are the ones in docs/formats/saves-options.md ("Known fields", sections 3
  and 5 to 7): **not traced yet** (what the game does with a written value was not seen), **the game's own record**
  (it only says what happened), **padding** or **nothing to write**. `saves fields` lists them, and `saves set` of
  such a field says why it refuses.
- Car names need the game folder; without it a car shows its type hash.
- **Compare** (the last part): the copy against **the profile** it came from (what a session of play changed: make a copy
  before, play, compare), against **the last backup** (what the last apply changed) or against **another profile or
  copy** (a second row steps through every other working copy and every profile of the game; `saves compare --name A
  --with B` takes `profile:NAME`, `copy:NAME` or a bare name, the copy first). It lists each field that
  differs as before and after, cars that hold another car, and how many bytes differ in all; bytes the editor has no
  field for (the visit table, messages, controls) are counted and said to be only that.
- **Manager.** In the list, a copy has Open, **Duplicate**, **Rename**, **Export** and **Remove** (Enter again).
  Duplicate and Rename write the new name into the folder, the file and the profile's own name together. **Export**
  writes the copy as `<folder>/<NAME>/<NAME>` into a folder you type, for a test run to use as its profile folder; it
  refuses the game's own profile folder. **Profile sets** keep all the copies together under a name (Keep the copies
  as a set), to test a mod against the same profiles again: **Bring back** makes the set's profiles the copies again
  (what each had is kept as a backup), **Export** writes the set into a folder, **Remove** deletes it. Studio never
  writes into the game's profile folder; putting a profile there, restoring the game's own backups, importing and
  exporting zips stay on the launcher's Saves page.

The command line has the same: `saves list`, `saves show`, `saves copy`, `saves set` (shows the change, writes it into
the copy with `--yes`), `saves undo`, `saves fields`, `saves compare`, `saves duplicate`, `saves rename`, `saves remove`,
`saves restore`, `saves export`, `saves sets` and `saves parts` (a car's slots and parts with the owned bit each sets) and `saves cars` (the cars a slot can take);
`saves fields` lists which fields are verified.

**How the Saves page's output is checked.** `ob_studio::saves` tests read a made-up profile into its parts, build
drafts, apply them with a backup, undo, refuse values and a copy folder inside the game's profile folder, and compare
the whole profile folder byte for byte before and after; `studio::saves_tests` makes a copy from the page by key, edits,
applies and undoes, checks the Experimental labels and draws the page at the matrix sizes with the mouse, the keys and
the pad; with the game files it picks, fits and owns a part with the keys and the pad, draws the picker at the matrix
sizes and refuses a part the game would not find. Every profile in them is made up; `ob_studio`'s `saves_load` test
loads an edited copy of a save the original wrote (private test set).

## Live

Ctrl+. (or `ob://<mod id>/@live`, `--workspace live`; the Go menu; the RUN entry of the rail) is the page for a server
you run: who is on it, what its rooms are doing and what was done about problems. It is a wide page like Data and the
Career board, and like Saves it works with or without an open mod. (Ctrl+I is taken by Import in Data and Browser.)
Nothing connects until you choose a server.

- **No connection**: what Live is and the three ways in. *This machine*: the server's own admin socket, no port and no
  password (Connect uses the socket of `ob-server` under your user, `$XDG_RUNTIME_DIR/ob-server-27020/admin.sock`, else
  that of the one server there on another port, else the service's `/run/ob-server/admin.sock`, as `ob-server admin` does;
  with none, or with several, it says which places it looked at; a server in a container or with another socket path is added with **Add a
  server…**, whose *Socket* field takes that path, for example `~/ob-server-data/admin/admin.sock` written out in full). *Through SSH*: Studio starts `ssh -N -L` itself; your ssh agent and keys
  sign you in and Studio keeps no password (the dialog's *Where to ssh* is `user@host` or a Host of your ssh config; *Server's
  socket* is the socket's path on that machine, empty for `/run/ob-server/admin.sock`; a host key ssh does not know yet fails
  with ssh's own words, so connect once with `ssh user@host` first). Adding a server does not connect: press its Connect. *With an operator key*: over the game's own port, for a moderator without an
  account on the server (the address, the server's pin, which is the `admin pin:` line of `ob-server --check-config` and of the server's start log (dashes allowed), and the key
  file; the server must have `admin-remote` on and the key's line in its keys file). Add a server… opens the dialog
  (a name and the way, with the keys on the name). **Make an operator key** writes a new key file in `~/.config/overbright/operator-keys/` (never
  over an old one), puts the line for the server's keys file on the clipboard and shows it on a line of its own; the Add dialog's key way
  then offers that file.
- **Your servers**: the list kept in `live-servers.toml` beside Studio's settings (names and ways, never a password or
  a key's bytes). Each shows its address or socket and has Connect (or Disconnect) and Remove (Enter twice); removing one
  does not touch the server. *This machine* has Disconnect too while it is the one in use.
- **The header**: the server's name with a lamp (lime connected, amber connecting or trying again, red stopped), how it
  is reached and the role you have there (watch, moderate or owner), and the Servers chip, which shows the list over
  the server (Esc comes back). A lost link is tried again after 1, 2, 4 … 15 seconds and the page says so. A
  server with another admin version, a refused operator key and a certificate other than the pinned one are not tried
  again (three failed sign-ins lock your whole address out for 10 minutes, for good keys too): the page says what to do,
  and Connect in the list tries again. When the server has locked your address out, nothing is sent until the lockout
  ends; the page counts it down and then connects by itself.
- **Old data**: until the first answer the tabs are empty. While the link is down, or when a connected server has not
  answered for 6 seconds, what it said last is drawn faint, the line under the header says what time it is from, and
  every chip that would send something is off. Times are UTC and say so. An action is answered when it is in the server's
  audit log on disk: on a busy disk the page says that it waits for this, and for how long.
- **Overview**: health tiles (players, rooms and games, the world, traffic, the hub's tick, warnings, each warning in
  words), the sessions with their players, state, mode and age, and the last five actions of the audit log with who
  did them and why. An action inside its undo window has an **Undo m:ss** chip that counts down; Enter takes it back.
- **Players**: a filterable list (name, key fingerprint or "no key", where, doing, the ping of the last seconds, flags, a chat lamp that
  turns amber while the player is muted). At a narrow window the columns Flags, Ping and Doing leave, in that order. The
  **Find** field sits beside the tabs (a row of its own in a narrow window) and narrows by name or fingerprint. The
  focused row shows its chips: **Kick**, **Mute** (**Unmute** while muted), **Ban** and **Case**; a player without a
  key has no Ban and no Case (a ban needs a key); a role that may only watch has only Case.
- **The action panel** opens under the row (not a dialog), built like Saves' Draft row: **Why** (Cheating, Abuse,
  Griefing, Spam, Name, Other), the **Reason**, which takes the sentence of the category you pick (Enter types your own; the
  category chips then leave it alone; nothing is picked for you, and Apply waits until you did), **For** (mute 10 min, 1 h, 1 day; ban 1 day, 7 days, 30 days, and Permanent
  for the owner role only), **Where** (Server, Chat, and Rankings when the server keeps a store) and **Apply** /
  **Cancel**. Apply waits (and says "A reason is needed") while the reason is under 3 letters. A
  kick also keeps a player's key out for 10 minutes; the panel says so, and that a player without a key can join again at once. The rows, the focus and
  an open panel belong to a player, not to a place in the list: they stay with that player while others join and leave.
  When the focused player leaves, the page says so and the focus goes to the tabs; a panel stays where it was, says that
  its player has left, and Apply stays on only for a ban or mute of a key. The panel stays open until
  the server has answered, so a refusal (the server's own words: a role's longest ban, a rate limit, a player who has
  left) is shown with the panel still there to change. After Apply the action is in **Just done** at the top of the
  list with its Undo chip while the server's undo window is open and nobody else has undone it (the player's row may be gone: a kick and a server ban remove the connection), and the status
  bar says "Undo: Banned for 7 days, Racer (…) (9:58)". Undo needs no reason of its own: it sends a fixed one. A
  recorded fixture takes no action.
- **Cases**: the cases, open first (name, fingerprint, reports, actions, last change). Enter opens one: its chat
  reports (when the server keeps them), what was done, a note field, and the chips Kick, Mute, Ban (the same panel),
  **Add note** and **Close case**. The Case chip of a player opens that player's case. A watcher reads and has no chips.
- **Audit**: the newest 50 lines of the log, filtered by player, moderator or action, each with its Undo chip while its
  window is open, and the chain row: "Checked to #N, time", or a red "Broken at #N" line. Only the owner role has the
  **Check the chain** chip; other roles see the last result the server holds. The Find text of each tab is its own.

Keys and pad: ↑ ↓ rows, ← → chips, Enter (pad A) takes, pad X opens the action panel on the focused row (on the chip chosen;
Kick when it is not an action), pad Y undoes the newest action still inside its window, LB / RB the tabs, Esc (pad B) closes the
panel, then goes back. Controls a role may not use are not shown (a moderator has no Permanent, a watcher no action chips).

The window never waits for the server: the session runs on a thread of its own and the page draws its newest answers.
`--live-fixture FILE` draws the page from a recorded set of answers (`ob-server admin record FILE` makes one) with no
server, `--live-servers FILE` uses that list of servers and `--live-view servers|add-local|add-ssh|add-key` shows the
list or the dialog; `--live-tab overview|players|cases|audit`, `--live-case N` and `--live-panel kick|mute|unmute|ban[:N]`
show a tab, an open case and an open panel (pictures and tests). The keys are the other pages': ↑ ↓ rows, ← → chips, Enter takes, Esc goes back.

## Automation

Ctrl+U (or `ob://<mod id>/@automation`; Go ▸ Automation, Home's list of places and Find) opens the Automation page for the open
mod: the tools, templates, forms and check rules its `studio/` folder and Studio's own folder declare, and the history's
steps as command lines. The files and what each may do are in [Studio automation](studio-automation.md); the page
runs the command line's own commands, so each button has a counterpart there.

- **Tools**: each tool with where it comes from, what it reads and what it may change. Enter shows its command line and
  the plain warning that a tool is a program that runs as you; a second Enter runs it (moving away takes the question
  back). A tool that returns a document makes one history step (Ctrl+Z takes it back); one that only shows its output
  lists it under **The last run**. A tool on a selection uses the **Selection** row, which you type (a prop's key
  `added:<id>`, or a race's id).
- **New from template**: the templates, built in, Studio's own and the mod's. Enter opens the form editor on the values
  a template asks for; **Make it** makes everything as one step.
- **Forms**: a form for races is listed once for each race of the mod; Enter opens the form editor on that race's own
  values and **Apply** changes it as one step. Any other form can be tried (its checks run on the values).
- **Form editor**: ↑ ↓ choose a field, ← → change a yes/no, a choice or a number, Enter types in a text or number and
  Enter again keeps it, Esc (B) goes back. A field that is not good says why next to it; the button does not make a
  step from values the form refuses.
- **Check rules**: the rules found, and **Run the rules**, which lists what they find on the page. The same findings are
  in the Problems list and `checks run`.
- **Script lines**: the last steps; Enter copies a step as its command line (the clipboard), → then Enter runs it again.
  **A command line** takes a line you paste (Enter, paste, Enter) and **Run the line** runs it as one step. A step the
  window made by changing a panel's value has no line, and the row says so.

Files that do not read are listed under their section with the reason. Everything reads the files again every few
seconds while the page is open. **How the output is checked.** `studio::automation_tests` draws the page at the matrix
sizes for the mouse, keys and pad, runs a tool only on the second Enter, and makes a template, a form and a pasted line
as one step each.

## The Mod page

Ctrl+0 (SHARE ▸ Mod, `ob://<mod id>/@mod`) shows the open mod as you share it:

- **Name, Author, Description.** Enter (A) opens the field, Enter keeps it as one step of the mod's history
  ("Mod details"; Ctrl+Z takes it back), Esc (B) leaves it unchanged. While World or Races has the mod open, the
  step goes through the map editor, the mod's one writer.
- **In your game**: on, or "Off · Turn on in the launcher". Studio never turns a mod on itself.
- **Files**: what a shared copy holds, with sizes; Enter folds the list open. Work files (`work/`) and the editor's
  files (`.editor/` and every other name starting with a dot) are never shared.
- **Clashes**: the values another mod in your game gives too, each with who wins (read-only). Enter opens
  Changes on its Clashes view.
- **Version control**: Enter (**Use version control**) writes a `.gitattributes` and a `.gitignore` into the mod's
  folder (`vcs init`) so the mod lives in git: text files pinned to line feeds, images and sounds binary, and
  `.editor/` and `work/` kept out, and the mod's documents on Studio's per-field merge driver, which it sets in the
  folder's git repository with `git config` when there is one (no other git command; `git init` is yours to run, then
  Use version control again). The row says where the folder stands (`vcs status`): not set up, needs its lines, files
  in place (run `git init` in the folder, or merge driver not set), or ready for git; with conflicts waiting from a
  merge it says how many (Ctrl+M decides them).
- **Agents**: Enter opens the Agents page.
- **Convert from** and **Convert**: type the folder or `.zip` of an older map mod or Overbright texture pack and
  Convert makes a mod pack (`.obpk`) in the `exports` folder, as `overbright-studio-cli modpack convert` does. It
  refuses the game's own folder, as the old mod and as where the pack goes. Textures made from the original game's
  pixels need a second Convert as the yes. What the pack format has no place for is listed in the note.
- **Import**: Enter opens the Import dialog (also File ▸ Import… and Ctrl+Shift+I, with a mod open): type the path
  of a file from another tool and the dialog says which importer reads it and lists its verdicts, a lamp and a
  sentence each as in the Problems tab (info, warning, error). Import is on while no verdict is an error; nothing is
  written before it, and nothing is ever written over a file the mod has. Tab and the arrows (the D-pad) move
  between File, Import and Cancel, Enter (A) takes the focused one, Esc (B) cancels; the Mod page then says what
  came in. The importers are the **car importer**, the **sound importer** and the **script importer** (below) and the
  stub importer (`.obstub` text files, copied to the mod's `imports` folder). The file may also be a folder.
  The command line has `import check` and `import run`.
- **Car importer** (Import dialog, "Read as Car folder"): type the path of a car folder of the community's tools
  (`<NAME>/` with `GEOMETRY.BIN` and `TEXTURES.BIN`, as NFS-CarToolkit writes it, [community-formats.md](community-formats.md)),
  or of its `GEOMETRY.BIN`. The verdicts say what it found: the car's name (the folder's, in the game's spelling),
  the models and how many carry the car's name, the textures, an optional `VINYLS.BIN` and `PARTS_ANIMATIONS.BIN`, the
  files that are not brought in, the car whose record it copies, other enabled packs that add a car of the same name
  (a warning: the car registry keeps one of the two) and that saves are not touched. Errors that keep Import off: a
  name of a car the game has, models that are not named `<NAME>_…`, files that do not read as the game's, a missing
  `TEXTURES.BIN` (an empty one is fine), a car the mod has already, a `cars/added.toml` that does not read. Import
  copies the files unchanged to `cars/<NAME>/` of the mod and lists the car in `cars/added.toml` (kept as it was, the
  new entry after it) as a copy of `PEUGOT`; a `car.toml` next to the files with `copy_of = "TAXI"` picks another
  car. The mod then adds the car as [add-on cars](add-on-cars.md) describes, the Cars workspace lists it, and its
  checks list names a car that another enabled pack adds too. If a copy fails midway, the files already written are
  taken away again. Database edits (endscripts) and sound files are read by the importers below, not by this one.
- **Sound importer** (Import dialog, "Read as Sound pack"): type the path of an engine sound pack of the community's
  Car Sound Tuner: the folder that holds `scripts/CarSoundData` and `SOUND/ENGINE` (or its `scripts` or
  `CarSoundData` folder, or a file in it; [community-formats.md](community-formats.md), [sound-packs.md](sound-packs.md)).
  The tables are read the way the game reads an install of the tuner, and each car type whose recording differs from
  the game's gets the pack's recording at the engine levels that differ: the recordings (`.gin`) go to
  `audio/engine/recordings/` of the mod and the choices to `audio/engine/assign.toml` ([Engine sounds](#engine-sounds)).
  The verdicts say what is taken (recordings, car types) and, as warnings, what is not and why: a mapping for a car the
  game has not, a recording that is not in the pack or does not read as a recording, a recording or an assignment the
  mod has already (nothing is written over it), a key the tuner does not read, and what a mod has no place for (the
  engine records' banks, volumes, rpm ranges and mix points, shift patterns, sweeteners, turbo and idle launch
  records, `.abk` banks). A pack recording with the name of one of the game's replaces it for every car that plays it
  (a warning). Import is off when nothing can be taken, or the game's car list is not available. The pack's folder
  is only read.
- **Script importer** (Import dialog, "Read as Script file"): type the path of an endscript (`.end` or `.endscript`)
  of the community's Binary or Binarius. The lines `update_collection`, `increase_collection` and
  `decrease_collection` of `CarTypeInfos` (file `GLOBAL\GLOBALB.BUN` or `.LZC`) that set a value of a car the game
  has become entries of the mod's `records/car.toml` overlay with the game's value as the guard, applied in script
  order; a value equal to the game's needs no entry. Only the fields in the importer's name table are taken (engine
  rpm, inertia and curves, mass, size, inertia, the tyre values, centre of gravity, SUV, skin and traffic caps), each
  matched to the record by its place and size. Every other line is listed as not taken, grouped by reason: a car the
  game has not, a record added or removed, text, textures, files, careers, parts, a field not in the name table, a
  line inside `checkbox`, `combobox` or `if`, a command that is not in the Endscript documentation. A value the mod's
  overlay sets already is kept (nothing is written over it). A value beyond what the game's own cars have is a
  warning, as in the Data page. Import is off when no line can be taken or the game's car records are not available.
- **Edit report**: Enter shows what the open mod changes compared with the game, in words (its props, races,
  textures, credits), as `modpack report` prints it. It is made from a scratch pack in the mod's `.editor` folder,
  removed after; nothing is shared or written elsewhere.
- **Ready to share**: the map checks pass (a mod with races needs the game's race tracks, from the game folder the
  launcher set), the mod has a name, and each texture of the mod's texture list is in the pack data as the picture
  the list names, in a size the game reads (else an error that stops the export; when all are, "N textures in
  place"); textures made from the original game's pixels are listed as a warning. The
  tested mark comes later (#419).
- **Export to** and **Export**: one `.zip` (or, for a name without `.zip`, a new folder). It proposes
  `<folder>.zip` in the `exports` folder of Overbright's data folder ([Where Overbright keeps its files](../playing/platform-dirs.md)),
  which the first export makes; the note under it says where the file went. The `.zip` holds
  `<folder>/map.obmap`, as the map editor's and the launcher's exports do (all three write the same shared copy),
  so their Imports read it and bring every file back, plus the mod's other files (`looks.toml`, `textures/…`) and
  `provenance.toml`: the build that wrote it and the
  textures whose pixels came from the original game. A mod with such textures asks first ("Made from the original
  game"): Enter exports anyway, Esc does not. While the ready list has an error, Export says "Not ready to share
  yet: see the list" and writes nothing. You are responsible for what you share; Overbright never hosts or
  shares mods.

**File ▸ Export as mod pack…** writes the mod as one `<id>-<version>.obpk` instead: the file the launcher's Mods page
takes (it holds the placements, races and textures as their own files, with the same provenance). It asks for the
same yes for textures from the original game's pixels. The command line has `modpack export` (and `modpack convert`
for an older map mod or texture pack: [Studio command-line tool](studio-cli.md)).

The command-line tool exports the same way: `overbright-studio-cli pack export --mod <dir> --to <file.zip>`
(`--derived-ok` for textures from the original game's pixels; [Studio command-line tool](studio-cli.md)).

A mod whose `map.obmap` does not read, and has a safe repair (a sprint or drift race with more than one lap, the
known writer bug), shows **Repair** here and on Home instead of the page: it is `pack repair`, one undo step
named "Repair mod", and the report says what was put right. A file with no safe repair is left as it is: the page and Home say
which line does not read and have **Show its folder**; once the file is mended, Studio reads it again by itself.

**How the Mod page's output is checked.** `studio::mod_page_tests` draws it at the six matrix sizes for the mouse, keys and pad, keeps a detail as one step, and exports a pack and imports it again as the same mod.

## Windows and shading

**Pop-out docks.** Four docks can leave the window and live in a window of their own: the Runs list (Runs
workspace), the bottom dock's Log, the right dock's Browser and the 3D view. Focus the dock and press Ctrl+Shift+P
or take View ▸ Pop out; the window it left shows a note with a Dock back button. A pop-out is a window of the same
program (one process, one graphics device), so what it shows is the same state as the docked version: the same
runs, the same log, the same Browser search and selection, the same camera. Each pop-out has a header with its name
and Dock back; closing its window docks it back too.

Keys and the pad reach a pop-out: the window that has the keyboard focus gets the keys, and the pad's buttons go to
it as the arrows, Enter and PgUp / PgDn (the Runs list takes ↑ ↓ and its row keys as in the window). Esc docks it
back (not while a text field has the keys; not in the 3D view, where Esc is the editor's), so does Ctrl+Shift+P, and
B on a pad always does.

Where each pop-out stands (its size, its position and the monitor it is on) is kept in `studio-windows.toml`, in the
folder of `studio-settings.toml`, together with which pop-outs were open: the next start opens them where they were.
A window whose monitor is not there any more (unplugged, another desk) comes back onto a monitor that is: onto the
one it had when that is still listed, else the first, no larger than it and in its middle. A window that can still
be reached on a present monitor stays where it was put.

**Shading.** View ▸ Shading (F8 steps through them) chooses how a 3D view is drawn. The choice is kept for each
view (World, Races) in the same file. It only changes how Studio shows the map; nothing is written to the mod.
The view's Work light chip lights the game look only; in the other modes it is greyed out, with a tooltip that says so.

| Mode | Draws |
|---|---|
| Game look (default) | What the game draws, with the same shaders; the Work light / Game look buttons over the view still brighten or not |
| Textured | The textures alone: no vertex lighting, fog, headlights or lamps |
| Unlit | Flat grey surfaces: no textures, no lighting |
| Vertex light | The vertex lighting alone, no textures |
| Wireframe | The triangles' edges |

The other modes draw without the Work light, so what is shown is the mode itself. Cars in a replay keep the game's
look in every mode. Wireframe needs line drawing on the graphics card; without it the flat grey of Unlit is shown
instead. The game itself never changes: its modules and pipelines are the ones it always built, and a frame in Game
look is byte for byte the frame the game draws.

## Keyboard and pad

Studio has seven areas, always in this order: rail, address bar, toolbar, left panel, view, right dock, bottom
dock. F6 and Shift+F6 (the pad's RT and LT) step through the areas that are shown: a folded panel is skipped, a
drawer counts as its dock and opens when it gets focus. The focused area has a lime line along its top. Esc (B)
goes one level out: menu, field, row, area, and on a page the back link; it never leaves the workspace.

The keys and pad buttons below are the defaults. Settings ▸ Keys and pads changes them (see [Settings and accessibility](#settings-and-accessibility)); the key table of Help ▸ Controls, the menus' shortcuts, the tooltips, the status bar's test target, Find's list, the legend row and the rail show the keys as set.

Inside an area the arrows (the D-pad) move between its controls in reading order: the rail's workspaces, ← → the
address and Find, the toolbar's main action, a dock's tabs and rows, a page's rows. The focused one wears the
launcher's focus, the selection fill and a lime ring; ← → (◀ ▶) change a dock's tab, Enter (A) takes the control as
a click does. Tab and Shift+Tab move the same way and go on past an area's last control into the next area (an
area with nothing to focus is passed by), so Tab alone reaches every control of the window. In World and Races the
map editor's view, tree and bottom tabs keep their own keys.

The pad's buttons do the same as in the launcher and the game. The keyboard uses Studio's own keys, because
letters are the tools' keys and typing here (the launcher keeps Q E, Space and R).

| Pad (Xbox · PlayStation · Deck) | Keys | Does |
|---|---|---|
| A · ✕ · A | Enter | Select |
| B · ○ · B | Esc | Back, one level out |
| X · □ · X | Shift+F10, Menu key | The focused thing's menu: undo, redo, test here, reset (on Changes), show the stack, copy address |
| Y · △ · Y | Ctrl+K | Find: names, commands, places, pasted addresses |
| LB RB · L1 R1 · L1 R1 | Ctrl+PgUp, Ctrl+PgDn; Ctrl+1 … Ctrl+0; Ctrl+, (Settings) | Workspace |
| LT RT · L2 R2 · L2 R2 | Shift+F6, F6 | Area |
| D-pad | Tab, arrows; ← → | Move focus; ◀ ▶ change a value |
| Menu · Options · Menu | F5 | Test (the test target again) |
| View · Create · View | Alt+←, Alt+→ | Last place, and forward again |
| Sticks | Right mouse button + WASD | Move and look in the 3D view |
| Deck L4 R4 | Ctrl+Z, Ctrl+Y | Undo, redo |
| – | Ctrl+L, Ctrl+Shift+C | Show the address to edit or paste; copy it |
| – | Ctrl+D | Changes |
| – | Ctrl+G | Data |
| – | Ctrl+J | Agents |
| – | Ctrl+M | Conflicts |
| – | Ctrl+H | Extensions |
| – | Ctrl+F | Saves |
| – | Ctrl+. | Live |
| – | Ctrl+U | Automation |
| – | Ctrl+W | Career |
| – | Ctrl+N | New mod |
| – (Home's card) | F1 | The tutorial's step; starts the tutorial |
| – | F8 | Shading: the next mode of the 3D view |
| – | Ctrl+Shift+I | Import: a file from another tool into the open mod |
| – | Ctrl+Shift+P | Pop the focused dock out into its own window; in a pop-out, dock it back |

Every button is one press; a chord is never the only way. Help ▸ Controls lists the same table, made from the key
table in `crates/ob-studio-gui/src/studio/nav.rs`.

## Settings and accessibility

The Settings page keeps Studio's own settings in `studio-settings.toml` beside the game's settings, for every mod; the
game never reads them. Each setting is a row of choices: ↑ ↓ move between rows, ← → change the choice, Enter (A)
takes the next one, and a click takes the one clicked. A change is in force at once and kept at once.

| Setting | Choices | Does |
|---|---|---|
| World view | Auto, Full, Weak GPU | The lighter picture on slow graphics (see World and Races). |
| UI size | Auto, 100%, 125%, 150%, 200% | Auto sizes the window's text and shapes by the window's height (1.25 from 1000 points, 1.5 from 1400, 2 from 2000). A fixed size replaces that rule and keeps its limit: the window never falls under its smallest size, so a large choice in a small window is held back, and the row then says at which size it is shown. |
| High contrast | Off, On | A black page, white text, stronger lines and outlines, and status colours chosen to stay apart for the common kinds of colour blindness (blue for passed, vermilion for a problem, yellow for a warning). Text and marks read at 7:1 or better; a test checks every pair. |
| Reduced motion | Off, On | Busy marks stand still and animations run for no time. |
| Performance overlay | Off, On | A small panel at the top right, under the menu bar: what building a frame costs (mean and longest of the last 240 frames) and, while the window repaints without a pause, the frame rate, the mean frame time, the slowest 1 in 100 and the longest. Studio only repaints when something changes, so a gap of more than a quarter second is a rest and not a slow frame, and is left out. Off until chosen; while it is off nothing of it runs, not even the clock. The game has its own overlay (docs/playing/perf-overlay.md); Studio's does not read the game's spans. |
| Keys and pads | Change… | Opens the section below. |

**Keys and pads.** Change… on the Keys and pads row opens a list of every command that can be given another key or pad
button: the shell's (Test, Find, Undo, Redo, the workspaces' keys, the areas and the places), each page's own (Data,
Browser, Looks, Runs, Bench, World's Streaming tab) and the map editor's (the tools, Frame the selection, the top view
and its fit, Hide, Isolate and Show all, the collision layer, the places layer, the snap mode, Draw wall and Draw ground, Drop to the
ground, Delete, the previous and next checkpoint, and Play / pause), each with its key, its pad button, and a mark that
clears each. ↑ ↓ move between commands, ← → between the cells of a row (Key, clear, Pad, clear, Reset), Enter (A) takes
the cell: a key or pad cell then waits for the new key or button (Esc or B cancels the wait), a clear mark clears it,
Reset puts the command back. Back and Reset all are at the top, and Esc (B) leaves the section. Keyboard-only and
pad-only both work: a pad-only player changes pad buttons, a keyboard-only player changes keys. A key or button that
another command reads in the same place is a clash: a banner says what has it, and the change waits there until it is
resolved (Take it from the other command, which then has none, or Cancel); nothing that meets another command is saved.
Where a command is read decides what it meets: the shell's commands everywhere, a page's while that page is shown, the
map editor's in World and Races (and so a page's key meets the editor's on those workspaces); two pages that are never
shown together can have the same key or button. Enter, Esc, Tab, the arrows, the pad's A, B, X and D-pad keep their roles
and cannot be taken; so do the map editor's keys that hold the mouse (flying, dragging, the prop menu), its Esc, Enter,
Backspace and arrows, its file keys, Ctrl+D, undo and redo and the test keys (the shell's Test, Undo and Redo are in the
list); a shell command needs Ctrl or Alt (or a function key) so that typing is never taken, a page's or the map
editor's key may be a plain key where its own default is one. A page's command can have a pad button too: it works while
that page's rows have the focus and does what its key does. The nine buttons that can change are all a shell command's
by default (Find, the workspaces, the areas, Test, the last place, Undo and Redo), so a page command has none until it is
given one, and taking one from a shell command asks first. The map editor's commands have keys only: the pad drives the
editor through the shell's own commands and its rows. The changes are kept in `studio-settings.toml`
(`[keys]` and `[pads]`: the command's id and the key or button, empty for none), never in a mod; a file edited by hand into a clash
keeps one of the pair. What is set shows where the player looks for it: Studio's Help tab and Help ▸ Controls, the
legend row, the menus' key text, Find, the tooltips and the toolbar, and in the map editor Help ▸ Controls, its menus,
the tools' tooltips and the hint line; the tables of defaults in these docs are the defaults.
`studio::keys_tests` checks that the defaults meet nowhere, that every key is read through the table and, for the map
editor's commands, that each is in the table with the key its key table shows, what each meets and that a press is read
with exactly the key as set; `studio::keys_page_tests` draws the section at the six matrix sizes for the mouse, keys and
pad (with a clash shown), changes a key by keyboard alone (a map editor command too) and a pad button by the pad alone
(and presses it on its page), and `editor::menu::tests` presses a changed editor key in the editor's own frame.

A status is never shown by colour alone. Each mark has a shape of its own, a disc with a tick (passed), a ring with a
dot (note), a triangle with an exclamation mark (warning), a rounded square with a cross (problem) and an open arc
(working), and the map editor's marks and the badges next to its lists carry words too. Where a control is only
painted, it is named for the screen reader: every control a person can act on has a label in the accessibility tree
(egui's AccessKit data), and a test walks every page to check it. The focus is always visible: the selection fill and
the lime ring of the Keyboard and pad section, and egui's own controls draw a lime outline of two points.

The screen reader. The window hands its accessibility tree to the system through AccessKit (AT-SPI on Linux, UI
Automation on Windows), so Orca and NVDA read the controls and their labels and can press them. The tree is built
only while a screen reader asks for it; without one, nothing of it runs. What is not covered: macOS (not built), and
the map editor's own window, which has the labels but is not connected to the system.

Copy and paste work in Studio's text fields with the system's clipboard: Ctrl+C, Ctrl+X, Ctrl+V, Shift+Insert and the
Data page's cells. This is done with the system's own copy and paste tools (Windows `clip` and PowerShell's
`Get-Clipboard`, macOS `pbcopy` / `pbpaste`, `wl-copy` / `wl-paste` on Wayland, `xclip` or `xsel` on X11) and no
clipboard library, so nothing is added to the third-party licence list. On Windows a paste reads the clipboard through the Win32 clipboard functions (`clip` can only copy). Without such a tool copy and paste still work
inside the window.

### Keys that meet

Every key a page takes for itself is in one table (`studio/keymap.rs`). `studio::keys_tests` checks that no two of a
workspace's keys are the same, that none is a key of the shell's table (Keyboard and pad), that a key which is also
one of the map editor's (the Runs list's C, G, T and Delete, taken only while the list has the focus) is declared as
such, that the shell and the map editor share only the chords written down for them (Ctrl+D, Ctrl+N, Ctrl+Z, Ctrl+Y,
F5, Esc, Enter), and that a key added to the shell's key handler without a row in the table fails the build.

## Addresses

The address bar shows names ("Harbour edits › World"). Ctrl+L shows the address itself, selected, to copy or to
paste another: Enter goes there, Esc returns to the names. Ctrl+Shift+C copies it.

- An item: `ob://<mod id>/<kind>/<key>[#<field>][?guard=<value>]`, as the asset format names items, e.g.
  `ob://harbour-edits/placement/L4RA/1407/12#position`. In World the selected prop is the address
  (`placement/<region>/<section>/<index>`; the names read "Harbour edits › World › L4RA › <solid>"), in Races the
  selected race (`race/<mod id>:<race id>`); following one selects it.
- A screen: `ob://<mod id>/@<screen>[?name=value…]`, e.g. `ob://harbour-edits/@world`; Studio's own screens use
  `studio` (`ob://studio/@home`). A screen's name starts with `@`, which no kind name can.

Back and forward (Alt+← / Alt+→, the mouse's side buttons 4 and 5, the ← → buttons, the pad's View button) walk the
last 50 places of the window; a right-click on ← lists them by name, newest first, and goes back to the one taken.

Find (Ctrl+K, the pad's Y) lists Go to (the workspaces), your mods (taking one opens it; Home's Open a mod opens Find on them), Commands with their keys (Test while World or Races is
open, Last place and Next place when there is one, Address, Copy address, Changes, New mod, Tutorial, Undo, Redo), the places you were and, in World and Races, the game's neighbourhoods of the region (Places: Enter flies the view to one; the one under the camera is named in the address bar and the status bar), narrowed by what is typed. ↑ ↓ (the D-pad)
move in the list; Enter (A) or a click runs the command or goes to the workspace or place; a pasted `ob://` address
goes straight there. An address Studio cannot follow (a mod you do not have, a screen this version lacks) is
not followed silently: the window says why.

## Streaming check

World's dock has a **Streaming** tab (Ctrl+Shift+J opens it; the dock's tabs are reached by keyboard and pad as the others
are) that answers "will my additions stream in". It shows, for the camera's spot: the road section under it, the
sections the game loads there (the shared 2400, 2500 and 2600, the road's visible list and each listed section's
other level of detail) with what they take of the original's streaming pool (each section rounded up to 128 bytes,
out of 58.6 MB), and the sections it draws. With one prop selected it says
which section the prop is in, how many road sections draw it, and whether the roads near it load its collision.

Below, the flags for the props the mod added or moved:

- **pop-in**: a road section within sight of the prop does not draw its section, so the prop appears late or not at
  all from there;
- **collision gap**: a road section within 30 m of the prop does not load its section, so a car there passes through
  it (inferred from the loader, not seen in the original);
- **size**: a spot would load more than the original's Track Streaming pool holds (60,000 KB in a one-player game,
  each section rounded up to 128 bytes; the original then leaves a section that does not fit unloaded). Other parts
  of the game can borrow from the pool for a while, so a set close to the limit can still miss at times.

An addition's flag has **Stream with section N**: the section that the most road sections around it draw. It is one
history step (Ctrl+Z takes it back) and is kept in the mod as `section = N` on the prop's `[prop.add]` entry, and
as the command `props stream`. A mod without it behaves as before: an addition takes its nearest placement's
section. A moved original keeps its own section; its flag says where it pops in from. The rules and the addresses
they were read from are in `docs/original/streaming.md`; `ob_studio::streaming` holds them and its tests seed a
pop-in, flag it, fix it and read the section back from the drawn set.

## Checks

`cargo test -p ob-studio-gui studio` draws the window headless at every size of the resolution matrix (and at
display scales 1.5 and 2), in every workspace, for the mouse, the keyboard and a pad, and fails on any part
outside the window, two parts overlapping, a view or an address under its smallest size; it walks the window by
keyboard and by pad, and reads addresses back. `studio::inside_tests` tabs round every control of World and Home at
1920 × 1080, 1280 × 800 and 1024 × 768, reaches every row of each dock by the arrows and the D-pad, runs a command
and a place from Find, goes back and forward by the mouse's buttons 4 and 5, drags the docks' edges (the sizes are
kept with the mod) and reads the busy line and the counts in the status bar. `studio::world_tests` draws World and Races with the map editor at
the six matrix sizes with the same check and the editor's
toolbar check, and walks into and out of World by keyboard and pad. `studio::guide_tests` runs both tutorials by
keyboard and by pad on a stand-in city and makes the templates and the sample from Home;
`studio::guide_game_tests` takes both through every step on the player's own city; `studio::undo_tests` presses
Ctrl+Z on every page and closes the window with text typed; `studio::mod_page_tests`
keeps a detail as one step, exports a mod with derived textures and imports it again; `studio::changes_tests`
resets values and textures as single undoable steps and walks the rows by keyboard and pad.
`studio::access_tests` draws every workspace at the six matrix sizes in both looks, reads every text of every workspace against what is under it at 7:1 in high contrast, draws the Settings, Home and Mod pages at the six matrix sizes for the mouse, the keyboard and a pad at every UI size (and the pages in high contrast), tabs round every control of every page and checks that each step moves on and the focus is on screen, checks that every actionable control has a label in the accessibility tree, drives the Settings page by keys and by the pad and reads the settings file back, and checks that no status mark is told by colour alone; the high-contrast colours' ratios are tested in `ob-look`. `studio::docs_tests` reads this page against the code: the Keyboard and pad table is the key table both ways, and
`studio::sticky_tests` keeps the test target (chosen, replaced, kept with the mod between windows) and starts it
with F5 from every workspace on a stand-in game, and checks the Stack chip's count for two and for three mods on one
value, on the Changes rows and the Data cells, and that a click or Show the stack by keyboard or pad opens that value's
rows in Clashes.
`studio::docs_tests` reads this page against the code: the Keyboard and pad table is the key table both ways, and
every key the page names is in Studio's or the map editor's key table. A key added to the code needs a row here.
