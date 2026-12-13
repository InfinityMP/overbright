# Settings from NFSU2 Extra Options

NFSU2 Extra Options is a widely used community add-on for the original game (a script that changes the game while
it runs; GPL-3.0, its project publishes its source and its settings file). Its settings live in
`NFSU2ExtraOptionsSettings.ini`, an INI file with `[Section]` headers, `Key = value` lines and `//` comments, in the
game folder's `scripts/` folder (where script loaders keep it) or in the game folder itself.

The launcher's Mods page brings those settings over. When the game folder has the file, the page shows **Bring over
Extra Options settings** under the list. Enter (or the pad's A, or a click) reads the file, changes the launcher's
own settings that have a counterpart, keeps them as any other change on the launcher's pages, and lists every
setting of the file with what became of it. The file itself is never changed and nothing is written into the game
folder.

| Extra Options setting | Brought over as |
|---|---|
| `[Misc] WindowedMode` 1 or 2 | Display: Window (0, full screen: nothing to change) |
| `[Misc] SkipMovies` 1 | Skip Intro Movies on (0: nothing to change) |
| `[Misc] EnableSound`, `EnableMusic` 0 | not brought over: the game's Audio page sets each volume, down to silent |
| `[Hotkeys]` | not brought over: keys for the add-on's own switches |
| `[OpponentControllers] MaximumLANPlayers`, `[Menu] ShowOnline` | not brought over: the original's online and LAN modes are not there; Overbright's own online play is opt-in and experimental, one player hosts ([online.md](online.md)) |
| every other key of `[LapControllers]`, `[OpponentControllers]`, `[Drift]`, `[Menu]`, `[Gameplay]`, `[Weather]`, `[Fixes]`, `[Misc]` | not brought over: each changes the game's code and Overbright has no setting for it |

A key the add-on's file does not have is listed as "not a setting of Extra Options". The list of keys is the one
the add-on's own settings file and the code that reads it name (`crates/ob-settings/src/exopts.rs`, `KEYS`).

Code: `ob_settings::exopts` (`find`, `parse`, `outcome`, `plan`), the launcher's `App::import_exopts`. Tests:
`exopts::tests` (the add-on's shipped values change nothing, the settings with a counterpart come over, an unknown
key, the file found in `scripts/`) and `launcher::tests::extra_options_settings_come_over` (the button, the changes
and the result lines on the Mods page).
