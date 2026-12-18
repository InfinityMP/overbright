# Sounds in a mod pack

A mod pack can play its own sound in place of one of the game's sounds: the speech lines, the ambience, the menu
sounds and the effects (rain, wind, collisions, the menu click). The file replaces one sound; everything around it
stays as the game has it, so a replaced sound is as loud, loops the same way and sits at the same place in the world as
the sound it replaces. A pack's own music is a separate folder (see [Sound packs](sound-packs.md) and the player's
music folder).

## How

Put the file in the pack's `audio` folder, named for the sound it replaces:

```
my-pack/
  audio/
    sounds/
      IG_GLOBAL/FX_Rain_MB/7.ogg           sound 7 of the bank SOUND/IG_GLOBAL/FX_Rain_MB.abk
    speech/
      UG2_Speech/0x4024_1.flac             line 1 of the speech entry 0x4024 of the bank UG2_Speech
```

- A **sound of a sound bank**: `audio/sounds/<folder>/<bank>/<number>.<ending>`. The folder and the bank are the path of
  the bank file below the game's `SOUND` folder, without `.abk`. The number is the sound's place in the bank, as
  Studio's Browser (Sounds) shows it.
- A **speech line**: `audio/speech/<speech bank>/<entry>_<line>.<ending>`. The speech bank is `UG2_Speech` (or the one
  of the game's language) or `nisaudio`; the entry's id is decimal or `0x…`; the line is its number in the entry, as the
  Browser's Speech chip shows it. The game still chooses which line of an entry plays and when; only the voice you hear changes.
- Upper and lower case in names do not matter. Of two packs that hold the same sound, the one higher in your order plays.

## Formats

WAV (8, 16, 24 and 32 bit, and float), FLAC, Ogg Vorbis, Ogg Opus, and MP3. Endings `wav`, `flac`, `ogg`, `oga`, `opus`
and `mp3`; the file's content is what counts, so a file with the wrong ending still reads. One or two channels, 8 000 to
192 000 Hz, at most ten minutes and 256 MiB. The sound bank's sounds are played as one channel: a stereo file is
mixed down. A speech line keeps its channels.

## What stays the same

- **Volume and place.** The game's own event for the sound sets its volume, its pan and distance, and when it starts and
  stops. A file is not louder or quieter than the original's setting for it, only as loud as the file itself is.
- **Looping.** A sound that loops in the original loops the whole file; one that does not loop plays once.
- **Frame rate.** The sound is mixed by the sound's own clock: it is the same at 30, 60, 120 and 200 frames a second.

## When a file does not play

The game never stops for a bad file. A file that cannot be read, is longer than the limits, or names a sound the game does
not have is left out; the log says so once (`sound IG_GLOBAL/FX_Rain_MB #7: ... cannot be played (...); the original
sound plays`) and the original sound plays. Studio checks the same when you add the file and refuses it with the reason.

## Studio and the command line

Browser › Mod media ([Studio](studio.md#mod-media)) lists the mod's sound and movie files and what each is and checks; **Add a file** takes a file and the place it replaces, **Take out** and **Put back** move a file away and home, **Export all** writes them to a folder. On
the command line: `media list`, `media check`, `media add`, `media remove`, `media restore` and `media export` (see [Studio on the command line](studio-cli.md)):

```
overbright-studio media add --mod my-pack --kind sound --bank IG_GLOBAL/FX_Rain_MB --slot 7 --file rain.ogg
overbright-studio media add --mod my-pack --kind speech --bank UG2_Speech --entry 0x4024 --record 1 --file line.flac
overbright-studio media add --mod my-pack --kind movie --name Scene01 --file scene01.webm
overbright-studio media check --mod my-pack
```

`media check` reads every file as the game does and names each place against the game's files; its exit code says whether
every file passes. A pack file (`.obpk`) made from the mod folder carries these files and lists `audio` in its contents.

## The original's own sounds

The files above are your own. The game's sounds are never copied into a pack: Studio's Browser writes one as a WAV file
for your own use (marked as from the game files), and `media add` refuses nothing about where your file came from, but a pack
that you share should hold only sound you may share.
