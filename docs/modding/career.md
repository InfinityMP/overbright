# Career values

A mod can change the career's numbers without carrying any of the career's data: a record overlay names an event, a
stage, a sponsor, a milestone, a hidden cash pickup, a world challenge, a style trick or a race track, the field, and the
new value ([records.md](asset-format/records.md) is the format). With no overlay the career is the original's, byte for
byte.

## What you can change

| Kind (file) | Values |
|---|---|
| Events (`records/event.toml`) | the cash a win pays (`purse`), the traffic level (`traffic`), the AI throttle level (`throttle`) and each race's laps (`race.0.laps` …) |
| Stages (`records/stage.toml`) | the outrun bank (`outrun_bank`), the photo shoot's pay per rating point (`cover_cash`), and the opponents' skill range (`skill_wins`, `skill.0`, `skill.1`) |
| Sponsors (`records/sponsor.toml`) | the purse and the signing bonus |
| Milestones (`records/milestone.toml`) | the photo shoot's pay |
| Cash pickups (`records/cash-pickup.toml`) | the cash a hidden pickup holds |
| Challenges (`records/challenge.toml`) | the time of a world challenge |
| Tricks (`records/trick.toml`) | how a style trick scores: its time, timeout, threshold, cap, multiplier and points |
| Tracks (`records/track.toml`) | the shown record times, traffic by level, start gaps, the drag fill step, and the minimap and World Map calibration |

Records are named as the game names them: `event:S2_CIRCUIT_3`, `stage:2`, `sponsor:<NAME>`, `milestone:<NAME>`,
`cash-pickup:<flag>`, `challenge:<NAME>`, `trick:<index>`, `track:<number>`.

## What stays fixed

Nothing is added, removed or renamed. A native save names events and shops by hash, cash pickups by flag, and keeps lists
sized for the original's tables, so a save made with a career mod loads without it, and the other way round. Counts,
stages, categories and the rules that open events are the game's own.

## In Studio

Open Data, then Career. One sub-tab per kind lists the original's rows with the original's value, yours and another mod's.
A cell is edited like any other Data cell and is one undo step; the value is written to `records/<kind>.toml` with the
original's value as a guard, so a mod made for another edition leaves the entry out with a note.

```toml
schema = "ob.record-overlay/1.0"
kind = "event"

[[set]]
record = "S2_CIRCUIT_3"
field = "purse"
value = 2500
guard = 1500
```

### Experimental values

Every value above is read by the game; the readers are traced (docs/formats/career-1.md, career-2.md). For a few the trace
covers only the range the game's own data uses, or the game reads a table of fixed size with the value, and what it does
with an unusual value was not traced. Studio labels those **Experimental**, in the words and colour of the save editor and the Place panel,
and does not label the others:

| Value | Why it is experimental |
|---|---|
| Event `traffic` | The level picks a row of the traffic tables; levels 0 to 3 are the traced ones. |
| Event `throttle` | The level picks one of four caps (0.93, 0.97, 1.0, 1.0 at 0x783A28); no bound on it was traced. |
| Event `race.<k>.laps` | The standings and the lap chart are traced for up to 21 laps (10 or 11 rows in the chart); the field holds up to 99. |
| Stage `skill.0`, `skill.1` | The opponents' skill is traced from 0 to 10; other values are not. |
| Track `drag_fill_m.<k>` | The drag set-up fill's step is traced at 31 m; what 0x42E4A0 does with a very small or large step is not. |

The list is `ob_asset_format::career::UNTRACED`; the Data grid, `data kinds`, `data show` and `data set` read it, so the labels
cannot differ from it. It was drawn up from the traced ranges in the format notes, not from a probe of what the original does
with each unusual value; a value moves off the list when a trace or an observation under Wine covers it.
Experimental values are written as typed (the same checks of range and type apply) and change the mod only: nothing
refuses them. In the Data grid the column header carries the label under its name, the table says what it means, and a hover on
the header gives the reason; on the command line `data show` and `data kinds` mark the columns (`experimental`; the JSON has
`"experimental": true` on the column) and `data set` prints an `experimental:` line with the reason (`"experimental"` in its JSON).

The **Career board** (Ctrl+W) shows the same career as one column per stage, one card per event; the **Check** column
(below) lists the events a player cannot reach.

