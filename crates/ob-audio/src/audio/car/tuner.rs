//! The car sound records a "Car Sound Tuner" install sets (docs/modding/sound-packs.md).
//!
//! SPEED2.EXE keeps its car sound records in the executable: the car-type switch 0x459240 (car type → mapping row),
//! the mapping rows 0x7F2230 (per engine level: engine record, shift pattern, turbo record), the engine records
//! 0x7F0DE0 (EE / SPU bank names, sound id, accel GIN, decel record, launch record, rpm range, mix), the decel
//! records 0x7F1AA8, the shift patterns 0x7F2860, the sweeteners 0x7F3040, the launches 0x7F3248 and the turbos
//! 0x7F3338. The community's NFSU2 Car Sound Tuner (an ASI plugin, `scripts/NFSU2CarSoundTuner.asi`) replaces those
//! arrays at start with 100-entry copies read from `scripts/CarSoundData/<table>/<nn>.ini` and the car-type switch
//! with `scripts/CarSoundData/CarTypeMapping/<CAR TYPE NAME>.ini`; engine sound packs (new GINs, new banks, new
//! engine records) are built on it. Overbright does not run the plugin, so it reads the same files the same way:
//!
//! * Opt-in: only with the setting `enh.car_sound_tuner` on (the launcher's Mods page, "Car Sound Tuner sounds"); off (the
//!   default) every lookup is the built-in table, exactly the executable's. On, it is used when
//!   `scripts/NFSU2CarSoundTuner.asi` and `scripts/CarSoundData` are in the game folder and
//!   `scripts/NFSU2CarSoundTunerSettings.ini` does not set `[Main] EnableCarSoundTuner` to anything but 1 (the
//!   plugin's own switch, default 1).
//! * Logged: one line per car type a CarTypeMapping file moves, one per key a file has that the plugin does not
//!   read (a typo, or a newer plugin's field: the built-in value stays), one per file that cannot be read.
//! * Every table has 100 entries; entry `i` starts as the built-in record `i % count` (the plugin's wrap-around
//!   copy), then the keys a file `<nn>.ini` has replace its fields (a missing key keeps the copy's value).
//! * The plugin also lifts the sound id limit 60 (0x47D9E8, 0x46137C, 0x4721BB, 0x47239E, 0x4851D7) and the
//!   sweetener limit 43 (0x45E6DA, 0x45F72C) to 99.

use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;

use ob_formats::exe_tables::records::{Rec80, Rec84, ShiftRec};

/// Entries per table (the plugin's `MAX_FILES`).
pub const MAX: usize = 100;

/// The folder (under the game folder) the plugin reads, next to itself.
const SCRIPTS: &str = "scripts";

/// One engine record (0x7F0DE0, 0x4C bytes).
#[derive(Clone, Copy, Debug)]
pub struct Engine {
    /// +0x00 / +0x04: the player's (EE) and the other cars' (SPU) bank, under `SOUND/ENGINE`.
    pub main_bank: &'static str,
    pub aux_bank: &'static str,
    /// +0x08: the sound id the banks' events take.
    pub car_id: i32,
    /// +0x18: the launch record.
    pub launch: usize,
    /// The rest (+0x0C, +0x10, +0x14, +0x1C …).
    pub rec: Rec80,
}

/// One shift pattern (0x7F2860, 0x60 bytes): the bank under `SOUND/SHIFTING`, the up- and down-shift volumes
/// (+4 / +0x3C) and the timing record.
#[derive(Clone, Copy, Debug)]
pub struct Shift {
    pub bank: &'static str,
    pub vol_up: i32,
    pub vol_down: i32,
    pub rec: ShiftRec,
}

/// One sweetener record (0x7F3040, 12 bytes): the bank under `SOUND/ENGINE`, the volumes at +4 and +8.
#[derive(Clone, Copy, Debug)]
pub struct Sweetener {
    pub bank: &'static str,
    pub vol4: i32,
    pub vol8: i32,
}

/// One turbo record (0x7F3338, 24 bytes): the bank under `SOUND/TURBO`, the spool whine's and the blow-offs'
/// volumes, the full spool and the spool lost per tick.
#[derive(Clone, Copy, Debug)]
pub struct Turbo {
    pub bank: &'static str,
    pub whine: i32,
    pub blow1: i32,
    pub blow23: i32,
    pub full: f32,
    pub decay: f32,
}

