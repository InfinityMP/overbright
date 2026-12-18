# Replacement movies

A mod pack can play its own video in place of one of the game's movies: the logos, the opening, the career's scenes,
the tutorials and the neighbourhood flybys.

## How

Put the movie in the pack's `movies` folder, named for the movie it replaces:

```
my-pack/
  movies/
    Scene01.vp6        replaces the career's first scene
    ealogo.vp6         replaces the EA logo
```

- The name is the one the game asks for (`Scene01`, `FMVOpening`, `ealogo`), or the file name the original builds for
  it (`Scene01_fr.vp6`). Upper and lower case do not matter.
- The file is one of:
  - **AV1** in an `.ivf`, `.webm` or `.mkv` file (open formats; any ordinary encoder makes them: FFmpeg with
    `libsvtav1` or `libaom-av1`, `SvtAv1EncApp`, `aomenc`, `rav1e`). The picture is 8, 10 or 12 bit, 4:2:0, 4:2:2, 4:4:4
    or grey; the file says its colour matrix (BT.709, BT.601, BT.2020) and range (limited or full) and the game follows
    it, and a file that says nothing is read as the encoders write HD video (BT.709, limited).
  - **VP6** in the original's movie format (EA `.vp6` with EA sound), the one the files in the game's `MOVIES` folder
    have. Studio's Browser lists the game's movies and what each holds.
- The **sound** of an AV1 movie is in the same WebM or Matroska file as **Opus**, **Vorbis**, **FLAC** or PCM. An IVF file has
  no sound of its own: put a sound file with the same name beside it (`Scene01.ivf` and `Scene01.opus`, `.flac`, `.ogg`,
  `.wav` or `.mp3`). No sound file: the movie is silent. The sound is as loud as the game's setting for that movie.
- Any picture size and shape up to 8192 × 8192 (and 37 megapixels) plays, 16:9, 21:9, 1:1 or anything else: the picture
  keeps its shape and is fitted inside the movie's rectangle with bars. The original's 4:3 movies fill it as before.
- A pack file (`.obpk`) made from a mod folder carries the folder's movies (`movies/*.vp6`, `.ivf`, `.webm`, `.mkv`, and the
  sound file beside an IVF) that read as movies; the pack lists `movies` in its contents.
- Of two packs that hold the same movie the one higher in your order plays.

## What plays

- No pack switched on, or no pack with a `movies` folder: the game plays exactly the movies of the game folder, as the
  original does.
- A pack's movie that reads plays instead of the original. The log says `movie <name>: replaced by <file> from mod
  pack <id>`.
- A pack's movie that does not read, holds no video frames, or whose first picture does not decode, is not used: the log says `movie <name>: <file> of mod
  pack <id> cannot be played (...); the original movie plays`, and the next weaker pack's movie or the original plays.
- The movie's volume is the game's own for that name; the skip keys and the movie settings work as for the original's.
- **Time.** The movie runs on the game's own clock: the picture shown is the one due at that time,
  whatever the game's frame rate (30, 60, 120 or 200 frames a second show the same pictures at the same times), and the
  sound follows the same clock. A skip or a pause stops the movie with the screen. A computer too slow for a movie
  shows the newest picture that is ready and never holds the game back.
- **Limits.** A file is untrusted input: a file over 8 GiB, a picture over 8192 on a side or 37 megapixels, a frame over
  64 MiB, a sound over 256 MiB or ten minutes is refused, and a damaged file ends the movie where it breaks (or falls
  back to the original when its first picture does not decode).
- Of the same name in one pack, `.webm` plays before `.mkv`, `.ivf` and `.vp6`; Studio's `media add` tells you when a
  second file for a name is in the mod.

## Packs unpacked by an older version

An installed pack is unpacked once into the cache. Movies came into that list with unpack layout 5 (it was 4); the AV1 movies and the sounds need no new layout: the
first start after the update unpacks each pack again, and nothing else needs doing.

## Decode speed

Measured on a 16-thread desktop (the pure-Rust decoder, no assembly; another load was on the machine, so read the numbers as
upper bounds), the game's default of four decoder threads: a typical 1080p movie (25 fps, 3 Mbit/s) decodes in 6 ms a
picture (about 165 pictures a second), 2560×1080 in 7.4 ms, 5120×1440 in 18 ms, 1280×720 in 2.4 ms. A hard 1080p
movie (37 Mbit/s of noise) takes 15.7 ms a picture with four threads and 71 ms with one. The decoder runs on its own threads
ahead of the clock and keeps a few pictures ready, so a slow stretch is absorbed and, when it is not, the newest picture
that is ready is shown; the game never waits for it.

## A movie that stops

A movie file that breaks while it plays does not hang the game. If the decoder reports an error from inside, or no picture
comes for ten seconds while the decoder is working (waiting for the game to take pictures does not count, and neither does
a pause), the movie is dropped, the log says `the mod pack's movie cannot be played (...); the original movie plays`, and the
original movie plays from its start in its place. The game never waits for the stuck decoder, also not when it quits. The
ten seconds is 140 times the slowest picture measured (71 ms for a hard 1080p picture on one thread), so a slow computer or
a busy one still plays its movie.
