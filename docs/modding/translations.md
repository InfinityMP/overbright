# Translating the game and the tools

Two things can be translated by a mod pack: the game's own texts (menus, dialogs, messages: the **strings** below) and
the buttons and lines of Overbright's own tools (launcher, map editor, Studio: the **tools' words**, further down).
A pack can also add a whole language. Nothing is translated by machine and no translation is shipped with Overbright.

## The game's strings

Every text the game shows is a string of the language's table, found by the hash of its label (`IND_GRAPHICS_BODY`).
A pack changes or adds strings per language in `text/<language>/strings.toml` (the language in lower case, as above):

```toml
schema = "ob.strings/1.0"

[[string]]
label = "IND_GRAPHICS_BODY"
text = "Die Grafikoptionen"

[[string]]
hash = "0x881F8EFA"
text = "Zeile eins\nZeile zwei"
```

A string is named by its `hash` (`0x` and up to 8 hex digits), by its `label`, or by both (they must agree). The text
is written as a one-line TOML string with escapes (`\n` for a line break), up to 4,096 bytes, no NUL; an empty text blanks
the string. The packs are read in load order and the stronger pack's text wins; a string a pack leaves out is the
original's. A file that cannot be read is left out whole, an entry that is wrong alone (not a hash, a label that does not
give the hash, a repeated hash, a text too long, the byte form `bytes = ...`, `op = "disabled"`), and the log names
the pack, the entry and the reason once; the original's text stays. With no pack nothing changes: the game reads
its own tables as before.

A string that only a pack's `english/strings.toml` has (one the game's tables do not) reads English in every other
language too, until that language's file gives it. An English text that replaces a string the other languages have
changes English only.

### A language of your own

1. **Add language** on Studio's Data page, Strings tab ([studio.md](studio.md), "Strings"), or
   `strings addlanguage --name Klingon` (command line, [studio-cli.md](studio-cli.md)) or, by hand, a
   `text/klingon/language.toml`:

   ```toml
   schema = "ob.language/1.0"
   op = "add"
   name = "Klingon"
   role = "player"
   ```

2. Put the strings in `text/klingon/strings.toml`: in Studio's Strings table (a string you change is written there), or **Add string** for a string the game does not have, with its text in each language you write. A string you leave out reads English.
3. For a script the game's fonts do not cover, add fonts in `text/klingon/fonts/` and their glyph pages as UI textures
   ([HUD layout](hud-layout.md), "UI art"). A language that uses the game's letters needs nothing more.

With the pack switched on the launcher's Game language row lists Klingon (the language's name, when it is its key in
another case) and the game starts in it with `--language Klingon`. The language's strings, fonts and glyph pages
start from the English file's. Only one-byte letters the game's English fonts have are shown unless you add fonts.
The game's own languages are chosen as before: the ones whose file is in the game's `LANGUAGES` folder and that the
engine can show (English, French, German, Italian, Spanish, Dutch, Swedish and Danish); English unless the player
chooses another (**choice**; the original's `Language` setting is traced in docs/original/tracing/language.md). A language's credits and save texts are files of their own, below.

### Credits and save messages

The Credits screen and the messages of the save dialogs ("Save successful", "Overwrite?") come from files of their own.
A pack gives them in `text/<language>/credits/<FILE>.toml` and `text/<language>/memcard.toml`. Start from the game's:

```sh
overbright-studio-cli strings files
overbright-studio-cli strings files --file text/german/memcard.toml --to my-pack/text/german/memcard.toml
```

Edit the texts and leave their number and order as they are: the game asks for the save messages by place. Such a file
takes the original's place whole, and with several packs the strongest one's counts. One that does not read is left out
and the log says why; `anim check` names it before you play. The screens read the file when they open.

### Tables for translators

`strings export` writes a language's strings as a **CSV** or **PO** table and `strings import` reads one back
([studio-cli.md](studio-cli.md)); Studio's Data page (Strings) does the same with its Export table and Import
table buttons ([studio.md](studio.md), "Data").

- CSV has the columns `hash`, `label`, `original` (the game's text, for reference) and `text`, with a byte-order mark
  so a spreadsheet opens it as UTF-8. Only `hash` (or `label`) and `text` are read back.
- PO is GNU gettext: `msgctxt` is the hash, `msgid` the original's text, `msgstr` your text, `#. label` the label's
  name; Poedit and the like open it. A `#, fuzzy` entry is left out on import.
- Both come back text for text: line breaks, quotes, commas, tabs, leading and trailing spaces and the C1 control
  characters of the original's texts are kept; nothing is trimmed or normalised.
- A line with no text is untranslated and left out; `strings import --keep-empty` keeps it as a blank string.
- An import is all or none and one undo step; one line that cannot be used (a hash that is not a string of the game and
  has no label, a text too long) refuses the file and names the line.

The two tables are made by `ob_asset_format::strings` (tests: `strings::tests`, `ob_studio::strings::tests`).

## The tools' words

## Make one

1. In your pack's folder make `text/<language>/words.toml`, where `<language>` is the game's language in lower
   case (`german`, `french`, `spanish`, …). The tools use the language the game is set to.
2. List the words. The key is the English text exactly as the tool shows it.

```toml
schema = "ob.words/1.0"

[words]
"Back" = "Zurück"
"Create" = "Erstellen"
```

A word you leave out shows in English, so you can translate a little at a time. With several packs on, the stronger
pack's word wins. A file that cannot be read is left out whole and the log names the pack and the reason.

The format is in [asset-format/text.md](asset-format/text.md) §3.10. The game's own texts (menus, dialogs) are the
string tables above and are not changed by this file.

## Fonts

Studio's own words use Studio's fonts. The game's text (menus, subtitles) is drawn with the game's bitmap fonts, which a
mod pack can replace or add to, for every language or for one (`text/<language>/fonts/`), for scripts the original's
fonts do not cover: see "UI art" in [HUD layout](hud-layout.md).

## State of the tools

The lookup and the file are in place (`ob_look::words::tr`, `ob_assets::words_table`). Studio reads the table at its
start and shows its own words (menus, rail, pages, legends, dialogs) through it; the launcher and the map editor's
standalone program move over one screen at a time, so a word shows translated once its screen has been moved. A few
words stay English by design: lines with a number or name in them, the key names, and the names of the two tutorial
mods, which the tutorials type for you.
