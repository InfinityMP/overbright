# Saved races in Quick Race

A mod or pack that supplies race presets (`ob.race`, `races/<id>.toml`, or a map mod's `[race]` section; see
[roads-ai.md](asset-format/roads-ai.md) 3.7) adds a **Saved Races** entry after Free Run in Quick Race's mode
strip. It opens a strip of the presets, each titled with its name and showing its mode's icon; choosing one goes to
the car select and starts the race on the preset's own route.

- **Without a preset the menu is the original's**: the same seven modes, nothing added (checked by a test and the
  Quick Race shots).
- A preset is listed only when its base track exists and a career event of the same mode on that track can lend
  its set-up (opponents, traffic, barriers); a preset whose route fails the road check is refused with a log line.
- It is a Quick Race: nothing is entered, won, paid or filed. No visit entry is added or read, the profile is not
  written, and the base track's best times and totals are not updated with the preset's route. A future path that
  wins a career event for a preset would have to add the event's visit entry first (the win handler writes through
  a null pointer for an entry that is missing).
- Back from the car select returns to the list; Back from the list returns to the mode strip. Starting a plain
  Quick Race or a career race clears the preset's route.

Status: clone extra, off with no pack. Preset race digests and Studio's tested mark are unchanged.
