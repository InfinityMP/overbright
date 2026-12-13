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

## The open files

An imported base set that was graduated by this version holds the career as text files under `global/career/`
(`events.toml`, `stages.toml`, `pool.toml` and the others, [asset-format/career.md](asset-format/career.md)). The game then
reads the career from them; without such a set it reads the original file as before. The magazine setups stay in the original file.
