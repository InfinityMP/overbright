# Asset format: menus (FEng packages), fonts, HUD and front-end scenes

Status: **implemented for menu packages, fonts and the HUD layout**: the import writes every package and font of the
menu files as text (§2, §5), the game reads its menus from them when a base set holds them, and a mod pack changes
single elements ([Menus and fonts](../menus.md), §4). The garage platforms and environment maps (§3.5) are units of
the pages that own their items. Part of the [Overbright asset format](README.md); rules from [conventions.md](conventions.md),
[layout.md](layout.md), [layering.md](layering.md) and [residual.md](residual.md) apply and are not repeated.
Rule prefix: `UI`.

The original's menus and HUDs are **FEng packages**: trees of objects (images, strings, groups, movies) with
keyframed scripts and message responses, stored as tagged binary and mostly JDLZ- or HUFF-compressed. The format
keeps each package as one TOML object tree with every field, in the original object order, with the original ids
and hashes; scripts, events and responses are plain data. Values the original stores twice or can compute (sizes,
counts, type tables, name offsets) are not stored: a small encoder writes them, and the import proves that the
encoder gives back every package byte for byte. Fonts are glyph tables in TOML whose glyph pages are textures
([textures.md](textures.md)).

Schemas: [`fe-package`](schemas/fe-package.schema.json), [`font`](schemas/font.schema.json). Examples:
[`examples/ui/`](examples/ui/).

## 1. Scope

