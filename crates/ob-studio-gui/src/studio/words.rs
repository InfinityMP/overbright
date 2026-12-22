//! The shell's words, in one table (docs/STYLE.md: plain words, one word per action). The words the programs share
//! (Back, Select, Undo …) come from `ob_look::words`.

pub use ob_look::words::QUIT;

/// A word as the language in force writes it (docs/modding/translations.md): every word the shell shows goes
/// through this at the place it is shown, so with English (no table) it is the word itself.
pub fn t(english: &'static str) -> &'static str {
    ob_look::words::tr_static(english)
}

/// Edit hygiene (the map editor): the snap mode shown in the hint line, and the status after Esc puts a drag back.
pub const DRAG_CANCELLED: &str = "Drag cancelled: everything is back where it was";
pub const SNAP_TO_SURFACE: &str = "To surface";
pub const SNAP_KEEP_HEIGHT: &str = "Keep height";
pub const SNAP_FREE: &str = "Free";
pub const SNAP: &str = "Snap";
/// The hint line's snap part: "Snap: To surface · K: next mode".
pub fn snap_hint(mode: &str) -> String {
    format!("Snap: {mode} · K: next mode")
}
pub const SNAP_HINT_ROAD: &str = "To the road";
pub const STREET_SELECTED: &str = "Street selected up to the junctions at both ends";
pub const NO_STREET_HERE: &str = "No street to select: select a prop on a street first";
pub const APPLY: &str = "Apply";
/// The map editor's Look section (a prop's swapped textures and tint) and Edit ▸ Revert look.
pub const LOOK: &str = "Look";
pub const REVERT_LOOK: &str = "Revert look";
pub const TEXTURE_AS_GAME: &str = "As the game has it";
pub const FIND_TEXTURE: &str = "Find a texture…";
pub const NO_SWAPPABLE: &str = "This model has no texture you can swap.";
pub const TINT: &str = "Tint";
pub const TINT_HINT: &str = "Multiplies the prop's colours: 1 leaves them, 0 takes the colour out, up to 2";
pub const LOOK_NOTE: &str = "Only this prop changes. Its mapping and edges stay; the mod holds names and numbers, no picture.";
pub const NOTHING_TO_REVERT: &str = "Its look is not changed by this map mod";
pub const MORE_TEXTURES: &str = "More: type to narrow the list";
pub const TYPED_VALUE_WAITING: &str = "Enter or Apply uses it; Esc puts it back";

/// The World dock's Streaming tab (docs/modding/studio.md, "Streaming check").
pub const STREAM_FROM_CAMERA: &str = "From the camera";
pub const STREAM_NO_ROAD: &str = "No road section here: the camera is off the region's roads";
pub const STREAM_NOTHING: &str = "Nothing added or moved yet, so nothing can pop in.";
pub const STREAM_ALL_GOOD: &str = "Every added or moved prop loads and draws where it is seen.";
pub const STREAM_DRAWS: &str = "Draws";
pub const STREAM_LOADS: &str = "Loads";
pub const STREAM_SELECTED: &str = "Selected prop";
pub const STREAM_COLLISION_OK: &str = "Its collision loads wherever the road is near it";
pub const STREAM_COLLISION_GAP: &str = "A road near it does not load it: a car there passes through";
pub const STREAM_NOTE: &str = "Measured from the region's section lists. The size check compares with the original's streaming pool (60,000 KB, each section rounded up to 128 bytes); loading screens and other borrowers can take part of the pool for a while.";
/// "From the camera: road section 121 · loads 38 sections (12.4 of 58.6 MB) · draws 21".
pub fn stream_spot(road: u32, loads: usize, mb: f64, pool_mb: f64, draws: usize) -> String {
    format!("{}: road section {road} · loads {loads} sections ({mb:.1} of {pool_mb:.1} MB) · draws {draws}", t(STREAM_FROM_CAMERA))
}
/// "Draws: 101, 102 … (+3)" and "Loads: …".
pub fn stream_list(what: &'static str, sections: &[u32]) -> String {
    const SHOWN: usize = 40;
    let v: Vec<String> = sections.iter().take(SHOWN).map(u32::to_string).collect();
    if sections.len() > SHOWN {
        format!("{}: {} … (+{})", t(what), v.join(", "), sections.len() - SHOWN)
    } else {
        format!("{}: {}", t(what), v.join(", "))
    }
}
/// "Selected prop XO_CONE: section 1407, drawn from 4 road sections; …".
pub fn stream_item(name: &str, section: u32, from: usize, collision: &'static str) -> String {
    format!("{} {name}: section {section}, drawn from {from} road section{}. {}", t(STREAM_SELECTED), if from == 1 { "" } else { "s" }, t(collision))
}
/// The fix's button.
pub fn stream_fix(section: u32) -> String {
    format!("Stream with section {section}")
}
pub const STREAM_FIX_HELP: &str = "Give this added prop the stream section that the most road sections around it draw: one step you can undo";

pub const STUDIO: &str = "Overbright Studio";
/// Shading modes of the 3D view and pop-out windows (docs/modding/studio.md, "Windows and shading").
pub const VIEW_3D: &str = "3D view";
pub const SHADING: &str = "Shading";
pub const SHADE_GAME: &str = "Game look";
pub const SHADE_TEXTURED: &str = "Textured";
pub const SHADE_UNLIT: &str = "Unlit";
pub const SHADE_VERTEX: &str = "Vertex light";
pub const SHADE_WIRE: &str = "Wireframe";
pub const SHADE_NEXT: &str = "Next shading";
pub const SHADE_HELP: &str = "Draw the 3D view as the game does, or textured, unlit, vertex light or wireframe";
pub const SHADE_NO_LINES: &str = "This graphics card cannot draw lines: wireframe shows flat grey instead";
pub const POP_OUT: &str = "Pop out";
pub const DOCK_BACK: &str = "Dock back";
pub const POP_OUT_HELP: &str = "Pop the focused dock out into its own window; in a pop-out, dock it back (Esc, B)";
pub const IN_OWN_WINDOW: &str = "In its own window";
pub const F8: &str = "F8";
pub const CTRL_SHIFT_P: &str = "Ctrl+Shift+P";
pub const TOO_SMALL: &str = "Studio needs at least 960 × 600";
pub const FIND_HINT: &str = "Find anything…";
pub const NO_MOD_TITLE: &str = "No mod open";
pub const NO_MOD_LINE: &str = "Open one of your mods, or start a new one.";
pub const OPEN_A_MOD: &str = "Open a mod";
pub const READY_TITLE: &str = "Your new mod is ready";
pub const READY_LINE: &str =
    "Nothing changed yet. Move or add things in World, or make a race. Studio saves your work automatically.";
/// The Changes page's focus menu.
pub const RESET_TO_ORIGINAL: &str = "Reset to original";
pub const SHOW_IN_WORLD: &str = "Show in World";
pub const CHANGED_LINE: &str = "Studio saves your work automatically. Changes lists what differs from the original.";
pub const READ_ONLY_TITLE: &str = "Open to look at";
pub const GO_TO_WORLD: &str = "Go to World";
pub const MAKE_A_RACE: &str = "Make a race";
pub const OFF_IN_GAME: &str = "Off · Turn on in the launcher";
pub const SAVED: &str = "Saved automatically";
pub const SAVING_BEHIND: &str = "Saving is behind";
pub const SAVING: &str = "Saving…";
pub const PREVIOUS_WORKSPACE: &str = "Previous workspace";
pub const NEXT_WORKSPACE: &str = "Next workspace";
pub const PREVIOUS_AREA: &str = "Previous area";
pub const NEXT_AREA: &str = "Next area";
pub const TEXT_EDITING: &str = "Text editing";
pub const NO_KEY: &str = "No key";
pub const NO_BUTTON: &str = "No button";
pub const KEYS_AND_PADS: &str = "KEYS AND PADS";
pub const KEYS_AND_PADS_LINE: &str = "Every command's key and pad button. Change one, clear it, or put it back. The keys that move, select and leave, and the map editor's mouse and file keys, stay as they are.";
pub const KEYS_CHANGE: &str = "Change…";
pub const KEYS_KEY: &str = "Key";
pub const KEYS_PAD: &str = "Pad";
pub const KEYS_CLEAR: &str = "Clear";
pub const KEYS_RESET_ALL: &str = "Reset all";
pub const PRESS_A_KEY: &str = "Press the new key (Esc cancels)";
pub const PRESS_A_BUTTON: &str = "Press the new button (B cancels)";
pub const KEYS_CLEAR_MARK: &str = "×";
pub const KEYS_WAITING: &str = "…";
pub const KEYS_CHANGED_NOTE: &str = "Kept in Studio's settings, for every mod";
pub const KEY_NEEDS_CTRL: &str = "That key types text: add Ctrl or Alt, or use a function key";
pub const BUTTON_IS_FIXED: &str = "That button keeps its role";
pub const KEYS_CLASH_OPEN: &str = "Keys and pads, open";
/// The clash banner: what the new key or button meets.
pub fn clash_line(chord: &str, with: &str) -> String {
    format!("{chord} is already {with}.")
}
pub fn keys_range(from: usize, to: usize, of: usize) -> String {
    format!("{from}–{to} of {of}")
}
pub fn take_from(with: &str) -> String {
    format!("Take it from {with}")
}
pub const SETTINGS_PAGE: &str =
    "Studio's settings: the world view, the size of the window, contrast and motion, and the keys and pad buttons.";
pub const WORLD_VIEW: &str = "WORLD VIEW";
pub const WORLD_VIEW_LINE: &str = "Auto draws the lighter picture on integrated and software graphics. Weak GPU draws smaller, shorter and without shadows or reflections. Only Studio's view changes, never the game.";
pub const TOOLS_COME: &str = "Open a mod to edit its world";
pub const DOES_NOT_READ: &str = "Does not read";
/// [`DOES_NOT_READ`] after a name or in a line ("Harbour does not read").
pub fn does_not_read() -> String {
    t(DOES_NOT_READ).to_lowercase()
}
pub const CHANGES_NOT_KNOWN: &str = "Not known: its file does not read";
pub const OPEN_WHEN_IT_READS: &str = "Nothing until it reads";
pub const CANNOT_READ_LINE: &str = "Nothing was changed in it. Correct that line in the file, and Studio reads it again.";
pub const HOME_HAS_ITS_REPAIR: &str = "Home and Problems say what is wrong with its file";
pub const SHOW_ITS_FOLDER: &str = "Show its folder";
pub const VIEW_PLACEHOLDER: &str = "Open a mod on Home or in the Mod menu";
pub const INSPECTOR_EMPTY: &str = "Pick something in the view or the tree.";
pub const LEGEND_NOTE_KEYS: &str = "Keyboard: the legend follows the device you used last";
pub const LEGEND_NOTE_PAD: &str = "Pad: the legend follows the device you used last";

/// The Runs workspace.
pub const RUNS: &str = "Runs";
pub const NO_RUNS: &str = "No runs yet";
pub const NO_RUNS_HOW: &str = "Simulate a race with the Simulate button and its run is kept here.";

/// The Runs workspace's AI view and Performance view.
pub const AI_ACTION: &str = "AI action";
pub const AI_GOAL: &str = "AI goal";
pub const AI_TARGET_SPEED: &str = "Target speed";
pub const AI_MARKS: &str = "AI marks";
pub const AI_MARKS_HOVER: &str = "Where the chosen racer changed what it was doing, its aim and the speed it aimed for";
pub const AI_NONE: &str = "This run has no AI records. Record it with Drive to record, or the game's --run-channels ai.";
pub const AI_NOT_THIS_CAR: &str = "The AI does not drive this car in this run.";
pub const AI_JUST_DRIVE: &str = "Drive the line";
pub const AI_PASS: &str = "Pass";
pub const AI_BLOCK: &str = "Block";
pub const AI_GOT_HIT: &str = "Got hit";
pub const AI_AVOID: &str = "Avoid";
pub const AI_RECOVER: &str = "Recover";
pub const AI_PURSUIT: &str = "Pursue";
pub const AI_DRAG_LANE: &str = "Drag lane";
pub const AI_DRAG_WALL: &str = "Drag wall";
pub const AI_DRAG_HIT: &str = "Drag hit";
pub const AI_GOAL_PURSUIT: &str = "Pursuit";
pub const PERFORMANCE: &str = "Performance";
pub const PROFILE_RUNS: &str = "Profile test runs";
pub const PROFILE_RUNS_HOVER: &str = "A kept test run also writes its frame times and the game's profiler spans beside the run, for the Performance tab. Off unless you turn it on; it changes nothing in the run";
/// Runs' Difference tab (docs/modding/studio.md, "Runs"): where two runs part ways.
pub const DIFFERENCE: &str = "Difference";
pub const DIFF_NO_RUN: &str = "No run shown. Open one in the list on the left, then Compare it with a second run.";
pub const DIFF_NO_SECOND: &str = "Compare the run with a second one (C on a row of the list) to see where they part ways.";
pub const DIFF_NONE: &str = "The two runs are the same: every record and every state hash they share match. State hashes compared:";
pub const DIFF_PART_AT: &str = "The runs part ways at";
pub const DIFF_HASH_ONLY: &str = "Every record matches, but the state hash differs from";
pub const DIFF_GO_TO: &str = "Go to it";
pub const DIFF_GO_TO_HOVER: &str = "Move the timeline to that moment";
pub const DIFF_MORE_AT_TICK: &str = "More values differ at that tick:";
pub const DIFF_PART: &str = "Part of the world";
pub const DIFF_FIELD: &str = "Field";
pub const DIFF_HASH_FIRST: &str = "The state hash, which covers the whole world, first differs at tick";
pub const DIFF_HASH_EARLIER: &str = "The state hash already differs at tick";
pub const DIFF_HASH_EARLIER_WHY: &str = "A part of the world the run file does not record changed first.";
pub const DIFF_HASH_WINDOW: &str = "The change is in a part of the world the run file does not record. It began within this many ticks up to the hash:";
pub const DIFF_SEE_STATE_FILES: &str = "To see which field, compare the two runs' state files below.";
pub const DIFF_TICKS_HELD: &str = "Ticks held by the first and the second run:";
pub const DIFF_STATE_FILES: &str = "State files";
pub const DIFF_STATE_FILES_HOW: &str = "Two world state files (ob.state), compared field by field: every field that differs, in the part of the world it belongs to.";
pub const DIFF_STATE_A: &str = "First state file";
pub const DIFF_STATE_B: &str = "Second state file";
pub const DIFF_STATES_SAME: &str = "The two state files hold the same state: no field differs.";
pub const DIFF_FIELDS_DIFFER: &str = "Fields that differ:";
pub const DIFF_MORE_FIELDS: &str = "More fields differ:";
pub const DIFF_FIRST_FILE: &str = "First file";
pub const DIFF_SECOND_FILE: &str = "Second file";
pub const NO_PERF: &str = "This run has no performance trace. Turn on Profile test runs on the Runs list, then Drive to record.";
pub const FRAME_TIMES: &str = "Frame times";
pub const WORST_FRAMES: &str = "Worst frames";
pub const PROFILER_SPANS: &str = "Profiler spans";
pub const EXPORT_FOR_PROFILER: &str = "Export for profiler";
pub const EXPORT_FOR_PROFILER_HOVER: &str = "Write the trace as a Chrome trace file next to the run, for Perfetto, chrome://tracing or Speedscope";
pub const PERF_NO_FRAMES: &str = "This trace has spans but no frame times.";

/// The Browser's menus, fonts, animations, magazines, movies and speech.
pub const SEARCH_MENUS: &str = "Search menus by name";
pub const SEARCH_FONTS: &str = "Search fonts by name";
pub const SEARCH_ANIMATIONS: &str = "Search animations by the model they move";
pub const SEARCH_MAGAZINES: &str = "Search magazine covers by name";
pub const SEARCH_MOVIES: &str = "Search movies by name";
pub const SEARCH_SPEECH: &str = "Search speech lines by bank, entry or keys";
/// The Browser's Engine sounds (docs/modding/studio.md "Engine sounds"): the recordings, the bench, the assignment.
pub const ENGINE_SOUNDS: &str = "Engine sounds";
pub const SEARCH_ENGINES: &str = "Search engine recordings by name or by a car that plays one";
pub const HINT_ENGINES: &str = "Engine recordings: Enter plays an rpm sweep, Ctrl+E writes it as a WAV";
pub const NO_ENGINES: &str = "The game has no engine recordings here";
pub const PREVIEW_ENGINE: &str = "Engine recording";
pub const PLAY_SWEEP: &str = "Play sweep";
pub const USE_FOR_BENCH_CAR: &str = "Use for the Bench car";
pub const ENGINE_USE_FOR_CAR: &str = "Use for a car…";
pub const ENGINE_ADD: &str = "Add a recording…";
pub const ENGINE_USE_TITLE: &str = "Use for a car";
pub const ENGINE_ADD_TITLE: &str = "Add a recording";
pub const ENGINE_USE_LINE: &str = "Give a car type this engine recording in the mod. Nothing is written until you take Use.";
pub const ENGINE_ADD_LINE: &str = "Add a GIN engine recording to the mod: a new name, or one the game has to replace that recording.";
pub const ENGINE_CAR_HINT: &str = "A car type, as the Cars table of Data has it";
pub const ENGINE_LEVELS: &str = "Engine levels";
pub const ENGINE_EVERY_LEVEL: &str = "Every level";
pub const ENGINE_FILE: &str = "GIN file";
pub const ENGINE_FILE_HINT: &str = "The path of the GIN file";
pub const ENGINE_NAME_HINT: &str = "Left empty: the file's name";
pub const ENGINE_USE_BUTTON: &str = "Use";
pub const ENGINE_TYPE_A_CAR: &str = "Type a car type, or step through them with the arrows";
pub const ENGINE_TYPE_A_FILE: &str = "Type the path of a GIN file";
pub const ENGINE_STEP_KEYS: &str = "← → change the car or the levels";
pub const MEDIA_SEARCH: &str = "Search the mod's sound and movie files by place or file name";
pub const MEDIA_HINT: &str = "Your sound and movie files: Ctrl+Shift+M adds, Ctrl+Shift+T takes out, Ctrl+Shift+R puts back, Ctrl+E exports";
pub const MEDIA_NONE: &str = "This mod has no sound or movie files yet. Add one with Add a file (Ctrl+Shift+M).";
pub const MEDIA_NO_MOD: &str = "Open a mod first: the sound and movie files are the mod's own";
pub const MEDIA_CHOOSE_FILE: &str = "Choose one of the mod's files first (Ctrl+Shift+T takes the chosen one out)";
pub const PREVIEW_MEDIA: &str = "A sound or movie file of this mod";
pub const MEDIA_ADD: &str = "Add a file…";
pub const MEDIA_ADD_TITLE: &str = "Add a sound or a movie";
pub const MEDIA_ADD_LINE: &str = "Replaces one of the game's sounds, speech lines or movies. Nothing is written until Add.";
pub const MEDIA_REMOVE: &str = "Take out";
pub const MEDIA_UNDO: &str = "Put back";
pub const MEDIA_EXPORT: &str = "Export all";
pub const MEDIA_KIND: &str = "What it replaces";
pub const MEDIA_SOUND: &str = "A sound";
pub const MEDIA_SPEECH: &str = "A speech line";
pub const MEDIA_MOVIE: &str = "A movie";
pub const MEDIA_FILE: &str = FILE;
pub const MEDIA_FILE_HINT: &str = "The path of a WAV, FLAC, Ogg, Opus or MP3 file, or an AV1 or VP6 movie file";
pub const MEDIA_BANK: &str = LABEL_BANK;
pub const MEDIA_BANK_SOUND_HINT: &str = "Below SOUND, as the Sounds chip shows it: IG_GLOBAL/FX_Rain_MB";
pub const MEDIA_BANK_SPEECH_HINT: &str = "UG2_Speech or nisaudio";
pub const MEDIA_SLOT: &str = "Sound number";
pub const MEDIA_SLOT_HINT: &str = "The sound's number in the bank";
pub const MEDIA_ENTRY: &str = LABEL_ENTRY;
pub const MEDIA_ENTRY_HINT: &str = "0x4024 or a number";
pub const MEDIA_RECORD: &str = LABEL_LINE;
pub const MEDIA_RECORD_HINT: &str = "The line's number";
pub const MEDIA_MOVIE_NAME: &str = PREVIEW_MOVIE;
pub const MEDIA_MOVIE_HINT: &str = "The game's name for it: Scene01, ealogo";
pub const MEDIA_SOUNDTRACK: &str = "Soundtrack (IVF only)";
pub const MEDIA_SOUNDTRACK_HINT: &str = "A sound file for an IVF movie; empty for none";
pub const MEDIA_TYPE_A_FILE: &str = "Type the path of the file";
pub const MEDIA_CHECKING: &str = "Reading the file…";
pub const MEDIA_STEP_KEYS: &str = "← → change what it replaces";
pub const MEDIA_LABEL_REPLACES: &str = "Replaces";
pub const MEDIA_LABEL_FILE: &str = FILE;
pub const MEDIA_LABEL_SIZE: &str = SIZE;
pub const MEDIA_LABEL_HOLDS: &str = "Holds";
pub const MEDIA_LABEL_CHECK: &str = "Check";
/// "FE/FE_MB #3 is added to this mod" after an Add.
pub fn media_added(place: &str, replaced: &[String]) -> String {
    if replaced.is_empty() {
        format!("{place} is added to this mod")
    } else {
        format!("{place} is added to this mod; the mod also has {}, and only one file plays for a place: take it out", replaced.join(", "))
    }
}
pub fn media_removed(place: &str) -> String {
    format!("{place} is taken out of this mod; Put back (Ctrl+Shift+R) returns it")
}
pub fn media_restored(files: &[String]) -> String {
    format!("Put back: {}", files.join(", "))
}
pub fn media_exported(n: usize, to: &str) -> String {
    format!("{n} media file{} written to {to}", if n == 1 { "" } else { "s" })
}
/// The Browser's Engine sounds: "Level 2".
pub fn engine_level(l: usize) -> String {
    format!("Level {l}")
}
/// The levels a form's choice names (0 is every level).
pub fn engine_levels_choice(i: usize) -> String {
    if i == 0 { t(ENGINE_EVERY_LEVEL).to_string() } else { engine_level(i - 1) }
}
pub fn engine_no_car(car: &str) -> String {
    format!("The game has no car type {car}")
}
pub fn engine_use_goes(car: &str, recording: &str, levels: &str) -> String {
    format!("{car} will play {recording} at {}", levels.to_lowercase())
}
pub fn engine_use_done(car: &str, recording: &str) -> String {
    format!("{car} plays {recording} in this mod")
}
pub fn engine_added(name: &str, replaces: bool) -> String {
    if replaces {
        format!("{name} replaces the game's recording of that name in this mod")
    } else {
        format!("{name} is added to this mod")
    }
}
pub const BENCH_CAR_FIRST: &str = "Choose a car on the Bench first: the recording is given to that car";
pub const RPM_TABLE: &str = "Rpm table";
pub const LABEL_RPM_RANGE: &str = "Rpm range";
pub const LABEL_SAMPLE_RATE: &str = "Sample rate";
pub const LABEL_CYCLES: &str = "Cycles";
pub const LABEL_PLAYED_BY: &str = "Played by";
pub const LABEL_GIVEN_BY_MOD: &str = "Given by the mod to";
pub const HINT_MENUS: &str = "The front end's screens: the preview is the screen as it starts";
pub const HINT_FONTS: &str = "The front end's bitmap fonts: the glyph sheet and a sample line";
pub const HINT_ANIMATIONS: &str = "The region's world animations: Enter plays one in World";
pub const HINT_MAGAZINES: &str = "The magazine covers and the pictures each picks from";
pub const HINT_MOVIES: &str = "The game's movies and the rules the original plays them by";
pub const HINT_SPEECH: &str = "Speech lines: Enter plays one";
pub const NO_MENUS: &str = "The game has no front-end screens here";
pub const NO_FONTS: &str = "The game has no fonts here";
pub const NO_ANIMATIONS: &str = "This region has no world animations";
pub const NO_MAGAZINES: &str = "The game has no magazine covers here";
pub const NO_MOVIES: &str = "The game has no movies listed here";
pub const NO_SPEECH: &str = "The game has no speech banks here";
pub const NO_VIEW_MATCH: &str = "Nothing matches";
pub const PLAY_IN_WORLD: &str = "Play in World";
pub const STOP_ANIMATION: &str = "Stop";
pub const PLAYING_ANIMATION: &str = "Playing in World: Esc or Stop puts it back";
pub const SAMPLE_TEXT: &str = "THE QUICK BROWN FOX JUMPS 0123456789";
pub const PREVIEW_FONT: &str = "Font";
pub const PREVIEW_ANIMATION: &str = "Animation";
pub const PREVIEW_COVER: &str = "Magazine cover";
pub const PREVIEW_MOVIE: &str = "Movie";
pub const PREVIEW_SPEECH: &str = "Speech line";
pub const SPEECH_LENGTH: &str = "Length";
pub const LABEL_PACKAGE: &str = "Package";
pub const LABEL_OBJECTS: &str = "Objects";
pub const LABEL_IMAGES: &str = "Images";
pub const LABEL_STRINGS: &str = "Strings";
pub const LABEL_BUTTONS: &str = "Buttons";
pub const LABEL_SCRIPTS: &str = "Scripts";
pub const LABEL_RESOURCES: &str = "Resources";
pub const LABEL_GLYPH_SHEET: &str = "Glyph sheet";
pub const LABEL_GLYPHS: &str = "Glyphs";
pub const LABEL_LINE_HEIGHT: &str = "Line height";
pub const LABEL_SHEET_SIZE: &str = "Sheet size";
pub const LABEL_KIND: &str = "Kind";
pub const LABEL_ID: &str = "Id";
pub const LABEL_PARTS: &str = "Parts";
pub const LABEL_STANDS_AT: &str = "Stands at";
pub const LABEL_IN_THIS_TRACK: &str = "In this track";
pub const LABEL_KEYS: &str = "Keys";
pub const LABEL_SETUP: &str = "Setup";
pub const LABEL_BACKGROUNDS: &str = "Backgrounds";
pub const LABEL_MASTHEADS: &str = "Mastheads";
pub const LABEL_MODELS: &str = "Models";
pub const LABEL_EXTRAS: &str = "Extras";
pub const LABEL_CAMERAS: &str = "Cameras";
pub const LABEL_ENVIRONMENT_MAPS: &str = "Environment maps";
pub const LABEL_GROUP: &str = "Group";
pub const LABEL_PICTURE_SIZE: &str = "Picture size";
pub const LABEL_FILE_SIZE: &str = "File size";
pub const LABEL_BANK: &str = "Bank";
pub const LABEL_ENTRY: &str = "Entry";
pub const LABEL_SELECTOR: &str = "Selector";
pub const LABEL_LINE: &str = "Line";
pub const LABEL_PLAYS: &str = "Plays";
pub const LABEL_OPENS: &str = "Opens";
pub const LABEL_SKIP: &str = "Skip";
pub const LABEL_SUBTITLES: &str = "Subtitles";
pub const LABEL_PICTURE: &str = "Picture";

pub const NO_PROBLEMS: &str = "No problems found";
pub const NOTHING_LOGGED: &str = "Nothing logged yet";
pub const NO_JOBS: &str = "No jobs running";
pub const PROBLEMS: &str = "Problems";
pub const SIMULATING: &str = "Simulating…";
pub const FIND_GO_TO: &str = "GO TO";
pub const FIND_COMMANDS: &str = "COMMANDS";
pub const FIND_MODS: &str = "YOUR MODS";
pub const PLACES_YOU_WERE: &str = "PLACES YOU WERE";
pub const FIND_PLACES: &str = "PLACES";
pub const NO_STEPS: &str = "No steps yet";
pub const NO_MODS_YET: &str = "No mods yet";
pub const ONLY_THIS_WINDOW: &str = "Changes · only this window writes it";
pub const IN_GAME_ON: &str = "In your game: on";
pub const IN_GAME_OFF: &str = "In your game: off · ";
pub const TURN_ON_IN_LAUNCHER: &str = "Turn on in the launcher";
pub const RESET_LAYOUT: &str = "Reset layout";
pub const COPY_ADDRESS: &str = "Copy address";
pub const TEST_HERE: &str = "Test here";
pub const NOTHING_SELECTED: &str = "Nothing selected";

/// The Mod page.
pub const MOD_PAGE_NO_MOD: &str = "Open a mod to see its details, check it and share it.";
pub const MOD_DETAILS: &str = "Mod details";
pub const IN_GAME_ON_SHORT: &str = "On";
pub const READY_TO_SHARE: &str = "READY TO SHARE";
pub const EXPORT: &str = "Export";
pub const EXPORT_ANYWAY: &str = ob_look::words::EXPORT_ANYWAY;
pub const DERIVED_TITLE: &str = ob_look::words::DERIVED_TITLE;
pub const SHOW: &str = "Show";
pub const HIDE: &str = "Hide";
pub const NOT_SET: &str = "Not set";

/// Making a mod: Home's "Start something new", File ▸ New mod… and its dialog.
pub const NEW_MOD: &str = "New mod…";
pub const IMPORT: &str = "Import…";
/// The words the importer begins a verdict with when it leaves something out.
pub const IMPORT_NOT_TAKEN: &str = "Not taken";
pub const EXPORT_AS_MOD_PACK: &str = "Export as mod pack…";
pub const IMPORT_TITLE: &str = "Import";
pub const IMPORT_LINE: &str = "Bring in a file or folder from another tool. Nothing is written until you take Import.";
pub const IMPORT_FILE_HINT: &str = "The path of the file or folder";
pub const IMPORT_READ_AS: &str = "Read as";
pub const IMPORT_MORE: &str = "More";
pub const IMPORT_OPEN_A_MOD_FIRST: &str = "Open a mod first: a file is imported into the open mod";
pub const IMPORT_ROW_VALUE: &str = "Bring in a file from another tool";
pub const IMPORT_DONE: &str = "Imported";
pub const CTRL_SHIFT_I: &str = "Ctrl+Shift+I";
pub const IMPORT_WHAT: &str = "Import a file from another tool into the open mod";
pub const ADD_LANGUAGE: &str = "Add language";
pub const ADD_STRING: &str = "Add string";
pub const ADD: &str = "Add";
pub const LANGUAGE_NAME: &str = "Language name";
pub const LANGUAGE_NAME_HINT: &str = "Klingon";
pub const ADD_LANGUAGE_LINE: &str =
    "A new language starts on the English strings; translate them in the Strings table.";
pub const ADD_STRING_LINE: &str = "A string the game does not have: its label and its text in each language you write.";
pub const STRING_LABEL: &str = "Label or hash";
pub const STRING_LABEL_HINT: &str = "MY_NEW_LABEL";
pub const STRING_LANGUAGE: &str = "Language";
pub const STRING_TEXT: &str = "Text";
pub const STRING_TYPE_FIRST: &str = "Type the label of the string";
pub const STRING_NOT_A_LABEL: &str = "Not a label: letters, digits and _, or 0x and the hash";
pub const STRING_NEEDS_TEXT: &str = "Type the text in at least one language";
pub const LANGUAGE_GOES: &str = "Goes in the mod as";
pub const STRING_GOES: &str = "Written in";
pub const ADD_LANGUAGE_FIRST: &str = "Choose the Strings table first";
pub const NEW_MOD_TITLE: &str = "New mod";
pub const NEW_MOD_LINE: &str = "Move, add and hide props and make races. The game's own files stay as they are.";
pub const NAME: &str = "Name";
pub const FOLDER: &str = "Folder";
pub const NAME_HINT: &str = "Docks remix";
pub const NEW_MOD_GOES: &str = "Goes in the folder";
pub const NEW_MOD_NAME_FIRST: &str = "Type a name; the folder is made from it";
pub const START_NEW: &str = "START SOMETHING NEW";
pub const EMPTY_MAP_MOD: &str = "Empty map mod";
pub const EMPTY_MAP_MOD_LINE: &str = "Props and races, nothing else";

/// Home's start and the tutorials (`guide`).
pub const START_HERE: &str = "START HERE";
pub const PLACES: &str = "WHAT EACH PLACE DOES";
pub const TUTORIAL: &str = "Tutorial";
pub const TUTORIAL_ROW: &str = "Your first mod";
pub const TUTORIAL_ROW_LINE: &str = "Tutorial · make a mod, place a prop, drive it, share it";
pub const END_TUTORIAL: &str = "End tutorial";
pub const GO_TO_RACES: &str = "Go to Races";
pub const RACE_TUTORIAL_ROW: &str = "Make your first race";
pub const RACE_TUTORIAL_ROW_LINE: &str = "Tutorial · base track, start, race points, test, share";
pub const OPEN_SAMPLE: &str = "Open the sample";

/// Home's templates and the sample (`ob_studio::create::Template`).
pub const SPRINT_RACE: &str = "Sprint race";
pub const SPRINT_RACE_LINE: &str = "One sprint along the docks, ready to change";
pub const CIRCUIT_RACE: &str = "Circuit race";
pub const CIRCUIT_RACE_LINE: &str = "Three laps downtown, ready to change";
pub const SAMPLE: &str = "SAMPLE";
pub const SAMPLE_RACE_PACK: &str = "Sample race pack";
pub const SAMPLE_LINE: &str = "Three races with start gates and signs";
pub const STARTS_WITH: &str = "Starts with";

/// Moved here from the pages: every plain word Studio draws is in this table (the test `every_word_comes_from_the_table`).
pub const BROWSER: &str = "Browser";
pub const NO_MOD_OPEN_OPEN_ONE_ON: &str = "No mod open: open one on Home to browse the game's models and textures of its region";
pub const SEARCH_MODELS_AND_TEXTURES_BY_NAME: &str = "Search models and textures by name, 0x hash or section:1407";
pub const CHOOSE_MODELS_OR_TEXTURES_TO_FILTER: &str = "Choose Models or Textures to filter them";
pub const NOTHING_IN_THIS_REGION: &str = "Nothing in this region";
pub const DID_YOU_MEAN: &str = "Did you mean";
pub const NO_MODEL_OR_TEXTURE_MATCHES: &str = "No model or texture matches";
pub const CHOOSE_A_RESULT_TO_SEE_IT: &str = "Choose a result to see it and where it is used";
pub const OPEN_IN_LOOKS: &str = "Open in Looks";
pub const DRAWING: &str = "Drawing…";
pub const MORE: &str = "More…";
pub const NO_PICTURE: &str = "No picture";
pub const NO_MESH_HELPER: &str = "No mesh (helper)";
pub const USED_BY_MODELS: &str = "Used by models";
pub const TEXTURES: &str = "Textures";
pub const EXPORT_GLTF: &str = "Export glTF";
pub const BRING_BACK: &str = "Bring back";
pub const WATCH_MODEL: &str = "Watch edits";
pub const CHOOSE_AN_ENGINE_RECORDING: &str = "Choose an engine recording first";
pub const CHOOSE_A_MODEL_TO_WATCH: &str = "Choose a model to watch: textures have no glTF";
pub const THIS_MOD: &str = "This mod";
/// Looks: the before / after switches under the texture's picture.
pub const SLIDER: &str = "Slider";
pub const SIDE_BY_SIDE: &str = "Side by side";
pub const SWAP_SIDES: &str = "Swap sides";
pub const HISTORY_STEP: &str = "History step";
pub const COMPARE_VERSIONS: &str = "Compare versions";
pub const CLASHES: &str = "Clashes";
pub const POSITION: &str = "Position";
pub const HEADING: &str = "Heading";
pub const HIDDEN: &str = "Hidden";
pub const PROP: &str = "Prop";
pub const RACE_TYPE: &str = "Race type";
pub const LAPS: &str = "Laps";
pub const BASE_TRACK: &str = "Base track";
pub const BACKWARD: &str = "Backward";
pub const SWITCH_DIRECTION_TIP: &str = "Run the race the other way round on its base track, as one undo step; the simulation itself changes nothing";
pub const CHECKPOINTS: &str = "Checkpoints";
pub const AI_LINE: &str = "AI line";
pub const START_GRID: &str = "Start grid";
pub const RACE: &str = "Race";
pub const IMAGE: &str = "Image";
pub const RACE_ADDED_BY_YOU: &str = "Race · added by you";
pub const NOTHING_TO_RESET_HERE_PICK_A: &str = "Nothing to reset here: pick a value of yours";
pub const UNDONE: &str = "Undone";
pub const REDONE: &str = "Redone";
pub const NOTHING_TO_TAKE_BACK: &str = "Nothing to take back";
pub const ORDER_CHANGED_SINCE: &str = "Not undone: the load order was changed again since, in the launcher or by another program";
pub const UNDO_NO_MOD: &str = "Nothing to take back: no mod is open";
pub const UNDO_NOT_SAVES: &str = "A save belongs to no mod, so Ctrl+Z does not reach it: Undo the last apply takes the last change back";
pub const UNDO_NOT_LIVE: &str = "What was done on the server is not a step of a mod: its own Undo in the log takes it back";
pub const SHOW_IN_RACES: &str = "Show in Races";
pub const SHOW_IN_HISTORY: &str = "Show in History";
pub const WORLD: &str = "← World";
pub const ESC: &str = "Esc";
pub const CHANGES: &str = "Changes";
pub const NO_MOD_OPEN_OPEN_ONE_ON_2: &str = "No mod open: open one on Home to see what it changes";
pub const EVERYTHING_THIS_MOD_CHANGES: &str = "Everything this mod changes";
pub const ONLY_WHAT_LOSES: &str = "Only what loses";
pub const ALL_VALUES: &str = "All values";
pub const ONLY_EDITED: &str = "Only edited";
pub const RESET: &str = "Reset";
pub const REMOVE: &str = "Remove";
pub const SHOW_IN_CLASHES: &str = "Show in Clashes";
pub const KEEP_YOURS: &str = "Keep yours";
pub const NOTHING_OF_YOURS_LOSES_EVERY_VALUE: &str = "Nothing of yours loses: every value you give is used in your game";
pub const NOTHING_CHANGED_YET_THE_ORIGINAL_EVERYWHERE: &str = "Nothing changed yet: the original everywhere";
pub const NO_VALUES_DIFFER: &str = "No values differ";
pub const THE_STACK_AS_COLUMNS_IN_YOUR: &str = "· the stack as columns, in your game's order";
pub const IN_YOUR_GAME: &str = "In your game";
pub const INSPECTOR: &str = "Inspector";
pub const ORIGINAL: &str = "Original";
pub const YOURS: &str = "Yours";
pub const CHANGED_IN: &str = "Changed in";
pub const TOUCHES: &str = "Touches";
pub const RETURN_TO_ORIGINAL: &str = "Return to original";
pub const PICK_SEVERAL_ROWS_SHIFT_OR_A: &str = "Pick several rows (Shift+↓, or A on each with the pad) to reset them in one step.";
pub const RACES: &str = "Races";
pub const PROPS: &str = "Props";
pub const CARS: &str = "Cars";
pub const PRESET_CARS: &str = "Preset cars";
/// The Data page's career tabs (the first tab "Career" is [`SAVES_CAREER`]).
pub const CAREER_EVENTS: &str = "Events";
pub const CAREER_STAGES: &str = "Stages";
pub const CAREER_SPONSORS: &str = "Sponsors";
pub const CAREER_MILESTONES: &str = "Milestones";
pub const CAREER_PICKUPS: &str = "Cash pickups";
pub const CAREER_CHALLENGES: &str = "Challenges";
pub const CAREER_TRICKS: &str = "Tricks";
pub const CAREER_TRACKS: &str = "Tracks";
/// The Data page's magazine tabs.
pub const MAGAZINES_TAB: &str = "Magazines";
pub const MAG_CAMERAS: &str = "Cover cameras";
pub const MAG_SETUPS: &str = "Cover setups";
pub const SHOW_CAMERAS: &str = "Showcase cameras";
pub const SHOW_LIGHTS: &str = "Showcase lights";
pub const SHOW_SETUPS: &str = "Showcase setups";
/// The Data page's free-roam tabs (under [`WORLD_2`]), and the Changes page's words for their rows.
pub const WORLD_PLACES: &str = "Places";
pub const WORLD_DISTRICTS: &str = "Districts";
pub const WORLD_PLACE: &str = "Place";
pub const WORLD_DISTRICT: &str = "District";
pub const SHOW_IN_DATA: &str = "Show in Data";
pub const DATA: &str = "Data";
pub const SEARCH: &str = "Search";
pub const NO_MOD_OPEN_OPEN_ONE_ON_3: &str = "No mod open: open one on Home to see its data";
pub const THIS_MOD_GIVES_NO_VALUES_OF: &str = "This mod gives no values of this kind yet";
pub const NO_ROW_MATCHES_THE_SEARCH: &str = "No row matches the search";
pub const FILL: &str = "Fill";
pub const CELLS: &str = "Cells";
pub const PASTE: &str = "Paste";
pub const NOT_CHANGED: &str = "Not changed";
pub const NOT_PASTED: &str = "Not pasted";
pub const NOT_IMPORTED: &str = "Not imported";
pub const COPIED: &str = "Copied";
pub const NOTHING_TO_CHANGE: &str = "Nothing to change";
pub const TABLE_WRITTEN_TO: &str = "Table written to";
pub const EXPORT_TABLE: &str = "Export table";
pub const IMPORT_TABLE: &str = "Import table";
pub const TAKES_IT_BACK: &str = "Ctrl+Z takes it back";
pub const NO_TABLE_FILE_YET: &str = "Export the table first: the file it brings back is not there yet";
pub const SELECT_MODE_ON: &str = "Selecting: arrows extend the selection, Back ends it";
pub const SELECT_MODE_OFF: &str = "Selecting ended";
pub const IN_CHANGES: &str = "In Changes";
pub const MAKE_A_MOD: &str = "Make a mod";
pub const GO_TO_A_STREET: &str = "Go to a street";
pub const PLACE_A_PROP: &str = "Place a prop";
pub const DRIVE_IT: &str = "Drive it";
pub const CHOOSE_A_BASE_TRACK: &str = "Choose a base track";
pub const PLACE_THE_START: &str = "Place the start";
pub const ADD_RACE_POINTS: &str = "Add race points";
pub const TEST_THE_RACE: &str = "Test the race";
pub const SHARE_IT: &str = "Share it";
pub const YOUR_FIRST_RACE_IS_DONE: &str = "Your first race is done";
pub const YOUR_FIRST_MOD_IS_DONE: &str = "Your first mod is done";
pub const TAKE_ME_THERE: &str = "Take me there";
pub const PLACE_A_BARREL: &str = "Place a barrel";
pub const DRIVE_HERE: &str = "Drive here";
pub const GO_TO_THE_DOCKS: &str = "Go to the docks";
pub const ADD_THEM_AHEAD: &str = "Add them ahead";
pub const TEST_RACE: &str = "Test race";
pub const GO_TO_MOD: &str = "Go to Mod";
pub const CLOSE: &str = "Close";
/// The question before the window closes with text that is not kept.
pub const CLOSE_ASK: &str = "Close and lose what is typed?";
pub const KEEP_EDITING: &str = "Keep editing";
pub const CLOSE_ANYWAY: &str = "Close anyway";
pub const UNKEPT_DRAFT: &str = "Saves: the draft is not applied to the copy yet";
pub const TEXT_WAITS: &str = "The text waits in its field";
/// "Cars: what is typed there is not kept yet".
pub fn typed_on(place: &str) -> String {
    format!("{place}: what is typed there is not kept yet")
}
/// "Not kept in the mod that was open: 12x".
pub fn typed_dropped(text: &str) -> String {
    format!("Not kept in the mod that was open: {text}")
}
pub const MY_FIRST_MOD: &str = "My first mod";
pub const MY_FIRST_RACE: &str = "My first race";
pub const HERE_STREET_LEVEL_A_PLACE_TO: &str = "Here: street level, a place to start";
pub const MAKE_A_RACE_FIRST_GO_TO: &str = "Make a race first: Go to the docks, or Test › New race";
pub const START_LINE_PLACED_THE_CARS_LINE: &str = "Start line placed: the cars line up behind it, facing down the road";
pub const PLACE_THE_START_LINE_FIRST: &str = "Place the start line first";
pub const NO_GROUND_FOR_DROP: &str = "Nothing placed: there is no ground under the pointer. Drop it on a road or a pavement.";
pub const NO_GROUND_IN_VIEW_PRESS_TAKE: &str = "No ground in view: press Take me there, or fly down to a street";
pub const NO_BARREL_IN_THIS_CITY_DRAG: &str = "No crash barrel in this city: drag a prop from the Prop browser";
pub const NONE_YET_THE_ORIGINAL_EVERYWHERE: &str = "None yet · the original everywhere";
pub const AUTHOR: &str = "Author";
pub const DESCRIPTION: &str = "Description";
pub const FILES: &str = "Files";
pub const EXPORT_TO: &str = "Export to";
pub const YOURS_WINS: &str = "Yours wins";
pub const THE_ORIGINAL_STAYS: &str = "The original stays";
pub const NOT_EXPORTED: &str = "Not exported";
pub const NOT_READY_TO_SHARE_YET_SEE: &str = "Not ready to share yet: see the list";
pub const SAY_WHERE_TO_EXPORT_TO: &str = "Say where to export to";
pub const MOD: &str = "Mod";
pub const NONE_WITH_THE_MODS_IN_YOUR: &str = "None with the mods in your game";
pub const RAIL: &str = "Rail";
pub const ADDRESS: &str = "Address";
pub const TOOLBAR: &str = "Toolbar";
pub const LEFT_PANEL: &str = "Left panel";
pub const VIEW: &str = "View";
pub const RIGHT_DOCK: &str = "Right dock";
pub const BOTTOM_DOCK: &str = "Bottom dock";
pub const ENTER: &str = "Enter";
pub const SELECT: &str = "Select";
pub const TAKE_THE_FOCUSED_ITEM: &str = "Take the focused item";
pub const BACK: &str = "Back";
pub const ONE_LEVEL_OUT_MENU_FIELD_ROW: &str = "One level out: menu, field, row, area, then the page's back link";
pub const SHIFT_F10_MENU_KEY: &str = "Shift+F10 / Menu key";
pub const MENU: &str = "Menu";
pub const THE_FOCUSED_THING_S_MENU_UNDO: &str = "The focused thing's menu: undo, redo, test here, reset (on Changes), copy address";
pub const CTRL_K: &str = "Ctrl+K";
pub const FIND: &str = "Find";
pub const FIND_NAMES_COMMANDS_PLACES_AND_PASTED: &str = "Find names, commands, places and pasted addresses";
pub const CTRL_PGUP_CTRL_PGDN: &str = "Ctrl+PgUp / Ctrl+PgDn";
pub const WORKSPACE: &str = "Workspace";
pub const THE_WORKSPACE_ABOVE_OR_BELOW_ON: &str = "The workspace above or below on the rail";
pub const CTRL_1_CTRL_0_CTRL: &str = "Ctrl+1 … Ctrl+0, Ctrl+,";
pub const A_WORKSPACE_BY_ITS_NUMBER_ON: &str = "A workspace by its number on the rail; Ctrl+, opens Settings";
pub const F6_SHIFT_F6: &str = "F6 / Shift+F6";
pub const AREA: &str = "Area";
pub const THE_NEXT_OR_PREVIOUS_AREA_RAIL: &str = "The next or previous area: rail, address, toolbar, left panel, view, right dock, bottom dock";
pub const TAB_ARROWS: &str = "Tab / arrows";
pub const MOVE: &str = "Move";
pub const BETWEEN_THE_CONTROLS_OF_AN_AREA: &str = "Between the controls of an area, in reading order";
pub const TEXT: &str = "← →";
pub const CHANGE: &str = "Change";
pub const CHANGE_A_VALUE_BY_ITS_NUDGE: &str = "Change a value by its nudge step (Shift: ten steps)";
pub const TEST: &str = "Test";
pub const TEST_WHAT_THE_TEST_BUTTON_NAMES: &str = "Test again what you last chose to test (the status bar names it)";
pub const ALT: &str = "Alt+←";
pub const LAST_PLACE: &str = "Last place";
pub const BACK_TO_THE_LAST_PLACE_FORWARD: &str = "Back to the last place (forward: Alt+→)";
pub const FORWARD_AGAIN: &str = "Forward again";
pub const NEXT_PLACE: &str = "Next place";
pub const ALT_2: &str = "Alt+→";
pub const CTRL_L: &str = "Ctrl+L";
pub const SHOW_THE_ADDRESS_TO_EDIT_OR: &str = "Show the address to edit or paste; Enter goes there";
pub const CTRL_SHIFT_C: &str = "Ctrl+Shift+C";
pub const CTRL_SHIFT_L: &str = "Ctrl+Shift+L";
pub const CTRL_SHIFT_N: &str = "Ctrl+Shift+N";
pub const COPY_THE_FOCUSED_ITEM_S_ADDRESS: &str = "Copy the focused item's address";
pub const CTRL_D: &str = "Ctrl+D";
pub const WHAT_THE_OPEN_MOD_CHANGES_VALUE: &str = "What the open mod changes, value by value, and which mod wins";
pub const CTRL_G: &str = "Ctrl+G";
pub const CTRL_J: &str = "Ctrl+J";
pub const CTRL_U: &str = "Ctrl+U";
pub const YOUR_PROPS_AND_RACES_AS_A: &str = "Your props and races as a table: sort, search, edit a cell";
pub const CTRL_N: &str = "Ctrl+N";
pub const MAKE_A_NEW_MAP_MOD_HOME: &str = "Make a new map mod (Home: Empty map mod)";
pub const DO_THE_TUTORIAL_S_STEP_HOME: &str = "Do the tutorial's step (Home's card holds it for the pad); starts the tutorial";
pub const CTRL_Z: &str = "Ctrl+Z";
pub const UNDO: &str = "Undo";
pub const TAKE_BACK_THE_LAST_STEP_DECK: &str = "Take back the last step (Deck: L4)";
pub const CTRL_Y: &str = "Ctrl+Y";
pub const REDO: &str = "Redo";
pub const MAKE_IT_AGAIN_DECK_R4: &str = "Make it again (Deck: R4)";
pub const RMB_WASD: &str = "RMB + WASD";
pub const FLY: &str = "Fly";
pub const MOVE_AND_LOOK_IN_THE_3D: &str = "Move and look in the 3D view while it has focus";
pub const THAT_RUN_IS_THE_ONE_SHOWN: &str = "That run is the one shown: pick another to compare it with";
pub const DRIVE_TO_RECORD: &str = "Drive to record";
pub const START_THE_GAME_ON_THE_CHOSEN: &str = "Start the game on the chosen race (or from the camera's spot), drive it yourself, and keep the drive here as a run";
pub const ENTER_OPEN_IT_C_COMPARE_WITH: &str = "Enter: open it · C: compare with the run shown · R: replay check · T: take over here · G: race against it · M: make a race from it · F2: rename · Delete: delete";
/// The cross-rate replay check, Take over here and the problem marks (Runs; `runs replay-check`, `runs note`).
pub const REPLAY_CHECK: &str = "Replay check";
pub const REPLAY_CHECK_HOVER: &str = "Replay this run from its inputs at 30, 60, 120 and 200 frames a second and compare it tick for tick (R)";
pub const REPLAY_CHECKING: &str = "Replay check under way";
/// A run's portability (Runs; docs/modding/asset-format/runs.md, "Portable runs").
pub const RESIMULATES_ANY_PC: &str = "Re-simulates on any PC";
pub const RESIMULATES_WITH_MODS: &str = "Re-simulates on any PC (mods)";
pub const GHOST_ONLY: &str = "Ghost only";
pub const GHOST_ONLY_HOVER: &str = "It has no recorded inputs, an earlier release made it, or it does not say which car it was raced with: it plays as a ghost from its recorded positions but cannot be re-simulated";
pub const RESIMULATES_HOVER: &str = "It carries its inputs: the game re-simulates it on a PC with the same build, gameplay data and gameplay settings, and shows it as a ghost where one differs";
pub const REPLAY_PASSES: &str = "Passes the replay check";
pub const REPLAY_DIFFERS: &str = "Replay check: differs";
pub const REPLAY_STOPPED: &str = "Replay check: a replay stopped early";
pub const REPLAY_CANNOT: &str = "Cannot be replayed";
pub const TAKE_OVER_HERE: &str = "Take over here";
pub const TAKE_OVER_HOVER: &str = "Start the game at the timeline's point of this run, replayed to there, and drive on from it yourself (T); the drive is kept as a new run";
pub const TAKE_OVER_OPEN_FIRST: &str = "Open the run and move its timeline to the point to take over at";
pub const RACE_NEEDS_THE_CHECK: &str = "Only a run that passes the replay check is offered as a ghost: run Replay check (R) first";
pub const MARKS: &str = "Problem marks";
pub const MARK_AT: &str = "Mark at";
pub const SHOULD_BE_HERE: &str = "Should be here";
pub const SHOULD_BE_HERE_HINT: &str = "What should be here (Enter keeps it)";
pub const GO_TO_MARK: &str = "Go to";
pub const RACE_AGAINST_IT: &str = "Race against it";
pub const START_A_TEST_RACE_WITH_THIS_RUN: &str = "Start a test race in the game with this run as a see-through car (G)";
pub const CANNOT_RACE_AGAINST: &str = "Cannot race against";
/// A race made from a driven line (Runs, `runs race`).
pub const MAKE_A_RACE_FROM_THIS_RUN: &str = "Make a race from the line this run drove: its start, checkpoints at the road's junctions and its finish, in the direction it went; edit it in Races (M)";
pub const CANNOT_MAKE_A_RACE: &str = "Cannot make a race from";
pub const NO_MOD_TO_MAKE_A_RACE_IN: &str = "Open a mod to make a race in";
/// "Made race <name> from <run>: <n> checkpoints, <m> m".
pub fn made_a_race(name: &str, run: &str, checkpoints: usize, metres: f32) -> String {
    format!("Made race {name} from {run}: {checkpoints} checkpoints, {metres:.0} m (Races to edit it, Ctrl+Z takes it back)")
}
/// Live telemetry (Runs, `--telemetry`).
pub const SEND_TELEMETRY: &str = "Send telemetry";
pub const SEND_TELEMETRY_HOVER: &str = "While a test run is open the game sends each tick's speed, position, gear, rpm, pedals and state hash as one JSON line over UDP to this port on this computer (not beyond it). Off unless you turn it on; it changes nothing in the run";
pub const TELEMETRY_PORT: &str = "Port";
pub const TELEMETRY_PORT_BAD: &str = "A port is 1 to 65535";
pub const RENAME: &str = "Rename";
pub const CANCEL: &str = "Cancel";
/// The Validation tab while the placement and collision checks run, and after one was cancelled.
pub const CHECKING_PLACEMENT: &str = "Checking placement and collision";
pub const CHECK_AGAIN: &str = "Check again";
pub const DELETE: &str = "Delete";
pub const KEEP: &str = "Keep";
pub const SHOW_IT_IN_THE_VIEW_ENTER: &str = "Show it in the view (Enter)";
pub const OPEN: &str = "Open";
pub const COMPARE: &str = "Compare";
pub const STOP_COMPARING: &str = "Stop comparing";
pub const DRAW_IT_AS_GHOSTS_OVER_THE: &str = "Draw it as ghosts over the run shown (C)";
pub const HELP: &str = "Help";
pub const GO: &str = "Go";
pub const EDIT: &str = "Edit";
pub const FILE: &str = "File";
pub const DATA_SHOWS_A_MOD_OPEN_ONE: &str = "Data shows a mod: open one first";
pub const CHANGES_SHOWS_A_MOD_OPEN_ONE: &str = "Changes shows a mod: open one first";
pub const CHANGES_HAS_NO_ENTRY_FOR_THAT: &str = "Changes has no entry for that row";
pub const CHOOSE_A_MODEL_TO_EXPORT_IT: &str = "Choose a model to export it: textures have no glTF";
pub const CHOOSE_A_MODEL_TO_BRING_BACK: &str = "Choose a model to bring back: textures have no glTF";
pub const FIND_2: &str = "Find…";
pub const CONTROLS: &str = "Controls";
pub const MAP_EDITOR: &str = "Map editor";
pub const NONE_YET: &str = "None yet";
pub const TEST_F5: &str = "Test  F5";
/// Test ▸ Test again (F5): the test target that stays, and what the status bar names it with.
/// The Stack chip ("2 mods": that many enabled mods change this value) and what it opens.
pub fn stack_chip(n: usize) -> String {
    format!("{n} mods")
}
pub fn stack_tip(n: usize) -> String {
    format!("{n} of your enabled mods change this value. Click to see them on the Changes page: the original, yours, each other mod's, and which one wins.")
}
pub const SHOW_THE_STACK: &str = "Show the stack";
pub const NO_STACK_HERE: &str = "No other enabled mod changes this value";
pub const TEST_AGAIN: &str = "Test again";
pub const NOTHING_TO_TEST_YET: &str = "Nothing to test yet: choose Test race in Races or Drive here in World, then F5 tests it again";
pub const OPEN_A_MOD_TO_TEST: &str = "Open a mod to test it";
/// The status bar's target: "F5: Test race 'Docks sprint'", "F5: Drive here (120, -40)", then the car and clock.
pub fn f5_race(name: &str) -> String {
    format!("{}: {TEST_RACE} '{name}'", super::bindings::label("test"))
}
pub fn f5_here(x: f32, y: f32) -> String {
    format!("{}: {DRIVE_HERE} ({x:.0}, {y:.0})", super::bindings::label("test"))
}
pub fn f5_car(car: &str) -> String {
    format!(" · {car}")
}
pub fn f5_clock(seconds: f32) -> String {
    format!(" · clock {seconds:.0}")
}
pub const JOBS: &str = "Jobs";
pub const LOG: &str = "Log";
pub const HISTORY: &str = "History";
pub const SHIFT_F5: &str = "Shift+F5";
pub const COMPARE_WITH_THE_RUN_SHOWN: &str = "Compare with the run shown";
pub const HOME: &str = "Home";
pub const WORLD_2: &str = "World";
pub const SETTINGS: &str = "Settings";
pub const YOUR_MODS_AND_WHERE_TO_START: &str = "Your mods, and where to start";
pub const MOVE_ADD_AND_HIDE_PROPS_IN: &str = "Move, add and hide props in the city, and drive there";
pub const MAKE_A_RACE_START_CHECKPOINTS_FINISH: &str = "Make a race: start, checkpoints, finish; test and simulate it";
pub const FIND_THE_GAME_S_MODELS_AND: &str = "Find the game's models and textures by name, and where each is used";
pub const PLAY_A_RECORDED_RUN_BACK_READ: &str = "Play a recorded run back, read its telemetry, compare two runs";
pub const EVERYTHING_YOUR_MOD_CHANGES_AND_WHICH: &str = "Everything your mod changes, and which mod wins";
pub const ITS_DETAILS_WHETHER_IT_IS_READY: &str = "Its details, whether it is ready to share, and Export";
pub const STUDIO_S_OWN_SETTINGS: &str = "Studio's own settings";
pub const TELEMETRY: &str = "Telemetry";
pub const THE_MOD_IS_NOT_OPEN_IN: &str = "The mod is not open in the map editor";
pub const A_PROP_S_ADDRESS_IS_REGION: &str = "A prop's address is region/section/index";
pub const NO_SUCH_PROP_IN_THIS_REGION: &str = "No such prop in this region";
pub const NO_SUCH_ROAD: &str = "No such road in this region";
pub const ROAD_POINT: &str = "Point";
pub const ROAD_WIDTH: &str = "Width at";
pub const ROAD_SPLIT: &str = "Split at";
pub const FORWARD_LANES: &str = "Forward lanes";
pub const BACKWARD_LANES: &str = "Backward lanes";
pub const TRAFFIC_SPEED: &str = "Traffic speed";
pub const RACERS_ENTER: &str = "Racers enter";
pub const ROAD_JOINS: &str = "Joins";
pub const ROAD_START_JOINS: &str = "Start joins";
pub const ROAD_END_JOINS: &str = "End joins";
pub const NO_SUCH_RACE_IN_THIS_MOD: &str = "No such race in this mod";
pub const ROW_SAVED: &str = "Saved";
pub const ROW_OPEN_FOR: &str = "Open for";
pub const ROW_YOUR_MODS: &str = "Your mods";
pub const AUTOMATICALLY: &str = "Automatically";

/// The row under Open for when another program has the mod.
pub fn looking_only_row(who: &str) -> String {
    format!("Looking only · {who} has it")
}

/// Every word above, for the tests.
pub const SEARCH_SOUNDS_BY_BANK_OR_NAME: &str = "Search sounds by bank or name";
pub const SEARCH_LINES_BY_WORDS: &str = "Search a language's lines by words, 0x hash or label";
pub const ENTER_PLAYS_A_SOUND: &str = "Enter plays a sound, Ctrl+E writes it as a WAV";
pub const GAME_HAS_NO_SOUND_BANKS: &str = "The game has no sound banks here";
pub const NO_SOUND_MATCHES: &str = "No sound matches";
pub const NO_LINES_IN_THIS_LANGUAGE: &str = "No lines in this language file";
pub const NO_LINE_MATCHES: &str = "No line matches";
pub const CHOOSE_A_MODEL_OR_SOUND_TO_EXPORT: &str = "Choose a model or a sound to export it: textures and lines have no file";
pub const EXPORT_AREA: &str = "Export area";
pub const PLAY: &str = "Play";
pub const EXPORT_WAV: &str = "Export WAV";
pub const NOT_DECODABLE: &str = "Not decodable: only the banks' own codec plays";
pub const LANGUAGE_FILES_NEED_GAME: &str = "The language files are read when the game folder is set";
pub const GAME_FOLDER_NOT_SET: &str = "The game folder is not set: the launcher's setup has it";
pub const LOOKS: &str = "Looks";
pub const PAINT_THE_GAME_S_TEXTURES_IN_YOUR: &str = "Paint the game's textures in your own program, before and after";
pub const OPEN_IN_PAINT_PROGRAM: &str = "Open in paint program";
pub const REPAINT_FROM_BLANK: &str = "Repaint from blank";
pub const PICK_IN_THE_3D_VIEW: &str = "Pick in the 3D view";
pub const SEARCH_TEXTURES_BY_NAME_OR_HASH: &str = "Search the region's textures by name or hash";
pub const NO_MOD_OPEN_OPEN_ONE_FOR_LOOKS: &str = "No mod open: open one on Home to paint the textures of its region";
pub const NOTHING_PAINTED_YET: &str = "This mod paints no texture yet: search for one above and open it in your paint program";
pub const NO_TEXTURE_MATCHES: &str = "No texture matches";
pub const DERIVED: &str = "Derived";
pub const YOUR_OWN: &str = "Your own";
pub const CHOOSE_A_TEXTURE_TO_SEE_IT: &str = "Choose a texture to see it before and after";
pub const NOT_PAINTED_YET: &str = "Not painted yet";
pub const NOT_IN_THIS_REGION: &str = "The region you edit does not use it";
pub const MADE_FROM_THE_GAME_S_PIXELS: &str = "Made from the original game's pixels: Studio warns before you share this mod";
pub const YOUR_OWN_PIXELS: &str = "Your own pixels: nothing from the original game";
pub const NOT_WATCHING: &str = "Not watching: open a texture again to watch its saves";
pub const OPEN_A_TEXTURE_TO_WATCH: &str = "Open a texture in your paint program: each save becomes one step of the history";
pub const NO_GAME_FOR_CAR_TEXTURES: &str = "The game folder is not set, so the car textures cannot be read";
pub const CAR_TEXTURE: &str = "Car texture";
pub const CLICK_A_SURFACE_TO_OPEN_ITS_TEXTURE: &str = "Click a surface in the 3D view to open its texture in Looks · Esc cancels";
pub const NO_SURFACE_UNDER_THAT_CLICK: &str = "No surface under that click: nothing was picked";
pub const PICK_CANCELLED: &str = "Pick cancelled";

/// Looks: the title line, "3 painted · 412 textures in L4RA".
pub fn looks_sub(painted: usize, textures: usize, region: &str) -> String {
    format!("{painted} painted · {textures} textures in {region}")
}
/// The mod's UI art (HUD and Looks sub-lines): how many UI textures, fonts and menu packages its folder changes.
pub fn ui_art_sub((textures, fonts, packages): (usize, usize, usize)) -> String {
    let t = if textures == 1 { "1 UI texture".to_string() } else { format!("{textures} UI textures") };
    let f = if fonts == 1 { "1 font".to_string() } else { format!("{fonts} fonts") };
    match packages {
        0 => format!("{t}, {f}"),
        1 => format!("{t}, {f}, 1 menu package"),
        n => format!("{t}, {f}, {n} menu packages"),
    }
}
pub const UI_ART: &str = "UI art from this mod";
pub const NOT_USED_HERE: &str = "Not used in this region";
/// Looks: how many models draw a texture.
pub fn models(n: usize) -> String {
    match n {
        0 => t(NOT_USED_HERE).to_string(),
        1 => "1 model".to_string(),
        n => format!("{n} models"),
    }
}
/// Looks: a texture's kind line.
pub fn texture_line(w: u32, h: u32, id: &str) -> String {
    format!("Texture · {w}×{h} · {id}")
}
/// Looks: the sections a texture is seen in.
pub fn seen_in(sections: Vec<String>, n: usize) -> String {
    const SHOWN: usize = 6;
    let v: Vec<String> = sections.into_iter().take(SHOWN).collect();
    if n > SHOWN { format!("Seen in sections: {} … (+{})", v.join(", "), n - SHOWN) } else { format!("Seen in sections: {}", v.join(", ")) }
}
/// Looks: where the work file is.
pub fn work_file_line(rel: &str) -> String {
    format!("Work file: {rel}")
}
/// Looks: what opening a texture did.
pub fn opened_line(name: &str, path: &str) -> String {
    format!("Opened {name} in your paint program ({path}): each save is one step of the history")
}
/// Looks: the watcher runs; the last take-in when there is one.
pub fn watching_line(last: Option<&str>) -> String {
    match last {
        Some(l) => format!("Watching · last save taken in: {l}"),
        None => "Watching · waiting for the first save".to_string(),
    }
}
/// Looks: what went wrong with a save.
pub fn watch_error(e: &str) -> String {
    format!("Not taken in: {e}")
}

pub const SOUND: &str = "Sound";
/// View menu: marks the road nearest the selection (else the camera) and goes to it.
pub const SHOW_NEAREST_ROAD: &str = "Show nearest road";

/// The collision layer: what a click names.
pub const COLLISION_SURFACE: &str = "Surface";
pub const COLLISION_BARRIER_GROUP: &str = "Barrier group";
pub const COLLISION_NEXT_TO: &str = "Next to the prop";
pub const COLLISION_NO_PROP: &str = "No prop nearby";
pub const COLLISION_ADDED_PROP: &str = "An added prop";
pub const COLLISION_MOVED_PROP: &str = "A moved prop";
pub const COLLISION_DRAWN_BY_MOD: &str = "Drawn by this mod";
pub const COLLISION_ROAD_FLOOR: &str = "A road floor";
pub const COLLISION_FLOOR_OFF: &str = "A floor that is not ground";

/// Settings ▸ UI size, High contrast and Reduced motion (the window's own settings, kept for every mod).
pub const UI_SIZE: &str = "UI SIZE";
pub const UI_SIZE_LINE: &str = "Auto sizes the window's text and shapes to the screen. A fixed size keeps it, as far as the window has room. Only Studio's window changes, never the game.";
/// The chosen UI size (`chosen`) does not fit: the size it is shown at (`room`), both in percent.
pub fn ui_size_room(chosen: u32, room: u32) -> String {
    format!("This window has room for {room}%, so {chosen}% shows as {room}%. A larger window shows it larger.")
}
pub const UI_SIZE_AUTO: &str = "Auto";
pub const HIGH_CONTRAST: &str = "HIGH CONTRAST";
pub const HIGH_CONTRAST_LINE: &str = "A black page, white text, stronger lines, and status colours that stay apart for colour blindness. Statuses always carry a shape or words as well.";
pub const REDUCED_MOTION: &str = "REDUCED MOTION";
pub const REDUCED_MOTION_LINE: &str =
    "Nothing in the window turns or fades: busy marks stand still and panels change at once.";
pub const PERF_OVERLAY: &str = "PERFORMANCE OVERLAY";
pub const PERF_OVERLAY_LINE: &str = "Shows what building each frame costs and, while the window repaints, the frame rate and frame times, at the top right under the menu bar. Off until you turn it on; while it is off nothing of it runs. Only Studio's window, never the game.";
pub const PERF_BUILD: &str = "Frame build";
pub const PERF_RATE: &str = "Frame rate";
pub const PERF_SLOW: &str = "Slowest 1 in 100";
pub const PERF_MAX: &str = "Longest";
pub const PERF_RESTING: &str = "Resting: nothing changes";
pub const OFF: &str = "Off";
pub const FORWARD: &str = "Forward";
pub const SHOW_PANEL: &str = "Show panel";
pub const RESIZE_PANEL: &str = "Resize panel";
pub const RESULT: &str = "Result";
pub const CELL: &str = "Cell";
pub const VALUE: &str = "Value";
/// On, as the settings' switches say it.
pub const ON: &str = IN_GAME_ON_SHORT;
/// A status mark's name: said in words wherever a screen reader or a tooltip needs it, and the shape's name.
pub const MARK_OK: &str = "Passed";
pub const MARK_INFO: &str = "Note";
pub const MARK_WARN: &str = "Warning";
pub const MARK_ERROR: &str = "Problem";
pub const MARK_BUSY: &str = "Working";
/// The test window's notice when the linked game stopped with an error (docs/modding/studio.md, "When the game stops").
pub const GAME_STOPPED: &str = "The game stopped";
pub const GAME_LAST_LOG_LINES: &str = "The game's last log lines";
pub const GAME_NO_LOG_LINES: &str = "The game wrote no log lines before it stopped";
pub const OPEN_LOG: &str = "Open log";
pub const SAVE_SUPPORT_FILE: &str = "Save support file";
pub const SAVING_SUPPORT_FILE: &str = "Saving the support file…";
/// The status line after a stop: "The game stopped: <message>".
pub fn game_stopped_line(message: &str) -> String {
    format!("{GAME_STOPPED}: {message}")
}
/// The notice's line for how the game's process ended ("exit status: 101").
pub fn game_ended_with(how: &str) -> String {
    format!("The game's process ended with {how}")
}
pub fn support_file_saved(path: &str) -> String {
    format!("Support file saved: {path}")
}
pub fn support_file_failed(why: &str) -> String {
    format!("The support file was not saved: {why}")
}
pub fn log_not_opened(why: &str) -> String {
    format!("The log was not opened: {why}")
}
pub const NO_LOG_FILE: &str = "The game wrote no log file";

pub const REPAIR: &str = "Repair";
pub const REPAIR_TITLE: &str = "This mod needs a repair";
pub const CANNOT_READ_TITLE: &str = "This mod does not read";
pub const REPAIR_LINE: &str = "Repair puts the file right as one step you can undo; nothing else in the mod changes.";
pub const REPAIRED_TITLE: &str = "Repaired";
pub const REPAIR_REPORT: &str = "Repair report";
pub const NOT_REPAIRED: &str = "Not repaired";
pub const CONVERT_FROM: &str = "Convert from";
pub const CONVERT_A_PACK: &str = "Convert";
pub const CONVERT_OLD_MOD: &str = "Convert an old map mod or texture pack";
pub const CONVERT_AGAIN: &str = "Convert again to convert them anyway.";
pub const CONVERT_FROM_HINT: &str = "A folder or .zip of an old mod or pack";
pub const CONVERT_NEEDS_FROM: &str = "Say what to convert: the folder or .zip of an old map mod or texture pack";
pub const EDIT_REPORT: &str = "Edit report";
pub const EDIT_REPORT_NOT_MADE: &str = "The edit report could not be made";
pub const BROWSER_TAB_HINT: &str = "Press Enter to search the game's models and textures here";

pub const HUD: &str = "HUD";
pub const HUD_STEP_START: &str = "Start the HUD from the native layout";
pub const SEE_THE_HUD_ON_EVERY_SCREEN_SHAPE: &str = "See the HUD on every screen shape and place its parts";
pub const NO_MOD_OPEN_OPEN_ONE_FOR_HUD: &str = "No mod open: open one on Home to lay out its HUD";
pub const THE_HUD_NEEDS_THE_GAME_FOLDER: &str = "The game folder is not known: choose it once in the launcher to see the HUD.";
pub const READING_THE_GAME_S_HUD: &str = "Reading the game's HUD…";
pub const THE_GAME_S_HUD_DID_NOT_LOAD: &str = "The game's HUD did not load:";
pub const SCREEN: &str = "Screen";
pub const START_FROM_THE_NATIVE_LAYOUT: &str = "Start from the native layout";
pub const THE_LAYOUT_HAS_ITS_OWN_FILE: &str = "This mod has its own HUD layout";
pub const ELEMENTS: &str = "ELEMENTS";
pub const NO_ELEMENTS_SHOWN: &str = "Nothing to show for this race";
pub const PICK_AN_ELEMENT: &str = "Pick an element in the list or the picture.";
pub const MOVE_RIGHT: &str = "Move right";
pub const MOVE_DOWN: &str = "Move down";
pub const SIZE: &str = "Size";
pub const SHOWN: &str = "Shown";
pub const YES: &str = "Yes";
pub const NO: &str = "No";
pub const STICKS_TO: &str = "Sticks to";
pub const THE_ORIGINAL_S_RULE: &str = "The original's rule";
pub const HUD_FIELDS_HINT: &str = "Enter opens the fields; ← → change one, Shift ten at a time; Esc goes back.";
pub const LEFT: &str = "Left";
pub const RIGHT: &str = "Right";
pub const TOP: &str = "Top";
pub const BOTTOM: &str = "Bottom";
pub const CENTRE: &str = "Centre";
/// The HUD workspace: the race modes it can show, in the order ◀ ▶ walk them.
pub const FREE_ROAM_AND_CIRCUITS: &str = "Free roam and circuits";
pub const DRAG_RACE: &str = "Drag";
pub const DRIFT_RACE: &str = "Drift";
pub const STREET_X_RACE: &str = "Street X";
pub const RACE_MODES: [&str; 4] = [FREE_ROAM_AND_CIRCUITS, DRAG_RACE, DRIFT_RACE, STREET_X_RACE];
/// The HUD workspace's sub-line.
pub fn hud_sub(entries: usize) -> String {
    match entries {
        0 => "the original's layout".to_string(),
        1 => "1 object changed".to_string(),
        n => format!("{n} objects changed"),
    }
}
/// The Agents page and the Mod page's version-control row (docs/modding/studio.md, "Agents").
pub const AGENTS: &str = "Agents";
pub const CONNECT_AN_AGENT_SEE_WHAT: &str = "Connect an AI agent, see what it did, accept its suggestions";
pub const AGENTS_SHOW_A_MOD_OPEN_ONE: &str = "Agents work on a mod: open one on Home";
pub const AGENTS_MAY: &str = "Agents may";
pub const MODE_READ_ONLY: &str = "Read only";
pub const MODE_SUGGEST: &str = "Suggest edits";
pub const MODE_WRITE: &str = "Edit directly";
pub const MODE_READ_ONLY_LINE: &str = "An agent can look at the mod and change nothing.";
pub const MODE_SUGGEST_LINE: &str = "An agent's edits wait here until you accept them, one by one.";
pub const MODE_WRITE_LINE: &str = "An agent's edits are made at once, each one a step of the history. Undo takes them back.";
pub const AGENT_RIGHTS_NOTE: &str = "An agent on your computer has your rights. Studio limits what its tools do in this mod, not what the agent can do another way.";
pub const CONNECT_AN_AGENT: &str = "Connect an agent";
pub const CONNECT_LINE: &str = "Paste this command into your agent's list of MCP servers, or the JSON under it.";
pub const COPY_COMMAND: &str = "Copy command";
pub const COPY_AS_JSON: &str = "Copy as JSON";
pub const STOP_AGENTS: &str = "Stop agents";
pub const LET_AGENTS_WORK_AGAIN: &str = "Let agents work again";
pub const STOP_AGENTS_LINE: &str = "Every call of a connected agent is refused until you let it work again.";
pub const AGENTS_ARE_STOPPED: &str = "Agents are stopped: every call is refused";
pub const SUGGESTIONS: &str = "Suggestions";
pub const NO_SUGGESTIONS_WAITING: &str = "No suggestions waiting";
pub const ACCEPT: &str = "Accept";
pub const REJECT: &str = "Reject";
pub const THIS_SESSION: &str = "This session";
pub const NO_AGENT_YET: &str = "No agent has connected to this mod yet";
pub const SUGGESTION_ARROWS_LINE: &str = "← → choose Accept or Reject, Enter does it";
pub const NOT_MADE: &str = "Not made";
pub const VERSION_CONTROL: &str = "Version control";
pub const USE_VERSION_CONTROL: &str = "Use version control";
pub const VERSION_CONTROL_READY: &str = "Ready for git";
pub const VERSION_CONTROL_NOT_SET: &str = "Not set up · Use version control";
pub const VERSION_CONTROL_NEEDS: &str = "Needs its lines · Use version control";
pub const VERSION_CONTROL_NO_REPO: &str = "Files in place · run git init in the folder";
pub const VERSION_CONTROL_DONE: &str = "Ready for git: run git init in the mod's folder if you have not yet";
pub const MAKING_THE_EDIT: &str = "Making the edit…";
pub const STEP: &str = "Step";
pub const CONFLICTS: &str = "Conflicts";
pub const EXTENSIONS: &str = "Extensions";
pub const CTRL_H: &str = "Ctrl+H";
pub const CTRL_M: &str = "Ctrl+M";
pub const CONFLICTS_WHAT: &str = "What a git merge of your mod could not decide: keep ours, take theirs or type a value";
pub const EXTENSIONS_WHAT: &str = "Install, turn off and remove what others made for Studio";
pub const CONFLICTS_SHOW_A_MOD_OPEN_ONE: &str = "Conflicts belong to a mod: open one on Home";
pub const CONFLICTS_NOTE: &str = "A git merge found a field both sides changed. The file keeps ours so it still reads; decide each one. Every decision is a step of the history.";
pub const NO_CONFLICTS: &str = "No conflicts: the last merge settled every field";
pub const KEEP_OURS: &str = "Keep ours";
pub const TAKE_THEIRS: &str = "Take theirs";
pub const BASE: &str = "Base";
pub const OURS: &str = "Ours";
pub const THEIRS: &str = "Theirs";
pub const NOT_THERE: &str = "(not there)";
pub const INSTALL_AN_EXTENSION: &str = "INSTALL AN EXTENSION";
pub const EXTENSIONS_NOTE: &str = "An extension is a folder or .zip made by someone else. It holds data and command lines, never code that runs in Studio; nothing runs when it is installed, and a command starts only when you start it.";
pub const INSTALL_FROM: &str = "Install from";
pub const INSTALL_FROM_HINT: &str = "A folder or .zip: type its path";
pub const SHOW_WHAT_IT_ADDS: &str = "Show what it adds";
pub const INSTALL_THIS: &str = "Install this extension?";
pub const INSTALL: &str = "Install";
pub const INSTALLED: &str = "Installed";
pub const NO_EXTENSIONS: &str = "No extensions installed";
pub const TURN_ON: &str = "Turn on";
pub const TURN_OFF: &str = "Turn off";
pub const REMOVED: &str = "Removed";
pub const ENTER_AGAIN_TO_REMOVE: &str = "Press Enter again to remove";
pub const SAY_WHAT_TO_INSTALL: &str = "Type the extension's folder or .zip first";
pub const DECIDE_THEM_CTRL_M: &str = "Decide them in Conflicts (Ctrl+M)";
pub const VERSION_CONTROL_NO_DRIVER: &str = "Files in place, merge driver not set · Use version control";
pub const AGENTS_ROW_VALUE: &str = "Connect an agent · what it did · suggestions";
/// The Automation page (docs/modding/studio-automation.md): tools, templates, forms, check rules, script lines.
pub const AUTOMATION: &str = "Automation";
pub const AUTOMATION_WHAT: &str = "Your mod's tools, forms, templates and check rules; any step as a command line";
pub const AUTOMATION_SHOW_A_MOD_OPEN_ONE: &str = "Automation works on a mod: open one on Home";
pub const AUTOMATION_ROW_VALUE: &str = "Tools · templates · forms · rules · script lines";
pub const TOOLS: &str = "Tools";
pub const NO_TOOLS: &str = "No tools. A tool is a file in the mod's studio/tools folder or in Studio's own folder.";
pub const TOOL_READS: &str = "Reads";
pub const TOOL_MAY_CHANGE: &str = "May change";
pub const TOOL_CHANGES_NOTHING: &str = "Changes nothing";
pub const TOOL_ON_THE_SELECTION: &str = "Works on the selection";
pub const TOOL_ENTER_AGAIN: &str = "Press Enter again to run it";
pub const TOOL_RUNS_AS_YOU: &str = "A tool is a program. It runs as you, so run only the tools of mods you trust.";
pub const TOOL_NEEDS_A_SELECTION: &str = "This tool works on a selection: type one in the Selection row first";
pub const SELECTION: &str = "Selection";
pub const SELECTION_HINT: &str = "A prop's key (added:id) or a race's id, for the tools on a selection";
pub const NEW_FROM_TEMPLATE: &str = "New from template";
pub const NO_TEMPLATES: &str = "No templates";
pub const MAKE_IT: &str = "Make it";
pub const FORMS: &str = "Forms";
pub const EDIT_WITH_THE_FORM: &str = "Edit with the form";
pub const TRY_THE_FORM: &str = "Try the form";
pub const NO_RACE_TO_EDIT: &str = "This mod has no race to edit with a form";
pub const THESE_VALUES_ARE_GOOD: &str = "These values are good";
pub const CHECK_RULES: &str = "Check rules";
pub const NO_RULES: &str = "No rules. A rule is a file in the mod's studio/rules folder or in Studio's own folder.";
pub const RUN_THE_RULES: &str = "Run the rules";
pub const RUN_THE_RULES_VALUE: &str = "The findings are in the Problems list too";
pub const SCRIPT_LINES: &str = "Script lines";
pub const COPY_AS_SCRIPT_LINE: &str = "Copy as script line";
pub const RUN_AGAIN: &str = "Run again";
pub const NO_SCRIPT_LINE: &str = "No command line: made in a panel of the window";
pub const RUN_A_PASTED_LINE: &str = "A command line";
pub const PASTED_LINE_HINT: &str = "Paste a line the command line or Copy as script line gave";
pub const RUN_THE_LINE: &str = "Run the line";
pub const RUN_THE_LINE_VALUE: &str = "One step, like the edit it is";
pub const FILES_THAT_DO_NOT_READ: &str = "Files that do not read";
pub const THE_LAST_RUN: &str = "The last run";
pub const KEYS_FORM_LINE: &str = "Up and Down choose a field, Left and Right change it, Enter types in a text, Esc goes back";
/// The Changes preview strip over the 3D view (docs/modding/studio.md "Changes").
pub const PREVIEW_MOVED: &str = "Moved prop: where it stood and where it is";
pub const PREVIEW_ADDED: &str = "Added prop: no original";
pub const PREVIEW_HIDDEN: &str = "Hidden prop: where it stood";
pub const PREVIEW_ROUTE: &str = "Race route: the original's against yours";
pub const PREVIEW_ROUTE_ADDED: &str = "Race route: no original";

/// The Dyno view of the Cars table (docs/modding/studio.md, "Dyno").
pub const DYNO: &str = "Dyno";
pub const DYNO_OPEN_HELP: &str = "Show this car's torque and power curves, gears and shift points";
pub const TABLE_VIEW: &str = "Table";
pub const DYNO_TORQUE: &str = "Torque";
pub const DYNO_POWER: &str = "Power";
pub const DYNO_SHIFT: &str = "Shift up";
pub const DYNO_BEYOND: &str = "Beyond the original's limits";
pub const DYNO_BEYOND_HELP: &str =
    "Off: every value stays inside the range the game's own cars use. On: this mod may go past it (up to what the record can hold).";
pub const DYNO_BEYOND_ON: &str = "On: values may go past every original car";
pub const DYNO_TEST: &str = "Test drive";
pub const DYNO_TEST_HELP: &str = "Start the game on this mod and drive the car (F5)";
pub const DYNO_NO_CAR: &str = "No car to show: the game folder is not set or has no car records.";
pub const DYNO_AT_LIMIT: &str = "Already at the limit of the game's own cars";
pub const DYNO_PREVIOUS_CAR: &str = "Previous car";
pub const DYNO_NEXT_CAR: &str = "Next car";
pub const DYNO_NM: &str = "N m";
pub const DYNO_BEYOND_IS_ON: &str = "Beyond the original's limits: on";
pub const DYNO_BEYOND_IS_OFF: &str = "Beyond the original's limits: off";
pub const DYNO_STEP_ON: &str = "Beyond the original's limits on";
pub const DYNO_STEP_OFF: &str = "Beyond the original's limits off";
pub const DYNO_RANGE: &str = "Range";
pub const DYNO_COARSE_ON: &str = "Big steps on";
pub const DYNO_COARSE_OFF: &str = "Big steps off";
pub const DYNO_KEYS: &str = "Arrows: choose and change a value (Shift: big steps) · Enter: type a value";
pub const DYNO_PAD: &str = "D-pad: choose and change · A: type · View: big steps";
/// "Range 150 to 320 N m".
pub fn dyno_range(lo: &str, hi: &str, unit: &str) -> String {
    format!("{} {lo}-{hi} {unit}", t(DYNO_RANGE))
}
/// "was 160".
pub fn dyno_was(v: &str) -> String {
    format!("was {v}")
}

// --- Saves (the save editor page, docs/modding/studio.md, "Saves") ---------------------------------------------
pub const SAVES: &str = "Saves";
pub const SAVES_WHAT: &str = "Open a copy of a profile: its career, money, cars and unlocks, and edit the copy";
pub const CTRL_F: &str = "Ctrl+F";
pub const SAVES_NOTE: &str = "Studio edits a copy of a profile, never the profile the game uses. Make a copy to open it; every change waits in a draft until you apply it, and each apply keeps the copy's earlier state as a backup.";
pub const SAVES_PROFILES: &str = "Profiles";
pub const SAVES_COPIES: &str = "Working copies";
pub const SAVES_NO_PROFILES: &str = "No profiles in the game's profile folder";
pub const SAVES_NO_COPIES: &str = "No working copies yet";
pub const SAVES_MAKE_COPY: &str = "Make a copy";
pub const SAVES_CLOSE: &str = "Close the copy";
pub const SAVES_COPY_OF: &str = "Working copy";
pub const SAVES_COPY_NOTE: &str = "A copy kept in Studio's folder; the profile the game uses is not touched";
pub const SAVES_CHECK_OK: &str = "Check on open: the game can load this copy and nothing looks odd";
pub const SAVES_CANNOT_LOAD: &str = "The game cannot load this file";
pub const SAVES_PROBLEM_CHECKSUM: &str = "A section checksum is wrong; the game loads it anyway and the next apply fixes it";
pub const SAVES_PROBLEM_STAGE: &str = "The stage is past the career's end";
pub const SAVES_PROBLEM_BANK: &str = "The bank holds more than the game shows";
pub const SAVES_PROBLEM_COUNT: &str = "The races entered are more than the game reaches";
pub const SAVES_PROBLEM_DIFFICULTY: &str = "The difficulty is not Easy, Normal or Hard";
pub const SAVES_PROBLEM_VISITS: &str = "The visit table holds more entries than the game keeps";
pub const SAVES_PROBLEM_REPUTATION: &str = "A stage's reputation is not a number";
pub const SAVES_PROBLEM_CAR: &str = "A car slot says it has a car but holds no car type";
pub const SAVES_PROBLEM_AHEAD: &str = "More stages are completed than the career has reached";
pub const SAVES_PROBLEM_NAME: &str = "The profile has no name";
pub const SAVES_CAREER: &str = "Career";
pub const SAVES_UNLOCKS: &str = "Unlocks";
pub const SAVES_STATS: &str = "Statistics";
pub const SAVES_DRAFT: &str = "Draft";
pub const SAVES_DISCARD: &str = "Discard";
pub const SAVES_APPLY_BACKUP: &str = "Applied to the copy; its earlier state is kept as a backup";
pub const SAVES_RISK_HEAD: &str = "This could break the career";
pub const SAVES_RISK_AGAIN: &str = "This edit could break the career (see the Draft lines). Apply again to write it anyway; Undo brings the copy back";
pub const SAVES_UNDO_APPLY: &str = "Undo the last apply";
pub const SAVES_LAST_APPLY: &str = "Last apply";
pub const SAVES_UNDONE: &str = "The copy is back to its earlier state";
pub const SAVES_NOTHING_TO_UNDO: &str = "No earlier state to go back to";
pub const SAVES_EXPERIMENTAL: &str = "Experimental";
/// Under a Data table that has experimental columns (shared with `data show`).
pub const DATA_EXPERIMENTAL_NOTE: &str = ob_studio::data::EXPERIMENTAL_NOTE;
pub const SAVES_EXPERIMENTAL_NOTE: &str = "Experimental fields are written where the file keeps them, but what the game does with an unusual value is not traced. They change the copy only.";
pub const SAVES_ESC_AGAIN: &str = "The draft is not applied: Esc again closes the copy and drops it";
pub const SAVES_ENTER_TO_TYPE: &str = "Enter types a new value; on and off fields switch with Enter";
pub const SAVES_BANK: &str = "Money";
pub const SAVES_STAGE: &str = "Stage";
pub const SAVES_ON_ITS_OWN_CAR: &str = "Has a car of its own";
pub const SAVES_CAREER_UNDER_WAY: &str = "Career under way";
pub const SAVES_RACES_ENTERED: &str = "Races entered";
pub const SAVES_DRIVE_TIME: &str = "Free-roam driving time";
pub const SAVES_REPUTATION: &str = "Reputation";
pub const SAVES_OUTRUNS: &str = "Outruns";
pub const SAVES_COMPLETED: &str = "Completed";
pub const SAVES_NOT_COMPLETED: &str = "Not completed";
pub const SAVES_LOCKED: &str = "Locked";
pub const SAVES_SPENT: &str = "Money spent on the car";
pub const SAVES_SET_PART: &str = "Set a part";
pub const SAVES_SET_PART_HINT: &str = "Type slot=part, for example 0x09=COBRA or 0x3F=0x1A2B; the part must be one the car takes in that slot";
pub const SAVES_NO_CARS: &str = "No cars in this profile yet";
pub const SAVES_PAINT: &str = "Paint";
pub const SAVES_NO_CAR_NAME: &str = "Car not known";
pub const SAVES_DIFFICULTY: &str = "Difficulty";
pub const SAVES_AUTOSAVE: &str = "Autosave";
pub const SAVES_SAVE_PROMPTS: &str = "Save prompts";
pub const SAVES_METRIC: &str = "Metric units";
pub const SAVES_AUDIO_MODE: &str = "Audio mode";
pub const SAVES_TRAX_RANDOM: &str = "EA Trax random";
pub const SAVES_RECORDS: &str = "Records in the book";
pub const SAVES_FIRSTS: &str = "Races won";
pub const SAVES_RACES_COUNTED: &str = "Races counted";
pub const SAVES_TOTAL_REPUTATION: &str = "Total reputation";
pub const SAVES_VISITS: &str = "Places visited";
pub const SAVES_CASH_PICKUPS: &str = "Cash pickups collected";
pub const SAVES_LEGEND: &str = "World Map groups shown";
pub const SAVES_INBOX: &str = "Messages";
pub const SAVES_INTRO: &str = "Rachel's first races";
pub const SAVES_NO_GAME: &str = "Car names need the game folder";
pub const SAVES_NONE: &str = "None";
pub const SAVES_EASY: &str = "Easy";
pub const SAVES_NORMAL: &str = "Normal";
pub const SAVES_HARD: &str = "Hard";
pub const SAVES_PROLOGUE: &str = "Prologue";
pub const SAVES_CAREER_COMPLETE: &str = "Career complete";
pub const SAVES_NOT_DONE: &str = "Not done";
pub const SAVES_SLOT: &str = "Career slot";
pub const SAVES_MY_CAR: &str = "My Cars";
pub const SAVES_RANKED: &str = "Ranked car";
pub const SAVES_CHANGED: &str = "Changed in the draft";

pub const SAVES_THE_PROFILE: &str = "The profile";
pub const SAVES_LAST_BACKUP: &str = "The last backup";
pub const SAVES_NO_DIFF: &str = "No difference";
pub const SAVES_NO_ORIGIN: &str = "The profile this copy came from is not known or no longer there";
pub const SAVES_NO_BACKUP: &str = "This copy has no earlier state yet";
pub const SAVES_COPY_TO_PROFILE: &str = "Copy to profile";
pub const SAVES_BACKUP_TO_COPY: &str = "Earlier state to copy";
pub const SAVES_ONLY_UNNAMED: &str = "Only bytes the editor has no field for differ";
pub const SAVES_CAR_CHANGED: &str = "Another car";
pub const SAVES_DUPLICATE: &str = "Duplicate";
pub const SAVES_NAME_HINT: &str = "Type the new name (letters, digits, space, _ and -)";
pub const SAVES_EXPORT_HINT: &str = "Type the folder to write the profile into, not the game's profile folder";
pub const SAVES_WRITTEN_TO: &str = "Written to";
pub const SAVES_SETS: &str = "Profile sets";
pub const SAVES_NO_SETS: &str = "No sets yet";
pub const SAVES_KEEP_SET: &str = "Keep the copies as a set";
pub const SAVES_SET_NAME_HINT: &str = "Type a name for the set";
pub const SAVES_SET_NOTE: &str = "A set is the copies as they are now, kept together to test a mod against the same profiles again. Export writes them into a folder for a test run.";
pub const SAVES_DONE: &str = "Done";
pub const SAVES_PART_SLOT: &str = "Part slot";
pub const SAVES_LAUNCHER_NOTE: &str = "Importing a profile, exporting a zip and the game's own backups are on the launcher's Saves page.";
pub const SAVES_CAR: &str = "Car";
pub const SAVES_CAR_PICK: &str = "Change the car";
pub const SAVES_HOLDS_NOW: &str = "In the slot now";
pub const SAVES_IN_DRAFT: &str = "In the draft";
pub const SAVES_CAR_NOTE: &str = "The slot gets the stock car, as the car lot's trade-in gives it: every part stock, the owned parts, performance parts and money spent cleared. Apply it first, then edit its parts.";
pub const SAVES_ANOTHER: &str = "Another profile or copy";
pub const SAVES_COMPARE_OTHER: &str = "Compare with";
pub const SAVES_THIS_COPY: &str = "This copy";
pub const SAVES_COPY_WORD: &str = "Copy";
pub const SAVES_PROFILE_WORD: &str = "Profile";
pub const SAVES_NO_OTHERS: &str = "There is no other profile or copy to compare with";
pub const SAVES_OTHER_UNREADABLE: &str = "That profile or copy does not read";
pub const SAVES_READ_ONLY_NOTE: &str = "Studio shows these but does not write them. Each says why.";

pub const SAVES_PART: &str = "Part";
pub const SAVES_PREVIOUS: &str = "Previous";
pub const SAVES_NEXT: &str = "Next";
pub const SAVES_FIT: &str = "Fit";
pub const SAVES_OWN: &str = "Owned on or off";
pub const SAVES_FITTED: &str = "Fitted";
pub const SAVES_OWNED: &str = "Owned";
pub const SAVES_NOT_OWNED: &str = "Not owned";
pub const SAVES_NO_PART_TABLES: &str = "Choosing parts needs the game folder";
pub const SAVES_PARTS_SHOWN: &str = "Parts shown";
pub const SAVES_CHANGED_PARTS: &str = "Changed from stock";
pub const SAVES_ALL_PARTS: &str = "All parts";
pub const SAVES_RAW_VALUES: &str = "Raw values";
pub const SAVES_VINYLS: &str = "Vinyls";
pub const SAVES_ALL_STOCK: &str = "All parts are the car's stock parts";
pub const SAVES_PARTS_NOTE: &str = "Part slot picks a slot, Part a part of it: Fit puts it on the car, Owned on or off marks it bought (career cars). Only parts the game itself finds for the car are offered.";

/// "Stage 3".
pub fn saves_stage(n: u32) -> String {
    format!("{} {n}", t(SAVES_STAGE))
}
/// "Stage record 3".
pub fn saves_record(n: u8) -> String {
    format!("{} {}", t(SAVES_STAGE), n + 1)
}
/// "Volume 2".
pub fn saves_volume(n: u8) -> String {
    format!("Volume {}", n + 1)
}
/// "3 changes, not written yet".
pub fn saves_draft_count(n: usize) -> String {
    if n == 1 { "1 change, not written yet".into() } else { format!("{n} changes, not written yet") }
}
/// "Career slot 2".
pub fn saves_slot(n: u8) -> String {
    format!("{} {}", t(SAVES_SLOT), n + 1)
}
/// "My Cars 3".
pub fn saves_my_car(n: u8) -> String {
    format!("{} {}", t(SAVES_MY_CAR), n + 1)
}
/// "Ranked car 2".
pub fn saves_ranked(n: u8) -> String {
    format!("{} {}", t(SAVES_RANKED), n + 1)
}
/// "3 owned part bits".
pub fn saves_owned(n: u32) -> String {
    format!("{n} owned")
}
/// "4 bytes differ".
pub fn saves_bytes(n: usize) -> String {
    format!("{n} bytes differ in all")
}
/// "1 profile".
pub fn saves_members(n: usize) -> String {
    if n == 1 { "1 profile".into() } else { format!("{n} profiles") }
}
/// "12 parts".
/// "and 80 stock parts".
pub fn saves_stock_parts(n: usize) -> String {
    if n == 1 { "And 1 stock part".into() } else { format!("And {n} stock parts") }
}

/// "2 performance parts".
pub fn saves_performance(n: u32) -> String {
    if n == 1 { "1 performance part".into() } else { format!("{n} performance parts") }
}

/// "owns 3 parts together".
pub fn saves_shared(n: usize) -> String {
    format!("owns {n} parts together")
}

pub fn saves_parts(n: usize) -> String {
    if n == 1 { "1 part".into() } else { format!("{n} parts") }
}
/// "stage 3 won 5 of 35, sponsor 1 of 4, URL 0 of 10".
pub fn saves_wins(normal: u8, sponsor: u8, url: u8) -> String {
    format!("{normal} of 35 won · sponsor {sponsor} of 4 · URL {url} of 10")
}
/// "3 of 8 stages completed".
pub fn saves_stages_done(n: usize) -> String {
    format!("{n} of 8")
}
/// "Copy 0002 kept".
pub fn saves_backups(n: usize) -> String {
    if n == 1 { "1 backup kept".into() } else { format!("{n} backups kept") }
}

/// The Cars workspace (docs/modding/studio.md, "Cars").
pub const SHOW_IN_CARS: &str = "Show in Cars";
pub const CARS_WHAT: &str = "Make a new car from a copy of one the game has: name it, see its checks, preview it";
pub const CARS_NOTE: &str = "A new car starts as a copy of a car the game has. The mod keeps the list of added cars; the game's own files and saves stay as they are. Removing a car takes it off the list and keeps its files in cars/NAME/; importing a car of that name again takes the folder over.";
pub const CARS_NO_MOD: &str = "Open a mod to add cars to it.";
pub const CARS_MAKE: &str = "Make a car";
/// What an added car is on the Changes page, and the part form's choice of every car.
pub const CARS_ONE: &str = "Car";
pub const CARS_EVERY: &str = "Every car";
pub const CARS_COPY_OF: &str = "Copy of";
pub const CARS_NAME_HINT: &str = "Press Enter, then type a name";
pub const CARS_UNLOCK: &str = "Unlocked by";
pub const CARS_UNLOCK_HINT: &str = "From the start; Enter, then type a career event (S2_CIRCUIT_3)";
pub const CARS_SET_UNLOCK: &str = "Use the unlock";
pub const CARS_ENGINE: &str = "Engine sound of";
pub const CARS_ZERO_60: &str = "0–60 factor";
pub const CARS_ZERO_100: &str = "0–100 factor";
pub const CARS_TABLES_COPIED: &str = "The copied car's";
pub const CARS_FACTOR_HINT: &str = "The copied car's; Enter, then type a number (0.95)";
pub const CARS_SET_TABLES: &str = "Use the engine and times";
pub const CARS_MAKE_COPY: &str = "Make the copy";
pub const CARS_TYPE_A_NAME: &str = "Type a name for the new car first";
pub const CARS_THIS_MODS: &str = "This mod's cars";
pub const CARS_NONE: &str = "No cars added yet";
pub const CARS_CHECKS: &str = "Checks";
pub const CARS_ON_BENCH: &str = "Preview on the Bench";
pub const CARS_IN_DATA: &str = "Values in Data";
pub const CARS_PARTS_HEAD: &str = "This mod's parts";
pub const CARS_PARTS_NONE: &str = "No parts added yet";
pub const CARS_PARTS_NOTE: &str = "A part is a new variant of a part the game has: it takes the source part's kind and models and the price of its slot's category at its level. The mod keeps the list with its cars. The source is the hash or the name of a part of the game's part tables.";
pub const CARS_PART_FOR: &str = "Part for";
pub const CARS_PART_SLOT: &str = "Slot";
pub const CARS_PART_SLOT_HINT: &str = "Press Enter, then type a slot (9 hood, 12 spoiler)";
pub const CARS_PART_NAME_HINT: &str = "Press Enter, then type the name the shop shows";
pub const CARS_PART_COPY: &str = "Starts from";
pub const CARS_PART_COPY_HINT: &str = "Press Enter, then type a part's hash or name";
pub const CARS_PART_LEVEL: &str = "Level";
pub const CARS_PART_LEVEL_SOURCE: &str = "The source part's";
pub const CARS_PART_ADD: &str = "Add the part";
pub const CARS_PART_NEEDS_SLOT: &str = "Type the part's slot first";
/// "slot 9".
pub fn cars_part_slot(slot: u8) -> String {
    format!("{slot} (0x{slot:02X})")
}
pub fn cars_part_bad_slot(text: &str) -> String {
    format!("{text} is not a slot: a number from 0 to 169 (or 0x00 to 0xA9)")
}
pub fn cars_part_added(name: &str, car: &str) -> String {
    format!("Added the part {name} for {car}")
}
pub fn cars_part_removed(name: &str) -> String {
    format!("Removed the part {name}")
}
pub fn cars_step_add_part(name: &str) -> String {
    format!("Add part {name}")
}
pub fn cars_step_remove_part(name: &str) -> String {
    format!("Remove part {name}")
}
/// "PEUGOT · slot 9 · level 2".
pub fn cars_part_line(car: &str, slot: u8, level: Option<u8>) -> String {
    match level {
        Some(l) => format!("{car} · slot {slot} · level {l}"),
        None => format!("{car} · slot {slot}"),
    }
}
pub fn cars_parts_unreadable(why: &str) -> String {
    format!("The mod's list of added parts does not read: {why}")
}
pub const CARS_VINYLS_HEAD: &str = "This mod's vinyls";
pub const CARS_VINYLS_NONE: &str = "No vinyls added yet";
pub const CARS_VINYLS_NOTE: &str = "A vinyl is listed in the Graphics Shop only for the cars the mod has its picture for (vinyls/images/<ID>/<CAR>.png); the game's own vinyls stay on every car. The list is the mod's vinyls list file; edit that file and the pictures, this page shows how the game reads them.";
/// "Flames · level 1 · PEUGOT, OBGARAGE".
pub fn cars_vinyl_line(kind: u8, level: u8, cars: &[String]) -> String {
    format!("{} · level {level} · {}", ob_assets::car::addon_vinyls::group_name(kind), if cars.is_empty() { "no picture".to_string() } else { cars.join(", ") })
}
pub fn cars_vinyls_unreadable(why: &str) -> String {
    format!("The mod's list of added vinyls does not read: {why}")
}
pub const BUILD_ROW: &str = "Car build";
pub const BUILD_PUT: &str = "Put in the draft";
pub const BUILD_SAVE: &str = "Save as a build";
pub const BUILD_NONE: &str = "No car builds in this mod yet: Save as a build keeps this car in it";
pub const BUILD_UPGRADE: &str = "Upgrade level";
pub const BUILD_SECOND_STEP: &str = "This slot takes the car first: Apply, then put the build in the draft again for its parts";
pub const BUILD_ADDED: &str = "An added car: the copy holds its stand-in, an original car, and its sidecar keeps the added car (Apply writes both)";
pub const BUILDS_HEAD: &str = "Car builds";
pub const BUILDS_NOTE: &str = "A car build is a small file in the mod (builds/): the car, its parts, paint, vinyls and performance upgrades. It travels with the mod's export; load it from the Saves page, Cars, Car build.";
/// "Put Harbour Peugot in the draft (12 changes)".
pub fn build_put(name: &str, n: usize) -> String {
    format!("Put {name} in the draft ({n} changes)")
}
/// "Kept PEUGOT Career slot 1 as a car build in the mod".
pub fn build_kept(name: &str) -> String {
    format!("Kept {name} as a car build in the mod")
}
/// "46 cars in the game".
pub fn cars_in_game(n: usize) -> String {
    format!("{n} cars in the game")
}
/// "Offered once S2_CIRCUIT_3 is won" (the car lot).
pub fn cars_unlock_value(event: &str) -> String {
    format!("{event} (car lot)")
}
/// "OBTEST is offered in the car lot once S2_CIRCUIT_3 is won".
pub fn cars_unlock_set(name: &str, event: Option<&str>) -> String {
    match event {
        Some(e) => format!("{name} is offered in the car lot once {e} is won"),
        None => format!("{name} is offered in the car lot from the start"),
    }
}
pub fn cars_step_unlock(name: &str) -> String {
    format!("Set the unlock of car {name}")
}
/// "copy of TAXI".
pub fn cars_copy_of(src: &str) -> String {
    format!("copy of {src}")
}
/// "copy of TAXI · unlocked by S2_CIRCUIT_3 · engine of RX7 · 0–60 ×0.95".
pub fn cars_line(c: &ob_studio::cars::AddedCar) -> String {
    let unlock = c.unlock.as_deref().map_or(String::new(), |u| format!(" · unlocked by {u}"));
    format!("{}{unlock}{}", cars_copy_of(&c.copy_of), cars_tables(&c.tables))
}
/// " · engine of RX7 · 0–60 ×0.95 · 0–100 ×1.1"; nothing for a car with none of its own.
fn cars_tables(t: &ob_assets::car::registry::Tables) -> String {
    let factor = |what: &str, v: Option<f32>| v.map_or(String::new(), |v| format!(" · {what} ×{v}"));
    t.engine.as_deref().map_or(String::new(), |e| format!(" · engine of {e}"))
        + &factor("0–60", t.zero_60_factor)
        + &factor("0–100", t.zero_100_factor)
}
/// "OBTEST · engine of RX7 · 0–60 ×0.95", or that it has the copied car's.
pub fn cars_tables_set(name: &str, t: &ob_assets::car::registry::Tables) -> String {
    if t.is_empty() { format!("{name} has the copied car's engine sound and 0–60 factors") } else { format!("{name}{}", cars_tables(t)) }
}
pub fn cars_step_tables(name: &str) -> String {
    format!("Set the engine and times of car {name}")
}
/// "Made HARBOUR_TAXI as a copy of TAXI".
pub fn cars_made(name: &str, src: &str) -> String {
    format!("Made {name} as a copy of {src}")
}
pub fn cars_removed(gone: &[String]) -> String {
    format!("Removed {}", gone.join(", "))
}
pub fn cars_no_preview(name: &str) -> String {
    format!("{name} has no car of the game to show: its source is missing")
}
pub fn cars_unreadable(why: &str) -> String {
    format!("The mod's list of added cars does not read: {why}")
}
/// The history steps.
pub fn cars_step_add(name: &str) -> String {
    format!("Add car {name}")
}
pub fn cars_step_remove(name: &str) -> String {
    format!("Remove car {name}")
}

/// The Career board (docs/modding/studio.md, "Career board").
pub const CAREER_WHAT: &str = "See the career as stages and events: what each event is, what opens it, what it gives";
pub const CTRL_W: &str = "Ctrl+W";
pub const SCROLL_BAR: &str = "Scroll bar";
pub const CAREER_NOTE: &str = "Each column is a stage of the career; each card an event. Enter on a card lists what opens it and what it gives.";
pub const CAREER_NO_GAME: &str = "Set the game folder to read the career.";
pub const CAREER_ROWS_IN_DATA: &str = "Rows in Data";
pub const CAREER_START: &str = "Start";
pub const CAREER_NEEDS: &str = "Needs";
pub const CAREER_GIVES: &str = "Gives";
pub const CAREER_ENDS: &str = "Ends";
pub const CAREER_GOAL: &str = "Goal";
pub const CAREER_NOT_CHECKED: &str = "Not checked";
pub const CAREER_NO_LINKS: &str = "No links: the event is open from the start of its stage";
pub const CAREER_NO_KIND: &str = "The Data grid has no career table yet: the career opens there with the career kind of the open files (#607).";
/// "Stage 2 · 18 events".
pub fn career_stage_head(stage: u8, n: usize) -> String {
    let name = if stage == 0 { CAREER_START.to_string() } else { format!("{} {stage}", SAVES_STAGE) };
    format!("{name} · {n} {}", if n == 1 { "event" } else { "events" })
}
/// "Check · 3 problems".
pub fn career_check_head(n: usize) -> String {
    match n {
        0 => "Check · no problems".to_string(),
        1 => "Check · 1 problem".to_string(),
        n => format!("Check · {n} problems"),
    }
}
/// "Sprint · 4014 · 2 laps".
pub fn career_card_line(kind: &str, track: &str, laps: u8) -> String {
    if laps > 1 { format!("{kind} · {track} · {laps} {}", LAPS.to_lowercase()) } else { format!("{kind} · {track}") }
}
/// "$4,500".
pub fn career_cash(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("${out}")
}
/// "S2_CIRCUIT_3 selected, stage 2".
pub fn career_card_named(name: &str, stage: u8) -> String {
    format!("{name}, stage {stage}")
}

pub const ALL: &[&str] = &[
    LIVE_STOPPED_AGAIN,
    LIVE_WAITING_OUT,
    LIVE_PICK_WHY,
    LIVE_NAME_A_SOCKET,
    LIVE_NOT_REACHED,
    LIVE_LINK_DOWN,
    LIVE_OLD_NO_ACTIONS,
    LIVE_OLD_FROM,
    LIVE_SILENT,
    LIVE_KICK_BARS,
    LIVE_KICK_NO_KEY,
    LIVE_SAVED_NEXT,
    LIVE_THE_PLAYER,
    LIVE_LEFT,
    LIVE_LEFT_NOTHING,
    LIVE_LEFT_KEY,
    LIVE_SENDING,
    LIVE_WAITING_DISK,
    LIVE_KEY_PIN_HINT,
    LIVE_CASE_CLOSED_DONE,
    LIVE_NOTE_ADDED,
    LIVE_DO_MENUS,
    LIVE_DO_SCENE,
    LIVE_DO_SHOP,
    LIVE_DO_CAREER,
    LIVE_DO_PAUSED,
    LIVE_DO_FREEROAM,
    LIVE_CAT_CHEATING,
    LIVE_CAT_ABUSE,
    LIVE_CAT_GRIEFING,
    LIVE_CAT_SPAM,
    LIVE_CAT_OTHER,
    LIVE_SCOPE_SERVER,
    LIVE_SCOPE_CHAT,
    LIVE_SCOPE_RANKINGS,
    LIVE_KICK,
    LIVE_MUTE,
    LIVE_UNMUTE,
    LIVE_BAN,
    LIVE_CASE,
    LIVE_WHY,
    LIVE_REASON,
    LIVE_FOR,
    LIVE_WHERE,
    LIVE_PERMANENT,
    LIVE_REASON_HINT,
    LIVE_REASON_NEEDED,
    LIVE_REASON_TOO_LONG,
    LIVE_REASON_BAD_TEXT,
    LIVE_NOTE,
    LIVE_NOTE_HINT,
    LIVE_ADD_NOTE,
    LIVE_CLOSE_CASE,
    LIVE_CASE_CLOSED_NOTE,
    LIVE_NOTE_NEEDED,
    LIVE_FIND_HINT,
    LIVE_FIND_AUDIT_HINT,
    LIVE_NO_PLAYERS,
    LIVE_NO_MATCH,
    LIVE_NO_CASES,
    LIVE_NO_MATCH_CASES,
    LIVE_NO_LINES,
    LIVE_COL_DOING,
    LIVE_COL_PING,
    LIVE_COL_FLAGS,
    LIVE_JUST_DONE,
    LIVE_CASE_CLOSED,
    LIVE_CASE_REPORTS,
    LIVE_CASE_HISTORY,
    LIVE_CASE_LOADING,
    LIVE_CASE_NO_REPORTS,
    LIVE_CASE_NO_HISTORY,
    LIVE_CASE_FOLD,
    LIVE_CASE_NEEDS_KEY,
    LIVE_CASE_NONE_YET,
    LIVE_AUDIT_CHAIN,
    LIVE_AUDIT_NOT_CHECKED,
    LIVE_AUDIT_CHECK,
    LIVE_AUDIT_CHECKING,
    LIVE_AUDIT_OWNER_ONLY,
    LIVE_NO_REQUESTS,
    LIVE_NOT_ALLOWED_WATCH,
    LIVE_UNDO_REASON,
    LIVE_UNDONE_NOTE,
    LIVE_KEY_MADE,
    LIVE_KEY_PASTE,
    LIVE_KEY_PIN_NEXT,
    LIVE_KEY_NOT_MADE,
    LIVE_KEY_NOTE,
    LIVE_TYPE_ADDRESS,
    LIVE_TYPE_KEY_FILE,
    LIVE_MODE_SPRINT,
    LIVE_MODE_CIRCUIT,
    LIVE_MODE_URL,
    LIVE_STATE_LOBBY,
    LIVE_STATE_COUNTDOWN,
    LIVE_STATE_RACING,
    LIVE_STATE_RESULTS,
    LIVE_STATE_ROAMING,
    LIVE,
    LIVE_WHAT,
    CTRL_PERIOD,
    LIVE_SERVERS,
    LIVE_OVERVIEW,
    LIVE_TAB_CASES,
    LIVE_TAB_AUDIT,
    LIVE_TILE_PLAYERS,
    LIVE_TILE_ROOMS,
    LIVE_TILE_TRAFFIC,
    LIVE_TILE_TICK,
    LIVE_TILE_WARNINGS,
    LIVE_SESSIONS,
    LIVE_LAST_ACTIONS,
    LIVE_NO_SESSIONS,
    LIVE_NO_ACTIONS,
    LIVE_WAITING,
    LIVE_CONNECTING,
    LIVE_FIXTURE,
    LIVE_THE_SERVER,
    LIVE_NOT_CONNECTED,
    LIVE_INTRO,
    LIVE_WAYS,
    LIVE_WAY_LOCAL,
    LIVE_WAY_LOCAL_WHAT,
    LIVE_WAY_SSH,
    LIVE_WAY_SSH_WHAT,
    LIVE_WAY_KEY,
    LIVE_WAY_KEY_WHAT,
    LIVE_GUIDE,
    LIVE_YOUR_SERVERS,
    LIVE_NO_SERVERS,
    LIVE_CONNECT,
    LIVE_DISCONNECT,
    LIVE_ADD_SERVER,
    LIVE_MAKE_KEY,
    LIVE_MAKE_KEY_WHAT,
    LIVE_CONNECTED_TO,
    LIVE_SERVER_NAME_HINT,
    LIVE_SOCKET_PATH,
    LIVE_SOCKET_HINT,
    LIVE_SSH_TARGET,
    LIVE_SSH_HINT,
    LIVE_SSH_SOCKET,
    LIVE_SSH_SOCKET_HINT,
    LIVE_KEY_ADDRESS_HINT,
    LIVE_KEY_PIN,
    LIVE_KEY_FILE,
    LIVE_WAY,
    LIVE_ADD_TITLE,
    LIVE_ADD_LINE,
    LIVE_TYPE_A_NAME,
    LIVE_NAME_TAKEN,
    LIVE_SOCKET_NOT_ABSOLUTE,
    LIVE_TYPE_SSH,
    LIVE_SAVED_AT,
    LIVE_NOT_SAVED,
    LIVE_REMOVE_AGAIN,
    LIVE_REMOVED,
    LIVE_SOCKET_ON_WINDOWS,
    LIVE_WARN_TICK,
    LIVE_WARN_QUEUE,
    LIVE_WARN_STORE,
    LIVE_WARN_BANS,
    LIVE_WARN_SINK,
    LIVE_WARN_KEYS,
    LIVE_WARN_AUDIT,
    LIVE_WARN_STATE,
    LIVE_SERVER_LOBBY,
    LIVE_ROOM,
    LIVE_GAME,
    CAREER_WHAT,
    CTRL_W,
    SCROLL_BAR,
    CAREER_NOTE,
    CAREER_NO_GAME,
    CAREER_ROWS_IN_DATA,
    CAREER_START,
    CAREER_NEEDS,
    CAREER_GIVES,
    CAREER_ENDS,
    CAREER_GOAL,
    CAREER_NO_LINKS,
    CAREER_NOT_CHECKED,
    CAREER_NO_KIND,
    SHOW_IN_CARS,
    CARS_WHAT,
    CARS_NOTE,
    CARS_NO_MOD,
    CARS_MAKE,
    CARS_EVERY,
    CARS_COPY_OF,
    CARS_NAME_HINT,
    CARS_UNLOCK,
    CARS_UNLOCK_HINT,
    CARS_SET_UNLOCK,
    CARS_MAKE_COPY,
    CARS_TYPE_A_NAME,
    CARS_THIS_MODS,
    CARS_NONE,
    CARS_CHECKS,
    CARS_ON_BENCH,
    CARS_IN_DATA,
    CARS_PARTS_HEAD,
    CARS_VINYLS_HEAD,
    CARS_VINYLS_NONE,
    CARS_VINYLS_NOTE,
    CARS_PARTS_NONE,
    CARS_PARTS_NOTE,
    CARS_PART_FOR,
    CARS_PART_SLOT,
    CARS_PART_SLOT_HINT,
    CARS_PART_NAME_HINT,
    CARS_PART_COPY,
    CARS_PART_COPY_HINT,
    CARS_PART_LEVEL,
    CARS_PART_LEVEL_SOURCE,
    CARS_PART_ADD,
    CARS_PART_NEEDS_SLOT,
    BUILD_ROW,
    BUILD_PUT,
    BUILD_SAVE,
    BUILD_NONE,
    BUILD_UPGRADE,
    BUILD_SECOND_STEP,
    BUILD_ADDED,
    BUILDS_HEAD,
    BUILDS_NOTE,
    SAVES_THE_PROFILE,
    SAVES_LAST_BACKUP,
    SAVES_NO_DIFF,
    SAVES_NO_ORIGIN,
    SAVES_NO_BACKUP,
    SAVES_COPY_TO_PROFILE,
    SAVES_BACKUP_TO_COPY,
    SAVES_ONLY_UNNAMED,
    SAVES_CAR_CHANGED,
    SAVES_DUPLICATE,
    SAVES_NAME_HINT,
    SAVES_EXPORT_HINT,
    SAVES_WRITTEN_TO,
    SAVES_SETS,
    SAVES_NO_SETS,
    SAVES_KEEP_SET,
    SAVES_SET_NAME_HINT,
    SAVES_SET_NOTE,
    SAVES_DONE,
    SAVES_PART_SLOT,
    SAVES_CAR,
    SAVES_LAUNCHER_NOTE,
    SAVES_CAR_PICK,
    SAVES_HOLDS_NOW,
    SAVES_IN_DRAFT,
    SAVES_CAR_NOTE,
    SAVES_ANOTHER,
    SAVES_COMPARE_OTHER,
    SAVES_THIS_COPY,
    SAVES_COPY_WORD,
    SAVES_PROFILE_WORD,
    SAVES_NO_OTHERS,
    SAVES_OTHER_UNREADABLE,
    SAVES_READ_ONLY_NOTE,
    SAVES_PART,
    SAVES_PREVIOUS,
    SAVES_NEXT,
    SAVES_FIT,
    SAVES_OWN,
    SAVES_FITTED,
    SAVES_OWNED,
    SAVES_NOT_OWNED,
    SAVES_NO_PART_TABLES,
    SAVES_PARTS_NOTE,
    SAVES_PARTS_SHOWN,
    SAVES_CHANGED_PARTS,
    SAVES_ALL_PARTS,
    SAVES_RAW_VALUES,
    SAVES_VINYLS,
    SAVES_ALL_STOCK,
    SAVES,
    SAVES_WHAT,
    CTRL_F,
    SAVES_NOTE,
    SAVES_PROFILES,
    SAVES_COPIES,
    SAVES_NO_PROFILES,
    SAVES_NO_COPIES,
    SAVES_MAKE_COPY,
    SAVES_CLOSE,
    SAVES_COPY_OF,
    SAVES_COPY_NOTE,
    SAVES_CHECK_OK,
    SAVES_CANNOT_LOAD,
    SAVES_PROBLEM_CHECKSUM,
    SAVES_PROBLEM_STAGE,
    SAVES_PROBLEM_BANK,
    SAVES_PROBLEM_COUNT,
    SAVES_PROBLEM_DIFFICULTY,
    SAVES_PROBLEM_VISITS,
    SAVES_PROBLEM_REPUTATION,
    SAVES_PROBLEM_CAR,
    SAVES_PROBLEM_AHEAD,
    SAVES_PROBLEM_NAME,
    SAVES_CAREER,
    SAVES_UNLOCKS,
    SAVES_STATS,
    SAVES_DRAFT,
    SAVES_DISCARD,
    SAVES_APPLY_BACKUP,
    SAVES_RISK_HEAD,
    SAVES_RISK_AGAIN,
    SAVES_UNDO_APPLY,
    SAVES_LAST_APPLY,
    SAVES_UNDONE,
    SAVES_NOTHING_TO_UNDO,
    SAVES_EXPERIMENTAL,
    SAVES_EXPERIMENTAL_NOTE,
    DATA_EXPERIMENTAL_NOTE,
    SAVES_ESC_AGAIN,
    SAVES_ENTER_TO_TYPE,
    SAVES_BANK,
    SAVES_STAGE,
    SAVES_ON_ITS_OWN_CAR,
    SAVES_CAREER_UNDER_WAY,
    SAVES_RACES_ENTERED,
    SAVES_DRIVE_TIME,
    SAVES_REPUTATION,
    SAVES_OUTRUNS,
    SAVES_COMPLETED,
    SAVES_NOT_COMPLETED,
    SAVES_LOCKED,
    SAVES_SPENT,
    SAVES_SET_PART,
    SAVES_SET_PART_HINT,
    SAVES_NO_CARS,
    SAVES_PAINT,
    SAVES_NO_CAR_NAME,
    SAVES_DIFFICULTY,
    SAVES_AUTOSAVE,
    SAVES_SAVE_PROMPTS,
    SAVES_METRIC,
    SAVES_AUDIO_MODE,
    SAVES_TRAX_RANDOM,
    SAVES_RECORDS,
    SAVES_FIRSTS,
    SAVES_RACES_COUNTED,
    SAVES_TOTAL_REPUTATION,
    SAVES_VISITS,
    SAVES_CASH_PICKUPS,
    SAVES_LEGEND,
    SAVES_INBOX,
    SAVES_INTRO,
    SAVES_NO_GAME,
    SAVES_NONE,
    SAVES_EASY,
    SAVES_NORMAL,
    SAVES_HARD,
    SAVES_PROLOGUE,
    SAVES_CAREER_COMPLETE,
    SAVES_NOT_DONE,
    SAVES_SLOT,
    SAVES_MY_CAR,
    SAVES_RANKED,
    SAVES_CHANGED,

    DYNO,
    DYNO_OPEN_HELP,
    TABLE_VIEW,
    DYNO_TORQUE,
    DYNO_POWER,
    DYNO_SHIFT,
    DYNO_BEYOND,
    DYNO_BEYOND_HELP,
    DYNO_BEYOND_ON,
    DYNO_TEST,
    DYNO_TEST_HELP,
    DYNO_NO_CAR,
    DYNO_AT_LIMIT,
    DYNO_PREVIOUS_CAR,
    DYNO_NEXT_CAR,
    DYNO_NM,
    DYNO_BEYOND_IS_ON,
    DYNO_BEYOND_IS_OFF,
    DYNO_STEP_ON,
    DYNO_STEP_OFF,
    DYNO_RANGE,
    DYNO_COARSE_ON,
    DYNO_COARSE_OFF,
    DYNO_KEYS,
    DYNO_PAD,

    PREVIEW_MOVED,
    PREVIEW_ADDED,
    PREVIEW_HIDDEN,
    PREVIEW_ROUTE,
    PREVIEW_ROUTE_ADDED,
    REPAIR,
    REPAIR_TITLE,
    CANNOT_READ_TITLE,
    REPAIR_LINE,
    REPAIRED_TITLE,
    REPAIR_REPORT,
    NOT_REPAIRED,
    CONVERT_FROM,
    CONVERT_A_PACK,
    CONVERT_OLD_MOD,
    CONVERT_AGAIN,
    CONVERT_FROM_HINT,
    CONVERT_NEEDS_FROM,
    EDIT_REPORT,
    EDIT_REPORT_NOT_MADE,
    BROWSER_TAB_HINT,
    QUIT,
    STUDIO,
    TOO_SMALL,
    F8,
    CTRL_SHIFT_P,
    VIEW_3D,
    SHADING,
    SHADE_GAME,
    SHADE_TEXTURED,
    SHADE_UNLIT,
    SHADE_VERTEX,
    SHADE_WIRE,
    SHADE_NEXT,
    SHADE_HELP,
    SHADE_NO_LINES,
    POP_OUT,
    DOCK_BACK,
    POP_OUT_HELP,
    IN_OWN_WINDOW,
    FIND_HINT,
    NO_MOD_TITLE,
    NO_MOD_LINE,
    OPEN_A_MOD,
    READY_TITLE,
    READY_LINE,
    RESET_TO_ORIGINAL,
    SHOW_IN_WORLD,
    CHANGED_LINE,
    READ_ONLY_TITLE,
    GO_TO_WORLD,
    MAKE_A_RACE,
    OFF_IN_GAME,
    SAVED,
    SAVING_BEHIND,
    SAVING,
    SETTINGS_PAGE,
    PREVIOUS_WORKSPACE,
    NEXT_WORKSPACE,
    PREVIOUS_AREA,
    NEXT_AREA,
    TEXT_EDITING,
    NO_KEY,
    NO_BUTTON,
    KEYS_AND_PADS,
    KEYS_AND_PADS_LINE,
    KEYS_CHANGE,
    KEYS_KEY,
    KEYS_PAD,
    KEYS_CLEAR,
    KEYS_RESET_ALL,
    PRESS_A_KEY,
    PRESS_A_BUTTON,
    KEYS_CLEAR_MARK,
    KEYS_WAITING,
    KEYS_CHANGED_NOTE,
    KEY_NEEDS_CTRL,
    BUTTON_IS_FIXED,
    KEYS_CLASH_OPEN,
    UI_SIZE,
    UI_SIZE_LINE,
    UI_SIZE_AUTO,
    HIGH_CONTRAST,
    HIGH_CONTRAST_LINE,
    REDUCED_MOTION,
    REDUCED_MOTION_LINE,
    OFF,
    PERF_OVERLAY,
    PERF_OVERLAY_LINE,
    PERF_BUILD,
    PERF_RATE,
    PERF_SLOW,
    PERF_MAX,
    PERF_RESTING,
    FORWARD,
    SHOW_PANEL,
    RESIZE_PANEL,
    RESULT,
    CELL,
    MARK_OK,
    MARK_INFO,
    MARK_WARN,
    MARK_ERROR,
    MARK_BUSY,
    WORLD_VIEW,
    WORLD_VIEW_LINE,
    TOOLS_COME,
    DOES_NOT_READ,
    CHANGES_NOT_KNOWN,
    OPEN_WHEN_IT_READS,
    CANNOT_READ_LINE,
    SHOW_ITS_FOLDER,
    HOME_HAS_ITS_REPAIR,
    VIEW_PLACEHOLDER,
    INSPECTOR_EMPTY,
    LEGEND_NOTE_KEYS,
    LEGEND_NOTE_PAD,
    RUNS,
    NO_RUNS,
    NO_RUNS_HOW,
    SEARCH_MENUS,
    SEARCH_FONTS,
    SEARCH_ANIMATIONS,
    SEARCH_MAGAZINES,
    SEARCH_MOVIES,
    SEARCH_SPEECH,
    ENGINE_SOUNDS,
    SEARCH_ENGINES,
    HINT_ENGINES,
    NO_ENGINES,
    PREVIEW_ENGINE,
    PLAY_SWEEP,
    USE_FOR_BENCH_CAR,
    ENGINE_USE_FOR_CAR,
    ENGINE_ADD,
    ENGINE_USE_TITLE,
    ENGINE_ADD_TITLE,
    ENGINE_USE_LINE,
    ENGINE_ADD_LINE,
    ENGINE_CAR_HINT,
    ENGINE_LEVELS,
    ENGINE_EVERY_LEVEL,
    ENGINE_FILE,
    ENGINE_FILE_HINT,
    ENGINE_NAME_HINT,
    ENGINE_USE_BUTTON,
    ENGINE_TYPE_A_CAR,
    ENGINE_TYPE_A_FILE,
    MEDIA_SEARCH,
    MEDIA_HINT,
    MEDIA_NONE,
    MEDIA_NO_MOD,
    MEDIA_CHOOSE_FILE,
    PREVIEW_MEDIA,
    MEDIA_ADD,
    MEDIA_ADD_TITLE,
    MEDIA_ADD_LINE,
    MEDIA_REMOVE,
    MEDIA_UNDO,
    MEDIA_EXPORT,
    MEDIA_KIND,
    MEDIA_SOUND,
    MEDIA_SPEECH,
    MEDIA_MOVIE,
    MEDIA_FILE_HINT,
    MEDIA_BANK_SOUND_HINT,
    MEDIA_BANK_SPEECH_HINT,
    MEDIA_SLOT,
    MEDIA_SLOT_HINT,
    MEDIA_ENTRY_HINT,
    MEDIA_RECORD_HINT,
    MEDIA_MOVIE_HINT,
    MEDIA_SOUNDTRACK,
    MEDIA_SOUNDTRACK_HINT,
    MEDIA_TYPE_A_FILE,
    MEDIA_CHECKING,
    MEDIA_STEP_KEYS,
    MEDIA_LABEL_REPLACES,
    MEDIA_LABEL_HOLDS,
    MEDIA_LABEL_CHECK,
    ENGINE_STEP_KEYS,
    BENCH_CAR_FIRST,
    RPM_TABLE,
    LABEL_RPM_RANGE,
    LABEL_SAMPLE_RATE,
    LABEL_CYCLES,
    LABEL_PLAYED_BY,
    LABEL_GIVEN_BY_MOD,
    HINT_MENUS,
    HINT_FONTS,
    HINT_ANIMATIONS,
    HINT_MAGAZINES,
    HINT_MOVIES,
    HINT_SPEECH,
    NO_MENUS,
    NO_FONTS,
    NO_ANIMATIONS,
    NO_MAGAZINES,
    NO_MOVIES,
    NO_SPEECH,
    NO_VIEW_MATCH,
    PLAY_IN_WORLD,
    STOP_ANIMATION,
    PLAYING_ANIMATION,
    SAMPLE_TEXT,
    PREVIEW_FONT,
    PREVIEW_ANIMATION,
    PREVIEW_COVER,
    PREVIEW_MOVIE,
    PREVIEW_SPEECH,
    SPEECH_LENGTH,
    LABEL_PACKAGE,
    LABEL_OBJECTS,
    LABEL_IMAGES,
    LABEL_STRINGS,
    LABEL_BUTTONS,
    LABEL_SCRIPTS,
    LABEL_RESOURCES,
    LABEL_GLYPH_SHEET,
    LABEL_GLYPHS,
    LABEL_LINE_HEIGHT,
    LABEL_SHEET_SIZE,
    LABEL_KIND,
    LABEL_ID,
    LABEL_PARTS,
    LABEL_STANDS_AT,
    LABEL_IN_THIS_TRACK,
    LABEL_KEYS,
    LABEL_SETUP,
    LABEL_BACKGROUNDS,
    LABEL_MASTHEADS,
    LABEL_MODELS,
    LABEL_EXTRAS,
    LABEL_CAMERAS,
    LABEL_ENVIRONMENT_MAPS,
    LABEL_GROUP,
    LABEL_PICTURE_SIZE,
    LABEL_FILE_SIZE,
    LABEL_BANK,
    LABEL_ENTRY,
    LABEL_SELECTOR,
    LABEL_LINE,
    LABEL_PLAYS,
    LABEL_OPENS,
    LABEL_SKIP,
    LABEL_SUBTITLES,
    LABEL_PICTURE,
    AI_ACTION,
    AI_GOAL,
    AI_TARGET_SPEED,
    AI_MARKS,
    AI_MARKS_HOVER,
    AI_NONE,
    AI_NOT_THIS_CAR,
    AI_JUST_DRIVE,
    AI_PASS,
    AI_BLOCK,
    AI_GOT_HIT,
    AI_AVOID,
    AI_RECOVER,
    AI_PURSUIT,
    AI_DRAG_LANE,
    AI_DRAG_WALL,
    AI_DRAG_HIT,
    AI_GOAL_PURSUIT,
    PERFORMANCE,
    PROFILE_RUNS,
    PROFILE_RUNS_HOVER,
    NO_PERF,
    DIFFERENCE,
    DIFF_NO_RUN,
    DIFF_NO_SECOND,
    DIFF_NONE,
    DIFF_PART_AT,
    DIFF_HASH_ONLY,
    DIFF_GO_TO,
    DIFF_GO_TO_HOVER,
    DIFF_MORE_AT_TICK,
    DIFF_PART,
    DIFF_FIELD,
    DIFF_HASH_FIRST,
    DIFF_HASH_EARLIER,
    DIFF_HASH_EARLIER_WHY,
    DIFF_HASH_WINDOW,
    DIFF_SEE_STATE_FILES,
    DIFF_TICKS_HELD,
    DIFF_STATE_FILES,
    DIFF_STATE_FILES_HOW,
    DIFF_STATE_A,
    DIFF_STATE_B,
    DIFF_STATES_SAME,
    DIFF_FIELDS_DIFFER,
    DIFF_MORE_FIELDS,
    DIFF_FIRST_FILE,
    DIFF_SECOND_FILE,
    FRAME_TIMES,
    WORST_FRAMES,
    PROFILER_SPANS,
    EXPORT_FOR_PROFILER,
    EXPORT_FOR_PROFILER_HOVER,
    PERF_NO_FRAMES,
    NO_PROBLEMS,
    NOTHING_LOGGED,
    NO_JOBS,
    PROBLEMS,
    SIMULATING,
    FIND_GO_TO,
    FIND_COMMANDS,
    FIND_MODS,
    PLACES_YOU_WERE,
    FIND_PLACES,
    NO_STEPS,
    NO_MODS_YET,
    ONLY_THIS_WINDOW,
    IN_GAME_ON,
    IN_GAME_OFF,
    TURN_ON_IN_LAUNCHER,
    RESET_LAYOUT,
    COPY_ADDRESS,
    TEST_HERE,
    NOTHING_SELECTED,
    MOD_PAGE_NO_MOD,
    MOD_DETAILS,
    IN_GAME_ON_SHORT,
    READY_TO_SHARE,
    EXPORT,
    EXPORT_AS_MOD_PACK,
    IMPORT_NOT_TAKEN,
    EXPORT_ANYWAY,
    DERIVED_TITLE,
    SHOW,
    HIDE,
    NOT_SET,
    NEW_MOD,
    IMPORT,
    IMPORT_TITLE,
    IMPORT_LINE,
    IMPORT_FILE_HINT,
    IMPORT_READ_AS,
    IMPORT_MORE,
    IMPORT_OPEN_A_MOD_FIRST,
    IMPORT_ROW_VALUE,
    IMPORT_DONE,
    CTRL_SHIFT_I,
    IMPORT_WHAT,
    ADD_LANGUAGE,
    ADD_STRING,
    ADD,
    LANGUAGE_NAME,
    LANGUAGE_NAME_HINT,
    ADD_LANGUAGE_LINE,
    ADD_STRING_LINE,
    STRING_LABEL,
    STRING_LABEL_HINT,
    STRING_LANGUAGE,
    STRING_TEXT,
    STRING_TYPE_FIRST,
    STRING_NOT_A_LABEL,
    STRING_NEEDS_TEXT,
    LANGUAGE_GOES,
    STRING_GOES,
    ADD_LANGUAGE_FIRST,
    NEW_MOD_TITLE,
    NEW_MOD_LINE,
    NAME,
    FOLDER,
    NAME_HINT,
    NEW_MOD_GOES,
    NEW_MOD_NAME_FIRST,
    START_NEW,
    EMPTY_MAP_MOD,
    EMPTY_MAP_MOD_LINE,
    START_HERE,
    PLACES,
    TUTORIAL,
    TUTORIAL_ROW,
    TUTORIAL_ROW_LINE,
    END_TUTORIAL,
    GO_TO_RACES,
    RACE_TUTORIAL_ROW,
    RACE_TUTORIAL_ROW_LINE,
    OPEN_SAMPLE,
    SPRINT_RACE,
    SPRINT_RACE_LINE,
    CIRCUIT_RACE,
    CIRCUIT_RACE_LINE,
    SAMPLE,
    SAMPLE_RACE_PACK,
    SAMPLE_LINE,
    STARTS_WITH,
    BROWSER,
    NO_MOD_OPEN_OPEN_ONE_ON,
    SEARCH_MODELS_AND_TEXTURES_BY_NAME,
    CHOOSE_MODELS_OR_TEXTURES_TO_FILTER,
    NOTHING_IN_THIS_REGION,
    DID_YOU_MEAN,
    NO_MODEL_OR_TEXTURE_MATCHES,
    CHOOSE_A_RESULT_TO_SEE_IT,
    OPEN_IN_LOOKS,
    DRAWING,
    MORE,
    NO_PICTURE,
    NO_MESH_HELPER,
    USED_BY_MODELS,
    TEXTURES,
    EXPORT_GLTF,
    BRING_BACK,
    WATCH_MODEL,
    CHOOSE_A_MODEL_TO_WATCH,
    CHOOSE_AN_ENGINE_RECORDING,
    THIS_MOD,
    SLIDER,
    SIDE_BY_SIDE,
    SWAP_SIDES,
    HISTORY_STEP,
    COMPARE_VERSIONS,
    CLASHES,
    POSITION,
    HEADING,
    HIDDEN,
    PROP,
    RACE_TYPE,
    LAPS,
    BASE_TRACK,
    BACKWARD,
    SWITCH_DIRECTION_TIP,
    CHECKPOINTS,
    AI_LINE,
    START_GRID,
    RACE,
    IMAGE,
    RACE_ADDED_BY_YOU,
    NOTHING_TO_RESET_HERE_PICK_A,
    UNDONE,
    REDONE,
    NOTHING_TO_TAKE_BACK,
    ORDER_CHANGED_SINCE,
    UNDO_NO_MOD,
    UNDO_NOT_SAVES,
    UNDO_NOT_LIVE,
    NOT_USED_HERE,
    CLOSE_ASK,
    KEEP_EDITING,
    CLOSE_ANYWAY,
    UNKEPT_DRAFT,
    TEXT_WAITS,
    SHOW_IN_RACES,
    SHOW_IN_HISTORY,
    WORLD,
    ESC,
    CHANGES,
    NO_MOD_OPEN_OPEN_ONE_ON_2,
    EVERYTHING_THIS_MOD_CHANGES,
    ONLY_WHAT_LOSES,
    ALL_VALUES,
    ONLY_EDITED,
    RESET,
    REMOVE,
    SHOW_IN_CLASHES,
    TAKE_THEIRS,
    KEEP_YOURS,
    NOTHING_OF_YOURS_LOSES_EVERY_VALUE,
    NOTHING_CHANGED_YET_THE_ORIGINAL_EVERYWHERE,
    NO_VALUES_DIFFER,
    THE_STACK_AS_COLUMNS_IN_YOUR,
    VALUE,
    IN_YOUR_GAME,
    INSPECTOR,
    ORIGINAL,
    YOURS,
    CHANGED_IN,
    TOUCHES,
    RETURN_TO_ORIGINAL,
    PICK_SEVERAL_ROWS_SHIFT_OR_A,
    RACES,
    PROPS,
    CARS,
    PRESET_CARS,
    CAREER_EVENTS,
    CAREER_STAGES,
    CAREER_SPONSORS,
    CAREER_MILESTONES,
    CAREER_PICKUPS,
    CAREER_CHALLENGES,
    CAREER_TRICKS,
    CAREER_TRACKS,
    MAGAZINES_TAB,
    WORLD_PLACES,
    WORLD_DISTRICTS,
    WORLD_PLACE,
    WORLD_DISTRICT,
    SHOW_IN_DATA,
    MAG_CAMERAS,
    MAG_SETUPS,
    SHOW_CAMERAS,
    SHOW_LIGHTS,
    SHOW_SETUPS,
    DATA,
    SEARCH,
    NO_MOD_OPEN_OPEN_ONE_ON_3,
    THIS_MOD_GIVES_NO_VALUES_OF,
    NO_ROW_MATCHES_THE_SEARCH,
    FILL,
    CELLS,
    PASTE,
    NOT_CHANGED,
    NOT_PASTED,
    NOT_IMPORTED,
    COPIED,
    NOTHING_TO_CHANGE,
    TABLE_WRITTEN_TO,
    EXPORT_TABLE,
    IMPORT_TABLE,
    TAKES_IT_BACK,
    NO_TABLE_FILE_YET,
    SELECT_MODE_ON,
    SELECT_MODE_OFF,
    IN_CHANGES,
    MAKE_A_MOD,
    GO_TO_A_STREET,
    PLACE_A_PROP,
    DRIVE_IT,
    CHOOSE_A_BASE_TRACK,
    PLACE_THE_START,
    ADD_RACE_POINTS,
    TEST_THE_RACE,
    SHARE_IT,
    YOUR_FIRST_RACE_IS_DONE,
    YOUR_FIRST_MOD_IS_DONE,
    TAKE_ME_THERE,
    PLACE_A_BARREL,
    DRIVE_HERE,
    GO_TO_THE_DOCKS,
    ADD_THEM_AHEAD,
    TEST_RACE,
    GO_TO_MOD,
    CLOSE,
    MY_FIRST_MOD,
    MY_FIRST_RACE,
    HERE_STREET_LEVEL_A_PLACE_TO,
    MAKE_A_RACE_FIRST_GO_TO,
    START_LINE_PLACED_THE_CARS_LINE,
    PLACE_THE_START_LINE_FIRST,
    NO_GROUND_FOR_DROP,
    NO_GROUND_IN_VIEW_PRESS_TAKE,
    DRAG_CANCELLED,
    SNAP_TO_SURFACE,
    SNAP_KEEP_HEIGHT,
    SNAP_FREE,
    SNAP,
    SNAP_HINT_ROAD,
    STREET_SELECTED,
    NO_STREET_HERE,
    APPLY,
    TYPED_VALUE_WAITING,
    NO_BARREL_IN_THIS_CITY_DRAG,
    NONE_YET_THE_ORIGINAL_EVERYWHERE,
    AUTHOR,
    DESCRIPTION,
    FILES,
    EXPORT_TO,
    YOURS_WINS,
    THE_ORIGINAL_STAYS,
    NOT_EXPORTED,
    NOT_READY_TO_SHARE_YET_SEE,
    SAY_WHERE_TO_EXPORT_TO,
    MOD,
    NONE_WITH_THE_MODS_IN_YOUR,
    RAIL,
    ADDRESS,
    TOOLBAR,
    LEFT_PANEL,
    VIEW,
    RIGHT_DOCK,
    BOTTOM_DOCK,
    ENTER,
    SELECT,
    TAKE_THE_FOCUSED_ITEM,
    BACK,
    ONE_LEVEL_OUT_MENU_FIELD_ROW,
    SHIFT_F10_MENU_KEY,
    MENU,
    THE_FOCUSED_THING_S_MENU_UNDO,
    CTRL_K,
    FIND,
    FIND_NAMES_COMMANDS_PLACES_AND_PASTED,
    CTRL_PGUP_CTRL_PGDN,
    WORKSPACE,
    THE_WORKSPACE_ABOVE_OR_BELOW_ON,
    CTRL_1_CTRL_0_CTRL,
    A_WORKSPACE_BY_ITS_NUMBER_ON,
    F6_SHIFT_F6,
    AREA,
    THE_NEXT_OR_PREVIOUS_AREA_RAIL,
    TAB_ARROWS,
    MOVE,
    BETWEEN_THE_CONTROLS_OF_AN_AREA,
    TEXT,
    CHANGE,
    CHANGE_A_VALUE_BY_ITS_NUDGE,
    TEST,
    TEST_WHAT_THE_TEST_BUTTON_NAMES,
    ALT,
    LAST_PLACE,
    BACK_TO_THE_LAST_PLACE_FORWARD,
    FORWARD_AGAIN,
    NEXT_PLACE,
    ALT_2,
    CTRL_L,
    SHOW_THE_ADDRESS_TO_EDIT_OR,
    CTRL_SHIFT_C,
    CTRL_SHIFT_L,
    CTRL_SHIFT_N,
    COPY_THE_FOCUSED_ITEM_S_ADDRESS,
    CTRL_D,
    WHAT_THE_OPEN_MOD_CHANGES_VALUE,
    CTRL_G,
    CTRL_J,
    CTRL_U,
    YOUR_PROPS_AND_RACES_AS_A,
    CTRL_N,
    MAKE_A_NEW_MAP_MOD_HOME,
    DO_THE_TUTORIAL_S_STEP_HOME,
    CTRL_Z,
    UNDO,
    TAKE_BACK_THE_LAST_STEP_DECK,
    CTRL_Y,
    REDO,
    MAKE_IT_AGAIN_DECK_R4,
    RMB_WASD,
    FLY,
    MOVE_AND_LOOK_IN_THE_3D,
    THAT_RUN_IS_THE_ONE_SHOWN,
    DRIVE_TO_RECORD,
    START_THE_GAME_ON_THE_CHOSEN,
    ENTER_OPEN_IT_C_COMPARE_WITH,
    REPLAY_CHECK,
    REPLAY_CHECK_HOVER,
    REPLAY_CHECKING,
    RESIMULATES_ANY_PC,
    RESIMULATES_WITH_MODS,
    GHOST_ONLY,
    GHOST_ONLY_HOVER,
    RESIMULATES_HOVER,
    REPLAY_PASSES,
    REPLAY_DIFFERS,
    REPLAY_STOPPED,
    REPLAY_CANNOT,
    TAKE_OVER_HERE,
    TAKE_OVER_HOVER,
    TAKE_OVER_OPEN_FIRST,
    RACE_NEEDS_THE_CHECK,
    MARKS,
    MARK_AT,
    SHOULD_BE_HERE,
    SHOULD_BE_HERE_HINT,
    GO_TO_MARK,
    RACE_AGAINST_IT,
    START_A_TEST_RACE_WITH_THIS_RUN,
    CANNOT_RACE_AGAINST,
    MAKE_A_RACE_FROM_THIS_RUN,
    CANNOT_MAKE_A_RACE,
    NO_MOD_TO_MAKE_A_RACE_IN,
    SEND_TELEMETRY,
    SEND_TELEMETRY_HOVER,
    TELEMETRY_PORT,
    TELEMETRY_PORT_BAD,
    RENAME,
    CANCEL,
    CHECKING_PLACEMENT,
    CHECK_AGAIN,
    STREAM_FROM_CAMERA,
    STREAM_NO_ROAD,
    STREAM_NOTHING,
    STREAM_ALL_GOOD,
    STREAM_DRAWS,
    STREAM_LOADS,
    STREAM_SELECTED,
    STREAM_COLLISION_OK,
    STREAM_COLLISION_GAP,
    STREAM_NOTE,
    STREAM_FIX_HELP,
    DELETE,
    KEEP,
    SHOW_IT_IN_THE_VIEW_ENTER,
    OPEN,
    COMPARE,
    STOP_COMPARING,
    DRAW_IT_AS_GHOSTS_OVER_THE,
    HELP,
    GO,
    EDIT,
    FILE,
    DATA_SHOWS_A_MOD_OPEN_ONE,
    CHANGES_SHOWS_A_MOD_OPEN_ONE,
    CHANGES_HAS_NO_ENTRY_FOR_THAT,
    CHOOSE_A_MODEL_TO_EXPORT_IT,
    CHOOSE_A_MODEL_TO_BRING_BACK,
    FIND_2,
    CONTROLS,
    MAP_EDITOR,
    NONE_YET,
    TEST_F5,
    SHOW_THE_STACK,
    NO_STACK_HERE,
    TEST_AGAIN,
    NOTHING_TO_TEST_YET,
    OPEN_A_MOD_TO_TEST,
    JOBS,
    LOG,
    HISTORY,
    SHIFT_F5,
    COMPARE_WITH_THE_RUN_SHOWN,
    HOME,
    WORLD_2,
    SETTINGS,
    YOUR_MODS_AND_WHERE_TO_START,
    MOVE_ADD_AND_HIDE_PROPS_IN,
    MAKE_A_RACE_START_CHECKPOINTS_FINISH,
    FIND_THE_GAME_S_MODELS_AND,
    PLAY_A_RECORDED_RUN_BACK_READ,
    EVERYTHING_YOUR_MOD_CHANGES_AND_WHICH,
    ITS_DETAILS_WHETHER_IT_IS_READY,
    STUDIO_S_OWN_SETTINGS,
    TELEMETRY,
    THE_MOD_IS_NOT_OPEN_IN,
    A_PROP_S_ADDRESS_IS_REGION,
    NO_SUCH_PROP_IN_THIS_REGION,
    NO_SUCH_ROAD,
    ROAD_POINT,
    ROAD_WIDTH,
    ROAD_SPLIT,
    FORWARD_LANES,
    BACKWARD_LANES,
    TRAFFIC_SPEED,
    RACERS_ENTER,
    ROAD_JOINS,
    ROAD_START_JOINS,
    ROAD_END_JOINS,
    NO_SUCH_RACE_IN_THIS_MOD,
    ROW_SAVED,
    ROW_OPEN_FOR,
    ROW_YOUR_MODS,
    AUTOMATICALLY,
    SOUND,
    SEARCH_SOUNDS_BY_BANK_OR_NAME,
    SEARCH_LINES_BY_WORDS,
    ENTER_PLAYS_A_SOUND,
    GAME_HAS_NO_SOUND_BANKS,
    NO_SOUND_MATCHES,
    NO_LINES_IN_THIS_LANGUAGE,
    NO_LINE_MATCHES,
    CHOOSE_A_MODEL_OR_SOUND_TO_EXPORT,
    EXPORT_AREA,
    PLAY,
    EXPORT_WAV,
    NOT_DECODABLE,
    LANGUAGE_FILES_NEED_GAME,
    GAME_FOLDER_NOT_SET,
    LOOKS,
    HUD,
    HUD_STEP_START,
    SEE_THE_HUD_ON_EVERY_SCREEN_SHAPE,
    NO_MOD_OPEN_OPEN_ONE_FOR_HUD,
    THE_HUD_NEEDS_THE_GAME_FOLDER,
    READING_THE_GAME_S_HUD,
    THE_GAME_S_HUD_DID_NOT_LOAD,
    SCREEN,
    START_FROM_THE_NATIVE_LAYOUT,
    THE_LAYOUT_HAS_ITS_OWN_FILE,
    ELEMENTS,
    NO_ELEMENTS_SHOWN,
    PICK_AN_ELEMENT,
    MOVE_RIGHT,
    MOVE_DOWN,
    SIZE,
    SHOWN,
    YES,
    NO,
    STICKS_TO,
    THE_ORIGINAL_S_RULE,
    HUD_FIELDS_HINT,
    UI_ART,
    LEFT,
    RIGHT,
    TOP,
    BOTTOM,
    CENTRE,
    FREE_ROAM_AND_CIRCUITS,
    DRAG_RACE,
    DRIFT_RACE,
    STREET_X_RACE,
    PAINT_THE_GAME_S_TEXTURES_IN_YOUR,
    OPEN_IN_PAINT_PROGRAM,
    REPAINT_FROM_BLANK,
    PICK_IN_THE_3D_VIEW,
    SEARCH_TEXTURES_BY_NAME_OR_HASH,
    NO_MOD_OPEN_OPEN_ONE_FOR_LOOKS,
    NOTHING_PAINTED_YET,
    NO_TEXTURE_MATCHES,
    DERIVED,
    YOUR_OWN,
    CHOOSE_A_TEXTURE_TO_SEE_IT,
    NOT_PAINTED_YET,
    NOT_IN_THIS_REGION,
    MADE_FROM_THE_GAME_S_PIXELS,
    YOUR_OWN_PIXELS,
    NOT_WATCHING,
    OPEN_A_TEXTURE_TO_WATCH,
    NO_GAME_FOR_CAR_TEXTURES,
    CAR_TEXTURE,
    CLICK_A_SURFACE_TO_OPEN_ITS_TEXTURE,
    NO_SURFACE_UNDER_THAT_CLICK,
    PICK_CANCELLED,
    SHOW_NEAREST_ROAD,
    COLLISION_SURFACE,
    COLLISION_BARRIER_GROUP,
    COLLISION_NEXT_TO,
    COLLISION_NO_PROP,
    COLLISION_ADDED_PROP,
    COLLISION_MOVED_PROP,
    COLLISION_DRAWN_BY_MOD,
    COLLISION_ROAD_FLOOR,
    COLLISION_FLOOR_OFF,
    AGENTS,
    CONNECT_AN_AGENT_SEE_WHAT,
    AGENTS_SHOW_A_MOD_OPEN_ONE,
    AGENTS_MAY,
    MODE_READ_ONLY,
    MODE_SUGGEST,
    MODE_WRITE,
    MODE_READ_ONLY_LINE,
    MODE_SUGGEST_LINE,
    MODE_WRITE_LINE,
    AGENT_RIGHTS_NOTE,
    CONNECT_AN_AGENT,
    CONNECT_LINE,
    COPY_COMMAND,
    COPY_AS_JSON,
    STOP_AGENTS,
    LET_AGENTS_WORK_AGAIN,
    STOP_AGENTS_LINE,
    AGENTS_ARE_STOPPED,
    SUGGESTIONS,
    NO_SUGGESTIONS_WAITING,
    ACCEPT,
    REJECT,
    THIS_SESSION,
    NO_AGENT_YET,
    SUGGESTION_ARROWS_LINE,
    NOT_MADE,
    VERSION_CONTROL,
    USE_VERSION_CONTROL,
    VERSION_CONTROL_READY,
    VERSION_CONTROL_NOT_SET,
    VERSION_CONTROL_NEEDS,
    VERSION_CONTROL_NO_REPO,
    VERSION_CONTROL_DONE,
    CONFLICTS,
    EXTENSIONS,
    CTRL_H,
    CTRL_M,
    CONFLICTS_WHAT,
    EXTENSIONS_WHAT,
    CONFLICTS_SHOW_A_MOD_OPEN_ONE,
    CONFLICTS_NOTE,
    NO_CONFLICTS,
    KEEP_OURS,
    BASE,
    OURS,
    THEIRS,
    NOT_THERE,
    INSTALL_AN_EXTENSION,
    EXTENSIONS_NOTE,
    INSTALL_FROM,
    INSTALL_FROM_HINT,
    SHOW_WHAT_IT_ADDS,
    INSTALL_THIS,
    INSTALL,
    INSTALLED,
    NO_EXTENSIONS,
    TURN_ON,
    TURN_OFF,
    REMOVED,
    ENTER_AGAIN_TO_REMOVE,
    SAY_WHAT_TO_INSTALL,
    DECIDE_THEM_CTRL_M,
    VERSION_CONTROL_NO_DRIVER,
    AGENTS_ROW_VALUE,
    AUTOMATION,
    AUTOMATION_WHAT,
    AUTOMATION_SHOW_A_MOD_OPEN_ONE,
    AUTOMATION_ROW_VALUE,
    TOOLS,
    NO_TOOLS,
    TOOL_READS,
    TOOL_MAY_CHANGE,
    TOOL_CHANGES_NOTHING,
    TOOL_ON_THE_SELECTION,
    TOOL_ENTER_AGAIN,
    TOOL_RUNS_AS_YOU,
    TOOL_NEEDS_A_SELECTION,
    SELECTION,
    SELECTION_HINT,
    NEW_FROM_TEMPLATE,
    NO_TEMPLATES,
    MAKE_IT,
    FORMS,
    EDIT_WITH_THE_FORM,
    TRY_THE_FORM,
    NO_RACE_TO_EDIT,
    THESE_VALUES_ARE_GOOD,
    CHECK_RULES,
    NO_RULES,
    RUN_THE_RULES,
    RUN_THE_RULES_VALUE,
    SCRIPT_LINES,
    COPY_AS_SCRIPT_LINE,
    RUN_AGAIN,
    NO_SCRIPT_LINE,
    RUN_A_PASTED_LINE,
    PASTED_LINE_HINT,
    RUN_THE_LINE,
    RUN_THE_LINE_VALUE,
    FILES_THAT_DO_NOT_READ,
    THE_LAST_RUN,
    KEYS_FORM_LINE,
    MAKING_THE_EDIT,
    STEP,
    GAME_STOPPED,
    GAME_LAST_LOG_LINES,
    GAME_NO_LOG_LINES,
    OPEN_LOG,
    SAVE_SUPPORT_FILE,
    SAVING_SUPPORT_FILE,
    NO_LOG_FILE,
];

/// The characters beyond ASCII Studio's words and glyphs use (the faces must have them).
pub const USED_CHARS: &str = "…·×›←→↓";

#[cfg(test)]
mod tests {
    use super::*;

    /// Words a player should not have to know.
    const JARGON: [&str; 10] =
        ["commit", "journal", "repository", "serialize", "widget", "viewport", "payload", "uri", "url", "toml"];

    #[test]
    fn words_are_plain() {
        for w in ALL.iter().chain(super::super::nav::KEYS.iter().flat_map(|k| [&k.word, &k.help])) {
            let low = w.to_ascii_lowercase();
            for j in JARGON {
                assert!(!low.split(|c: char| !c.is_ascii_alphanumeric()).any(|p| p == j), "{w:?} says {j:?}");
            }
            assert!(w.chars().next().is_some_and(|c| c.is_uppercase() || !c.is_alphabetic()), "{w:?}");
            for c in w.chars().filter(|c| !c.is_ascii()) {
                assert!(USED_CHARS.contains(c), "{w:?}: {c:?} is not in USED_CHARS");
            }
        }
    }

    #[test]
    fn the_faces_have_every_character_used() {
        use ab_glyph::{Font, FontRef};
        for data in [
            ob_look::fonts::BODY,
            ob_look::fonts::BODY_SEMI,
            ob_look::fonts::LABEL_ITALIC,
            ob_look::fonts::TITLE_ITALIC,
        ] {
            let font = FontRef::try_from_slice(data).unwrap();
            for c in USED_CHARS.chars() {
                assert_ne!(font.glyph_id(c).0, 0, "a face lacks {c:?}");
            }
        }
    }

    /// The plain string literals of a page's code (not its tests): what Studio shows a player must be a word of
    /// this table, so a translation has one place to start from. A literal counts as a word when it starts with a
    /// capital (or ← ·), has a lowercase letter or a space, and has no `{` (a formatted line is built by a
    /// function of this file). Lines with assertions, panics, logs and attributes are not words.
    fn literals(src: &str) -> Vec<(usize, String)> {
        let body = src.split("#[cfg(test)]").next().unwrap_or(src);
        let mut out = vec![];
        'lines: for (n, line) in body.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") {
                continue;
            }
            const NOT_WORDS: [&str; 12] = [
                "assert", "expect(", "panic!", "unreachable", "anyhow", "bail", "\"ob://", "#[", "println!", "eprintln!",
                "log::", "warn!(",
            ];
            if NOT_WORDS.iter().any(|p| line.contains(p)) {
                continue;
            }
            let b: Vec<char> = line.chars().collect();
            let mut i = 0;
            while i < b.len() {
                match b[i] {
                    '/' if b.get(i + 1) == Some(&'/') => break,
                    '\'' => {
                        // A char literal ('"', '\n') or a lifetime.
                        if b.get(i + 2) == Some(&'\'') {
                            i += 3;
                        } else if b.get(i + 1) == Some(&'\\') && b.get(i + 3) == Some(&'\'') {
                            i += 4;
                        } else {
                            i += 1;
                        }
                    }
                    'r' if matches!(b.get(i + 1), Some('"') | Some('#'))
                        && (i == 0 || !(b[i - 1].is_alphanumeric() || b[i - 1] == '_')) =>
                    {
                        continue 'lines;
                    }
                    '"' => {
                        let mut j = i + 1;
                        while j < b.len() && b[j] != '"' {
                            j += if b[j] == '\\' { 2 } else { 1 };
                        }
                        if j >= b.len() {
                            continue 'lines;
                        }
                        let s: String = b[i + 1..j].iter().collect();
                        let first = s.chars().next();
                        if s.chars().count() >= 2
                            && first.is_some_and(|c| c.is_ascii_uppercase() || c == '←' || c == '·')
                            && s.chars().any(|c| c.is_ascii_lowercase() || c == ' ')
                            && !s.contains(['{', '\\'])
                        {
                            out.push((n + 1, s));
                        }
                        i = j + 1;
                    }
                    _ => i += 1,
                }
            }
        }
        out
    }

    #[test]
    fn every_word_comes_from_the_table() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/studio"));
        let mut bad = vec![];
        let mut seen = 0;
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") || ["words.rs", "matrix.rs", "tests.rs", "keymap.rs", "bindings.rs"].contains(&name.as_str()) {
                continue;
            }
            seen += 1;
            for (n, s) in literals(&std::fs::read_to_string(&p).unwrap()) {
                bad.push(format!("{name}:{n}: {s:?}"));
            }
        }
        assert!(seen >= 15, "{seen} files scanned");
        assert!(bad.is_empty(), "words outside the table (src/studio/words.rs):\n  {}", bad.join("\n  "));
    }

    #[test]
    fn the_scan_finds_a_loose_word() {
        let found = literals("fn f() { p.text(a, \"Hello there\"); let c = '\"'; x(\"id\"); }\n#[cfg(test)]\nmod t { \"Test only\"; }");
        assert_eq!(found, vec![(1, "Hello there".to_string())]);
        assert!(literals("let r = \"{n} items\"; // \"Comment\"").is_empty());
    }

    #[test]
    fn the_table_has_no_word_twice() {
        let mut v: Vec<&str> = ALL.to_vec();
        v.sort();
        let n = v.len();
        v.dedup();
        assert_eq!(v.len(), n, "a word is in the table twice");
    }
}

