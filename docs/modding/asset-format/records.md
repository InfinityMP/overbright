# Asset format: record overlays (single fields of the game's own records)

Status: **implemented** for the car type records, the performance packages, the preset rides and the career's records
(`crates/ob-asset-format/src/records.rs`, `career.rs`). Part of the
[Overbright asset format](README.md); rules from [conventions.md](conventions.md) and [layering.md](layering.md)
apply and are not repeated.

Rule prefix: `REC`.

## 1. Scope

A mod pack changes **single fields** of records the game reads without carrying the record. The kinds are the three below, the career's eight, the magazines' and free roam's two (`place`, `district`):

| Kind | Records | Name of a record | Read where the game reads them |
|---|---|---|---|
| `car` | the 0x890-byte car type record of each car type (GLOBALB chunk 0x34600): body, wheels, tyres, suspension, gearbox, engine curves, aero, brakes, nitrous, class ([cars.md](cars.md) §3). It holds the car's handling: there is no separate handling record | the car type's name (`350Z`) | `ob_assets::car::parse_car_types`, `car_type_records`, `parse_car_type_upgraded`, `parse_car_type_tuned`, `tuned_record` |
| `part` | the 30 performance packages of 0x17C bytes (career chunk 0x34A15, docs/formats/cars-1.md "Performance upgrades"): up to four parts each, with price and four gains | `<category>-<level>` (`engine-2`; categories `weight transmission nitrous engine turbo suspension brakes ecu tires aero` by number 0–9) | `ob_assets::performance::parse` |
| `preset` | the preset rides of 0x338 bytes (GLOBALB chunk 0x30220): named cars with their parts, the cars the front end and races start from | the ride's name at +0x28 (`DDAY_PLAYER_CAR`) | `ob_assets::car::parse_presets` | The overlay names the record, the field and the new value; the
game applies the overlays of the packs that are on, after it reads a record and before it uses it, in load order.

The career's kinds (the fields are [career.md](career.md)'s **M** fields; the names are the records' own, and a field's
place in its record is `ob_asset_format::career`'s layout):

| Kind | Records | Name of a record | Read where the game reads them |
|---|---|---|---|
| `event` | 224 events of 0x88 bytes (career chunk 0x34A11): `purse`, `traffic`, `throttle`, `race.<k>.laps` | the event's name from the string pool (`event:S2_CIRCUIT_3`) | `CareerData::load` |
| `stage` | 6 stages of 0x50 bytes (0x34A18): `outrun_bank`, `cover_cash`, `skill_wins`, `skill.0`, `skill.1` | the stage number (`stage:2`) | `CareerData::load` |
| `sponsor` | 20 sponsors of 0x10 bytes (0x34A19): `purse`, `bonus` | the sponsor's name | `CareerData::load` |
| `milestone` | 30 milestones of 0x40 bytes (0x34A16): `cash` | the milestone's name | `CareerData::load` |
| `cash-pickup` | 59 hidden cash pickups of 0x0C bytes (0x34A1E): `cash` | the save's flag number (`cash-pickup:12`) | `CareerData::load` |
| `challenge` | 28 world challenges of 0x18 bytes (0x34A1B): `time_s` | the challenge's name | `CareerData::load` |
| `trick` | 39 style tricks of 0x30 bytes (0x34A07): `min_time`, `timeout_s`, `threshold`, `cap`, `max_multiplier`, `multiplier_step`, `points`, `max_count` | the trick's index (`trick:3`) | `ob_sim::drift::parse_tricks` |
| `track` | 131 track records of 0x128 bytes (0x34201): `hidden`, `default_record_ms.<k>`, `traffic.<k>`, `start_gap_m.<k>`, `drag_fill_m.<k>`, `traffic_with.<k>`, `map_left`, `map_top`, `map_size`, `map_zoom`, `map_window.<k>`, `map_window_fixed` | the track number (`track:4014`; a number two records share applies to both) | `CareerData::load` |

