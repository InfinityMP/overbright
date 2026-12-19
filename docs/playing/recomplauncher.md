# Starting Overbright from RecompLauncher

[RecompLauncher](https://recomplauncher.com) is a third-party game launcher. It installs a release, asks for the
game folder and starts the game. It reads `recomplauncher.json`, which every Overbright release carries at the top of
its folder, next to `overbright` (`overbright.exe`). Using it is optional: the archives work as they are. Nothing
here is native; SPEED2.EXE has no launcher.

## What the file says

| Part | Value | Where it comes from |
|---|---|---|
| Game folder | one folder input, "Your Need for Speed Underground 2 folder", handed to the program as `NFSU2_ROOT` | `NFSU2_ROOT` is read first by the game and the launcher (`qol::setup::find`; [Launcher](../launcher.md), "Start and watch"). The folder is never copied or checked by RecompLauncher; the launcher's own game check does that. |
| Program | `overbright.exe` on Windows, `overbright` on Linux (the launcher; it opens the game) | docs/launcher.md. Skipping Easy Setup in RecompLauncher runs the same program with no game folder, as a plain start. |
| Data folder | `NFSU2_DATA_DIR` set to RecompLauncher's `{data}` folder | The same override portable mode uses ([Portable mode](platform-dirs.md#portable-mode)): settings, saves, logs, crash reports, screenshots and the cache all live in that one folder. |
| Saves | `{data}/NFS Underground 2` (the profiles) and `{data}/options.txt` | [Folders](platform-dirs.md#folders-platformdirs): the profiles' folder and Overbright's settings file under that override. |
| Logs | `{data}/logs`, with an "Open Logs Folder" button | The game's log files (`logs`). |
| Game language | A "Game language" setting with the eight languages the engine can show (English, French, German, Italian, Spanish, Dutch, Swedish, Danish), handed to the program as `--language <name>`; its first choice passes nothing, so the launcher's own Game language (`language.txt`) stays in force | The game's `--language` flag ([Native deviations](native-deviations.md), Language); the list is `language_support`. A language whose file is not in the game folder starts in English (a log line says so). |
| Needs | Windows 10, glibc 2.28 | README.md, Requirements. |

## What differs from a normal start

- A copy started from RecompLauncher keeps its own settings and saves in RecompLauncher's data folder, not in
  `~/.local/share/overbright` or `%LOCALAPPDATA%\Overbright`. Saves of a standalone install are not picked up
  automatically; copy the profiles folder by hand, or start the program the usual way.
- The game folder RecompLauncher passes wins over the one kept by the launcher (`game-root.txt`), as any
  `NFSU2_ROOT` does.

## What the file leaves out

- `config` and the other settings: the options file (`options.txt`) is one `key value` per line, not TOML, INI or
  JSON, so RecompLauncher cannot edit it; the launcher's Settings page does. The game language is the one setting
  that has a command-line flag, so it is the one setting the file offers. Anything else would need a flag or a
  file format the game does not have.
- `check`, `dumps` and verified-copy ids: RecompLauncher's verified tick comes from a disc or title id, a Switch build
  id or the CRC32 of one whole file. A PC game folder has no id of that kind, and `dumps` reads one file, not a folder.
  The game folder is checked by the launcher's own game check, which does not depend on one executable
  (`SPEED2.EXE` is not read, only fingerprinted for reports), so there is no hash list to state.
- A setup step (`prepare`): Overbright needs none; the asset cache builds itself on first run. (A launcher that
  insists on one can run `game --set-root <folder>`, which says `progress` and `wrong-input` lines when `RECOMPLAUNCHER` is
  set; the Infinity Launcher does.)

Test: `crates/ob-launcher/tests/recomplauncher_json.rs` (valid JSON, the language choices equal the supported
languages, the flag is spelled as the game spells it, no `config`, `dumps` or `check`).

The file is `recomplauncher.json` in the repository's top folder; the release package copies it into both
archives and checks it ([building-releases.md](../developing/building-releases.md)).
