# Differences from the original game

Overbright plays like the original (choice: the rule of this page; each row below carries its own basis) PC game (`SPEED2.EXE`, version 1.2) unless you change a setting. This page
lists every place where it knowingly differs, and every optional setting with the switch that controls it. If
you find a difference that is not listed here, it is a bug: please report it.

## 1. The rule

1. Out of the box, Overbright is the original game: its rules, its timing, its look and its sound.
2. Every extra is optional and off until you turn it on. You can turn it off again per row, per group, or all
   at once with **Restore Native** on the Enhancements page.
3. The few differences you get without changing anything are listed in section 2, each with the way back to
   the original's behaviour.
4. Speed-ups are allowed only when they change neither how the game plays nor how it looks (section 4).
5. Anything else that differs from the original is a bug (section 5).

## 2. Differences you get out of the box

| What | Original | This build | Why | Original behaviour | Basis |
|---|---|---|---|---|---|
| Display mode | First run is 640 x 480, full screen, image stretched; no aspect setting; vsync always off | The window or full-screen mode follows the monitor and the image keeps its aspect ratio. The first run currently opens a 1280 x 960 window; following the desktop resolution is planned (#419) | 640 x 480 stretched is unusable on current screens; it is neither gameplay nor art | Display page: Resolution 640 x 480, Aspect Ratio = Stretched (Original). A single "Original display mode" option that sets both is being added | choice |
| Extra resolutions and widescreen | Six modes, 640 x 480 to 1600 x 1200, 4:3 | Adds 1920 x 1080, 2560 x 1440, 3840 x 2160 and the monitor's own modes including ultrawide; Aspect Ratio "Wide" widens the view instead of stretching it | Modern displays | Aspect Ratio = Stretched (Original); pick one of the original's six resolutions | choice |
| Vsync Off Mode | Immediate presentation (tearing) | "No Tearing" (mailbox presentation) when vsync is off | Smooth uncapped output without tearing | Display page: Vsync Off Mode = Immediate | choice |
| World update rate | One world update per main-loop frame, at most 0.05 s long, so the original itself plays differently at different frame rates. One visible case: its weather update (0x61F130) is skipped for a frame of 0.009 s or less, so at its own 120 fps the rain amount, the wetness and the rain tint never change (docs/formats.md, Rain) | The world always advances in fixed 1/60 s steps at every display rate, following the original's 60 fps tick pattern; frames in between are interpolated; drawing is never capped. At 60 Hz this is exactly the original | The original at 60 fps is the reference; gameplay must be identical at 30, 60, 120 and 200 fps | None needed at 60 Hz. The optional Frame Rate Cap (Performance) only limits drawing | choice; original traced |
| Light trails when probes cost too much | One streak-buffer commit per main-loop frame, from that frame's scene | Exactly the 60 fps commits at any display rate (each tick's commit from that tick's own frame, drawn offscreen where no displayed frame stands on the tick). When those extra renders would cost the machine over a quarter of its time (measured, e.g. a GPU that cannot hold 60 fps), each displayed frame commits the ticks it took from its own scene: the same number of commits per second, the commit's scene up to one frame interval later than its tick (tiny invisible rounding, reported in docs/original/uncapped-fps.md "Streak buffer on ticks"). A steady 60 Hz needs no extra renders | Never lose frames to exactness on a slow machine | None needed at 60 Hz; the form is chosen from measured work | choice |
| High refresh rates | Tuned for 60 Hz | Uncapped drawing at any rate. Shop and garage drive-in and drive-out scenes are not held to 30 fps (their car still takes the 30 fps run's mover steps and is drawn between them); cut-scenes still are | Modern displays | Frame Rate Cap / Power Saving (Performance) | choice |
| Loading screens | Every loading screen is always shown, including the game start's | A loading screen is shown only when its load takes longer than 200 ms. The title screen is not a loading screen and is unchanged | Loads are much shorter on modern machines; a flashing screen helps nobody | No switch. An opt-in value in options.txt (`enh.boot_loading_min_ms`, no menu row) keeps the game-start screen up for at least that many milliseconds | choice |
| Saved races in Quick Race | Quick Race's mode strip lists Circuit, Sprint, Drag, Drift, Street X, URL Race and Free Run | While a mod or pack supplies race presets (`ob.race`), a Saved Races entry follows Free Run and lists them; one plays as a Quick Race on its own route. With none, the strip is the original's seven entries | Races made in the map editor or shipped in a pack are playable without a career | No preset, no entry; nothing is written to a profile (docs/modding/saved-races.md) | choice |
| Skipping scenes | Movies and in-engine scenes follow their own skip rules | Enter skips every movie and in-engine scene | Player convenience | No switch yet; an off switch that restores the original's skip rules is planned (#419) | choice |
| Front-end animation clock | Menu scripts step trunc(frame seconds x 1200) ms per frame, at most 20 ms (0x5662D0, 0x558DAB): 1.2x real time at a steady 60 fps, slower below 60 fps (0.6x at 30) and at rates where 1200/fps is not whole (0.96x at 144) | Always 1.2x real time | The original at 60 fps is the reference; menus must behave the same at every display rate | None needed at 60 Hz | choice; original traced |
| Language | The language comes from the registry string `Language` (a missing value is English; docs/original/tracing/language.md); the movie file names are a separate constant (the reference executable asks for `_fr` movies) | The text language is English (`LANGUAGES/English.bin`) unless another is chosen: in the launcher (Settings › Advanced › Game language, kept in `language.txt`), or with `game --language <name>`. The choices are the installed languages among English, French, German, Italian, Spanish, Dutch, Swedish and Danish; Korean, Japanese, Chinese, Thailand and any other file are listed as not supported. The menus, fonts, credits, save-library texts and the text language's movies follow the choice. A copy without `English.bin` starts in its first supported language. A language whose file is missing is English. The Metric option's default and the number separators follow the language as SetLanguage sets them (French groups with a space and writes `,` as the decimal mark; German to Danish group with `.`). The in-game speech bank follows the language as in the original (`UG2_Speech_FR`, `_GR`, `_IT`, `_SP`, `_JP`, else the English bank, with the original's fallback to any bank present). One of SetLanguage's other effects is not followed: the default profile name's label stays English's. Only English is checked against the original's sizes and checksums; another language's file is reported as "not verified". The movie file names are taken from the installed files as in Movie files | The original reads a Windows registry value that Overbright has no use for (there is no installer); the player's choice and the installed files take its place | Choose English, or delete `language.txt` | choice; original traced (SetLanguage 0x512360) |
| Region | The region byte 0x7FA73C is a constant of the executable (6, European, in the European PC 1.2 release); it picks the lot and Quick Race car lists, the random opponents' pool, the shared texture pack, the credits file, the lot's badges and the Best Buy code and vinyl | The region is read from the installed CARS folder: CIVIC and RSX present and CORSA and PEUGOT106 absent is region 0 (US), anything else 6; each table follows the region as the executable's do (docs/playing/region.md) | No executable is read; the car folders are what tells the two releases apart | None; the installed files decide | choice; original traced |
| Movie files | The reference executable builds `_fr` movie names (0x51C740, the constant "_fr.vp6" at 0x79B1EC; `<name>.vp6` only for blank, FMVOpening, the four neighbourhood flybys and THX_logo_fr) and skips a movie whose file is missing (0x566250). With English data it therefore skips the EA and THX logos, the PSA, the career's scenes, the tutorials and Scene15 (seen under Wine: the boot goes from blank.vp6 to FMVOpening, Start New Career finds no scene01_fr.vp6; docs/formats.md "Boot sequence") | The built name first; when that file is missing, this install's own name for it, matched without case: `<name>.vp6` without a suffix (the US edition's names; THX_logo.vp6 for THX_logo_fr), the text language's `<name>_<xx>.vp6`, `<name>_en.vp6`, then any one `<name>_<xx>.vp6` (another edition's language, the first by name). So the US, European and single-language editions' logos, scenes and tutorials play. A movie with none of these files is skipped as in the original, with one log line naming the files tried. The game-folder check (launcher, `--check-game`, start log, support file) reports the same resolution (`src/game_assets.rs`) | Each edition's executable names its own data's files; a mismatch between this build and the player's data is not the game's design | None; with `_fr` files installed Overbright plays them, as the original | choice; original traced and observed |
| Controller layout | DirectInput presentation: pad triggers and buttons as Windows and the original give them | Controller Layout defaults to Auto: standard gamepads use the Modern layout (analog triggers, Start pauses, shoulder buttons page the menus, pad button names); other devices stay Original | A gamepad that works properly out of the box | Controller group: Controller Layout = Original (this setting is a device setting; Restore Native leaves it alone) | choice |
| Gamepad hot-plug | Devices are read at start | A pad can be plugged in or out while the game runs | Modern expectation | None needed | choice |
| Mouse cursor | Shown for 2 s after a mouse move, also while driving and on the screens before the menus (the splash included) | Never shown while driving or before the menus; the system cursor is hidden over the window | Cleaner picture | None | choice |
| Audio device watchdog | None | The audio output is reopened if the device stops delivering | Device changes and sleep on modern systems | None | choice |
| Texture editor | None | Started with `--editor`, F7 opens a panel that lists the textures drawn, highlights one with a checker tint, exports originals and shows edited ones at once from an Overbright pack in Overbright's data folder (docs/modding/texture-editor.md) | Modding | Start without `--editor` (the default): the panel and its hotkey do not exist | choice |
| Performance overlay | None | F3 cycles a hidden / Minimal / Standard / Full overlay with FPS and frame times (hidden by default); Shift+F3 hides it | Measuring | Performance group: Performance Overlay; or never press F3 | choice |
| Diagnostics key and events | None | Ctrl+F8 writes the game's recent window, display, GPU and screen events to the log and saves a support file in the logs folder; the same events go to the log on a crash, a hang, or a lost GPU device (docs/troubleshooting.md). The key still reaches the game as before, and nothing the game simulates, draws or plays changes | Players' bug reports (a black screen, a start that ends at once) | None needed; never press Ctrl+F8 | choice |
| Font and 2D rendering | 640 x 480 canvas, original filtering | Text and 2D art may use modern filtering (sharper edges, better sampling) so that they look like the original at high resolutions; no UI or font upscaling is applied unless HD UI + Maps is on | Look like the original at today's resolutions | None | choice |
| First-run game detection | Registry-based install | Finds and checks the game folder on the first run; the game's saves are read and written in the original's profile format; extra settings go to a separate options file | Running on the player's own files | None | choice |

Kept as in the original on purpose (the master-volume curve observed under Wine: docs/original/audio-levels.md; the rest inferred: docs/notes/graphics/graphics-settings-audit.md): the master-volume curve (the original is
silent near 10 percent; an optional smooth curve is planned, #419), the original's
Customize Display rows and their values, what each physics step does at 60 Hz,
and all gameplay data.

## 3. Optional settings

All optional settings live under **Options → Display → Enhancements**. Every
default below is the original's behaviour. The page shows how many rows of each
group differ from the original, a Compare switch to preview the original look, a
filter (all / changed / costly), **Reset Group to Native** for each group and
**Restore Native** for everything. Values are stored in the options file as
`enh.*` lines, written only when they differ from the original's.

Count, for developers: the page has **105 rows** in 8 groups: 104 stored options and 1 action
button (Generate Texture Pack). Of those options, 96 appear as an entry in the
F3 overlay's Deviations rows and the crash reports' "deviations on" line; the other 8 are the four
overlay diagnostics, Lighting Strength and the three HDR calibration values,
which have no entry of their own. The code's tests set every option away from
the original's value and assert **99** entries: the rows' own, two extra entries from the
Detail Distance row (it covers three stored values) and the Car Sound Tuner sounds (no row). The Display page's Aspect
Ratio and Vsync Off Mode add two more entries outside the hub. The
legacy Reversed-Z row is hidden unless something switched it on.

### 3.1 Display (4)
| Option | Default | What it changes |
|---|---|---|
| HDR Output | Off | Sends an HDR signal (HDR10 or scRGB) where the display supports it |
| Peak Brightness | Auto | HDR calibration: display peak, 400 to 10000 nits |
| Paper White | Auto | HDR calibration: brightness of the original's white, 80 to 400 nits |
| SDR Gamma | Gamma 2.2 | How the original's image is decoded for HDR: 2.2, sRGB or 2.4 |

### 3.2 Image Quality (17)
| Option | Default | What it changes |
|---|---|---|
| Anti-Aliasing | Native (the original's own AA row) | FXAA, SMAA 1x, MSAA 2x/4x/8x, SSAA 2x/4x/8x/9x/16x. When a choice here or below overrides it, the original's Full Screen Anti-Aliasing row reads "Disabled - Enhancements" and keeps its saved value |
| MSAA Override | Auto | Sets the multisample count under the choice above (Off, 2x to 16x) |
| AA Post Filter | Auto | Adds FXAA, SMAA or SMAA + FXAA on top |
| Sharpening | Off | Contrast-adaptive sharpening of the final image (Low, Medium, High) |
| Texture Filtering | The original's value | Adds anisotropic filtering above the original's tiers |
| Post-Processing | Native | High-precision scene and screen passes (High, Ultra): smoother glow, no banding |
| LOD Fade | Off | Scenery and car detail changes cross-fade instead of popping |
| Enhanced Reflections | Off | Surface-aware car reflection shading and filtered road reflections |
| Road Reflection Res | The original's value | Higher road-reflection resolution (above the original's top tier) |
| Screen-Space Reflections | Off | Reflections of on-screen objects on wet roads and paint (High, Ultra; the ray-traced tier needs a restart) |
| Enhanced Car Paint | Off | Clear-coat, metallic flake and pearl shift per paint type |
| Enhanced Glass | Off | Windows and lamp covers with refraction and sharper reflection |
| Car Reflection Res | The original's value (128) | Larger car environment maps |
| Reflection Update Rate | The original's value | More faces of the car reflection updated per frame |
| Car Detail Distance | The original's value | Keeps detailed car models farther away |
| Smooth Car Shapes | Off | Rounds low-poly curves of cars at load (applies to cars loaded next) |
| Fix Original Model Errors | Off | Small load-time corrections of errors in car and rim models |

### 3.3 Lighting & Effects (17)
| Option | Default | What it changes |
|---|---|---|
| Lighting | Original (the baked light) | Modern lighting tiers lit by lamps, neon and signs with shadows; the top tier uses ray queries where the GPU can |
| Lighting Strength | Mid value (only offered with Modern Lighting) | From classic (baked look kept) to bold (deeper dark, stronger pools) |
| Ambient Occlusion | Off | Screen-space contact shadows |
| Shadow Quality | The original's value | Higher-resolution and softer car shadow tiers |
| Dynamic Lamps | Off | Street lamps light the road and cars (replaced by Modern Lighting when that is on) |
| Lamp Shadows | Off | Nearby lamps and headlights cast soft shadows |
| Contact Shadows | Off | Soft darkening right under each car |
| Headlight Beams | Off | Every car's headlights as a projected beam; Next-Gen adds light in the air, tail and underglow light |
| Light Probes | Off | Cars pick up the colour of nearby neon and lamps |
| Surface Detail | Off | Material roughness and normal-mapped response to lights |
| Volumetric Fog | Off | Light scattered in the night air |
| Sky | Original | A procedural night sky (moon, stars, clouds) |
| Particles | Original | Smoke as many soft lit puffs; same emitters |
| Sparks & Fire | Original | Lit, light-casting sparks and flames; same emitters and timing |
| Motion Blur | The original's value | Camera and per-object blur tiers above the original's |
| Depth Of Field | The original's value | Cinematic depth of field in scenes, replays, garage and photo mode; never while driving |
| Ambient Detail | Off | Litter, props, leaves, steam and moths; visual only |

### 3.4 Weather & Water (7)
| Option | Default | What it changes |
|---|---|---|
| Wet Roads | Off | Rain-driven ripples, puddles and streaked road reflections |
| Wet Car | Off | Cars get wet with rain and spray |
| Rain Detail | Off | Finer lit rain, ground splashes, wet-air glow (On, High) |
| Spray & Splashes | Off | Wheel spray and mist behind cars on wet roads |
| Wet Road Interaction | Off | Tracks, wakes, rooster tails, mirrored lights (includes Wet Roads and Spray) |
| Lens Drops | Off | Extra drops on the screen, wiped by speed |
| Animated Water | Off | Flowing fountains, pools and streams (On, Realistic, Next-Gen) |

Where and when it rains stays the original's.

### 3.5 Performance (12)
| Option | Default | What it changes |
|---|---|---|
| Render Scale | 100% | Draws the 3D scene at 50 to 100% of the screen; the HUD stays sharp |
| Upscaling | Off | Temporal upscaler, AMD FSR 1 or FSR 2 tiers |
| Detail Distance | Native | Scenery detail and draw distance; the top tiers keep all of the city loaded and stop pop-in |
| Reversed-Z Depth | Off (row hidden unless on) | Legacy: no visible effect in any tested scene |
| Frame Rate Cap | Off | Caps drawing; the world rate is unaffected |
| Low Latency | Off | With vsync: one frame in flight, input read after the display wait; vsync off: the GPU queue kept to about one frame |
| In the Background | Native (pause) | Keep running, or keep running drawn at 30 FPS, while the window is not focused (the original pauses) |
| Power Saving | Off | Frame caps where nothing the player watches changes |
| Performance Overlay | Hidden | The F3 overlay's layout (Minimal, Standard, Full) |
| Overlay Position | Default | Overlay corner |
| Overlay Scale | 100% | Overlay size |
| Performance Log (CSV) | Off | Writes frame times to a CSV file |

### 3.6 Gameplay & Accessibility (28)
| Option | Default | What it changes |
|---|---|---|
| Field Of View | 0 | Degrees added to the player cameras (scene and replay cameras keep theirs) |
| HUD Scale | 100% | Size of the in-game HUD |
| HUD Layout | Centered | On screens wider than 16:9, Full Width pushes side elements to the edges |
| HUD Colours | Native | Colour-vision palettes (deuteranopia, protanopia, tritanopia) |
| Minimap Size | 100% | 70 to 150% |
| Speedometer Size | 100% | 70 to 150% |
| Race Info Size | 100% | 70 to 150% |
| Reduced Flashing | Off | Caps full-screen flashes |
| Lists Open on Installed | Off | Custom gauge and colour lists open on the fitted item |
| Outrun Variety | Off | A parked encounter racer that has been on the road gets a new car |
| Outrun Road Gap | Off | The outrun's lead gap (the meter and the 300 m win) is the road the leader has driven since your place on its path, instead of the straight line between the cars, when you are within about 15 m of that path; off it, the straight line as native. Passing the leader is judged as native. Makes U bends longer for the chaser. Always off in online sessions (`enh.outrun_road_gap`) |
| Traffic Density | Native | More (1.5x) or Dense (2x) free-roam traffic; races keep the original's pool |
| Hood View Shift Volume | Off | Gear shifts play as loud in the hood view as in the bumper view. The original plays them at about half volume (−6.6 dB) in every view but the bumper one (`enh.hood_shift_volume`) |
| Free Nitrous Purge | Off | A nitrous shot held with the gas released (the purge: smoke and sound as native) does not use up the tank, for your car only. Gas pressed under 5 mph still drains it, an empty tank still cannot start a purge, and SPRAY SHOW scores as before. Always off in online sessions (`enh.free_purge`) |
| Loading Screen | Original | On screens that are not 4:3 (Aspect Ratio Wide) the loading screens' picture is kept as it is and its edges carry on beside it (above and below on a tall screen), fading to black, instead of plain black bars. Wide Fill; no stretching or cropping (docs/playing/ultrawide.md; `enh.loading_fill`) |
| Keep View After Drift | Off | A fix of the original: after a drift race (free roam or the next race) the camera goes back to the view you had before it. The original puts a drift race on Super Far without keeping your view (0x4FF0CC, career 0x532569) and every later set-up turns Super Far into Far (0x4FF1BF free roam, 0x4FEFE0 / 0x4FF05F / 0x4FF146 / 0x53257E races), so you always come back in the far view. A view you pick during the drift race stays, as native. Other race types never change the view (`enh.keep_view_after_drift`) |
| Drift Stability Off | Off | Stability Control is switched off for the length of a drift event (Quick Race, career, custom and online drift races, and the drift Test Run) whatever your own setting, and your setting is back in free roam and in every other event. The original keeps your setting in drift events too (a drift event only drops the 0.85 grip factor of Stability Control, 0x5A4DA8). Your saved Stability Control option is never changed, and the AI racers keep taking your own setting as natively (0x403C20; **inferred** that nothing else reads it per event). Same physics at any frame rate (`enh.drift_stability_off`) |
| URL Race Count | Off | The invitation of a U.R.L. event with 2 or 3 races (a tournament) adds the race count to its race type, "U.R.L. - 3 Races", before you accept it. The original does not say (`enh.url_race_count`) |
| Outrun Prize Symbol | Off | The markers of the unique parts offered for outrun wins show the game's own check mark on the minimap and the World Map instead of the yellow star. The original gives the star to them and to the magazine covers alike; the magazine covers keep it. The legend rows and the Show/Hide groups stay the original's (the shared Special Event row shows the symbol of its first marker) (`enh.outrun_prize_symbol`) |
| Outrun Autosave | Off | The profile is written to its file as soon as an outrun ends, won or lost, the way Autosave writes it at a save point (no prompt, no message). The original does not save after an outrun (its end, 0x541330, only changes the career in memory); with this off nothing is written there (`enh.outrun_autosave`) |
| Replay Cameras | Native | Extra replay angles and slow-motion steps |
| Photo Mode in Pause Menu | Off | Adds Photo Mode to the pause menu |
| Skip Intro Movies | Off | On: the opening movies (EA, THX, the warning screen, the intro) are passed as missing movie files are (0x566250); the title screen still follows unless Skip Title Screen is on (docs/original/start-and-menus.md). Also in the launcher |
| Skip Title Screen | Off | On: the profile step comes where the title screen stood, without the title screen and its 4 s before Enter is taken (0x4C564E); independent of Skip Intro Movies (docs/original/start-and-menus.md). Also in the launcher |
| Mark Spot Key | Off | A key (F9 to F12) writes a report of the spot you are looking at |
| Durable Saves | Off | Flushes profile writes to disk before and after the rename |
| Save Backups | 0 | Keeps the last N copies of a profile before each save |
| Crash Reports | Off | A crash writes a local report; nothing leaves the machine |

### 3.7 Controller (15)
| Option | Default | What it changes |
|---|---|---|
| Controller Layout | Auto (see section 2) | Original, Modern or Auto |
| Stick Dead Zone | 0% | Dead zone for sticks |
| Trigger Dead Zone | 0% | Dead zone for triggers |
| Stick Saturation | 100% | Where the stick reaches full deflection |
| Steering Linearity | 1.00 | Steering response curve |
| Rumble | Off | Low, Medium or High: the pad shakes on crashes, bumps and hard speed changes (the original has no rumble for XInput pads) |
| Keyboard Steering | Original | Smooth or Smoother: the steering keys and the d-pad ramp the steering in and out instead of full lock at once (the original: a held key is full lock at once; sticks and wheels are not affected) |
| Pause on Disconnect | Off | Pauses a race or free roam when the driving pad is unplugged |
| Safe Axis Binding | Off | Capturing an axis on the Controls page keeps the roles of the other axes (the original clears them) |
| Quit with Both Sticks | Off | Pressing both sticks (L3 + R3) together on the main menu asks the quit question, as the Q key does (the original has no pad shortcut) |
| Controls in Pause Menu | Off | A race's and Explore Mode's pause options list Controls after Player and open the Controls page over the paused game (the original offers Controls from the main menu only) |
| Right Stick Shifting | Off | Pushing the right stick up shifts up, pulling it down shifts down, besides the bound inputs; the stick's vertical axis then no longer drives the pedals (the original binds axes only to steering and the pedals) |
| On-Screen Keys and Paste | Off | The profile name box takes Ctrl+V and Shift+Insert, and shows on-screen keys (Tab, a click or a pad's Select) that the d-pad, the keyboard and the mouse work; the name keeps the original's rules (letters and digits, seven at most). See [Typing text](text-entry.md) (the original's box takes typed letters and digits only; no paste, inferred from its character filter) |
| Right Stick in Menus | Off | The right stick moves the menu selection as the left stick does, with the same repeat; with the left stick off centre the right one waits (the original's menus read the mapped steering and combined axes only; `enh.pad_menu_right_stick`). See [Controllers](controller-support.md) |
| W A S D in Menus | Off | W, A, S and D step the menus as the arrow keys do; they still type in text boxes and still drive in a race (the original's menus take the arrow keys only; `enh.menu_wasd`) |

### 3.8 Packs (5)
| Option | Default | What it changes |
|---|---|---|
| HD UI + Maps | Off | Uses an installed HD interface and detailed-map pack (needs a restart) |
| Reload Packs When Changed | Off | Reloads pack files live when they change |
| World Texture Pack | Off | Sharper world and car textures: an imported pack or one generated from your files |
| Generate Texture Pack | Action | Builds the texture pack from your game files |
| Your Own Music | Off | Your own songs (MP3, Ogg Vorbis, FLAC, WAV) from the `music` folder in Overbright's data folder play where the game would play an EA Trax song ([own-music.md](own-music.md)); off, EA Trax plays as in the original |

Settings that apply later: Smooth Car Shapes and Fix Original Model Errors on
the next car load; Traffic Density on the next free-roam load; the texture
packs when the city or a car loads next; HD UI + Maps after a restart.

Packs are never shipped: HD UI + Maps and imported texture packs are files the player provides, and
the generated packs are made on the player's machine from their own game files.

Not in the hub: `enh.boot_loading_min_ms` and `overlay.hz` exist only in the
options file. Some combinations are resolved for you (for example Modern
Lighting replaces Dynamic Lamps); the page says so and never changes the
stored value.

Map mods and the map editor (docs/modding/map-editor.md): with no map mod listed in `maps/enabled.txt`, worlds and races
are the original's; the editor is reachable only after a start with `--editor`. Mod packs (`mods/order.txt`, docs/modding/asset-format/layering.md) are the same: with no `order.txt`, or no pack switched on, nothing beyond that file is read and the game is the original's.

Infinity ([infinity.md](infinity.md), this fork's addition): started by the Infinity Launcher, the main menu has one more
entry, **Infinity**, and races are recorded if the Launcher names a records server. Started any other way, neither is there.

Online play ([online.md](online.md), experimental): the original's PC online and LAN modes are not there. Overbright's
own online play is switched on in the launcher (the **Online** tab, off by default). With it off the game
opens no network connection, writes no online file and its pause menus are the original's; with it on, other players'
cars appear in free roam (render-only: no collisions, never in the simulation), the free-roam pause menu of the host
gains **Online Race** (a Sprint, Circuit, URL, Street X, Drag or Drift race, with the laps; a Drift race is scored by each game and the results list says "score not checked"), and an online race runs without AI rivals and traffic, each player on a grid slot of its own.
The other players' cars smoke, squeal and sound as the original's racers do (the same ground effects, one engine and one
tyre sound each, at the racers' levels). What their tyres do is worked out from how the cars move and is **inferred**: a
wheel locked by the brakes on a straight road is not seen. Free Run in a shared world with others in it starts beside the
original's start, not on it.
In a shared world's free roam with shared traffic, the game that runs a group's traffic places and keeps cars around
every player of the group, as the original does around its human racers (**traced**). The original measures from at most six human
cars, while a group can have up to 32 players, and the other players are measured where they were 0.2 s earlier (their
network poses) ([room protocol, Shared traffic](../developing/room-protocol.md#shared-traffic-version-5-the-traffic-feature-bit-864)).
The shared world's Free Run has the career free roam's traffic level (3) in place of Quick Race's setting.

Your career online (online play on only; [online.md](online.md#your-career-online)). Everything about a career you play offline is the original's. Added, all of it off or out of sight until online play is on:

- An online race can count for your own career: the host picks a career event with the **Career** entry of the Online Race strip, and it counts for you only if **Online races count for my career** is on (off by default) and the event is open in your save. The result goes through the game's own post-race path with your place among the people in the room. This is the one way an online race writes your save; a race from the lobby, a challenge or a plain pick never does.
- **Differs from the offline event:** the place is among human finishers only, so a Drift event online is ranked by the people's scores and has none of the computer rivals' scores (or a downhill track's fixed targets) that the offline event is ranked against; and the race's track records and race totals are not updated.
- The free-roam pause menu gains **Challenge** as its last item (after Quit), shown only while online play is on and somebody else is in your room or world. The other player sees the original's own challenge popup with its rows cut to what a challenge carries: Race Mode, Track Name, Number of Laps and Track Direction; the popup's Block button, its other rows (Game Type, Maximum Players, Collision Detection, Car Performance Restrictions) and the game-room warning are not shown, because there is no block list and no game room. The original's popup reads the track direction but shows no row for it (traced; the popup itself was not observed, as it needs EA's online service): the direction row is added, since a challenge can ask for a reversed track.
- Others see your tuned car, built from the part numbers your game sends (a part they do not have shows as the stock part).

The game's **LAN** tab, with online play on only ([online.md](online.md#host-or-join-from-the-games-lan-tab); with it off the tab is the original's own server search and everything else here is native):

- The tab is the original's **LAN Lobby** screen filled with the games on your network (name, type, racers, course, connection, a lock for a game that needs its join code), not the original's server search. **Create Game** runs the original's own screens (name, race mode, track, options), limited to Circuit, Sprint, Drag, Drift, URL and Street X, to tracks your game has and to two to eight players.
- The **Game Room** is the original's, with changes: a **Game Mode** row above Track; the original's Player Status, Challenge, Ranking Class and retail-only panels are not shown (they belonged to EA's online service); every player's row shows its car, the host's row an arrow, and the rows scroll past six players; **Select** on your own row opens the Quick Race car select with stock cars only (the original opens Client Options there); the options panel of another player holds only **Kick Player** and **Mute Chat** (no View Track Map, View Car, Send Private Message or voice rows); the room has a chat box and a countdown on the game's 1/60 s steps.
- A race started from the room runs without AI rivals and traffic, writes your career save only for a career event you chose to count (see above), and a player who is in a career race, a shop or a scene sits it out. After the race **Continue** on Event Results takes you to the LAN Lobby, and a race that is cancelled or does not load ends your game session there with the reason on the list.

## 4. Speed-ups that change neither the look nor the play

These need no switch: the same pictures, sounds and simulation come out, only
faster. Each is checked by comparing pictures and simulation state with a build
without the change.

- A cache of the converted world and car data, rebuilt automatically; once this build has written its own copy of
  an entry, other builds' copies unused for an hour are removed (docs/developing/asset-cache.md "Pruning").
- After the first frame, the files the next screens read (the boot movies, the main menu's car and showroom, the
  garage's platform, free roam's first files) are read ahead into the system's file cache on a low-priority
  thread that gives way to every load the player waits for (docs/developing/read-ahead.md; `NFSU2_READ_AHEAD=0` turns it off).
- A place's whole track is loaded at once. The original streams its sections into one fixed pool of 60000 KB (0x79DC5C; 43000 KB with two players, 36000 KB on L4RG), loads the sections ahead of the car first (the look-ahead 0x5E4F30: position + speed × 1.5 s, at most 100 m, inside trigger zones) and frees the oldest when it needs room. When its reads fall behind it stops the frame until the player's section is in (0x5E6C20), shows HUD_World_Loading in a race when a needed section would arrive in under 0.5 s (0x5DF820 / 0x5DF730), and draws a section only once it has loaded. With everything loaded none of these can happen; on a machine where the original's reads keep up (any current one) the frames are the same. Traced, not seen under Wine (**inferred** for the visible effect).
- Background and prefetch loading, with first-use graphics pipelines built before play, so transitions and first use do not stall.
- Less main-thread CPU per frame (menus, tuning screen and HUD no longer redo work every frame).
- Render-pass encoding spread over worker threads; a pipeline cache for the remaining pipelines.
- Faster texture pack loading through a cache of prepared arrays (only runs when a pack is on).
- Tiny invisible rounding is allowed where it is reported.

## 5. Known differences still being fixed

These still differ from the original. They are bugs, not choices (what you notice of each: README.md,
"Known issues"):

- **Random draws:** the draws are made at the original's places in its order (docs/original/rng.md): a
  race's set-up (line-up, looks, grid, world build, traffic) and free roam's entry match the
  original's draw for draw from the same state; still different are the front-end cars' render
  infos (one at Resume), some in-play audio draws and the traffic's route walk (docs/original/rng.md
  "Open"), so a session reaches those set-ups with another state and its picks still differ.
- **Physics:** a car held against a wall turns off it the same way as in the original, but leaves it
  sooner or later: from the second push of a hold the contacts' timing differs (docs/notes/parity/cornering-parity.md
  section 6).
- **AI:** a drag rival goes back to its lane a little more slowly after a shove and can be totaled by
  it, and Quick Race circuit traffic dodges and queues more (docs/original/coverage/, the gap lists).