A place (`place`, [career.md §12.5](career.md#125-moved-places-the-place-overlay)): a shop, the garage, a car lot or a
race start, named by its shop's name (`CRIB_1`, `CC_CAR_LOT_1`) or its race start trigger's (`EV_12`). Its fields are
`x`, `y`, `z` (where the place's trigger stands, in metres), `heading` (degrees, the turn of the car's drive-in marker) and
`gps.x`, `gps.y`, `gps.z` (where the GPS aims, as an offset from the place); the game moves the trigger's box and polygon,
the marker and the shop's glow, ring and smoke by the same amount.

A district (`district`, [career.md §12.6](career.md#126-edited-districts-the-district-overlay)) is one of the thirteen
neighbourhood outlines of free roam, named by the game's name for it (`AIRPORT`; the one without a name is `UNNAMED`). Its
fields are `name` (one of the game's thirteen names, or `none`), `points` (how many corners, 3 to 16) and `p.<k>.x`,
`p.<k>.y` (corner `k` from 0, in metres). Places and districts are records the game builds when it starts, from the region's
route data; they can be changed, not added or taken away.

Names, counts, stages, categories, hashes and flags are not fields, so a save's keys (events and shops by hash, cash pickups
by flag) never move.

With no overlay, nothing is touched: the record's bytes, the simulation and the frame rate are the original's.

Not on this page: whole-record replacement and added car types ([cars.md](cars.md)), the engine's built-in tables
([engine-tables.md](engine-tables.md)).

## 2. Files and keys

```text
<mod pack>/
  records/
    car.toml            ob.record-overlay    the file is named after the kind
    part.toml
    preset.toml
```

| Item | Key | Notes |
|---|---|---|
| a record | `<kind>:<NAME>` | the record's name (`car:350Z`, `part:engine-2`, `preset:DDAY_PLAYER_CAR`) |
| one field | `<kind>:<NAME>@<field>` | `car:350Z@tyre.front.grip` |

## 3. Source form

### 3.1 `records/<kind>.toml` (`ob.record-overlay/1.0`)

| Field | Type | Req. | Meaning |
|---|---|---|---|
| `schema` | string | yes | `ob.record-overlay/1.0` |
| `kind` | string | yes | `car`, `part`, `preset`, a career kind, `place` or `district`; MUST equal the file name without `.toml` (`REC.1`) |
| `set` | array of tables | no | the entries, in file order |
| `set[].record` | string | yes | the record's name |
| `set[].field` | string | yes | a field of the kind (§3.2) |
| `set[].value` | float, integer, boolean, or a word of the field's list (a district's `name`) | yes | the new value, in the field's own type and unit |
| `set[].guard` | as `value` | no | the original's value the author changed; Studio always writes it |

Two entries MUST NOT name the same record and field (`REC.4`). A file is at most 1 MiB. Floats are written with
the shortest digits that read back the same 32-bit value ([conventions.md](conventions.md) §3.4).

### 3.2 The fields of `car`

The catalog is `records::catalog("car")`: the key, the place in the record, the type (`f32`, `u8`, `i8`, `u32`,
`i32`, flag), the unit and the range. Groups: `body` (mass, size, inertia, centre of mass), `wheels` (position,
radius, width, outer face per wheel `fl fr rr rl`; rim sizes), `tyres` (`tyre.front|rear.*`), `suspension`
(`suspension.front|rear.*`), `gearbox` (final drives, torque split, gears, `gearbox.ratio.reverse|neutral|1..6`),
`engine` (rpm, inertia, the torque, turbo and braking curve points), `aero`, `driving` (steering, brakes, drift
grip, yaw limits, top speed), `nitrous`, `class` (fixed class, traffic caps, SUV, composited skin), `hud`.

Ranges: every float is finite; a whole-number field takes whole numbers within its type; and the range the layout
allows: `gearbox.gears` 0 to 6 (the ratios fit before the engine block at +0x300), `gearbox.rear_split` and
`brake.balance` 0 to 1 (the formulas that read them). Beyond that Studio compares a value with the span the
original's own records have and warns about a value outside it (going beyond the game's own limits is a separate
opt-in).

### 3.3 The fields of `part` and `preset`

`part`: `part.<k>.price` (u32, the shop's price) and `part.<k>.gain.<g>` (f32, −1 for none) for each part entry
`k` = 0–3 of the package (+0x0C + k × 0x5C, price +0x08, gains +0x30). A package with fewer parts keeps the
unused entries; the game reads only the first `count` (+0x08), which an overlay does not change.

`preset`: `perf_level` (i32, −1 to 3, +0x48: the performance level fitted, −1 for the per-part flags),
`slot.<n>` (u32, +0x4C + n × 4: the part hash per slot 0–169, 0 none, 1 the stock part) and `perf.<id>` (i8,
+0x2F4 + id: the performance part flags 0–67, −1 unset).

## 4. Applying

Packs are applied weakest first, so the pack the player ranks first has the last word ([layering.md](layering.md)
§2); a field no pack names keeps the original's exact bytes. An entry whose `guard` differs from this install's
value (`REC.5`) or whose record does not exist (`REC.6`) is left out with a log line; the rest of the file applies.
A district's corners are one shape: when a pack changes their number (`points`), the corners of the strongest pack that
touches that outline apply whole and the other packs' corners are left out; a `name` merges as any field does (`REC.8`).
A file that is refused (`REC.1`–`REC.4`, `REC.7`, `CONV.*`) is left out whole, with its reason.

The engine's built-in tables have their own files (`tables/`, [engine-tables.md](engine-tables.md)).

## 5. In Studio and on the command line

Studio's Data page shows each kind as a tab (Cars, Parts, Preset cars, Career, Magazines, World): one row per record, one column per field,
the original's value, yours and another mod's; an edit, a fill, a paste or a CSV import is one undo step of the
mod's history, written to `records/<kind>.toml` with the original's value as the guard. The command line does the
same with `data show|set|import --kind car|part|preset` ([studio-cli.md](../studio-cli.md)).

## 6. Errors

<!-- generated:rules -->
| Rule | Text |
|---|---|
| REC.1 | An overlay file whose `kind` differs from its file name, or names a kind that has no records. |
| REC.2 | A `field` the record kind does not have. |
| REC.3 | A value of the wrong type, not finite, not whole where the field is a whole number, or outside the range the record's layout allows. |
| REC.4 | Two entries of one file name the same record and field. |
| REC.5 | A `guard` unlike the value in this install's record: the entry is left out, the rest of the file applies (warning). |
| REC.6 | A `record` this install does not have: the entry is left out (warning). |
| REC.7 | An overlay file over 1 MiB. |
| REC.8 | A district's corners next to another pack that changes the number of corners: the strongest pack's outline applies whole, the others' corners are left out; an outline with a new number of corners and a stale `guard` is left out whole (warning). |
<!-- /generated -->

## Beyond the original's limits

An overlay file may carry `beyond_limits = true` at its top level (next to `schema` and `kind`). It is the mod's own
choice to go past the range the game's own records use for a field (the smallest and largest value any original
record has, `ob_asset_format::records::limits`). The game applies every entry either way; the choice only decides what
Studio does: with it off the Dyno and `dyno set` hold values to that range and the table and `data set` warn about a
value outside it; with it on they stop warning and the Dyno allows values up to the record's layout, never below zero
and at most ten times the largest the game's cars have. Without the key the value is `false`, so every file
written before it reads as it did. In the history it is one item of its own (`car:@beyond_limits`).