// --- Live (the server page, docs/modding/studio.md, "Live") -------------------------------------------------------
pub const LIVE: &str = "Live";
pub const LIVE_WHAT: &str = "Watch and moderate a server you run: who is on it, what its rooms do, what was done";
pub const CTRL_PERIOD: &str = "Ctrl+.";
pub const LIVE_SERVERS: &str = "Servers";
pub const LIVE_TAB_CASES: &str = "Cases";
pub const LIVE_TAB_AUDIT: &str = "Audit";
pub const LIVE_OVERVIEW: &str = "Overview";
pub const LIVE_TILE_PLAYERS: &str = "Players";
pub const LIVE_TILE_ROOMS: &str = "Rooms";
pub const LIVE_TILE_TRAFFIC: &str = "Traffic";
pub const LIVE_TILE_TICK: &str = "Hub tick";
pub const LIVE_TILE_WARNINGS: &str = "Warnings";
pub const LIVE_SESSIONS: &str = "Sessions";
pub const LIVE_LAST_ACTIONS: &str = "Last actions";
pub const LIVE_NO_SESSIONS: &str = "Nobody is in a room, a game or the world right now.";
pub const LIVE_NO_ACTIONS: &str = "Nothing has been done on this server yet.";
pub const LIVE_WAITING: &str = "Waiting for the server's first answer…";
pub const LIVE_CONNECTING: &str = "Connecting…";
pub const LIVE_FIXTURE: &str = "A recorded set of answers: no server is connected, nothing here changes.";
pub const LIVE_THE_SERVER: &str = "The server";
pub const LIVE_NOT_CONNECTED: &str = "Not connected";
pub const LIVE_INTRO: &str = "Live shows a server you run: who is on it, what its rooms are doing and what was done about problems. Nothing connects until you choose a server.";
pub const LIVE_WAYS: &str = "Ways in";
pub const LIVE_WAY_LOCAL: &str = "This machine";
pub const LIVE_WAY_LOCAL_WHAT: &str = "The server runs on this computer, under your user. No port, no password: its admin socket.";
pub const LIVE_WAY_SSH: &str = "Through SSH";
pub const LIVE_WAY_SSH_WHAT: &str = "The server is on another computer you reach with ssh. Your ssh agent and keys sign you in; Overbright keeps no password.";
pub const LIVE_WAY_KEY: &str = "With an operator key";
pub const LIVE_WAY_KEY_WHAT: &str = "For a moderator without an account on the server: a key you made, over the game's own port. The server must turn it on.";
pub const LIVE_GUIDE: &str = "The operator guide explains each way: docs/running-a-lobby-server.md (Admin access) in the source at github.com/j0braun/overbright. The server itself, ob-server, is built from that source; the release packages do not hold it.";
pub const LIVE_YOUR_SERVERS: &str = "Your servers";
pub const LIVE_NO_SERVERS: &str = "No server is saved yet. Add one, or connect to this machine.";
pub const LIVE_CONNECT: &str = "Connect";
pub const LIVE_DISCONNECT: &str = "Disconnect";
pub const LIVE_ADD_SERVER: &str = "Add a server…";
pub const LIVE_MAKE_KEY: &str = "Make an operator key";
pub const LIVE_MAKE_KEY_WHAT: &str = "Makes a key file in your key folder and shows the line for the server's keys file.";
pub const LIVE_CONNECTED_TO: &str = "Connected";
pub const LIVE_SERVER_NAME_HINT: &str = "Lakeside lobby";
pub const LIVE_SOCKET_PATH: &str = "Socket";
pub const LIVE_SOCKET_HINT: &str = "Empty: this machine's own default";
pub const LIVE_SSH_TARGET: &str = "Where to ssh";
pub const LIVE_SSH_HINT: &str = "Like op@lakeside, or a Host of your ssh config";
pub const LIVE_SSH_SOCKET: &str = "Server's socket";
pub const LIVE_SSH_SOCKET_HINT: &str = "Empty: /run/ob-server/admin.sock";
pub const LIVE_KEY_ADDRESS_HINT: &str = "Like lobby.example (port optional)";
pub const LIVE_KEY_PIN: &str = "Server's pin";
pub const LIVE_KEY_FILE: &str = "Key file";
pub const LIVE_WAY: &str = "Way in";
pub const LIVE_ADD_TITLE: &str = "Add a server";
pub const LIVE_ADD_LINE: &str = "Studio keeps the name and the way in, never a password or a key's bytes.";
pub const LIVE_TYPE_A_NAME: &str = "Type a name for the server.";
pub const LIVE_NAME_TAKEN: &str = "A server of that name is saved already.";
pub const LIVE_SOCKET_NOT_ABSOLUTE: &str = "A socket's path starts at the root: /run/ob-server/admin.sock";
pub const LIVE_TYPE_SSH: &str = "Type where to ssh to.";
pub const LIVE_SAVED_AT: &str = "It is kept in";
pub const LIVE_NOT_SAVED: &str = "The server list could not be kept";
pub const LIVE_REMOVE_AGAIN: &str = "Enter again removes this server from the list. The server itself is not touched:";
pub const LIVE_REMOVED: &str = "Removed from the list";
pub const LIVE_SOCKET_ON_WINDOWS: &str = "The socket and ssh ways are for Linux and macOS servers' operators; on Windows use an operator key.";
pub const LIVE_WARN_TICK: &str = "The hub's tick takes longer than its budget.";
pub const LIVE_WARN_QUEUE: &str = "The hub's event queue is nearly full.";
pub const LIVE_WARN_STORE: &str = "Writing the verified store fails.";
pub const LIVE_WARN_BANS: &str = "The ban file does not read; the last good list holds.";
pub const LIVE_WARN_SINK: &str = "The report sink drops reports.";
pub const LIVE_WARN_KEYS: &str = "The admin keys file does not read; the last good list holds.";
pub const LIVE_WARN_AUDIT: &str = "Writing the audit log fails; actions are refused meanwhile.";
pub const LIVE_WARN_STATE: &str = "Writing the admin state file fails.";
pub const LIVE_MODE_SPRINT: &str = "Sprint";
pub const LIVE_MODE_CIRCUIT: &str = "Circuit";
pub const LIVE_MODE_URL: &str = "Racing League";
pub const LIVE_RACE_MODES: [&str; 6] =
    [LIVE_MODE_SPRINT, LIVE_MODE_CIRCUIT, LIVE_MODE_URL, STREET_X_RACE, DRAG_RACE, DRIFT_RACE];