![Studio's Career board: a column per stage, a card per event with its type, track and purse](../screenshots/studio-career.png)

## The open files

An imported base set that was graduated by this version holds the career as text files under `global/career/`
(`events.toml`, `stages.toml`, `pool.toml` and the others, [asset-format/career.md](asset-format/career.md)). The game then
reads the career from them; without such a set it reads the original file as before. The magazine setups (`frontend/magazines/magazines.toml`, `showcase.toml`) are open files the same way, and Studio's Data page edits their cameras, setups, environment maps and lights as `records/magazine-*.toml` and `records/showcase-*.toml` overlays.

A pack that holds `records/event.toml` or another career file is tagged **affects play**. The [example pack](example-pack.md) raises the purse of one event.

## Reachability check

The career has rules the original follows exactly and tables of fixed size. A career that breaks one hangs, crashes or can
never be finished, so Studio checks the career the game reads (the original's, or a pack's open files) before it is played.
The rules are the traced ones in [formats/career-2.md](../formats/career-2.md), "Career progression: what opens events, ends
stages and unlocks, and the limits a career pack must keep"; each finding cites the number of its limit in that table.

Where it is: the Career board's last column, **Check**, one card per finding (arrow keys or the D-pad's right to reach it,
Enter for the list, Enter on the list's line to go to the event it is about), and on the command line `career check`.
The same rules answer **why is this locked**: every event's list on the board says what opens it (**traced**), and what keeps
it from ever opening, marked *Locked*; `career check --event <name>` prints that list. A lock line says what is wrong, then
`rule:` and the rule by name (the first column of the table below, as `ob_studio::career_check::rule` words it) and, where the
trace has one, `(limit N)`. World's Place panel shows the same lines for the events that start at the selected place.

### What it finds

| Finding | Rule | Limit |
|---|---|---|
| An event that can never open | A plain event needs a slot cap that is not 0 for its race type; a sponsor event needs a sponsor of the stage that is offered (its normal-win threshold can be met) and lists its race type; an SUV event needs a car that is an SUV and an SUV cap that is not 0; an always-open event needs the stage's always-open limit not 0; a URL event needs requirement kind 3 or 4 and the wins it asks for counted only from its own stage's plain (not SUV), sponsor and URL wins, and the milestones it needs offered; the last race (`0x04CCE3E1`) needs the event its requirement names opened. A category that is none of these opens by no rule. All **traced** (0x527D40, 0x527BC0, 0x513510). | - |
| A stage that can never end | A stage with a final event ends when it is won, so it must exist, be of that stage and open; a stage without one (the original's stage 1) needs every event of the stage, SUV, sponsor, URL and always-open ones included. Stages after it are never reached. **Traced** (0x532C70, 0x5130A0, 0x528330). | - |
| More than 64 events open at once | Slot places (a cap of -1 opens every candidate) added up. The original loops forever; the other adds (always-open, URL) are only dropped, a warning. **Observed** (the game froze at 26 + 26 + 25 with caps of -1). | 1 |
| More than 32 events for one slot of one stage | **Observed**: 33 candidates loaded and 34 crashed; the pick's array holds 32, so 33 is a warning and 34 an error. | 2 |
| More than 384 visit entries | Events, milestones, shops and world challenges together. **Observed**: the 385th entry is erased. | 3 |
| A win requirement above what a stage files | 35 plain, 4 sponsor, 10 URL wins; one above can never be met. **Traced** (0x513390). | 4 |
| The last race missing, or following no event | **Observed**: the original crashes entering the world in stage 5. | 5 |
| A missing stage definition, or a gap | A missing stage 5 crashes (**observed** for the last race, **inferred** for the definition); a gap leaves the next stage without caps. | 6 |
| A stage number above 7 | **Traced**: eight stage records. | 7 |
| A reachable event naming no world marker | **Traced** (0x533320). | 9 |
| More events than the World Map lists, or a track with no record | 71 per stage. **Traced** (0x4B1360). | 10 |
| More than 86 cost categories | The rest are always unlocked. **Traced** (0x515360). | 11 |
| More than 256 messages, more than 32 challenges in a stage | Dropped. **Traced** (0x529600, 0x527980). | 12, 13 |
| A hash used by two events | They share one visit entry. **Traced** (0x500B80). | 15 |

The original's own career has no finding.

### What it does not check

The check says so on the Check column's last card and on the command line instead of guessing: the average reputation a
sponsor asks for before it is offered, whether the world has the marker an event names and the 64 places of the marker table
(limits 8 and 9 beyond a marker being named), and stage 0 with the intro's flags.

Two things need no check because the game does not act on them (**traced** and **observed** under Wine,
docs/formats/career-2.md):

- Requirement kinds 0 to 2 of plain, sponsor and always-open events (the original's data notes "after event X", "after
  stage N" and the stage-2 sponsor races' groups there): only a URL event's kind is read, and only the last race's
  requirement, as the event it waits for. Changing them on every event of stages 1 to 5 opened the same events.
- Limit 14, the six photo shoots a stage record lists: a seventh shoot is not listed, and nothing reads the list. The
  original's own stages 4 and 5 have 9 and 12 milestones; a finished career lists the first 6 of each and ended both stages.
  A milestone counts as done by its own state, which has no such limit.

### How it is checked

`ob_studio::career_check` takes the career data and nothing else, so it is tested on small careers built in the test: one
that must come out clean, an unreachable event, and one case over each observed limit (64 open events, 33 and 34 candidates
in a slot, 385 visit entries, the missing last race `0x04CCE3E1`), with the game's own career required to pass.
