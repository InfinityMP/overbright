# Troubleshooting and bug reports

When Overbright does not start, shows a black screen or stops, a **support file** collects everything a
maintainer needs in one text file. Attach it to your report at
[github.com/j0braun/overbright/issues](https://github.com/j0braun/overbright/issues). Nothing is ever sent
anywhere by Overbright itself.

## Making the support file

Pick the first way that works for you:

1. **In the game:** press **Ctrl+F8** (on a black screen too). The file goes to the logs folder (below) and
   the log names it. Ctrl and F8 still reach the game, so pause first if Ctrl is bound to an action.
2. **From the command line, also when the launcher or the game closes at once** (it never shows a window, or the window vanishes):
   start the game program with `--support-file`. It opens no window and needs no working graphics driver.
   - Windows: press Win+R, type the full path of `game.exe` (in the folder Overbright is in) followed by
     `--support-file` and press Enter, for example `"D:\overbright\game.exe" --support-file`. A message box
     names the file and Explorer opens with it selected.
   - Linux: `./game --support-file` in a terminal in Overbright's folder; the path is printed.
   - A folder after the flag writes the file there: `game --support-file D:\reports`.

The file is named `overbright-support-<UTC date>-<time>.txt`. It is written to the logs folder; when that
folder cannot be written, next to the program, then to the temporary folder. The newest five are kept.

### What the file holds

- the version, the system (Windows version and build, or the Linux distribution, kernel and session), the
  processors and memory;
- Overbright's folders, whether they exist, portable mode, and the environment variables that change
  Overbright, wgpu, Vulkan, Mesa, DXVK or Wine;
- the game folder's check: each file Overbright needs with its size, the SHA-256 of the key files, the edition
  verdict and the mod files found (the same as `game --check-game`);
- the music: where `SDATA/sdat.viv` (the EA Trax music and the cut scenes' speech) was looked for (the game
  folder, then on Windows the game disc or the registry's `CD Drive`, then loose `pfdata` / `speech` folders at
  the top of the game folder: the original's order) and where the music was found, the archive's size, every
  entry and loose file with its size, and whether the music can play; made in the game, also the music
  volumes (master, menu music, game music), where the music is (front end, game, score, paused), the mix
  map's music levels and the song or score piece playing. The game's log has a `music:` line at the start
  (the archive found, or why no music will play) and one when the first song starts or a song cannot start
  or decode;
- the graphics adapters and drivers and the one the game picks (`game --list-adapters`), and the launcher's
  hardware check (`game --probe`), each asked in a process of its own with a 20 s limit: a driver that crashes
  or hangs while listing shows up as that (with its exit code, e.g. `0xc0000005 (access violation)`);
- made in the game (Ctrl+F8): the graphics adapter and the audio output in use (the sound device, its sample
  rate, its channel count and layout, e.g. `6 channels (5.1 …)`, and the sample format); the game's log has the
  same `audio:` line from each time the output opens;
- on Windows, the Application event log's recent crash entries for `overbright.exe` and `game.exe` (the
  faulting module and the exception code of a start that ended without a word);
- the settings files (options.txt, the kept game and texture-pack folders);
- the logs of the last starts: `launcher.log`, `launcher.old.log`, the newest three `launcher-*.log` and
  `game-*.log`, the newest two crash reports, and in the game the recent events (below).

Home folders are written as `~` and user names in paths as `<user>`. The file holds no saves and no game
files.

## When the game closes unexpectedly

The launcher's window then says how it ended in plain words (a signal or a Windows exception code named), shows
the system's own record of it where it can be read without admin rights (Linux: the coredump list and journal
lines of that process; Windows: the Application event log's crash entries of the last minutes), and names the
log files written during that run. **Copy for a bug report** puts one redacted text (no home folders, user
names, hardware serials or device ids) on the clipboard; without a clipboard tool it saves the text as a file
and shows its folder. **Open log folder** opens the logs. Nothing is sent anywhere.

### After Studio or the map editor ends badly

The same window appears. Each window run of Studio (and of the map editor) writes `studio-<time>.log` in the logs
folder (five kept) and a small note, `studio-runs/run-<process>.txt` in Overbright's own folder, that it holds
locked while it lives and removes when it ends by its own choice (a quit, or an error it told you about). A note
left behind with no live program holding it means a crash, a panic or a kill. The launcher shows the window at once
when it started the program, else at its next start (the game is then not started under it). The window names
Studio's version, the mod that was open (its name only), the log's last lines and how it ended (the signal or exit
code when the launcher saw it end), and offers **Copy for a bug report**, **Open log folder** and **Open Studio
again**; the text is redacted the same way. A bad end is told once.

### A test game that stops under Studio

When the game Studio started for a test (Test race, Drive here) ends with an error, Studio's test window shows the
crash message and the game's last log lines, with **Open log** and **Save support file** (written into the mod's
`.editor` folder). Attach that support file to a bug report; the full log is the newest `game-<time>.log` in the
logs folder below. A game that was just closed shows nothing ([the game link](modding/studio.md#the-game-link)).

## Where the logs are

| File | Windows | Linux |
|---|---|---|
| Launcher log (from its first line; the run before as `launcher.old.log`) | `%LOCALAPPDATA%\Overbright\launcher.log` | `~/.local/share/overbright/launcher.log` |
| Game logs (the newest five) and the launcher's per-start logs | `%LOCALAPPDATA%\Overbright\logs\` | `~/.local/share/overbright/logs/` |
| Crash reports (Enhancements: Crash Reports) | `%LOCALAPPDATA%\Overbright\crashes\` | `~/.local/share/overbright/crashes/` |

In portable mode (a `portable.txt` beside the programs) all of these are in the `data` folder beside the
programs; `NFSU2_DATA_DIR` moves them too (docs/playing/platform-dirs.md).

## No music

The EA Trax songs, the score and the cut scenes' speech come from `SDATA/sdat.viv` in the game folder, or from
the same files unpacked at the top of the game folder (a `pfdata` folder with `MusicSFx.mpf` and `MusicSFx.mus`,
a `speech` folder), as some installs have them. Overbright looks where the original does: the archive in the
game folder, then on Windows on the game disc (a CD drive or mounted disc image with `bin.dat` at its root, else
the registry's `CD Drive`), then the loose folders; the names are found without regard to case.

When the music stays silent:

- The launcher's game check says "Ready, the music won't play" and its Details name what is missing (see "What
  the game check says"); `game --check-game <folder>` prints the same.
- The game's log (see "Where the logs are") has a `music:` line near the start: `music: from the game folder
  (…)` or `music: from loose files in the game folder's pfdata folder (…)` with the size of `MusicSFx.mus` and its
  number of streams when the music can play, `music: none will play: …` with the reason when it cannot, and
  `music: first song started: …` once a song plays. A song or score piece that cannot start or decode has a
  `music: … cannot play` or `not started` line; "its bytes are not an EA audio stream" names the place in
  `MusicSFx.mus` and the bytes found there (a damaged file, or a `.mpf` that belongs to another `.mus`).
- A replaced `MusicSFx.mus` (a music mod, a repacked install) plays as in the original: its songs may lie in any
  order and be EALayer3, EA-XA or PCM. Its `MusicSFx.mpf` must be the one made with it. The game's own `.mus` is
  125,873,408 bytes.
- The support file's music section lists every place looked at, each music file found with its size, and the
  verdict.

If the files are missing, copy the `SDATA` folder (or the `pfdata` and `speech` folders) from the game disc or a
full install into the game folder. If they are there and the log says the music plays, check the menu's music
volume (Audio options) and the sound device.

## The Controls page shows another key's name

The Controls page shows what your keyboard layout prints on a key, as the original does. On Linux a key's name is
known once you have pressed it; until then, the default keys show their names on a US keyboard. If the name is
still wrong after you press the key, check the system's keyboard layout. A binding belongs to the key's place on
the keyboard, so changing the layout changes its name but not the key that works. Every key can be bound except
the Windows key, Print Screen, the media keys and F13 and up, including the extra keys of European (ISO),
Brazilian (ABNT2) and Japanese (JIS) keyboards. Letters the game's fonts lack, such as Cyrillic ones, show the US
keyboard's name.

## Keys that do not work together

Left and right Shift, Ctrl and Alt are separate keys, so you can brake with one Shift and shift gears with the
other. If some keys still do not work together, the cause is often the keyboard: many cannot report certain
groups of three or more keys pressed at once, and no program sees the missing key. Try the same keys in a keyboard
tester; if one is missing there too, choose other keys on the Controls page.

On Windows, pressing Shift five times turns on Sticky Keys, and holding the right Shift key for eight seconds
turns on Filter Keys. The question Windows then shows takes the keyboard away from the game, which lets go of every
key. If you drive with Shift, turn off these keyboard shortcuts in Windows' accessibility settings.

## The game's recent events

The game keeps its last 256 events in memory: the start, the GPU adapters tried and the one chosen, the window
(made, its size, full screen or windowed, focus, hidden, resized, scale), the swap chain (configured; an image
that did not come: timeout, occluded, outdated, lost), the first image shown, every screen and load, frames
longer than 0.25 s and errors. A repeat of the same event is counted, not stored again. The list goes to the
game's log:

- on Ctrl+F8;
- on a panic (with the panic's message and call stack);
- when the main thread has not turned for 10 s (a hang, or a very long load), or no frame was drawn for 10 s
  while the window is shown; the end of such a stall is an event too;
- when the GPU device is lost (a driver reset, a removed GPU);
- when the window cannot be made;
- when the game runs out of memory (an allocation that fails).

Reading it for a black screen: `images shown 0` and `no image: …` lines mean the display never took a frame
(a driver, compositor or full-screen problem: try windowed, update the driver); images shown with a screen
that stays the same mean the game is drawing a black picture (report the screen named in the list); a
`stall` line means the game stopped working.

Out of memory: before the game ends with `memory allocation of … bytes failed`, it writes one line to its error
output (the launcher keeps it among the game's last lines, and the support file shows it), the same line and the
recent events to its log, and a crash report while Crash Reports is on: `out of memory: an allocation of N bytes
failed; the game: resident … MB (peak … MB), private … MB; the machine: … MB, … MB available; screen: …; last
load: …`. On Windows "resident" is the working set and "private" the memory the commit limit counts. Each
`drive:` line of the log ends with the same figures (`; memory resident … MB …`), so a long session's log shows
how the game's memory went from drive to drive.

On Windows a crash that is no Rust panic (an access violation in a driver or an overlay that injects itself)
adds one line to the game's log, `native crash: exception 0x… (…) at <module>+0x…`, before Windows ends the
process. A stack overflow or an abort skips that line; Windows records it in the Application event log, which
the support file reads.

## What the game check says

The launcher checks the game folder you choose (the **Game folder** screen) and shows one verdict. Its title
is one of these:

| What the screen says | What it means | What to do |
|---|---|---|
| Ready to play | Every file the game needs is there and is the original release (version 1.2). | Use this folder. |
| Ready, some movies won't play | Some movies are not in the MOVIES folder. The game skips them, as the original does. | Use this folder; Details lists which ones. |
| Ready, some menu files are missing | A menu file is missing; some menus may not load. | Use this folder; if a menu fails, save a support file. |
| Ready, the music won't play | The music files are missing or damaged: `SDATA/sdat.viv` (the EA Trax music and the cut scenes' speech), or the same files unpacked at the top of the game folder (`pfdata/MusicSFx.mpf` and `pfdata/MusicSFx.mus`, `speech/…`). The game runs without them, with the sound effects only. Like the original, Overbright looks for the archive in the game folder, then on Windows on the game disc (a CD drive or mounted disc image with `bin.dat` at its root), else under the registry's `CD Drive`, and then for the loose files. | Copy the SDATA folder from the game disc or a full install into the game folder. |
| Ready, the in-game voices won't play | The in-game speech bank is missing or damaged: `speech/UG2_Speech.big`, `.csi`, `.evt` and `.idx` in `SDATA/sdat.viv` or a `speech` folder in the game folder. Single-language editions name it after their language (`UG2_Speech_FR`, `_GR`, `_IT`, `_SP`, `_JP`); like the original, Overbright takes the game language's bank, else the English one, else any language's. Without it Rachel and the other in-game voices are silent; everything else plays. Details names the voices' language when it is a language's own bank. | Copy the SDATA folder from the game disc or a full install into the game folder. |
| Ready, with changed game files | Some game files are not the original ones (a mod or another release). The game may look or play differently. | Use this folder; attach a support file to any report. |
| This copy isn't recognised | None of the game files match the release Overbright knows. Overbright asks before it uses the folder. | Choose another folder, or Use it anyway; a support file helps add the release. |
| The game's text file is missing | The copy has no text file Overbright can show: no `LANGUAGES/English.bin` and no file of another supported language (for example a copy with Korean text only). The game reads its menus and text from such a file and does not start without one. | Choose a copy that has one. |
| Some game files are missing | Files the game needs are not in the folder (an install or a copy stopped early). | Reinstall or copy the whole folder again, then Check again. |
| No game here | The folder is not the game's. | Choose the folder with GLOBAL, FRONTEND and TRACKS in it. |
| There is no folder at this path | The path has a typing mistake, or its drive is unplugged. | Check the path or choose the folder; plug the drive in, then Check again. |
| This is Overbright's folder | Overbright's own folder was chosen. | Choose the folder the game was installed to. |
| Overbright can't open this folder | Your account cannot read the folder. | Choose a folder you can open, or copy the game to one. |

The **Details** button lists the missing and changed files by name and the movies per group. The full list
(sizes, checksums, the file each movie plays from) is in `game --check-game` and in the support file.

## What players see when a start fails

- On Windows, the launcher and the game show a message box when they stop with an error and no terminal sees
  their output; the launcher's names its log. On Linux the launcher does the same with the desktop's own message
  program (zenity, kdialog, xmessage or notify-send), when one is installed.
- A start that crashes offers **Start with safe settings**: the original graphics, in a window, with "Use mods"
  off. Turn "Use mods" on again on the Mods page and every mod is as it was.
- When the game folder you chose is gone (an unplugged drive, a moved game), the launcher opens with "The game
  folder is not there": plug the drive in and press Check again, or choose the folder's new place.
- A game start that fails writes the reason to its log as an `[ERROR …]` line (no usable game folder, no
  window, an error that ended the game), and the launcher's failure screen shows the game's last output.

## A crash in the graphics driver

When the game closes and its log names a graphics driver in the `native crash` line (for example
`at amdvlk64.dll+0x…`, AMD's Vulkan driver), the driver itself stopped, usually while it turned one of the
game's shaders into a program for the graphics card. The line names the thread that crashed and, when it was
making one, the shader module or pipeline and where the game asked for it (`on thread programs, making a
pipeline (src/…:…, vs_main + fs_world, 1 sample)`); it ends with what to try. The launcher's "Get shaders
ready" step makes the same programs in a run of its own: when the driver crashes there, the launcher says so,
names the driver when Windows does, and offers to start with safe settings. Your settings change only if you
choose that. In order:

1. **Update the graphics driver** from the card maker (on a handheld or a laptop, the maker's or AMD's,
   NVIDIA's or Intel's current one). Driver updates fix most of these.
2. **Set Graphics to Original** in the launcher (or start once with the launcher's safe start). The game then
   builds far fewer shader programs, so a crash in one of the Enhanced effects' programs does not happen.

One such crash is known and handled: AMD's own Vulkan driver (`amdvlk64.dll`, "AMD proprietary driver",
LLPC) crashes building the programs that write a per-sample coverage mask, which LOD Fade with multisampling
and the Anti-Aliasing page's MSAA alpha-to-coverage use
([#155](https://github.com/j0braun/overbright/issues/155), [#682](https://github.com/j0braun/overbright/issues/682)).
On that driver the game does not build them: LOD Fade dithers per pixel with multisampling as it does at 1
sample, and alpha-tested scenery keeps the plain alpha test under the MSAA override (the game log says so
at the start). `NFSU2_SAMPLE_MASK=0` does the same on any driver, `=1` builds them on any.

Those programs declared the mask in a form Vulkan does not allow
([gfx-rs/wgpu#7311](https://github.com/gfx-rs/wgpu/issues/7311)). Intel's driver on Windows also crashed while it
built LOD Fade's programs with Anti-Aliasing on (`igc1464.dll` in the `native crash` line,
[#865](https://github.com/j0braun/overbright/issues/865)). Every driver that gets them is now given the correct form;
on AMD's own driver they stay off until someone has tried the correct form there. If the game still closes there, turn
LOD Fade off (Graphics page; `enh.lod_fade 0` in `options.txt`).

A maintainer may ask you for one more start to narrow it down, for example with wgpu's `WGPU_DEBUG=1`
switch (it hands the driver the shaders with their source lines; a known crash of AMD's Windows Vulkan driver
while it builds a program depends on that, [wgpu #6329](https://github.com/gfx-rs/wgpu/issues/6329)). The
reply then says how to start the game with it.

Whatever helped, please send a support file (above): it names the driver version and the settings, which is
what a fix needs.

## An antivirus program stops the game or removes its files

Overbright's programs are new and not signed, and some antivirus programs (behaviour checks such as Bitdefender's
Advanced Threat Defense) stop them while they start or play and then remove files they wrote: logs, crash reports
and the converted textures in the `data` folder. The game's log then ends normally with no crash in it, and the
antivirus program's own history names `game.exe` or `overbright.exe`. This is a false positive: add an exception
for the Overbright folder in the antivirus program, then start the game again. The removed caches are made again on
the next start ([#681](https://github.com/j0braun/overbright/issues/681)).

## For maintainers: reading a report

1. `summary` and `what happened`: who wrote the file and why.
2. `game folder`: a missing or unknown file explains most failed starts.
3. `graphics adapters` and `hardware check`: no adapter, a software adapter (llvmpipe, Microsoft Basic
   Render Driver) or a failed listing explain most black screens and crashes at the window.
4. `Windows crash events`: the faulting module of a start that ended at once (an overlay DLL, a graphics
   driver, a missing runtime: `0xc0000135`). A crash inside a graphics driver adds what to try to the game
   log's `native crash` line (`diag::native_crash::driver_hint`, "A crash in the graphics driver" above).
5. `logs`: `launcher.log` says how far the launcher came (a log without its last line `end: the launcher closed
   normally` stopped hard); the game's log has the events.

Code: `src/diag/` (`support.rs`, `events.rs`, `native_crash.rs`), the game's hooks in
`crates/ob-game/src/shell/{startup,window,frame_loop,waits,support}.rs`, `crates/ob-game/src/render/frame/mod.rs` and
`crates/ob-render/src/render/core/gpu.rs`.