pub const LIVE_STATE_LOBBY: &str = "Lobby";
pub const LIVE_STATE_COUNTDOWN: &str = "Countdown";
pub const LIVE_STATE_RACING: &str = "Racing";
pub const LIVE_STATE_RESULTS: &str = "Results";
pub const LIVE_STATE_ROAMING: &str = "Roaming";
pub const LIVE_STATES: [&str; 5] =
    [LIVE_STATE_LOBBY, LIVE_STATE_COUNTDOWN, LIVE_STATE_RACING, LIVE_STATE_RESULTS, LIVE_STATE_ROAMING];
pub const LIVE_SERVER_LOBBY: &str = "Server Lobby";
pub const LIVE_ROOM: &str = "Room";
pub const LIVE_GAME: &str = "Game";

/// "Undo 2:50": the chip of an action still inside its window.
pub fn live_undo_chip(ms: u64) -> String {
    let s = ms.div_ceil(1000);
    format!("{} {}:{:02}", t(UNDO), s / 60, s % 60)
}

/// The header's second line: how the server is reached and what the operator may do there.
pub fn live_header(way: &str, role: &str) -> String {
    format!("{way} · {role}")
}

/// "Reconnecting: the socket is gone. Trying again (attempt 3)."
/// `before`: there was a link.
pub fn live_reconnecting(why: &str, attempt: u32, before: bool) -> String {
    let stop = if why.ends_with(['.', '!', '?']) { "" } else { "." };
    format!("{} {why}{stop} Trying again (attempt {attempt}).", t(if before { LIVE_LINK_DOWN } else { LIVE_NOT_REACHED }))
}