/// The tuner's tables, read once.
#[derive(Debug)]
pub struct Data {
    /// Per car type (the game's car type index): its mapping row when a CarTypeMapping file names one.
    pub types: Vec<Option<usize>>,
    /// Per mapping row and engine level: (engine record, shift pattern, turbo record).
    pub mapping: Vec<[[usize; 3]; 4]>,
    pub engines: Vec<Engine>,
    pub decels: Vec<Rec84>,
    pub shifts: Vec<Shift>,
    pub sweeteners: Vec<Sweetener>,
    pub launches: Vec<(f32, i32, i32, i32, i32)>,
    pub turbos: Vec<Turbo>,
    /// The ini files read (the log line).
    pub files: usize,
}

#[cfg_attr(test, allow(dead_code))]
static DATA: RwLock<Option<&'static Data>> = RwLock::new(None);

#[cfg(test)]
thread_local! {
    /// The tests' tables: per test thread, so a test that puts tuner data in use does not change the lookups of the
    /// tests running beside it.
    static TEST_DATA: std::cell::Cell<Option<&'static Data>> = const { std::cell::Cell::new(None) };
}

/// The tuner's tables when they are in use.
pub fn active() -> Option<&'static Data> {
    #[cfg(test)]
    {
        TEST_DATA.with(|d| d.get())
    }
    #[cfg(not(test))]
    {
        *DATA.read().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Puts `data` in use (None: the built-in tables). The tables live for the rest of the process (a start reads them
/// once; a few kB).
pub fn set(data: Option<Data>) {
    let d = data.map(|d| &*Box::leak(Box::new(d)));
    #[cfg(test)]
    {
        TEST_DATA.with(|t| t.set(d));
    }
    #[cfg(not(test))]
    {
        *DATA.write().unwrap_or_else(std::sync::PoisonError::into_inner) = d;
    }
}

/// The highest sound id the banks' events take (0x47D920's clamp; the plugin's 99).
pub fn id_max() -> i32 {
    if active().is_some() { MAX as i32 - 1 } else { 60 }
}

/// Reads the tuner's data from the game folder `root` when it is installed and on, and puts it in use; `car_types`
/// are the game's car type names by index (the CarTypeMapping files are named after them); `enabled` is the setting
/// `enh.car_sound_tuner`. Logs what it took.
pub fn install(root: &Path, car_types: &[&str], enabled: bool) {
    let data = if enabled { load(root, car_types) } else { None };
    if !enabled && plugin_present(root) {
        // A `fact`: in the default log whatever `RUST_LOG` filters, as the `music:` line.
        ob_core::log_file::fact(
            "car sounds: a Car Sound Tuner install is in the game folder; the 2004 car sounds are used (turn on \
             \"Car Sound Tuner sounds\" in the launcher's Mods page to use it)",
        );
    }
    if let Some(d) = &data {
        ob_core::log_file::fact(&format!(
            "car sounds: Car Sound Tuner data from {SCRIPTS}/CarSoundData ({} files; {} car types mapped)",
            d.files,
            d.types.iter().filter(|t| t.is_some()).count()
        ));
    }
    set(data);
}

fn plugin_present(root: &Path) -> bool {
    ob_core::game_fs::find_in(root, SCRIPTS, "NFSU2CarSoundTuner.asi").is_some()
}

/// The tuner's data in `root`, None when it is not installed or switched off in its settings.
pub fn load(root: &Path, car_types: &[&str]) -> Option<Data> {
    if !plugin_present(root) {
        return None;
    }
    let folder = format!("{SCRIPTS}/CarSoundData");
    if !ob_core::game_fs::is_dir(root, &folder) {
        log::warn!(
            "car sounds: {SCRIPTS}/NFSU2CarSoundTuner.asi is installed but {folder} is missing; built-in car sounds"
        );
        return None;
    }
    let settings = ob_core::game_fs::find_in(root, SCRIPTS, "NFSU2CarSoundTunerSettings.ini")
        .and_then(|p| ob_core::game_fs::read_file(&p).ok())
        .map(|b| Ini::parse(&b));
    if settings.as_ref().is_some_and(|s| s.int("Main", "EnableCarSoundTuner", 1) != 1) {
        ob_core::log_file::fact("car sounds: Car Sound Tuner installed but switched off in its settings; built-in car sounds");
        return None;
    }
    Some(read_tables(root, car_types))
}

/// The tables the tuner's files under `<root>/scripts/CarSoundData` make, read the way the plugin reads them (a
/// folder that is not an install works too: no plugin or settings file is needed, a file that is not there leaves
/// the built-in record). Studio's sound importer reads a pack's folder through it.
pub fn read_tables(root: &Path, car_types: &[&str]) -> Data {
    let folder = format!("{SCRIPTS}/CarSoundData");
    let mut files = 0;
    let mut read = |table: &str, name: &str| -> Option<Ini> {
        let dir = format!("{folder}/{table}");
        let p = ob_core::game_fs::find_in(root, &dir, name)?;
        match ob_core::game_fs::read_file(&p) {
            Ok(b) => {
                files += 1;
                let ini = Ini::parse(&b);
                for (section, key) in ini.unknown(table) {
                    log::warn!("car sounds: {dir}/{name}: [{section}] {key} is not a Car Sound Tuner field; left out");
                }
                Some(ini)
            }
            Err(e) => {
                log::warn!("car sounds: {dir}/{name} cannot be read ({e}); its built-in record is used");
                None
            }
        }
    };
    let mut d = builtin();
    d.types = vec![None; car_types.len()];
    for (i, name) in car_types.iter().enumerate() {
        if let Some(ini) = read("CarTypeMapping", &format!("{name}.ini")) {
            d.types[i] = ini.get("CarTypeMapping", "CarDataMapping").map(|v| int(v).clamp(0, MAX as i64 - 1) as usize);
            if let Some(row) = d.types[i] {
                log::info!("car sounds: {name} plays mapping row {row} (Car Sound Tuner)");
            }
        }
    }
    for i in 0..MAX {
        let n = format!("{i:02}.ini");
        if let Some(f) = read("CarDataMapping", &n) {
            for (l, s) in ["Stock", "Street", "Pro", "Extreme"].iter().enumerate() {
                for (k, key) in ["EngineData", "ShiftPattern", "TurboDataSet"].iter().enumerate() {
                    let v = &mut d.mapping[i][l][k];
                    *v = f.int(s, key, *v as i64).clamp(0, MAX as i64 - 1) as usize;
                }
            }
        }
        if let Some(f) = read("EngineData", &n) {
            let e = &mut d.engines[i];
            const S: &str = "EngineData";
            e.main_bank = f.string(S, "MainRAMBankName", e.main_bank);
            e.aux_bank = f.string(S, "AuxRAMBankName", e.aux_bank);
            e.car_id = f.int(S, "CarID", e.car_id as i64) as i32;
            e.rec.gin = f.string(S, "GinsuAccel", e.rec.gin);
            let dual = f.int(S, "Unk1", e.rec.hybrid as i64);
            e.rec.hybrid = f.int(S, "UseDualGinsu", dual) != 0;
            e.rec.decel = f.int(S, "GinsuDecelID", e.rec.decel as i64).clamp(0, MAX as i64 - 1) as usize;
            e.launch = f.int(S, "AccelFromIdleID", e.launch as i64).clamp(0, MAX as i64 - 1) as usize;
            let r = &mut e.rec;
            r.rpm_max = f.float(S, "MaxRPM", r.rpm_max);
            r.rpm_min = f.float(S, "MinRPM", r.rpm_min);
            r.vol_a = f.int(S, "AEMSVol", r.vol_a as i64) as i32;
            r.vol_b = f.int(S, "GinsuAccelVol", r.vol_b as i64) as i32;
            r.d0 = f.float(S, "AccelDeltaRPMThreshold", r.d0);
            r.a1 = f.float(S, "AEMSMixLRPM", r.a1);
            r.b1 = f.float(S, "GinsuMixLRPM", r.b1);
            r.a0 = f.float(S, "AEMSMixSRPM", r.a0);
            r.b0 = f.float(S, "GinsuMixSRPM", r.b0);
            r.fixed_a = f.float(S, "UnkFloat1", r.fixed_a);
            r.fixed_b = f.float(S, "UnkFloat2", r.fixed_b);
            r.cutoff = f.int(S, "Unk2", r.cutoff as i64) as i32;
        }
        if let Some(f) = read("DualGinsu", &n) {
            let r = &mut d.decels[i];
            const S: &str = "DualGinsu";
            r.gin = f.string(S, "GinsuDecelFileName", r.gin);
            r.vol_a = f.int(S, "AEMSDecelVol", r.vol_a as i64) as i32;
            r.vol_d = f.int(S, "GinsuDecelVol", r.vol_d as i64) as i32;
            r.rpm0 = f.int(S, "MinRPM", r.rpm0 as i64) as i32;
            r.rpm1 = f.int(S, "MaxRPM", r.rpm1 as i64) as i32;
            r.up = f.float(S, "FadeIn", r.up);
            r.down = f.float(S, "FadeOut", r.down);
            r.d0 = f.float(S, "DecelDeltaRPMThreshold", r.d0);
            r.a1 = f.float(S, "DecelAEMSMixLRPM", r.a1);
            r.b1 = f.float(S, "DecelGinsuMixLRPM", r.b1);
            r.a0 = f.float(S, "DecelAEMSMixSRPM", r.a0);
            r.b0 = f.float(S, "DecelGinsuMixSRPM", r.b0);
            // +0x20: every built-in record has 0 and the decel chain here does not read it (**open**).
            if f.int(S, "Unk0", 0) != 0 {
                log::warn!("car sounds: {folder}/DualGinsu/{n}: Unk0 is not used by Overbright; left out");
            }
        }
        if let Some(f) = read("ShiftPatterns", &n) {
            let s = &mut d.shifts[i];
            const S: &str = "ShiftPattern";
            s.bank = f.string(S, "BankName", s.bank);
            s.vol_up = f.int(S, "Unk1", s.vol_up as i64) as i32;
            s.vol_down = f.int(S, "Unk13", s.vol_down as i64) as i32;
            let r = &mut s.rec;
            r.up_delay = f.float(S, "UnkFloat1", r.up_delay);
            for (key, v) in [
                ("Unk2", &mut r.up_drop),
                ("Unk3", &mut r.up_drop_ms),
                ("Unk4", &mut r.up_add),
                ("Unk5", &mut r.up_add_ms),
                ("Unk6", &mut r.bump_ms),
                ("Unk7", &mut r.wob_vol),
                ("Unk8", &mut r.wob_vol_period),
                ("Unk9", &mut r.wob_vol_ms),
                ("Unk10", &mut r.wob_rpm),
                ("Unk11", &mut r.wob_rpm_period),
                ("Unk12", &mut r.wob_rpm_ms),
                ("Unk14", &mut r.down_drop),
                ("Unk15", &mut r.down_drop_ms),
                ("Unk16", &mut r.down_add),
                ("Unk17", &mut r.down_blip_ms),
                ("Unk18", &mut r.down_fall),
                ("Unk19", &mut r.down_fall_ms),
            ] {
                *v = f.int(S, key, *v as i64) as i32;
            }
            r.bump = f.float(S, "UnkFloat2", r.bump);
            r.down_delay = f.float(S, "UnkFloat3", r.down_delay);
            r.settle = f.float(S, "UnkFloat4", r.settle);
        }
        if let Some(f) = read("SweetnerDataSet", &n) {
            let s = &mut d.sweeteners[i];
            const S: &str = "Sweetner";
            s.bank = f.string(S, "SweetBank", s.bank);
            s.vol4 = f.int(S, "SputterVol", s.vol4 as i64) as i32;
            s.vol8 = f.int(S, "ShiftSweetsVol", s.vol8 as i64) as i32;
        }
        if let Some(f) = read("TurboDataSet", &n) {
            let t = &mut d.turbos[i];
            const S: &str = "Turbo";
            t.bank = f.string(S, "TurboBank", t.bank);
            let whine = f.int(S, "Unk1", t.whine as i64);
            t.whine = f.int(S, "TurboChargeVol", whine) as i32;
            let blow1 = f.int(S, "Unk2", t.blow1 as i64);
            t.blow1 = f.int(S, "LowBoostBovVol", blow1) as i32;
            let blow23 = f.int(S, "Unk3", t.blow23 as i64);
            t.blow23 = f.int(S, "HighBoostBovVol", blow23) as i32;
            t.full = f.float(S, "UnkFloat1", t.full);
            t.decay = f.float(S, "ChargeTime", t.decay);
        }
        if let Some(f) = read("AccelFromIdle", &n) {
            let l = &mut d.launches[i];
            const S: &str = "AccelTrans";
            l.0 = f.float(S, "UnkFloat1", l.0);
            l.1 = f.int(S, "Unk1", l.1 as i64) as i32;
            l.2 = f.int(S, "Unk2", l.2 as i64) as i32;
            l.3 = f.int(S, "Unk3", l.3 as i64) as i32;
            l.4 = f.int(S, "Unk4", l.4 as i64) as i32;
        }
    }
    d.files = files;
    d
}

/// The built-in records as the plugin copies them before reading its files: entry `i` is record `i % count`.
pub fn builtin() -> Data {
    use crate::audio::car::tables::{LEVELS, SHIFT_BANKS, SHIFTS, SWTN, TURBO_BANKS, TURBO_DECAY, TURBO_FULL, TURBOS};
    use crate::audio::engine_chain::{DECELS, ENGINES};
    use crate::audio::transients::{LAUNCH_INDEX, LAUNCHES, SHIFT_RECS};
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let rows = LEVELS.len();
    let engines: Vec<Engine> = (0..ENGINES.len())
        .map(|e| {
            let id = vanilla_id(e);
            Engine {
                main_bank: leak(format!("CAR_{id:02}_ENG_MB_EE.abk")),
                aux_bank: leak(format!("CAR_{id:02}_ENG_MB_SPU.abk")),
                car_id: id as i32,
                launch: LAUNCH_INDEX[e] as usize,
                rec: ENGINES[e],
            }
        })
        .collect();
    let shifts: Vec<Shift> = (0..SHIFT_RECS.len())
        .map(|k| Shift {
            bank: leak(format!("{}.abk", SHIFT_BANKS[k].0)),
            vol_up: SHIFT_BANKS[k].1,
            vol_down: SHIFT_BANKS[k].3,
            rec: SHIFT_RECS[k],
        })
        .collect();
    let sweeteners: Vec<Sweetener> = SWTN
        .iter()
        .map(|s| Sweetener { bank: leak(format!("SWTN_CAR_{:02}_MB.abk", s.0)), vol4: s.1, vol8: s.2 })
        .collect();
    let turbos: Vec<Turbo> = TURBO_BANKS
        .iter()
        .map(|t| Turbo {
            bank: leak(format!("{}.abk", t.0)),
            whine: t.1,
            blow1: t.2,
            blow23: t.3,
            full: TURBO_FULL,
            decay: TURBO_DECAY,
        })
        .collect();
    let wrap = |n: usize| (0..MAX).map(move |i| i % n);
    Data {
        types: Vec::new(),
        mapping: wrap(rows)
            .map(|r| std::array::from_fn(|l| [LEVELS[r][l] as usize, SHIFTS[r][l] as usize, TURBOS[r][l] as usize]))
            .collect(),
        engines: wrap(engines.len()).map(|i| engines[i]).collect(),
        decels: wrap(DECELS.len()).map(|i| DECELS[i]).collect(),
        shifts: wrap(shifts.len()).map(|i| shifts[i]).collect(),
        sweeteners: wrap(sweeteners.len()).map(|i| sweeteners[i]).collect(),
        launches: wrap(LAUNCHES.len()).map(|i| LAUNCHES[i]).collect(),
        turbos: wrap(turbos.len()).map(|i| turbos[i]).collect(),
        files: 0,
    }
}

/// The built-in engine record's sound id (+0x08): its own index, but 14 for 41 and 12 for 42.
pub fn vanilla_id(entry: usize) -> usize {
    match entry {
        41 => 14,
        42 => 12,
        e => e,
    }
}

/// An ini file read the way GetPrivateProfileString reads it: `[section]` and `key=value` lines, names without
/// regard to case, the first occurrence wins, a value's surrounding blanks dropped.
#[derive(Debug, Default)]
pub struct Ini {
    values: HashMap<(String, String), String>,
}

impl Ini {
    pub fn parse(bytes: &[u8]) -> Ini {
        let text = String::from_utf8_lossy(bytes);
        let mut values = HashMap::new();
        let mut section = String::new();
        for line in text.lines() {
            let line = line.trim_start_matches('\u{feff}').trim();
            if let Some(s) = line.strip_prefix('[') {
                section = s.split(']').next().unwrap_or_default().trim().to_ascii_lowercase();
            } else if line.starts_with(';') {
                continue;
            } else if let Some((k, v)) = line.split_once('=') {
                values.entry((section.clone(), k.trim().to_ascii_lowercase())).or_insert_with(|| v.trim().to_string());
            }
        }
        Ini { values }
    }

    /// The (section, key) pairs of the file that the plugin does not read for `table` (sorted).
    pub fn unknown(&self, table: &str) -> Vec<(String, String)> {
        let known: &[(&str, &[&str])] = match table {
            "CarTypeMapping" => &[("carTypeMapping", &["CarDataMapping"])],
            "CarDataMapping" => &[
                ("stock", &["EngineData", "ShiftPattern", "TurboDataSet"]),
                ("street", &["EngineData", "ShiftPattern", "TurboDataSet"]),
                ("pro", &["EngineData", "ShiftPattern", "TurboDataSet"]),
                ("extreme", &["EngineData", "ShiftPattern", "TurboDataSet"]),
            ],
            "EngineData" => &[(
                "EngineData",
                &[
                    "MainRAMBankName",
                    "AuxRAMBankName",
                    "CarID",
                    "GinsuAccel",
                    "UseDualGinsu",
                    "Unk1",
                    "GinsuDecelID",
                    "AccelFromIdleID",
                    "MaxRPM",
                    "MinRPM",
                    "AEMSVol",
                    "GinsuAccelVol",
                    "AccelDeltaRPMThreshold",
                    "AEMSMixLRPM",
                    "GinsuMixLRPM",
                    "AEMSMixSRPM",
                    "GinsuMixSRPM",
                    "UnkFloat1",
                    "UnkFloat2",
                    "Unk2",
                ],
            )],
            "DualGinsu" => &[(
                "DualGinsu",
                &[
                    "GinsuDecelFileName",
                    "AEMSDecelVol",
                    "GinsuDecelVol",
                    "MinRPM",
                    "MaxRPM",
                    "FadeIn",
                    "FadeOut",
                    "DecelDeltaRPMThreshold",
                    "Unk0",
                    "DecelAEMSMixLRPM",
                    "DecelGinsuMixLRPM",
                    "DecelAEMSMixSRPM",
                    "DecelGinsuMixSRPM",
                ],
            )],
            "ShiftPatterns" => &[(
                "ShiftPattern",
                &[
                    "BankName",
                    "Unk1",
                    "UnkFloat1",
                    "Unk2",
                    "Unk3",
                    "Unk4",
                    "Unk5",
                    "Unk6",
                    "UnkFloat2",
                    "Unk7",
                    "Unk8",
                    "Unk9",
                    "Unk10",
                    "Unk11",
                    "Unk12",
                    "Unk13",
                    "UnkFloat3",
                    "Unk14",
                    "Unk15",
                    "Unk16",
                    "Unk17",
                    "Unk18",
                    "Unk19",
                    "UnkFloat4",
                ],
            )],
            "SweetnerDataSet" => &[("Sweetner", &["SweetBank", "SputterVol", "ShiftSweetsVol"])],
            "TurboDataSet" => &[(
                "Turbo",
                &[
                    "TurboBank",
                    "TurboChargeVol",
                    "LowBoostBovVol",
                    "HighBoostBovVol",
                    "Unk1",
                    "Unk2",
                    "Unk3",
                    "UnkFloat1",
                    "ChargeTime",
                ],
            )],
            "AccelFromIdle" => &[("AccelTrans", &["UnkFloat1", "Unk1", "Unk2", "Unk3", "Unk4"])],
            _ => &[],
        };
        let mut v: Vec<(String, String)> = self
            .values
            .keys()
            .filter(|(s, k)| {
                !known
                    .iter()
                    .any(|(ks, keys)| ks.eq_ignore_ascii_case(s) && keys.iter().any(|x| x.eq_ignore_ascii_case(k)))
            })
            .cloned()
            .collect();
        v.sort();
        v
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.values.get(&(section.to_ascii_lowercase(), key.to_ascii_lowercase())).map(String::as_str)
    }

    /// GetPrivateProfileInt: the value's leading decimal number (0 when it has none), `default` when the key is not
    /// there.
    pub fn int(&self, section: &str, key: &str, default: i64) -> i64 {
        self.get(section, key).map_or(default, int)
    }

    /// The plugin's float: atof of the value (0 when it is not a number), `default` when the key is not there.
    pub fn float(&self, section: &str, key: &str, default: f32) -> f32 {
        self.get(section, key).map_or(default, float)
    }

    /// The value (a bank or GIN file name), `default` when the key is not there.
    pub fn string(&self, section: &str, key: &str, default: &'static str) -> &'static str {
        match self.get(section, key) {
            Some(v) => Box::leak(v.to_string().into_boxed_str()),
            None => default,
        }
    }
}

/// The leading decimal integer of `v` (atoi).
fn int(v: &str) -> i64 {
    let v = v.trim_start();
    let (neg, digits) = match v.as_bytes().first() {
        Some(b'-') => (true, &v[1..]),
        Some(b'+') => (false, &v[1..]),
        _ => (false, v),
    };
    let n = digits
        .bytes()
        .take_while(u8::is_ascii_digit)
        .fold(0i64, |n, d| n.saturating_mul(10).saturating_add((d - b'0') as i64));
    if neg { -n } else { n }
}

/// The leading decimal number of `v` (atof).
fn float(v: &str) -> f32 {
    let v = v.trim_start();
    let end = v
        .char_indices()
        .take_while(|&(i, c)| c.is_ascii_digit() || c == '.' || ((c == '-' || c == '+') && i == 0))
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    v[..end].parse().unwrap_or(0.0)
}

// The lookups the car sounds make: the tuner's record when it is in use, else the built-in one.

/// The mapping row of a car type: the tuner's CarTypeMapping file for its name, else the built-in switch.
pub fn sound_index(car_type: usize, builtin: usize) -> usize {
    active().and_then(|d| d.types.get(car_type).copied().flatten()).unwrap_or(builtin)
}

/// The (engine record, shift pattern, turbo record) of a mapping row at an engine level, when the tuner is in use.
pub fn mapping(row: usize, level: usize) -> Option<[usize; 3]> {
    active().map(|d| d.mapping[row.min(MAX - 1)][level.min(3)])
}

/// How many engine records there are.
pub fn engine_count() -> usize {
    active().map_or(crate::audio::engine_chain::ENGINES.len(), |d| d.engines.len())
}

/// The engine record `entry` (clamped into the table).
pub fn engine(entry: usize) -> &'static Engine {
    match active() {
        Some(d) => &d.engines[entry.min(MAX - 1)],
        None => {
            static BUILTIN: std::sync::OnceLock<Vec<Engine>> = std::sync::OnceLock::new();
            let b = BUILTIN.get_or_init(|| {
                let d = builtin();
                let n = crate::audio::engine_chain::ENGINES.len();
                d.engines[..n].to_vec()
            });
            &b[entry.min(b.len() - 1)]
        }
    }
}

/// The decel record `k`, when the tuner is in use.
pub fn decel(k: usize) -> Option<&'static Rec84> {
    active().map(|d| &d.decels[k.min(MAX - 1)])
}

/// The shift pattern `k`, when the tuner is in use.
pub fn shift(k: usize) -> Option<&'static Shift> {
    active().map(|d| &d.shifts[k.min(MAX - 1)])
}

/// The sweetener record of engine record `entry`, when the tuner is in use.
pub fn sweetener(entry: usize) -> Option<&'static Sweetener> {
    active().map(|d| &d.sweeteners[entry.min(MAX - 1)])
}

/// The launch record `k`, when the tuner is in use.
pub fn launch(k: usize) -> Option<(f32, i32, i32, i32, i32)> {
    active().map(|d| d.launches[k.min(MAX - 1)])
}

/// The turbo record `k`, when the tuner is in use.
pub fn turbo(k: usize) -> Option<&'static Turbo> {
    active().map(|d| &d.turbos[k.min(MAX - 1)])
}

#[cfg(test)]
mod tests;