| Original | Reference install | Kind here | Engine reader today |
|---|---|---|---|
| FEng packages: chunk 0x30203 (plain) and 0x30210 (u32 hash, then a JDLZ or HUFF block) in `FRONTEND/FrontB.lzc` (137), `GLOBAL/GlobalB.lzc` (19), `GLOBAL/GLOBALA.BUN` (2), `GLOBAL/InGameCommon.lzc` (27), `GLOBAL/InGameRace.bun` (13), `InGameFreeRoam.bun` (1), `InGameDrag.bun` (14), `InGameDrift.bun` (14), `InGamePerformanceTuning.bun` (9) | 236 chunks (215 JDLZ, 6 HUFF, 15 plain), 206 distinct names; the 30 repeated copies are byte-identical (measured) | `ob.fe-package` | `crates/ob-formats/src/formats/feng.rs` |
| Fonts: chunk 0x30201 in `GLOBAL/GLOBALA.BUN` (1) and in every `LANGUAGES/<Lang>.bin` (6 or 7 each) | 87 chunks, 377,872 bytes, 15 distinct fonts | `ob.font` | `crates/ob-formats/src/formats/fe_font.rs` |
| The front-end asset set: which files the engine merges, in which order | 12 files (`asset_files(language)`: 11 shared, then the active language's text file) | rules, §3.3 | `crates/ob-assets/src/frontend/assets.rs` |
| HUD: packages, element tables, custom-gauge pictures | 4 single-player HUD packages, 8 split-screen ones, `HUD_World_Loading` | §3.4 (no kind of its own) | `crates/ob-menus/src/frontend/hud/mod.rs:50` |
| Garage platforms `FRONTEND/PLATFORMS/*.BIN`, environment maps `FRONTEND/ENVMAPS/*.bin` | 8 + 2 files | units, §3.5 | `src/garage.rs:570`, `crates/ob-formats/src/formats/magazines.rs:88` |

`GLOBAL/InGameCommon.bun` holds exactly the unpacked content of `InGameCommon.lzc`, and `GLOBALB.BUN` that of
`GlobalB.lzc` (measured); the index of the packed file says so (§2).

Not on this page:

- Every texture the menus and the HUD use (TPK chunks 0xB3300000 in the files above, `GLOBAL/HUD_CustomTextures_*.bin`,
  `LANGUAGES/LanguageTextures.bin` with the font glyph pages, the environment faces): [textures.md](textures.md).
- Solids in `FrontB.lzc`, `InGameCommon.*` and the platforms (0x80134000): [meshes.md](meshes.md). Camera tracks
  (0x8003B201, 0x8003B202) and the NIS start table (0x80037050): [animation.md](animation.md). Magazines
  (0x30230): [career.md](career.md). The track minimaps (`TRACKS/TRACKMAP*.BIN`): their pictures are
  [textures.md](textures.md)'s, their calibration (map edges, zoom, World Map window) is [career.md](career.md)'s
  (`ob.track-maps`).
- Data no kind owns yet, kept byte for byte in the residual ([README.md](README.md) §3, "Not yet owned by a
  kind"): the collision-audio stitch records (0x8003B500), the named car light setups (0x3B700 in `FrontB.lzc`,
  `crates/ob-render/src/render/native/car/lighting.rs:40`) and the particle effect descriptions (0x35021) in `Showroom.BIN`.
  `Showroom.BIN`'s placed emitters (0x35020, `src/particles/mod.rs`) are kept with them until a page takes them:
  [world.md](world.md) §3.4.6 decodes the emitters of regions only.
- Strings, credits and every other text: [text.md](text.md). Menu behaviour (which screen does what): engine code
  (docs/formats/front-end.md).

## 2. Files and keys

In a base set every menu file of the game has a folder of its own, in the unit that holds the file:

```text
<unit>/                            frontend, global, text-<language>
  ui/<file>/index.toml             ob.ui-file      what the file holds, in its order
  ui/<file>/packages/<NAME>.toml   ob.fe-package   one per menu package of the file
  ui/<file>/fonts/<name>.toml      ob.font         one per font of the file
  textures/…                       textures.md     its texture packs
```

`<file>` is the file's path in lower case, with `_` for every character that is no letter, digit or `-`, without the
extension, and with `_lzc` for a file that is packed as a whole: `ui/frontend_frontb_lzc/`, `ui/global_ingamerace/`,
`ui/languages_english/`. A package or font that several files hold is written for each of them. The copies of the
reference install are identical, and the files of a folder stand alone: a menu file the player replaces in the game
folder is read from there, and nothing of another file changes with it.

`index.toml` (schema [`ui-file`](schemas/ui-file.schema.json)) names the game file (`file`), how many texture packs it
holds (`texture_packs`), and its packages and fonts in the file's order (`packages`, `fonts`). For a packed file whose
content is that of the plain file beside it, it holds `same_as` with that file's path and nothing else.

In a mod pack the files are found by name, whichever game file holds the package:

```text
frontend/ui/packages/<NAME>.toml   ob.fe-package   the pack's changes of a package (§4)
frontend/ui/fonts/<name>.toml      ob.font         the pack's changes of a font, or a new one, for every language
text/<language>/fonts/<name>.toml  ob.font         the same for one language
frontend/ui/hud-layout.toml        ob.hud-layout   §3.6
frontend/platforms/<NAME>/…        meshes.md, textures.md   one garage platform (§3.5)
frontend/envmaps/<NAME>/…          textures.md     one environment map's six faces
```

| Key | Item | Notes |
|---|---|---|
| `fe-package:<NAME>` | a package | `NAME` without `.fng`, case as stored; the engine's package map uses the same key (`crates/ob-assets/src/frontend/assets.rs`). |
| `fe-object:<NAME>/0xID` | an object of a package | `ID` = the object's `id` (`OP` word 0) as 8 upper-case hex digits. Used by references and by the layering extension point (§4). |
| `font:<name>` | a font | Matched without case, by `fe_hash` of the name (`crates/ob-formats/src/formats/hash.rs:158`), as the engine looks fonts up (`crates/ob-assets/src/frontend/assets.rs`). Resolution order: the active language's `fonts/`, then `frontend/ui/fonts/` (§3.3). |
| `fe-platform:<NAME>` | the unit `frontend/platforms/<NAME>/` | `NAME` = the original file's stem (`Showroom`); the engine's table names (`SHOWROOM`, `src/garage.rs:52`) match it without case, as the original (choice: format rule; the original's layout is in docs/formats/)'s file lookup does (a file-name key, conventions §6.3, `CONV.13`). |
| `fe-envmap:<NAME>` | the unit `frontend/envmaps/<NAME>/` | Named by magazine records (`crates/ob-formats/src/formats/magazines.rs:77`). |

Object name hashes repeat inside 209 of the 236 package chunks (library instances share names); the `id` never
repeats within a package (measured), so it is the key.

## 3. Source form

### 3.1 Menu package (`ob.fe-package/1.0`)

**The original** (docs/formats/front-end.md "Front end", verified except noted): a tree of four-character tags
(`tag`, u32 size, body) whose `ObjD`, `Scrp`, `MsgR` and `PkgR` bodies are two-character tags (`tag`, u16 size,
body). Every shipped package follows one tag order (measured on all 236; the encoder writes it):

```text
FEn\xE7  PkHd  TypS  Res\xCC{ RsNm RsRq }  Obj\xCC{ Butn  FOb\xEA* }  [PkgR]  Targ
FOb\xEA  ObjD{ Ot Oh OP [PA] [If] [Sb St Sj Sl Sw SH] SA }  Scrp{ Sh [Sc] (FI To Kd)* [EV] }*  [MsgR]
MsgR, PkgR:  ( Mi MC (Ri Ru Rt)* )*
```

**Mapping.** Every tag and word maps to a field, a documented constant, or a derived value:

| Original | Field | Stored? |
|---|---|---|
| `FEn\xE7`, `Res\xCC`, `Obj\xCC`, `FOb\xEA` tag bytes | – | constants |
| `PkHd` words 0, 1 | – | constants 0x00020000, 0 |
| `PkHd` word 2 | – | derived: resource count |
| `PkHd` word 3 | `u_0x0c` | stored (open) |
| `PkHd` words 4, 5 | – | derived: name and path lengths including their NUL |
| `PkHd` +0x18 | `name`, `path` | stored; NUL-terminated, then zero bytes to a multiple of 4 (derived) |
| `TypS` | – | derived: (kind code, state bytes) for each object kind, in the order of each kind's first object |
| `RsNm` | `resource[].name` | stored; NUL-terminated in resource order, zero bytes to a multiple of 4 (derived) |
| `RsRq` | `resource[]` | count and name offsets derived; per entry `hash`, `kind`; three u32 words that are 0 (constant) |
| `Butn` | – | derived: one u32, the number of objects whose flags have bit 0x10000000 |
| `FOb\xEA` | `object[]` | stored, in file order |
| `Ot`, `Oh`, `OP`, `PA`, `If`, `SA` | `kind`, `name_hash`, (`id`, –, `flags`, `resource`), `parent`, `image_flags`, `state` | stored; `OP` word 1 is derived (= `Oh`) |
| `Sb`, `St`, `Sj`, `Sl`, `Sw`, `SH` | `text.sb`, `text.text`, `text.justify`, `text.leading`, `text.wrap_width`, `text.label_hash` | stored; `St` is UTF-16LE, NUL-terminated, zero bytes to a multiple of 4 (derived) |
| `Sh` | `name_hash`, `length_ms`, `flags` | stored; word 3 (track count) derived |
| `Sc`, `EV` | `chain`, `events` | stored |
| `FI`, `To`, `Kd` | `param`, (value size), `interpolation`, `mode`, `length_ms`; `target_word`; `base`, `keys` | stored; the value size is derived (4 × the number of `base` values); `Kd`'s first time word is the constant 0xFFFFFFFF |
| `Mi`, `MC`, `Ri`, `Ru`, `Rt` | `message`, –, `entries[i][0..3]` | stored; `MC` (entry count) derived |
| `Targ` | `targ` | stored (open) |

**Top level**

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `schema` | string | – | yes | – | `ob.fe-package/1.0` |
| `name` | string `[A-Za-z0-9_]{1,59}\.fng` | – | yes | – | The package's name as stored (`PkHd`). The file name is `name` without `.fng` (`UI.1`). |
| `path` | string ≤ 200, printable Latin-1 | – | no | `""` | The authoring path the original stores after the name. Not read by the engine. |
| `u_0x0c` | u32 | – | no | 0 | `PkHd` word 3. **Open.** |
| `targ` | array<u32> | – | yes | – | The `Targ` tag's words. **Open**; the first word is 0x00046354 in every shipped package. |
| `package_responses` | array<node> | – | no | absent | The `PkgR` message nodes (present in 208 packages). Absent = no `PkgR` tag. |
| `resource` | array<table> | – | no | `[]` | The resource requests; an object's `resource` is an index into this list. |
| `object` | array<table> | – | no | `[]` | The objects in file order. Order is data: the renderer and the message pump walk it (docs/formats/front-end.md "Layout"). |
| `extras` | table | – | no | – | conventions §9 |

**`resource[]`**

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `name` | string ≤ 255, printable ASCII | – | yes | – | The file name as authored (`MENU_BACK.tga`, `ConduitMdITC_TT21i.ffn`). Textures and fonts are found by `upper_hash` of the name without its extension (`crates/ob-assets/src/frontend/assets.rs`). |
| `kind` | enum | – | yes | – | `untextured` (0), `texture` (1), `font` (2), `movie` (4, **inferred** from the `.avi` names). |
| `hash` | hash32 | – | yes | – | `RsRq` word 0. For `untextured` it is `bin_hash` of the upper-case name; for the other kinds the derivation is **open** (228 of 2,978 match). Not read by Overbright. A pack's new resource may leave it out. |

**`object[]`**

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `id` | u32 | – | yes | – | `OP` word 0; the object's key (`fe-object:`). Events and focus refer to objects by it. |
| `name_hash` | hash32 | – | yes | – | `Oh`: `fe_hash` of the object's name (the screens find objects by it, `crates/ob-formats/src/formats/hash.rs:158`). |
| `name` | string ≤ 63, printable ASCII | – | no | – | The name when known (the list `crates/ob-asset-format/src/ui/names.txt`); `fe_hash(name)` MUST equal `name_hash` (`UI.10`). Informational. |
| `kind` | enum | – | yes | – | `Ot`: `image` 1, `string` 2, `model` 3, `list` 4, `group` 5, `code_list` 6, `movie` 7, `effect` 8, `colored_image` 9, `anim_image` 10, `simple_image` 11, `multi_image` 12. |
| `flags` | u32 | – | no | 0 | `OP` word 2. Bit 0 hidden at run time, 0x10000000 a button, 0x100000 a library instance, bit 31 a skipped group (docs/formats/front-end.md "Object"). |
| `resource` | u32 | – | yes | – | `OP` word 3: index into `resource` (every shipped object has one; groups point at the untextured request). |
| `parent` | u32 | – | no | absent | `PA`: the `id` of the group this object hangs from. Absent = no `PA` tag (a top-level object). Every shipped parent is an earlier `group` (measured). |
| `image_flags` | u32 | – | no | absent | `If`. Absent = no `If` tag. |
| `state` | table | – | yes | – | `SA`, the animatable state (below). |
| `text` | table | – | iff `kind = "string"` | – | The string tags (below). |
| `responses` | array<node> | – | no | absent | `MsgR` (at most one per object, measured). Absent = no `MsgR` tag. |
| `script` | array<table> | – | no | `[]` | `Scrp` tags in order. |
| `extras` | table | – | no | – | conventions §9 |

**`state`** (`SA`: 17 words; 21 with `uv`; 37 with `uv` and `corner_colors_bgra`; scripts address it by word
offset). All objects of one kind have the same state size (`UI.5`).

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `color_bgra` | array<i32>[4] | – | yes | – | Words 0–3: blue, green, red, alpha as integers, in the stored order. |
| `pivot` | vec3 | canvas px | yes | – | Words 4–6. |
| `position` | vec3 | canvas px | yes | – | Words 7–9 (the 640 × 480 canvas; z orders the draw). |
| `rotation` | vec4 | – | yes | – | Words 10–13, a quaternion x, y, z, w. |
| `size` | vec3 | – | yes | – | Words 14–16. |
| `uv` | vec4 | – | no | absent | Words 17–20: the texture rectangle (upper-left u, v, lower-right u, v). |
| `corner_colors_bgra` | array<array<i32>[4]>[4] | – | no | absent | Words 21–36: four corner colours of a coloured image. Requires `uv`. |

**Exception to conventions §5.3 and §5.4: values the original animates keep its own representation.** The state
is the block of words that scripts animate: a track names the first word it drives (`target_word`) and adds keyed
deltas to `base` word by word (colour tracks with negative integer steps, rotation tracks with quaternion
components). A `color` string or a 3×3 matrix would not be addressable by word, and converting a track's base and
deltas into them would not be exact in both directions (a matrix has no unique quaternion sign, a colour string has
no negative steps). So, normatively, and only for these fields:

- `color_bgra` and `corner_colors_bgra` are the stored `i32` words in the stored order (blue, green, red, alpha),
  not `color` strings; `rotation` is the stored quaternion (x, y, z, w), not a `mat3`. The same holds for the
  `base` and `delta` values of tracks (`track[]` below).
- Writers MUST write them as the original (choice: format rule; the original's layout is in docs/formats/)'s words; readers MUST NOT convert them before the scripts run, and
  refuse any other form (a `color` string, a matrix, Euler angles) with `UI.16`. Tools MAY show them as
  `#RRGGBBAA` colours and angles.

**`text`** (string objects)

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `text` | string ≤ 4,096 | – | yes | – | `St`, the text as authored (UTF-16 in the original; no shipped text has a surrogate), written as a basic string with escapes (conventions §3.2). The engine draws the screen's own text, else the label's string, else this text (`crates/ob-menus/src/frontend/feng/layout/mod.rs:285`; docs/formats/front-end.md "Layout" for the original's flag). |
| `label_hash` | hash32 | – | yes | – | `SH`: the label looked up in the active language ([text.md](text.md) §3.8). |
| `label` | string `[A-Za-z0-9_]{1,63}` | – | no | – | The label name when known (same list). |
| `justify` | u32 | – | no | 0 | `Sj` (`crates/ob-menus/src/frontend/feng/text.rs:74`): 1 centres lines on the origin, 2 ends them there, 4 centres the block vertically, 8 ends it there. |
| `leading` | i32 | px | no | 0 | `Sl`. |
| `wrap_width` | u32 | px | no | 0 | `Sw`. |
| `sb` | u32 | – | yes | – | `Sb`. **Open**: values 0x10–0x1000, which look like a text buffer size [guess]; not read by Overbright. |

**`script[]`**

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `name_hash` | hash32 | – | yes | – | `Sh` word 0, `bin_hash` of the name (`INIT` = `0x001744B3`). Unique per object (measured): the script's key. |
| `name` | string ≤ 63 | – | no | – | The name when known; `fe_hash(name)` MUST equal `name_hash`. |
| `length_ms` | u32 | ms (package clock) | yes | – | `Sh` word 1. The package clock runs 1.2 × real time (`crates/ob-menus/src/frontend/feng/script.rs:30`). |
| `flags` | u32 | – | no | 0 | `Sh` word 2; `flags & 3` is the end mode (0 hold, 1 loop, 2 ping-pong). |
| `chain` | hash32 | – | no | absent | `Sc`: the script of the same object that runs when this one ends. Absent = no `Sc` tag. |
| `events` | array<event> | – | no | absent | `EV`, in order. Absent = no `EV` tag. |
| `track` | array<table> | – | no | `[]` | `FI`, `To`, `Kd` triples in order. |

**`track[]`**

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `param` | u8 | – | yes | – | `FI` byte 0, the value type: 1 integer, 2 float, 3 vec2, 4 vec3, 5 quaternion (x, y, z, w), 6 colour (B, G, R, A integers). Shipped: 3, 4, 5, 6. |
| `interpolation` | u8 | – | no | 1 | `FI` byte 2: 0 step, 1 linear, 3 linear re-based at start (one shipped track). |
| `mode` | u8 | – | no | 0 | `FI` byte 3: bits 0–6 the loop mode (0 clamp, 1 loop, 2 ping-pong), bit 7 "done" (set on 5,028 key-less tracks). |
| `length_ms` | u32 < 2²⁴ | ms | yes | – | `FI` bytes 4–7 (24 bits read; the high byte is 0 in every shipped track). |
| `target_word` | u32 ≤ 36 | – | yes | – | `To`: the first `state` word the track drives. |
| `base` | array<number>[1..4] | – | yes | – | The value at time −1 (`Kd`'s first key). |
| `keys` | array<key> | – | no | `[]` | `{ time_ms = u32, delta = [..] }`: deltas from `base`, in stored order; `delta` has as many values as `base`. |

Value typing (`UI.7`): for `param` 1 and 6 every value is an `i32` (colour steps may be negative); for 2–5 an
`f32` (conventions §3.4: shortest round-trip decimal, `-0.0` kept: 1,373 shipped values are negative zero); any
other `param` stores the words as `u32`.

**`event`**: `{ message = hash32, target = i32, time_ms = u32 }` (`EV`, 12 bytes). `target` 0 broadcasts; −1
calls the screen's code; −4, −5, −6 pick other routes; any other value is an object `id` (docs/formats/front-end.md
"Scripts").

**`node`** (`responses`, `package_responses`): `{ message = hash32, entries = [[type, arg1, arg2], …] }`, each
entry three u32 (`Ri`, `Ru`, `Rt`). Messages are unique per list (measured). The entry types are documented in
docs/formats/front-end.md "Message responses".

**Limits** (beyond conventions §10): ≤ 65,535 objects (shipped maximum 375), ≤ 4,096 resources, ≤ 1,024 scripts per
object and tracks per script; every two-character tag MUST encode to ≤ 65,535 bytes (`UI.9`: a track's keys,
a script's events); a pack's package file ≤ 4 MiB and font file ≤ 1 MiB (the largest shipped package is under 1 MB as TOML).

**Example** (shortened from [`examples/ui/frontend/ui/packages/UI_DemoDialog.toml`](examples/ui/frontend/ui/packages/UI_DemoDialog.toml)):

```toml
schema = "ob.fe-package/1.0"
name = "UI_DemoDialog.fng"
path = "fe\\ui_demodialog.fng"
targ = [0x00046354, 0]
package_responses = [
  { message = "0xBDFD2DF9", entries = [[0x00000001, 0x35F8620B, 0x00000000]] },
]

[[resource]]
name = "DEMO_BACKING.tga"
kind = "texture"
hash = "0x7A0C51E2"

[[object]]
id = 2
name_hash = "0xB94E5A33"
name = "DemoBacking"
kind = "image"
resource = 1
parent = 1
image_flags = 0x00000000

[object.state]
color_bgra = [255, 255, 255, 0]
pivot = [0.0, 0.0, 0.0]
position = [0.0, -12.5, 10.0]
rotation = [0.0, 0.0, 0.0, 1.0]
size = [400.0, 160.0, 1.0]
uv = [0.0, 0.0, 1.0, 0.625]

[[object.script]]
name_hash = "0x5B0D9106"
name = "FADEIN"
length_ms = 200
events = [{ message = "0x35F8620B", target = -1, time_ms = 200 }]

[[object.script.track]]
param = 6
length_ms = 200
target_word = 0
base = [255, 255, 255, 0]
keys = [
  { time_ms = 0, delta = [0, 0, 0, 0] },
  { time_ms = 200, delta = [0, 0, 0, 255] },
]
```

### 3.2 Font (`ob.font/1.0`)

**The original** chunk 0x30201 (verified against the renderer: 0x51BDC0, 0x51BFC0, 0x6F45F0; docs/formats/front-end.md
"Fonts"; the layout of the open bytes measured on all 87 chunks). `FNTF` offsets are counted from the `FNTF`
magic, as the docs count them, and name the `u_0xNN` fields.

| Offset | Size | Type | Field | Unit | Notes |
|---|---|---|---|---|---|
| 0x000 | 256 | char[256] | name block | – | NUL-separated: `name`, then the `source` strings; zero-filled (derived) |
| 0x100 | 256 | char[256] | texture block | – | `texture`, then the `texture_source` strings; zero-filled (derived) |
| 0x200 | 4 | char[4] | magic | – | `FNTF` |
| 0x204 | 4 | u32 | `u_0x04` | – | open |
| 0x208 | 2 | u16 | `u_0x08` | – | open (0x019E or 0x016E) |
| 0x20A | 2 | u16 | glyph count | – | derived |
| 0x20C | 4 | u32 | `flags` | – | bit 0x40000: 16-byte glyphs (set in every shipped font; required, `UI.11`) |
| 0x210 | 2 | u16 | `u_0x10` | – | open (0) |
| 0x212 | 2 | u16 | `u_0x12` | – | open; not the line height |
| 0x214 | 4 | u32 | glyph table offset | – | 0x80 (constant) |
| 0x218 | 4 | u32 | kerning table offset | – | 0x80 + 16 × glyphs when any glyph has pairs, else 0 (derived) |
| 0x21C | 4 | u32 | `FNTF` size | bytes | from the magic to the chunk's end (derived) |
| 0x220 | 4 | u32 | `u_0x20` | – | open (0xFFFFFFFF) |
| 0x224 | 4 | i32 | `line_height_px` | px | |
| 0x228 | 4 | u32 | `u_0x28` | – | open (0) |
| 0x22C | 4 | f32 | `u_0x2c` | – | open (1.0) |
| 0x230 | 4 | u32 | `u_0x30` | – | open: the `FNTF` offset of a 32-byte record in the tail, or the bits of 0.5 |
| 0x234 | 4 | u32 | `u_0x34` | – | open: 0x7F, or the bits of 0.5 |
| 0x238 | 4 | f32 | `u_0x38` | – | open (1.0) |
| 0x23C | 4 | f32 | `u_0x3c` | – | open (1.0) |
| 0x240 | 4 | f32 | `inv_texture_width` | 1/px | 1 / the glyph page's width |
| 0x244 | 4 | f32 | `inv_texture_height` | 1/px | 1 / its height |
| 0x248 | 4 | u32 | `u_0x48` | – | open (1) |
| 0x24C | 52 | u32[13] | `u_0x4c` | – | open (zero, except the word at `FNTF`+0x5C = 1 in most fonts) |
| 0x280 | 16·n | glyph[n] | `glyph` | – | ascending `code` |
| … | 4 | u32 | pair count | – | present iff any glyph has pairs (derived) |
| … | 4·k | pair[k] | `glyph[].kerning` | – | grouped per glyph, in glyph order (derived offsets) |
| … | rest | u8[] | `tail` | – | open; 0–144 bytes shipped |

Glyph (16 bytes, alignment 2): 0x0 u16 `code`; 0x2 u8 `width_px`; 0x3 u8 `height_px`; 0x4 u16 `x_px`; 0x6 u16
`y_px`; 0x8 u8 `pad` (0 in all 10,156 shipped glyphs); 0x9 i8 `x_offset_px`; 0xA i8 `y_offset_px`; 0xB u8 pair
count (derived); 0xC u16 first pair (derived: the running sum, 0 in a glyph without pairs); 0xE i16 `advance_px`. Kerning pair (4 bytes):
u16 previous character, i8 adjust (px), u8 the low byte of the owning glyph's code (derived; true for all 3,233
shipped pairs).

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `schema` | string | – | yes | – | `ob.font/1.0` |
| `op` | enum | – | no | `merge` | layering.md §3.1 (packs) |
| `name` | name | – | yes | – | The font's name (`conduitmditc_tt14i`); the key `font:<name>`. |
| `source`, `texture_source` | array<string> | – | no | `[]` | The further strings of the two blocks (`bin` and a cut authoring file name; `bmp` and another). **Open**: not read. |
| `texture` | name | – | yes | – | The glyph page's texture name; it resolves to `texture:` + `upper_hash(texture)` ([textures.md](textures.md); the shipped pages are in `LANGUAGES/LanguageTextures.bin`). |
| `line_height_px` | i32 | px | yes | – | Read by the renderer (0x51BDC0). |
| `flags` | u32 | – | no | 0x00040009 | See the layout. |
| `inv_texture_width`, `inv_texture_height` | f32 | 1/px | yes | – | The reader takes 1 / value, 256 when not positive (`crates/ob-formats/src/formats/fe_font.rs`). |
| `u_0x04` … `u_0x48` | as the layout | – | no | the shipped constant shown in the layout, else 0 | Open words. |
| `u_0x4c` | array<u32>[13] | – | no | zeros | Open words. |
| `tail` | bytes | – | no | `"hex:"` | Open. |
| `glyph` | array<table> | – | yes | – | Keyed by `code` (u16, a UTF-16 code unit). Fields `width_px`, `height_px` (u8), `x_px`, `y_px` (u16), `x_offset_px`, `y_offset_px` (i8, default 0), `advance_px` (i16), `kerning` (array of `[previous u16, adjust_px i8]`, default `[]`). |

"Req." applies to a font that a base set holds or a pack adds (`op = "add"`); a `merge` entry holds only the
fields it changes (layering.md §3.1), so the schema requires only `schema` and `name`.

Example: [`examples/ui/frontend/ui/fonts/demo_font.toml`](examples/ui/frontend/ui/fonts/demo_font.toml).

### 3.3 The front-end asset set (normative for readers)

The engine builds one front-end asset set at start (`crates/ob-assets/src/frontend/assets.rs`). With the base set alone it MUST
get exactly what it gets from the original files today:

1. **Packages**: every `fe-package` item, keyed by name without `.fng`. The first file in `asset_files`
   (`frontend::assets`) order wins a name; a file's own list (`index.toml`) gives its names without reading the packages.
2. **Textures**: the UI texture sets of [textures.md](textures.md) in the original file order (`FrontB.lzc`,
   `GlobalB.lzc`, `GLOBALA.BUN`, `InGameCommon.lzc`, the four `InGame*.bun`, `InGamePerformanceTuning.bun`,
   `HUD_CustomTextures_ALL.bin`, `LanguageTextures.bin`): the first set holding a name wins, except that an in-game
   set's copy that differs in blend, size or pixels is kept under the alias `rotl(hash, 16) ^ 0x1A6E5EED`
   (`crates/ob-assets/src/frontend/assets.rs`). The set order and the in-game flag are therefore data the texture sets
   MUST keep.
3. **Fonts**: the shared fonts, then the active language's fonts; a language font replaces a shared one with the
   same `fe_hash` (today `English.bin`'s fonts are read after `GLOBALA.BUN`'s, `crates/ob-assets/src/frontend/assets.rs`).
4. **Strings**: the active language's table with the fallback of [text.md](text.md) §3.8.
5. **Resources** resolve by `upper_hash` of the name without extension: textures among the merged sets, fonts
   among the merged fonts. A string whose font resolves to nothing is not drawn.

### 3.4 The HUD: what is data and what is engine

| Part | Where | Notes |
|---|---|---|
| Every HUD object's position, size, colour, rotation, texture rectangle, show/hide/flash scripts, label and font | FEng packages (this page): `HUD_SingleRace` (`InGameRace`, `InGameFreeRoam`), `HUD_Short_Track` (`InGameRace`), `HUD_Drag`, `HUD_Drift`, `2PHudTop`/`2PHudBot` and their `_DRAG`, `_DRIFT`, `_OUTRUN` forms, `HUD_World_Loading` | Native positions are package data, not code. |
| Pictures: gauges, needles, the custom-gauge sets | texture sets ([textures.md](textures.md)): the in-game sets and `GLOBAL/HUD_CustomTextures_00…10`, `_ALL` | |
| Which package a race mode uses | engine code: `crates/ob-menus/src/frontend/hud/mod.rs:56` | |
| Which objects make up each HUD element and its feature mask; screen offsets such as the custom-gauge highlight's (21, 130) | engine code: `crates/ob-menus/src/frontend/hud/elements.rs:53`, `crates/ob-menus/src/frontend/custom_hud.rs:33` (constants traced from the executable; [engine-tables.md](engine-tables.md)) | |
| The minimap's calibration per track | career data ([career.md](career.md)) | The HUD mod changes these (§4). |
| Placement on screens wider than 4:3 | engine code: `crates/ob-menus/src/frontend/enh/widescreen.rs:38` | An Overbright rule; nothing moves at 4:3. |

A pack changes the HUD through `ob.hud-layout/1.0` (§3.6: where an object is, how big, whether it shows) or through its
package (§4: any field, scripts and texts included); the native placement stays the default. An object may also name an
`anchor` (§3.6): the side of a wide screen its element sticks to.

### 3.5 Garage platforms and environment maps

Front-end data whose items are stored by other pages. Each is a sub-unit of `frontend/` that the engine loads
whole, as the original (choice: format rule; the original's layout is in docs/formats/) loads the whole file:

| Unit | Original | Bytes | Contents (measured) | Read by |
|---|---|---|---|---|
| `frontend/platforms/AudioShop01/` | `FRONTEND/PLATFORMS/AudioShop01.BIN` | 3,080,192 | 6 solids, 2 texture packs (26 textures) | `src/garage.rs:570` |
| `…/CarLot01/` | `CarLot01.BIN` | 3,797,632 | 6 solids, 2 packs (32) | same |
| `…/Crib01/` | `Crib01.BIN` | 3,161,088 | 6 solids, 2 packs (23) | same |
| `…/MegaloShop01/` | `MegaloShop01.BIN` | 3,760,640 | 6 solids, 2 packs (28) | same |
| `…/PaintShop01/` | `PaintShop01.BIN` | 3,042,304 | 6 solids, 2 packs (29) | same |
| `…/PartsShop01/` | `PartsShop01.BIN` | 4,075,520 | 6 solids, 2 packs (35) | same |
| `…/PerfShop01/` | `PerfShop01.BIN` | 2,910,848 | 6 solids, 2 packs (24) | same |
| `…/Showroom/` | `Showroom.BIN` | 3,989,168 | 6 solids, 2 packs (50), a texture animation, particle descriptions and emitters | same |
| `frontend/envmaps/ElaborareGT/` | `FRONTEND/ENVMAPS/ElaborareGT.bin` | 2,098,176 | 1 pack, the six faces | `crates/ob-formats/src/formats/magazines.rs:88` |
| `frontend/envmaps/Showroom/` | `FRONTEND/ENVMAPS/Showroom.bin` | 2,098,176 | 1 pack, the six faces | same |

The solids (DISC01–03, BACKDROP, BACKDROP_FLOOR, PLATFORMBASE) follow [meshes.md](meshes.md); the texture packs,
the six environment faces (named `XPOS` … `ZNEG` and found by name hash in the unit, `crates/ob-formats/src/formats/magazines.rs:83`)
and the texture animation follow [textures.md](textures.md). `FRONTEND/FRONTA.BUN` is empty (0 bytes): the
residual records it.

### 3.6 HUD layout (`ob.hud-layout/1.0`)

A pack's `frontend/ui/hud-layout.toml` changes single HUD objects on top of the package's own values. The user page
is [docs/modding/hud-layout.md](../hud-layout.md).

```toml
schema = "ob.hud-layout/1.0"

[object."HUD_SingleRace/0x0000AB12"]   # <PACKAGE>/0x<ID>: the package name without .fng, the object's id (OP word 0)
dx = 12.0          # canvas pixels added to the object's position
dy = -8.0
scale = 1.25       # multiplies the object's size, so its children's too
hidden = false     # true: the object and its children are not drawn
anchor = "left"    # top-level objects: the side of a wide screen the element sticks to
```

| Field | Type | Unit | Req. | Default | Meaning |
|---|---|---|---|---|---|
| `schema` | string | – | yes | – | `ob.hud-layout/1.0` |
| `object` | table of tables | – | no | empty | Key `<PACKAGE>/0x<ID>` (`fe-object` key of §2 with the package first): `[A-Za-z0-9_]{1,59}`, `/0x`, up to 8 hex digits. |
| `dx`, `dy` | number | canvas pixel | no | 0 | Within ±4096. The canvas is the package's own 640 × 480; on wider screens the element's place strip moves with it as without a layout. |
| `scale` | number | factor | no | 1 | From 0.05 to 20. |
| `hidden` | bool | – | no | false | |
| `anchor` | string | – | no | native rule | `left`, `right`, `top`, `bottom`, `centre` (`center`, `middle`), or a vertical and a horizontal word joined by `-` (`top-left`, `bottom-centre`). Counts on a top-level object, for the whole element; elsewhere ignored. Nothing moves at 4:3. |

Rules, as the engine applies them:

- The file is read from every mounted pack, weakest first; a stronger pack's entry for an object replaces a weaker
  pack's whole entry (the entry, not its fields). No pack, or no file, is the native layout: the engine reads nothing
  and the quads are bit for bit those of the package alone, which a test holds (an entry that names every object and
  changes none draws the same quads as no file).
- The change is applied where the package's objects are placed, after the screen's own code set position and size, so
  it holds through every script and every HUD update.
- A file larger than 1 MiB, with another `schema`, or that is not TOML is not used at all; the log names the pack and
  the reason and the HUD keeps its own layout. A wrong entry (bad key, a value out of range, an unknown field) is left
  out alone, named in the log. An entry whose id is no object of its package is not used and is logged once per
  package.
- The file does not change the game's behaviour: only where and how big objects are drawn, and whether.

## 4. Layering

| Kind | `merge` | `add` | `replace` | `disabled` | Clash key |
|---|---|---|---|---|---|
| `fe-package` | yes, field by field (below) | yes, but only a screen the engine knows is ever shown | yes | refused for packages; allowed for objects, scripts, tracks and responses | (package, object `id`, field) |
| `font` | yes: fields; `glyph` is a keyed list (key `code`) | yes: a new name, in `frontend/ui/fonts/` or a language's `fonts/` | yes | refused for fonts; allowed for glyphs | (unit, font name, field or glyph `code`) |
| platforms, environment maps | their items per [meshes.md](meshes.md) and [textures.md](textures.md) | refused (`MRG.3`): a new platform needs engine code | – | – | – |

- **How it is applied**: to the packages and fonts the game has loaded, after the files are merged (§3.3), so a pack
  works the same with a base set and without one. Weakest pack first; a stronger pack changes what the weaker one
  left. With no such file nothing is touched.
- **What a package file names** (`ob.fe-package/1.1`; `op` as in layering.md §3.1 at every level):

  | List | Key | `merge` | `add` | `disabled = true` |
  |---|---|---|---|---|
  | `object` | `id` | the plain fields, `state` and `text` field by field, `script` and `responses` by their keys. `kind` stays, and a `name_hash` MUST be the object's (`UI.10`) | after the package's objects, so no original object moves in the draw order; the required fields of §3.1 | the object and everything under it is not drawn (it keeps its place, its scripts run and messages reach it) |
  | `script` | `name_hash` (or `name`) | its fields; `events` as a whole | `length_ms` is required | the object has no such script: starting it does nothing |
  | `track` | `param` and `target_word` | its fields; `keys` as a whole | `length_ms` and `base` are required | the script has no such track |
  | `responses` | `message` | the entries as a whole; a message not answered before is added | – | the message is not answered |
  | `resource` | `name` | a name the package has is left alone, another is added at the end of the list | same | – |

  An object's `resource` may be the resource's name in place of its index, so a pack need not count. `path`, `targ`,
  `u_0x0c` and `package_responses` are read and have no effect. Ids of added objects SHOULD be 0x80000000 or higher.
- **A wrong entry is left out alone**: an object entry that breaks a rule (with everything in it), a resource, a glyph.
  A file that is not TOML, has another schema, names a package the game does not have (`MRG.1`) or an unknown key at the
  top is not used at all. The log says each once, with pack, file, place and rule; `hud art` and Studio list them.
- **Glyph list**: a disabled glyph is left out of the font (the character then draws nothing, as for any missing
  code). The font's open words and `source` strings have no effect in a pack. No wildcard units.
- **Binary fonts**: a pack may also hold the body of the game's font chunk as `<name>.bin` ([HUD layout](../hud-layout.md),
  "UI art"); it replaces the font, and the same pack's `.toml` files apply over it.
- **The HUD mod** (today's registry, layering.md §7) is mounted as the legacy pack `hud-mod`: its pictures are
  texture overrides by hash (595 HUD and 115 map pictures, `src/hud_mod.rs:45`); its map calibration rows
  (`map-overrides.tsv`: `TrackMapCalibrationOffsetX/Y`, `TrackMapCalibrationZoomIn`, `MenuMapZoomOffsetX/Y`,
  `MenuMapZoomWidth` per track number, `crates/ob-menus/src/frontend/enh/map_pack.rs:8`) become field merges of the career data's
  track records ([career.md](career.md)), applied only for tracks whose map picture the pack also replaces (the
  rule of `crates/ob-menus/src/frontend/enh/map_pack.rs:41`). Off unless the player enables it, as today.

## 5. Import

The kinds `ui` (units `frontend`, `global` and `text-<language>`) and `ui-globalb` (`GLOBALB.BUN` and `GlobalB.lzc`, with
the cars kind, which owns the rest of that file) read each menu file, unpacked where it is packed as a whole, and walk
its chunks.

1. 0x30210: unpack the JDLZ or HUFF block. Decode the tag tree into the model of §3.1. `label` and `name` come from the
   list of names where the hashes match.
2. Write the text, read it back, encode the model and compare with the unpacked bytes (Eq2). That covers the canonical tag
   order, every constant and every derived value at once.
3. Each 0x30201 chunk is decoded (§3.2), written, read back, encoded and compared in the same way.
4. A file is written whole or not at all: when one of its packages or fonts fails (`UI.14`), or two have one name
   (`UI.13`), the file has no items and stays in the residual, and the game reads the original. None fails in the
   reference install.
5. Residual map: a 0x30203 or 0x30201 chunk is one `decoded` node with `proof = "bytes"`: nothing of it is stored
   beside the text. A 0x30210 chunk is `decoded` with `proof = "values"`: no compressor gives the game's own stream back,
   so the packed chunk is kept as the node's shadow ([residual.md](residual.md)). A file packed as a whole is kept as it
   is beside its items.

`FrontB.lzc`'s texture packs are written by the kind `textures-frontb` in the form of [textures.md](textures.md): the
textures kind reads plain files only.

**Platforms and environment maps**: their chunks go to [meshes.md](meshes.md) and [textures.md](textures.md);
the importer makes the units of §3.5.

## 6. Equality and verification

| Item | Level | Proof at import | Shadow |
|---|---|---|---|
| `fe-package` | Eq2 on the unpacked package, hence Eq1 | the encoder rebuilds the unpacked bytes (all 282 package chunks of the reference install, every language and the packed copies counted) | the packed chunk, for the 0x30210 chunks |
| `font` | Eq2, hence Eq1 | the encoder rebuilds the chunk (all 87) | none |
| the front-end asset set | Eq1 | the packages, textures, fonts and strings `Assets` holds from a mounted base set equal those from the original files (a test over the reference install) | – |

Gates ([parity.md](parity.md) §3), baselines recorded from the original files first: every menu and HUD shot
(`--shot main|career|explore|race|qrstart|drift|drag|…` and the options pages) at every resolution of the matrix;
the Credits screen; a test that hashes each package's `Package` model (`crates/ob-formats/src/formats/feng_data.rs`), each
`Font` and the string map.

## 7. Reading speed

The texts are read at every start; there is no cooked form. Three things keep that as fast as reading the original:
a file's `index.toml` says which names it holds, so only the copy of a package the game uses is read; the packages of all
files are read side by side on every core; and the texts go through a reader for the subset of TOML the writer uses, the
general TOML parser taking over for anything else (a hand-made file may use all of TOML). Both give the same tree,
which a test checks on every package and font. The texture blocks are used in place from the base set. Times: §11.

## 8. Errors

<!-- generated:rules -->
| Rule | Text |
|---|---|
| UI.1 | A package `name` that breaks its pattern, or a package file not named after it. |
| UI.2 | Two objects with one `id` in a package; two scripts with one `name_hash` on an object; two nodes with one `message` in a response list. |
| UI.3 | A `parent` that names no earlier `group` object of the package. |
| UI.4 | A `resource` index outside the resource list. |
| UI.5 | A `state` of the wrong shape: `corner_colors_bgra` without `uv`, or two objects of one kind with different state sizes. |
| UI.6 | `text` on an object that is not a string, or a string object without it. |
| UI.7 | A track whose `delta` lengths differ from `base`, whose values have the wrong type for its `param`, whose `target_word` plus value count passes the state's words, or whose `length_ms` is ≥ 2²⁴. |
| UI.8 | A `chain` that names no script of the same object. |
| UI.9 | A two-character tag that would encode to more than 65,535 bytes. |
| UI.10 | A `name` or `label` whose hash differs from the stored hash (`fe_hash` for objects and scripts; `bin_hash` of the label or of its upper-case form for labels). |
| UI.11 | A font with glyph codes not strictly ascending, more than 255 pairs on a glyph, `flags` without bit 0x40000, name or texture blocks over 256 bytes with their NULs, or a `tail` over 4,096 bytes. |
| UI.12 | A font `texture` that resolves to no texture in the layer stack. |
| UI.13 | (import) Two packages or two fonts of one name, letter case aside, in one menu file: the file is kept whole. |
| UI.14 | (import) A package or font chunk the model cannot represent exactly: its file is kept whole. |
| UI.15 | Not raised: every menu file keeps its own copy of a package, and the first in the load order is the one the game uses (§3.3). |
| UI.16 | A `state` colour or rotation, or a track's `base` or `delta`, in another form than the original's words (§3.1, "Exception to conventions §5.3 and §5.4"): a `color` string, a matrix, Euler angles. |
<!-- /generated -->

Warning (never stops a pack): a package resource of kind `font` or `texture` that resolves to nothing. The shipped
`HUD_Drift` and `HUD_Short_Track` each have one such font resource (`FONT_IMPACTHUD`, used by two string objects
each): those strings are not drawn.

## 9. Versioning and extension

- Minor versions add optional fields: names for the open words when they are traced (`Sb`, `PkHd` word 3, `Targ`,
  the font header words).
- `ob.fe-package/1.1` adds what a mod pack's changes need (§4): `op`, `disabled`, and a resource by its name.
- **HUD layout**: `ob.hud-layout/1.0` (§3.6) gives offsets, sizes, visibility and an anchor (left, centre, right × top, middle,
  bottom) per object, so a layout holds on every screen shape; a base set never contains it, so
  native placement is unchanged.
- New screens need engine code: a package a pack adds is loaded, and shown only where the engine asks for its name.

## 10. Open points

- `Sb` (`text.sb`): the docs describe alignment flags under `Sb` while the reader takes alignment from `Sj`
  (`crates/ob-menus/src/frontend/feng/text.rs:74`); the stored `Sb` values look like buffer sizes [guess]. To trace.
- `PkHd` word 3, the `Targ` words, the resource `hash` of textured, font and movie requests, resource kind 4
  (**inferred** "movie").
- The open font words (`u_0x04`, `u_0x08`, `u_0x10`, `u_0x12`, `u_0x30`, `u_0x34`, the trailing 32-byte record in
  `tail`, which begins with `{`).
- **Language fonts**: packages name `ConduitMdITC_TT14i`, while the Korean, Chinese, Japanese and Thai files hold
  `conduitmditc_tt14i_<language>` faces; how the original substitutes them (0x51BDC0's table 0x7F918C) is open
  until the original's language selection is traced. Until then the engine uses the language's fonts by exact
  name only.
- Whether the original reads `InGameCommon.bun` [to verify]. Overbright reads only the `.lzc`.

## 11. Sizes and timing

Text of the base set, before the bundle's compression: the menu files of the frontend unit 13.7 MB (138 items), of the
global unit without `GLOBALB.BUN` 6.7 MB (90 items), the language files 2.2 MB (101 items). The textures of
`FrontB.lzc` are 4.7 MB (501 items).

Load times (load-speed gate, `scripts/checks/loadgate.sh`; a development build, 14 runs a side, medians in ms), the
same game on a base set without and with these kinds:

| | without | with |
|---|---|---|
| start to the first frame | 142 | 133 |
| start to the title | 170 | 164 |
| start to the title, four cores | 248 | 244 |

The gate finds no load slower. A start from a base set is about 25 ms longer than one from the original's folder: the
car data still reads `GLOBALB.BUN` whole, which the layer rebuilds from the open files.