pub fn live_stopped(why: &str) -> String {
    format!("Stopped: {why} {}", t(LIVE_STOPPED_AGAIN))
}

/// "Waiting for the server: it answers when the action is in its audit log on disk (12 s)."
pub fn live_waiting_disk(secs: u64) -> String {
    format!("{} ({secs} s).", t(LIVE_WAITING_DISK))
}

/// Locked out: "… The next try is in 9:58, by itself."
pub fn live_waiting(why: &str, left_ms: u64) -> String {
    let s = left_ms.div_ceil(1000);
    format!("{why} {} {}:{:02}.", t(LIVE_WAITING_OUT), s / 60, s % 60)
}

pub fn live_tile_players(now: u32, max: u32) -> String {
    format!("{now} / {max}")
}

pub fn live_tile_rooms(rooms: u32, games: u32) -> String {
    format!("{rooms} · {games} {}", if games == 1 { "game" } else { "games" })
}

pub fn live_tile_world(players: u32, instances: u32) -> String {
    format!("{players} in {instances}")
}

pub fn live_tile_traffic(bytes_in: u64, bytes_out: u64) -> String {
    format!("in {} · out {}", live_rate(bytes_in), live_rate(bytes_out))
}

fn live_rate(b: u64) -> String {
    if b >= 10_000_000 {
        format!("{:.0} MB/s", b as f64 / 1e6)
    } else if b >= 1_000_000 {
        format!("{:.1} MB/s", b as f64 / 1e6)
    } else {
        format!("{:.0} kB/s", b as f64 / 1e3)
    }
}

