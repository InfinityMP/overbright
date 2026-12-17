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
- The file is in the original's movie format, the one the files in the game's `MOVIES` folder have (EA `.vp6` with VP6
  video and EA sound). Studio's Browser lists the game's movies and what each holds. Other video formats are not read
  yet.
- A pack file (`.obpk`) made from a mod folder carries the folder's `movies/*.vp6` that read as movies; the pack lists
  `movies` in its contents.
- Of two packs that hold the same movie the one higher in your order plays.

## What plays

- No pack switched on, or no pack with a `movies` folder: the game plays exactly the movies of the game folder, as the
  original does.
- A pack's movie that reads plays instead of the original. The log says `movie <name>: replaced by <file> from mod
  pack <id>`.
- A pack's movie that does not read, or holds no video frames, is not used: the log says `movie <name>: <file> of mod
  pack <id> cannot be played (...); the original movie plays`, and the next weaker pack's movie or the original plays.
- The movie's volume is the game's own for that name; the skip keys and the movie settings work as for the original's.

## Packs unpacked by an older version

An installed pack is unpacked once into the cache. Movies came into that list with unpack layout 5 (it was 4): the
first start after the update unpacks each pack again, and nothing else needs doing.
