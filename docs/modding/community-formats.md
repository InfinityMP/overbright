# Community car and mod tool formats

A survey of the tools and files that the community uses to make cars, sounds and data mods for the 2004 game, with
what each one writes, whether the format is written down, how the tool and its typical content are licensed, and
whether you can make test files without using anyone's content. It decides what the car, sound and script importers
of Studio accept ([asset-format/cars.md](asset-format/cars.md), [sound-packs.md](sound-packs.md)).

Overbright ships none of the tools or content named here. It reads files a player adds.

How sure a claim is: **read** (stated in the tool's own readme or documentation, or seen in its public source),
**not stated** (the source says nothing about it), **open** (not checked). Licences were read from each project's
repository page or its release page; no tool was downloaded or run for this survey.

## What a community car is

A car added to the game is not one file. It is a set of files that go into the game folder:

| Part | Files | Written by |
|---|---|---|
| Body, parts, wheels | `CARS/<NAME>/GEOMETRY.BIN`, `TEXTURES.BIN` (and `VINYLS.BIN`) | NFS-CarToolkit, from a 3D model |
| Car record, parts list, presets, strings | `GLOBAL/GLOBALB.LZC` and `GLOBALB.BUN` (car types, parts database, preset rides), `LANGUAGES/<language>.bin` | Binary / Binarius, by hand or by endscript |
| Part animation pivots | `CARS/<NAME>/PARTS_ANIMATIONS.BIN` | PartAnimatorulator, or a hex editor |
| Engine and gearbox sound | `scripts/CarSoundData/**.ini`, `SOUND/ENGINE/*.gin`, `*.abk` | NFSU2 Car Sound Tuner (plugin and its INI files) |
| More customisation, extra slots, add-on car limits | `scripts/UnlimiterData*.ini`, `NFSU2UnlimiterSettings.ini` | NFSU2 Unlimiter (plugin) |
| The code that makes the extras work | `scripts/*.asi`, `dinput8.dll` | the plugins above |

So an importer has three separable jobs: the **model files** (a car folder), the **database edits** (what a script
does to `GLOBALB`), and the **sound and extras INI files**. Overbright does not run `.asi` plugins or other EXE
patches; where a plugin gives a feature, Overbright reads the plugin's data files itself, as it does for the Car
Sound Tuner.

## Tools

### NFS-CarToolkit (car and part models)

- **What it does.** Turns a 3D model with the community's part names into a car folder, and the other way round.
  The NFSU2 and Most Wanted guides use it for every car and every new part set; parts are named through the
  `XNAME` field and the text files `Data\<game>\GenericParts.txt` and `Parts_Racer.txt`. (read, in the NFS Modders
  Corner add-on parts guide)
- **Files written.** `GEOMETRY.BIN` and `TEXTURES.BIN` for NFSU2; a car folder is copied to `CARS/<NAME>/`.
- **Format documented.** No. The guides call the tool the reference and the add-on parts guide says there is "no
  concise documentation on the subject".
- **Licence of the tool.** Not stated. It is described by an open-source competitor as Windows-only and closed
  source; no repository or licence page was found. Treat it as proprietary freeware.
- **Licence of typical content.** Cars are ripped or converted from other games; many are made from EA, other
  publishers' or licensed manufacturer models. Content pages usually ask for credit and state no licence. Overbright
  must never bundle such content.
- **Own test files.** The container is the game's own `GEOMETRY.BIN`, which Overbright already reads
  (`crates/ob-formats`). There is **no writer** in the tree today, so test files for the car importer come from
  one of two places: a tiny hand-built `GEOMETRY.BIN` made by a test-only writer (open work, see the sizing note), or
  a car folder of the player's own game, used only in tests that need the player's own files.

### Open-source readers of the same containers

- **PryHUB / `gizmo-nfs`** (Apache-2.0 or MIT, per the repository). A parser and command-line tool for NFSU2 car
  folders: `GEOMETRY.BIN`, TPK textures, `GLOBALB` car records, the player profile, glTF export. Its readme states
  that several sub-formats "have no public byte-level spec" and were found from a real install. Useful as a second
  opinion on byte layouts; its licence allows reading and citing, and code could be taken with a notice
  (THIRD-PARTY-NOTICES.md). Nothing in it is a community-facing exchange format.
- **NFSTools/GlobalLib** (MIT), **SpeedReflect/Nikki** (MIT) and **nlgxzef/Darius** (MIT): the libraries behind
  Binary and Binarius; they read and write `GLOBAL*.BUN`/`.LZC` and car parts. The repositories describe code, not a
  spec.

### Binary and Binarius (database editor and endscripts)

- **What it does.** Edits the `GLOBAL` databases: car types, parts (`DBModelParts`, slot overrides), presets, strings,
  textures, careers. Binarius is the maintained fork. Supports Underground 2. (read)
- **Files written.** `GLOBAL/GLOBALA.LZC`, `GLOBALB.LZC`, `LANGUAGES/*.bin`, backup files.
- **Scripts.** A mod ships a text **endscript** (`.end`, first line `[VERSN2]`) that tells the editor what to change.
  One command per line; about 60 commands in these groups: script control and choices (`version`, `checkbox`, `if`),
  collections (`add_collection`, `copy_collection`, `update_collection`, `import`), careers, car parts
  (`*_inparts`, attributes), strings, textures, game files, files and folders, INI files. (read: Endscript
  `DOCUMENTATION.md`)
- **Format documented.** The script language: yes, in full, with version tags per command. The databases the script
  edits: only by field names in the editor and the community guides, not byte layouts.
- **Licence.** Binary: GPL-3.0. Binarius: GPL-3.0. Endscript: MIT. Nikki, Darius, GlobalLib: MIT. All compatible with
  Overbright's GPL-3.0-or-later; any code taken keeps its header and goes into THIRD-PARTY-NOTICES.md. The
  Binary repository is archived; Binarius and Endscript were updated this month.
- **Licence of typical content.** A script is usually a short list of field values for a car (performance numbers,
  names). It refers to files the mod ships (textures, geometry) with their own terms.
- **Own test files.** Yes for scripts: they are text, and we write our own in the documented syntax. For the effect,
  a script applied to a record needs the game's `GLOBALB`, so the fixtures that show the result are private tests
  (`NFSU2_ROOT`); a test that only parses a script and lists what it would do needs no game file.
- **Related, already read.** The HUD mod in the launcher also ships a Binary-style `.end` (the HUD part's
  `assets/userstart.end` and the map part's `Binary/script.end`, [texture-packs.md](texture-packs.md)); today they
  are only used to find the package's parts, not executed.

### NFSU2 Car Sound Tuner (sound data)

- **What it does.** A plugin that moves the game's hardcoded sound tables into INI files. Sound packs depend on it.
- **Files written.** Under `scripts/CarSoundData/`: `CarTypeMapping/<CAR>.ini`, `CarDataMapping/<nn>.ini`,
  `EngineData`, `DualGinsu`, `ShiftPatterns`, `SweetnerDataSet`, `TurboDataSet`, `AccelFromIdle` (`<nn>.ini`);
  `NFSU2CarSoundTunerSettings.ini`; the recordings `*.gin` and banks `*.abk` a pack adds. (read)
- **Format documented.** Yes for the INI keys (the readme walks through an example of every level; the community
  keeps a value reference); the executable addresses it patches are in its source. `.gin` and `.abk` are the game's
  own sound formats, which Overbright already plays.
- **Licence.** The repository (nlgxzef/NFSU2CarSoundTuner) has no licence file and its release page states none; the
  mod page footer says "No rights reserved". Not clearly open: Overbright reads the files and must not copy the
  plugin's code or example files into the tree.
- **Licence of typical content.** Sound packs hold engine recordings made or ripped by pack authors; terms are not
  stated on the pack pages. Never bundled.
- **Already in Overbright.** The game reads these INI files directly when **Car Sound Tuner sounds** is on
  ([sound-packs.md](sound-packs.md)). The remaining step is an **import** into a mod pack (engine recordings and
  an assignment file, [asset-format/audio.md](asset-format/audio.md)) so the pack no longer needs the tuner's folder.
- **Own test files.** Yes. The INI keys are plain text; we write our own with invented values and our own tiny `.gin`.

### NFSU2 Unlimiter and the Extended Customization data

- **What it does.** A plugin that lifts limits for add-on cars (car count, traffic cars, extra customisation slots).
  Its data files: `NFSU2UnlimiterSettings.ini`, `UnlimiterData_General.ini`, `UnlimiterData/<CARNAME>.ini` (per
  car overrides), `_PresetCars`, `_PaintGroups`, `_RimBrands`, `_VinylGroups`, camera angle files per slot. (read:
  Unlimiter wiki)
- **Format documented.** The files and what they are for: yes, in the wiki (work in progress); the key lists are in
  the Features and "Modding with Unlimiter" pages.
- **Licence.** No licence file in the repository (not stated). The readme states that parts of the code were written
  with AI assistance. Reading its INI files is fine; copying its code or the assets its installer adds is not.
- **Relevance.** Add-on cars rely on it. Overbright's own car registry replaces the limit lifting
  (asset-format/layering.md); only the per-car data (names, icons, paint groups, rim brands, cameras) is a candidate
  import. Open: how many add-on cars in the wild need those files to look right.
- **Own test files.** Yes, once we choose the keys we read; we write our own INI files.

### Other tools seen

| Tool | What it does | Files | Licence | Importer scope |
|---|---|---|---|---|
| MemphisRider (AJLethal) | Exports and imports car slots and presets of a save; adds XNAMEs for add-on cars | save files, Binary preset data | MIT; Python | Not an importer input. Its preset export is a source of preset records; the save format is already read. Saves are never changed by Overbright importers |
| PartAnimatorulator (TVasya) | Edits hood, trunk, door pivots | `PARTS_ANIMATIONS.BIN` | not stated | Open: format not read yet; low priority |
| NFS-Hasher (in Binary) | The name hash used by parts and `XNAME` | none; a function | in Binary (GPL-3.0) | Already needed: Overbright has the name hash |
| NFSU2 ModTools (nfsu360) | Compiles geometry and textures, wheel positions | `GEOMETRY.BIN`, `TEXTURES.BIN`, `GLOBALB.LZC` | not stated | Superseded by CarToolkit; same containers |
| NFS-VltEd / `.modscript` | Edits the VLT databases of other games in the series | VLT | author says NFSU2 has no VLT database | Not applicable to this game |
| ZModeler 1.07b | 3D modelling, the usual modelling step before CarToolkit | `.z3d` | closed, free | Not an input; its models pass through CarToolkit |
| DXTBmp, GIMP DDS plugin, HxD | Texture and hex editing | `.dds` | various | `.dds` inside `TEXTURES.BIN` is the game's own container |
| Ed - The Car Dealer | Garage data for cars | not read | not stated | Open |
| NFSU2 Redux style `.tpf` | TexMod texture packages | `.tpf` | per pack | Already imported ([texmod-import.md](texmod-import.md)) |

## What Overbright already reads

| Format | State |
|---|---|
| `GEOMETRY.BIN`, `TEXTURES.BIN`, `VINYLS.BIN`, `GLOBALB`, name hash | read (car meshes, textures, car records, parts, presets) |
| `.gin`, `.abk` sound files | read and played |
| Car Sound Tuner INI files | read at run time with the setting on; imported as engine recordings and assignments (Studio's sound importer) |
| TexMod `.tpf` | converted ([texmod-import.md](texmod-import.md)) |
| The HUD mod package | unpacked, parts found |
| glTF 2.0 | written by Studio's mesh export; read for the asset format's meshes (asset-format/meshes.md) |
| Binary endscripts | `update_collection`, `increase_collection`, `decrease_collection` of car type values imported as overlay entries (Studio's script importer); the rest listed as not taken |
| A car folder (`GEOMETRY.BIN`, `TEXTURES.BIN`) | imported as an added car (Studio's car importer) |
| Unlimiter INI files | not read |
| `PARTS_ANIMATIONS.BIN` | not read |

## What can be tested without anyone's content

- **Scripts and INI files**: text, written by us in the documented syntax with invented values. No licence issue.
- **Binary containers** (`GEOMETRY.BIN`, `TEXTURES.BIN`, `.gin`, `.abk`): our own tiny files from a test writer. The
  car and sound tests that need real data use the player's own game (`NFSU2_ROOT`), never a downloaded add-on car.
- **Typical content** (cars, sound packs): never in the repository, never in a test, never as a screenshot. The
  survey found no car pack with a licence that allows redistribution.

## Order of work

Decided from the table above:

1. **Sound pack import** from Car Sound Tuner files (documented, text, already parsed at run time).
2. **Script reader**: parse endscripts, report what each command would change, and apply the commands that map to
   record overlays (car, part, preset fields; strings). The rest are reported as not importable.
3. **Car folder import**: read an add-on car's `CARS/<NAME>/` folder and its record into the car unit and the car
   registry.
   Done for the folder: Studio's car importer ([studio.md](studio.md), "Car importer"); the record comes from a copy of a game car,
   not from the folder's database edits (step 2).

Steps 1 and 2 are done in Studio's import dialog: the sound importer takes recordings and per-car choices, the
script importer takes value changes of existing car types ([studio.md](studio.md), "Sound importer", "Script importer").

How the script importer names fields: Binarius' property names are those of the Darius library's car type classes
(MIT, credited in THIRD-PARTY-NOTICES.md; `CarTypeInfo`, `EngineInfo`, `RigidBodyInfo`, `TireInfo`, read in the public source). A name is taken only when
its offset and size in that class equal a field of Overbright's car record (**observed** in the sources, not
traced in the game); `Cost`, `ManufacturerName`, `HeadlightFOV` and the rest are refused until their place in the
record is known here. The Endscript documentation's examples use both `GLOBAL\GLOBALB.LZC` and `.BUN` for
`CarTypeInfos`; in the reference install the decompressed LZC equals the BUN byte for byte (**observed**), so both
names are read as the car types.

Sizes are in the issue.