pub fn live_tile_tick(p99_us: u32) -> String {
    // An idle hub ticks in tens of microseconds: one decimal would show 0.0 ms.
    match p99_us {
        0..=9 => "p99 < 0.01 ms".to_string(),
        10..=999 => format!("p99 {:.2} ms", p99_us as f32 / 1000.0),
        _ => format!("p99 {:.1} ms", p99_us as f32 / 1000.0),
    }
}

pub fn live_session_name(id: &ob_net_proto::admin::SessionId, name: &str) -> String {
    use ob_net_proto::admin::SessionId as S;
    match id {
        S::Room(n) => format!("{} {n}", t(LIVE_ROOM)),
        S::Game(n) if name.is_empty() => format!("{} {n}", t(LIVE_GAME)),
        S::Game(n) => format!("{} {n} \"{name}\"", t(LIVE_GAME)),
        S::World(n) => format!("{} {n}", t(WORLD_2)),
        S::Hub => t(LIVE_SERVER_LOBBY).to_string(),
    }
}

/// "6/8 · Racing · Sprint · track 3 · 4 min"
pub fn live_session_value(players: u16, capacity: u16, state: usize, mode: Option<u8>, track: Option<u32>, age_s: u32) -> String {
    let mut v = vec![format!("{players}/{capacity}"), t(LIVE_STATES[state.min(4)]).to_string()];
    if let Some(m) = mode {
        v.push(t(LIVE_RACE_MODES[usize::from(m).min(5)]).to_string());
    }
    if let Some(k) = track {
        v.push(format!("track {k}"));
    }
    v.push(live_age(age_s));
    v.join(" · ")
}

/// "4 min", "2 h", "35 s".
pub fn live_age(secs: u32) -> String {
    match secs {
        s if s >= 7200 => format!("{} h", s / 3600),
        s if s >= 120 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

/// "14:03 UTC", with the day ("12-20 14:03 UTC") when it is not today's (`now_ms`).
pub fn live_clock(ms: u64, now_ms: u64) -> String {
    let full = ob_admin::target::time_words(ms);
    // "2026-12-20 14:03:11 UTC"
    let (day, clock) = (full.get(5..10).unwrap_or(""), full.get(11..16).unwrap_or(""));
    if ob_admin::target::time_words(now_ms).get(..10) == full.get(..10) { format!("{clock} UTC") } else { format!("{day} {clock} UTC") }
}

/// The first part of an action's row: "ban 7 days", "kick", "undo".
pub fn live_act(act: &str, for_secs: Option<u32>) -> String {
    match for_secs {
        Some(s) => format!("{act} {}", ob_admin::target::span_words(u64::from(s))),
        None => act.to_string(),
    }
}

pub fn live_action_value(who: &str, why: Option<(&str, &str)>, by: &str, undone: bool) -> String {
    let mut v = vec![];
    if !who.is_empty() {
        v.push(who.to_string());
    }
    if let Some((cat, text)) = why {
        v.push(format!("{cat}: {text}"));
    }
    v.push(format!("by {by}"));
    if undone {
        v.push(t(UNDONE).to_lowercase());
    }
    v.join(" · ")
}

pub fn live_connected_named(name: &str) -> String {
    format!("{}: {name}", t(LIVE_CONNECTED_TO))
}

pub fn live_saved_at(path: &str) -> String {
    format!("{} {path}", t(LIVE_SAVED_AT))
}

/// "Saved: Lakeside lobby. It is in Your servers: Connect opens it."
pub fn live_saved_server(name: &str) -> String {
    format!("{}: {name}. {}", t(ROW_SAVED), t(LIVE_SAVED_NEXT))
}

pub fn live_removed(name: &str) -> String {
    format!("{}: {name}", t(LIVE_REMOVED))
}

pub fn live_remove_again(name: &str) -> String {
    format!("{} {name}", t(LIVE_REMOVE_AGAIN))
}

pub fn live_not_saved(why: &str) -> String {
    format!("{}: {why}", t(LIVE_NOT_SAVED))
}

pub fn live_ssh_problem(dest: &str, why: &str) -> String {
    format!("ssh destination '{dest}': {why}")
}

/// Puts the words of `language` (the game's, `qol::setup::language_in_use`) in force from the mounted mod packs'
/// `text/<language>/words.toml` (docs/modding/translations.md); every word the table lacks stays English.
pub fn install_language(language: &str) {
    ob_look::words::set_table(ob_assets::words_table::load(language, &ob_assets::mod_packs::roots()));
}

/// The Bench workspace (docs/modding/studio.md, "Bench"): a car on a turntable, its launch test, the dyno and a
/// second car beside it.
pub const BENCH: &str = "Bench";
pub const TEST_A_CAR_SPIN_IT_LAUNCH: &str = "Test a car: turn it, launch it, run its dyno, set it beside another";
pub const BENCH_TURNTABLE: &str = "Turntable";
pub const BENCH_LAUNCH: &str = "Launch test";
pub const BENCH_DYNO: &str = "Dyno";
pub const BENCH_COMPARE: &str = "Compare";
pub const BENCH_RUN_COMPARE: &str = "Run compare";
pub const BENCH_FIND_VIEW: &str = "Find the broken mod";
pub const BENCH_VIEWS: [&str; 6] = [BENCH_TURNTABLE, BENCH_LAUNCH, BENCH_DYNO, BENCH_COMPARE, BENCH_RUN_COMPARE, BENCH_FIND_VIEW];
pub const BENCH_VIEW: &str = "View";
pub const BENCH_CAR: &str = "Car";
pub const BENCH_TURN: &str = "Turn";
pub const BENCH_TURNING: &str = "Turning";
pub const BENCH_HELD_STILL: &str = "Held still";
pub const BENCH_RUN: &str = "Run the launch test";
pub const BENCH_RUN_AGAIN: &str = "Run it again";
pub const BENCH_EDIT_VALUES: &str = "Edit the values";
pub const BENCH_COMPARE_WITH: &str = "Compare with";
pub const BENCH_ITS_ORIGINAL: &str = "Its original";
pub const BENCH_ORIGINAL: &str = "Original";
pub const BENCH_MOD: &str = "Mod";
pub const BENCH_THE_MODS: &str = "the mod's";
pub const BENCH_THE_ORIGINALS: &str = "the original's";
pub const BENCH_NO_MOD: &str = "No mod open: the bench shows the game's own cars";
pub const BENCH_NEEDS_GAME: &str = "The game folder is not known: choose it once in the launcher to test a car.";
pub const BENCH_NO_CARS: &str = "The game has no car records to show.";
pub const BENCH_FOLLOW_HINT: &str = "← → change View, Car and the rows below; Enter runs or opens; Esc goes back.";
pub const BENCH_RUN_KEY_HELP: &str = "Run the launch test again";
pub const BENCH_SPIN_KEY_HELP: &str = "Turn the car or hold it still";
pub const BENCH_FIGURES_ARE_THE_GAME_S: &str = "The figures are the garage's: the game's own standing start, 1/60 s steps from a standstill.";
pub const BENCH_HELD: &str = "Held at the game's own range (Beyond the original's limits is off):";
pub const BENCH_LAUNCH_ORIGINAL: &str = "Original";
pub const BENCH_LAUNCH_MOD: &str = "Mod";
pub const BENCH_SHIFT: &str = "Shift";
pub const BENCH_WHAT_CHANGED: &str = "What changed in play";
pub const BENCH_NOTHING_CHANGED: &str = "Nothing a driver would feel: the two cars give the same figures.";
pub const BENCH_OTHER_VALUES: &str = "Other values that differ";
pub const BENCH_A: &str = "A";
pub const BENCH_B: &str = "B";
pub const BENCH_BETTER: &str = "better";
pub const BENCH_WORSE: &str = "worse";
pub const BENCH_UNDER_WAY: &str = "Running…";
pub const BENCH_PRESS_RUN: &str = "Press Enter on Run the launch test";

/// A Bench row's name by its id (`ob_studio::bench::Row::id`).
pub fn bench_row(id: &str) -> &'static str {
    match id {
        "zero_60" => "0-60 mph",
        "zero_100" => "0-100 mph",
        "quarter" => "Quarter mile",
        "quarter_mph" => "Quarter-mile speed",
        "top_mph" => "Top speed",
        "peak_hp" => "Peak power",
        "peak_nm" => "Peak torque",
        "mass_kg" => "Weight",
        "redline" => "Redline",
        "gears" => "Gears",
        "first_shift_mph" => "First shift at",
        "class" => "Performance class",
        "run_time" => "Time",
        "best_lap" => "Best lap",
        "run_top_mph" => "Top speed",
        "avg_mph" => "Average speed",
        "distance_m" => "Distance",
        "crashes" => "Crashes",
        "apart_max" => "Line apart, most",
        "apart_mean" => "Line apart, on average",
        "sector" => "Sector",
        _ => "",
    }
}

/// A Bench row's unit.
pub fn bench_unit(id: &str) -> &'static str {
    match id {
        "zero_60" | "zero_100" | "quarter" => "s",
        "quarter_mph" | "top_mph" | "first_shift_mph" | "run_top_mph" | "avg_mph" => "mph",
        "run_time" | "best_lap" | "sector" => "s",
        "distance_m" | "apart_max" | "apart_mean" => "m",
        "peak_hp" => "hp",
        "peak_nm" => "N m",
        "mass_kg" => "kg",
        "redline" => "rpm",
        _ => "",
    }
}

/// The strip's sentence for a row that changed in play: B read against A.
pub fn bench_play(id: &str, a: f64, b: f64, decimals: usize) -> String {
    let d = b - a;
    let more = d > 0.0;
    let shown = |v: f64| format!("{v:.decimals$}");
    let by = format!("{:.decimals$}", d.abs());
    let unit = bench_unit(id);
    let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    let was = format!("{} → {}", shown(a), shown(b));
    match id {
        "zero_60" | "zero_100" | "quarter" => {
            format!("{}: {by} s {} ({was} s)", bench_row(id), if more { "slower" } else { "quicker" })
        }
        "top_mph" | "quarter_mph" => format!("{}: {by} mph {} ({was} mph)", bench_row(id), if more { "faster" } else { "slower" }),
        "peak_hp" | "peak_nm" => format!("{}: {by}{unit} {} ({was}{unit})", bench_row(id), if more { "more" } else { "less" }),
        "mass_kg" => format!("{}: {by} kg {} ({was} kg)", bench_row(id), if more { "heavier" } else { "lighter" }),
        "class" => format!("{}: class {} → {}", bench_row(id), a as i32, b as i32),
        "run_time" | "best_lap" => {
            format!("{}: {by} s {} ({was} s)", bench_row(id), if more { "slower" } else { "quicker" })
        }
        "run_top_mph" | "avg_mph" => {
            format!("{}: {by} mph {} ({was} mph)", bench_row(id), if more { "faster" } else { "slower" })
        }
        "crashes" => format!("{}: {} → {}", bench_row(id), a as i32, b as i32),
        "apart_max" | "apart_mean" => format!("{}: B's line runs {shown_b} m from A's", bench_row(id), shown_b = shown(b)),
        _ => format!("{}: the first gear lasts {by}{unit} {} ({was}{unit})", bench_row(id), if more { "longer" } else { "shorter" }),
    }
}

/// The page's sub-line: the car and whose figures.
pub fn bench_sub(car: &str, with: Option<&str>) -> String {
    match with {
        Some(w) => format!("{car} and {w}"),
        None => car.to_string(),
    }
}
pub const BENCH_CHANGE: &str = "Change";
pub const BENCH_ZOOM: &str = "Zoom";
pub const BENCH_DIMENSIONS: &str = "Show dimensions";
pub const BENCH_ON: &str = "on";
pub const BENCH_OFF: &str = "off";
pub const BENCH_MOUSE_HINT: &str = "Drag to turn and raise the car, scroll to zoom";

// Run compare and Find the broken mod (the Bench's other two views).
pub const BENCH_RUN_A: &str = "Run A";
pub const BENCH_RUN_B: &str = "Run B";
pub const BENCH_PROVE: &str = "Check at every frame rate";
pub const BENCH_PROVE_STOP: &str = "Stop the check";
pub const BENCH_NO_RUNS: &str = "No runs yet: record one in Runs, or put run files in the mod's runs folder.";
pub const BENCH_ONE_RUN: &str = "One run is saved: record a second to compare it with.";
pub const BENCH_RUNS_NEED_MOD: &str = "Runs belong to a mod: open one to compare its runs.";
pub const BENCH_CANNOT_COMPARE: &str = "A run has no car to look at.";
pub const BENCH_SPEED: &str = "Speed";
pub const BENCH_LINE: &str = "Line driven";
pub const BENCH_SECTORS: &str = "Sectors";
pub const BENCH_SECTOR: &str = "Sector";
pub const BENCH_RUNS_NOTHING: &str = "Nothing a driver would feel: the two runs give the same figures.";
pub const BENCH_RATE_NOT_CHECKED: &str = "Frame rates: not checked yet. The check replays both runs at 30, 60, 120 and 200 frames a second.";
pub const BENCH_RATE_NEEDS: &str = "The check needs the game, the mod's map and runs that carry their inputs.";
pub const BENCH_PROBLEM: &str = "Problem";
pub const BENCH_PROBLEM_CHECK: &str = "A check fails";
pub const BENCH_PROBLEM_CRASH: &str = "The test game crashes";
pub const BENCH_PROBLEM_DIFFERS: &str = "A run differs";
pub const BENCH_PROBLEMS: [&str; 3] = [BENCH_PROBLEM_CHECK, BENCH_PROBLEM_CRASH, BENCH_PROBLEM_DIFFERS];
pub const BENCH_PROBLEM_HELP: [&str; 3] = [
    "A mod that is on is refused by the stack's checks: the engine range, the base set, dependencies, conflicts and residual data.",
    "The test game, started headless on the stack, stops without finishing the run.",
    "The run played again on the stack is not the run that was recorded.",
];
pub const BENCH_FIND_RUN: &str = "With run";
pub const BENCH_FIND: &str = "Find the broken mod";
pub const BENCH_FIND_STOP: &str = "Cancel the search";
pub const BENCH_FIND_NO_MODS: &str = "No mod pack is switched on: there is nothing to search.";
pub const BENCH_FIND_SAFE: &str = "The search works on a temporary stack of its own; your mods and their order are never changed.";
pub const BENCH_FIND_NEEDS_RUN: &str = "This problem needs a run to play: record one in Runs first.";
pub const BENCH_FIND_NEEDS_GAME: &str = "This problem needs the game and the open mod's map.";
pub const BENCH_FIND_IDLE: &str = "Press Enter on Find the broken mod to start. Each trial switches half of the mods off and tests what is left.";
pub const BENCH_FIND_YOUR_MODS: &str = "Your mods, weakest first";
pub const BENCH_FIND_CANCELLED: &str = "The search was cancelled. Nothing was changed.";
pub const BENCH_FIND_DONE_ONE: &str = "The broken mod";
pub const BENCH_FIND_DONE_MANY: &str = "These mods cause it together";
pub const BENCH_FIND_FINE: &str = "fine";
pub const BENCH_FIND_SHOWS: &str = "shows the problem";
pub const BENCH_FIND_NOT_MODS: &str = "The problem does not come from your mods";
pub const BENCH_FIND_FAILED: &str = "The search stopped";

/// "Trial 3 of about 8" while the search runs.
pub fn bench_trial(n: usize, of: usize) -> String {
    format!("Trial {n} of about {of}")
}

/// A trial's line: the mods that were on and what was found.
pub fn bench_step(n: usize, on: &[String], bad: bool) -> String {
    let list = if on.is_empty() { "no mod".to_string() } else { on.join(" ") };
    format!("{n}. With {list} on: {}", if bad { BENCH_FIND_SHOWS } else { BENCH_FIND_FINE })
}

/// The check's state line under way: "Replaying at 60 fps (2 of 4)".
pub fn bench_rate_going(fps: u32, k: usize, of: usize) -> String {
    format!("Replaying both runs at {fps} fps ({k} of {of})")
}

/// The check's verdict.
pub fn bench_rate_done(p: &ob_studio::bench_runs::Proof) -> String {
    use ob_studio::bench_runs::Proof;
    match p {
        Proof::Identical { rates } => format!(
            "Frame rates: the comparison is identical at {} fps",
            rates.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
        ),
        Proof::Differs { fps, what } => format!("Frame rates: at {fps} fps the comparison differs: {what}"),
        Proof::Cannot(why) => format!("Frame rates: not checked: {why}"),
    }
}

/// Where the two runs part.
pub fn bench_parting(time: Option<f32>, tick: u64) -> String {
    match time {
        Some(t) => format!("The runs part at {t:.2} s (tick {tick})"),
        None => format!("The runs part at tick {tick}"),
    }
}

/// A sector's line in the strip.
pub fn bench_sector_play(n: usize, a: f32, b: f32) -> String {
    let d = b - a;
    format!("Sector {n}: {:.2} s {} ({a:.2} → {b:.2} s)", d.abs(), if d > 0.0 { "slower" } else { "quicker" })
}

// --- Live, part B: the Players, Cases and Audit tabs and the action panel ------------------------------------------
pub const LIVE_CAT_CHEATING: &str = "Cheating";
pub const LIVE_CAT_ABUSE: &str = "Abuse";
pub const LIVE_CAT_GRIEFING: &str = "Griefing";
pub const LIVE_CAT_SPAM: &str = "Spam";
pub const LIVE_CAT_OTHER: &str = "Other";
pub const LIVE_SCOPE_SERVER: &str = "Server";
pub const LIVE_SCOPE_CHAT: &str = "Chat";
pub const LIVE_SCOPE_RANKINGS: &str = "Rankings";
pub const LIVE_KICK: &str = "Kick";
pub const LIVE_MUTE: &str = "Mute";
pub const LIVE_UNMUTE: &str = "Unmute";
pub const LIVE_BAN: &str = "Ban";
pub const LIVE_CASE: &str = "Case";
pub const LIVE_WHY: &str = "Why";
pub const LIVE_REASON: &str = "Reason";
pub const LIVE_FOR: &str = "For";
pub const LIVE_WHERE: &str = "Where";
pub const LIVE_PERMANENT: &str = "Permanent";
pub const LIVE_REASON_HINT: &str = "Say why, in a few words";
pub const LIVE_REASON_NEEDED: &str = "A reason is needed: at least 3 letters.";
pub const LIVE_REASON_TOO_LONG: &str = "The reason is too long: 200 letters at most.";
pub const LIVE_REASON_BAD_TEXT: &str = "The reason holds a character the log does not take.";
pub const LIVE_SENDING: &str = "Sending to the server…";
pub const LIVE_WAITING_DISK: &str = "Waiting for the server: it answers when the action is in its audit log on disk";
pub const LIVE_KEY_PIN_HINT: &str = "The admin pin line of ob-server --check-config";
pub const LIVE_NOTE: &str = "Case note";
pub const LIVE_NOTE_HINT: &str = "A line for the other moderators";
pub const LIVE_ADD_NOTE: &str = "Add note";
pub const LIVE_CLOSE_CASE: &str = "Close case";
pub const LIVE_CASE_CLOSED_NOTE: &str = "Closed by a moderator";
pub const LIVE_NOTE_NEEDED: &str = "Type the note first.";
pub const LIVE_FIND_HINT: &str = "Name or fingerprint";
pub const LIVE_FIND_AUDIT_HINT: &str = "Player, moderator or action";
pub const LIVE_NO_PLAYERS: &str = "Nobody is on the server right now.";
pub const LIVE_NO_MATCH: &str = "Nobody matches that.";
pub const LIVE_NO_CASES: &str = "No case is open. A case starts with the first report on a player or the first action on them.";
pub const LIVE_NO_MATCH_CASES: &str = "No case matches that.";
pub const LIVE_NO_LINES: &str = "No line matches that.";
pub const LIVE_COL_DOING: &str = "Doing";
pub const LIVE_COL_PING: &str = "Ping";
pub const LIVE_COL_FLAGS: &str = "Flags";
pub const LIVE_JUST_DONE: &str = "Just done";
pub const LIVE_CASE_CLOSED: &str = "Closed";
pub const LIVE_CASE_REPORTS: &str = "Reports on this player";
pub const LIVE_CASE_HISTORY: &str = "What was done";
pub const LIVE_CASE_LOADING: &str = "Reading the case…";
pub const LIVE_CASE_NO_REPORTS: &str = "No chat report is kept on this player.";
pub const LIVE_CASE_NO_HISTORY: &str = "Nothing was done about this player yet.";
pub const LIVE_CASE_FOLD: &str = "Enter opens the case; Enter again folds it.";
pub const LIVE_CASE_NEEDS_KEY: &str = "That player has no key, so there is no case.";
pub const LIVE_CASE_NONE_YET: &str = "No case exists for this player yet: take an action and it opens one.";
pub const LIVE_AUDIT_CHAIN: &str = "Audit chain";
pub const LIVE_AUDIT_NOT_CHECKED: &str = "Not checked yet";
pub const LIVE_AUDIT_CHECK: &str = "Check the chain";
pub const LIVE_AUDIT_CHECKING: &str = "Checking the audit chain…";
pub const LIVE_AUDIT_OWNER_ONLY: &str = "Only the server's owner runs the check; this is its last result.";
pub const LIVE_NO_REQUESTS: &str = "A recorded set of answers takes no actions: connect to a server first.";
pub const LIVE_NOT_ALLOWED_WATCH: &str = "Your role here is watch: you can look, not act.";
pub const LIVE_UNDO_REASON: &str = "Undone by the operator inside the undo window";
pub const LIVE_UNDONE_NOTE: &str = "Undone.";
pub const LIVE_KEY_MADE: &str = "Operator key made";
pub const LIVE_KEY_PASTE: &str = "Its line for the server's admin keys file is on the clipboard. Give it to the server's owner:";
pub const LIVE_KEY_PIN_NEXT: &str = "Then add the server with its address and its pin (the admin pin line of ob-server --check-config, from the owner).";
pub const LIVE_KEY_NOT_MADE: &str = "The key could not be made";
pub const LIVE_KEY_NOTE: &str = "Studio";
pub const LIVE_TYPE_ADDRESS: &str = "Type the server's address, like lobby.example (the port is optional: 27020 when left out).";
pub const LIVE_TYPE_KEY_FILE: &str = "Type the operator key's file, or make a key first.";

/// "Ban Racer (0123-4567-89ab-cdef)", the panel's title.
pub fn live_panel_title(kind: &str, who: &str) -> String {
    format!("{kind} {who}")
}

/// "Takes effect now; you can undo it for 10 minutes."
/// `more`: what the action does, when its name does not say it.
pub fn live_panel_effect(undo_secs: u32, more: Option<&str>) -> String {
    let more = more.map(|m| format!("{m} ")).unwrap_or_default();
    format!("{more}Takes effect now; you can undo it for {}.", live_minutes(undo_secs))
}

/// "10 minutes", "1 minute", "30 seconds".
pub fn live_minutes(secs: u32) -> String {
    match secs {
        s if s >= 120 => format!("{} minutes", s / 60),
        s if s >= 60 => "1 minute".into(),
        s => format!("{s} seconds"),
    }
}

/// The focused player left: "Racer has left the server."
pub fn live_left(name: &str) -> String {
    t(LIVE_LEFT).replace("NAME", if name.is_empty() { t(LIVE_THE_PLAYER) } else { name })
}

/// A panel that needs its player here, after they left.
pub fn live_left_nothing(name: &str) -> String {
    format!("{} {}", live_left(name), t(LIVE_LEFT_NOTHING))
}

/// A panel on a player's key, after they left.
pub fn live_left_key(name: &str) -> String {
    format!("{} {}", live_left(name), t(LIVE_LEFT_KEY))
}

/// No socket on this machine, or more than one: "No server's … Add a server… takes a path."
pub fn live_no_socket(why: &str) -> String {
    format!("{why} {}", t(LIVE_NAME_A_SOCKET))
}

/// "What you see is from 14:02:11 UTC."
pub fn live_old(unix_ms: u64) -> String {
    let full = ob_admin::target::time_words(unix_ms);
    format!("{} {}.", t(LIVE_OLD_FROM), full.get(11..).unwrap_or(&full))
}

/// "The server has not answered for 8 s."
pub fn live_silent(secs: u64) -> String {
    format!("{} {secs} s.", t(LIVE_SILENT))
}

/// A duration chip: "10 min", "1 h", "1 day", "7 days".
pub fn live_dur_chip(secs: u32) -> String {
    match secs {
        s if s >= 2 * 86_400 && s % 86_400 == 0 => format!("{} days", s / 86_400),
        86_400 => "1 day".into(),
        s if s >= 3600 && s % 3600 == 0 => format!("{} h", s / 3600),
        s if s >= 60 && s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

/// What a done action says: "Banned for 7 days", "Kicked", "Muted for 1 h", "Unmuted".
pub fn live_result(act: &str, for_secs: Option<u32>) -> String {
    match (act, for_secs) {
        ("kick", _) => "Kicked".into(),
        ("mute", Some(s)) => format!("Muted for {}", live_dur_chip(s)),
        ("mute", None) => "Muted".into(),
        ("unmute", _) => "Unmuted".into(),
        ("ban", Some(s)) => format!("Banned for {}", live_dur_chip(s)),
        ("ban", None) => "Banned for good".into(),
        ("unban", _) => "Unbanned".into(),
        ("undo", _) => "Undone".into(),
        (a, _) => a.to_string(),
    }
}

/// The note after an action went through: "Banned Racer. 1 connection removed."
pub fn live_done_note(result: &str, who: &str, affected: u16) -> String {
    match affected {
        0 => format!("{result}: {who}."),
        1 => format!("{result}: {who}. 1 connection removed."),
        n => format!("{result}: {who}. {n} connections removed."),
    }
}

/// The status bar's "last step to undo": "Undo: Banned for 7 days, Racer (9:58)".
pub fn live_status_undo(result: &str, who: &str, ms: u64) -> String {
    let s = ms.div_ceil(1000);
    format!("Undo: {result}, {who} ({}:{:02})", s / 60, s % 60)
}

/// A case row's value: "0123-4567-89ab-cdef · 3 reports · 2 actions · 14:02".
pub fn live_case_value(fp: &str, reports: u16, actions: u16, clock: &str) -> String {
    format!(
        "{fp} · {reports} {} · {actions} {} · {clock}",
        if reports == 1 { "report" } else { "reports" },
        if actions == 1 { "action" } else { "actions" }
    )
}

/// One kept chat line of a report: "14:00  (12 s before) text".
pub fn live_report_line(clock: &str, secs_before: u32, text: &str) -> String {
    format!("{clock} · {secs_before} s before the report: {text}")
}

/// The audit chain's row: "Checked to #41, 14:09".
pub fn live_chain_ok(to: u64, clock: &str) -> String {
    format!("Checked to #{to}, {clock}")
}

/// The red line: "Broken at #17: that line does not follow the one before it."
pub fn live_chain_broken(at: u64, checked_to: u64) -> String {
    format!("Broken at #{at}: that line does not follow the one before it (checked to #{checked_to}).")
}

/// A players tab's tab chip when the Find field sits beside the tabs: "Find: rac".
pub fn live_find_chip(text: &str) -> String {
    if text.is_empty() { format!("{}…", FIND) } else { format!("{FIND}: {text}") }
}

/// "3 flags", "no flags".
pub fn live_flags(n: u16, strikes: u16) -> String {
    if strikes > 0 { format!("{n}+{strikes}") } else { n.to_string() }
}

/// "48 ms".
pub fn live_ping(ms: u16) -> String {
    format!("{ms} ms")
}

/// "Operator key made: /home/x/.config/overbright/operator-keys/studio.key"
pub fn live_key_made_at(path: &str) -> String {
    format!("{LIVE_KEY_MADE}: {path}")
}

pub fn live_key_not_made(why: &str) -> String {
    format!("{LIVE_KEY_NOT_MADE}: {why}")
}
pub const LIVE_DO_FREEROAM: &str = "Free roam";
pub const LIVE_DO_PAUSED: &str = "Paused";
pub const LIVE_DO_CAREER: &str = "Career race";
pub const LIVE_DO_SHOP: &str = "In a shop";
pub const LIVE_DO_SCENE: &str = "In a scene";
pub const LIVE_DO_MENUS: &str = "In menus";
pub const LIVE_NOTE_ADDED: &str = "Note added";
pub const LIVE_STOPPED_AGAIN: &str = "Connect in Servers tries again.";
pub const LIVE_WAITING_OUT: &str = "This counts for every key at your address. Nothing is sent until then; Studio connects again by itself in";
pub const LIVE_PICK_WHY: &str = "Pick why first.";
pub const LIVE_NAME_A_SOCKET: &str = "Add a server… takes the path of any socket.";
pub const LIVE_NOT_REACHED: &str = "The server was not reached:";
pub const LIVE_LINK_DOWN: &str = "The link is down:";
pub const LIVE_OLD_NO_ACTIONS: &str = "No action can be sent until the server answers again.";
pub const LIVE_OLD_FROM: &str = "What you see is from";
pub const LIVE_SILENT: &str = "The server has not answered for";
pub const LIVE_KICK_BARS: &str = "Removes them and keeps their key out for 10 minutes.";
pub const LIVE_KICK_NO_KEY: &str = "Removes them; without a key they can join again at once.";
pub const LIVE_SAVED_NEXT: &str = "It is in Your servers: Connect opens it.";
pub const LIVE_THE_PLAYER: &str = "That player";
/// NAME: the player's.
pub const LIVE_LEFT: &str = "NAME has left the server.";
pub const LIVE_LEFT_NOTHING: &str = "There is nobody to act on: Cancel closes this.";
pub const LIVE_LEFT_KEY: &str = "Apply still counts for their key.";
pub const LIVE_CASE_CLOSED_DONE: &str = "Case closed";

/// What a player is doing.
pub fn live_activity(a: ob_net_proto::Activity) -> &'static str {
    use ob_net_proto::Activity as A;
    t(match a {
        A::FreeRoam => LIVE_DO_FREEROAM,
        A::Racing => LIVE_STATE_RACING,
        A::Paused => LIVE_DO_PAUSED,
        A::CareerRace => LIVE_DO_CAREER,
        A::Shop => LIVE_DO_SHOP,
        A::Scene => LIVE_DO_SCENE,
        A::Menus => LIVE_DO_MENUS,
    })
}

/// "no key": a player without a proven key.
pub fn live_no_key() -> &'static str {
    t("no key")
}
