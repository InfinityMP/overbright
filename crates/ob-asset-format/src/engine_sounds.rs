//! Engine sounds in mod packs (docs/modding/asset-format/audio.md §3.3): engine recordings (`ob.engine-recording`,
//! one file per recording, `audio/engine/recordings/<name>.toml` next to its GIN) and the engine-sound assignment
//! (`ob.engine-assignment`, `audio/engine/assign.toml`): which recording a car type plays at which engine level.
//!
//! * [`gin_header`]: a GIN file's header and tables as the granular player reads them (`AUD.5`).
//! * [`parse_recording`] / [`render_recording`] / [`recording_from_gin`]: a recording file; its fields repeat the
//!   GIN's header and tables and are checked against them ([`check_payload`]).
//! * [`parse_assignment`] / [`render_assignment`]: the assignment file.
//! * [`load`]: the packs' files in load order; the stronger pack's recording of a name and its assignment of a car
//!   type and level win. No file: nothing changes, the game plays the engine sounds the executable picks.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::{Refusal, Rule, float, text};

/// The schema id a writer of this version puts in a recording file.
pub const RECORDING_SCHEMA: &str = "ob.engine-recording/1.0";
/// The schema id a writer of this version puts in the assignment file.
pub const ASSIGNMENT_SCHEMA: &str = "ob.engine-assignment/1.0";
/// The folder of a pack that holds the recordings (a TOML file and its GIN per recording).
pub const RECORDINGS_DIR: &str = "audio/engine/recordings";
/// The assignment file of a pack.
pub const ASSIGNMENT_FILE: &str = "audio/engine/assign.toml";
/// The limit of a recording's or the assignment's TOML file.
pub const MAX_FILE: usize = 1 << 20;
/// The limit of a GIN file (the original's largest is under 0.2 MB).
pub const MAX_GIN: usize = 64 << 20;
/// The engine levels (0 stock, 1–3 the engine upgrade packages: 0x0F, 0x13, 0x18 fitted).
pub const LEVELS: usize = 4;
/// The GIN's block: 19 bytes for 32 samples.
const BLOCK: usize = 19;

/// A recording's name: `[A-Za-z0-9_]{1,63}` (the original file name without `.gin`, or a pack's new name).
pub fn is_recording_name(s: &str) -> bool {
    (1..=63).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// The header and tables of a GIN file (audio.md §3.1.2).
#[derive(Clone, Debug, PartialEq)]
pub struct GinHeader {
    pub min_rpm: f32,
    pub max_rpm: f32,
    pub rate_hz: u32,
    pub frames: u32,
    pub rpm_positions: Vec<u32>,
    pub cycle_starts: Vec<u32>,
}

fn u32_at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

impl GinHeader {
    /// The checks of §3.3 that hold for every recording, from a GIN or a file's fields (`AUD.5`).
    pub fn check(&self) -> Result<(), Refusal> {
        let bad = |m: String| Err(Refusal::new(Rule::Aud5, m));
        if !self.min_rpm.is_finite() || !self.max_rpm.is_finite() || self.min_rpm >= self.max_rpm {
            return bad(format!("`min_rpm` {} must be below `max_rpm` {}", self.min_rpm, self.max_rpm));
        }
        if !(8_000..=96_000).contains(&self.rate_hz) {
            return bad(format!("`rate_hz` {} is outside 8000–96000", self.rate_hz));
        }
        if self.frames == 0 {
            return bad("`frames` is 0".into());
        }
        if self.rpm_positions.len() < 2 {
            return bad("`rpm_positions` needs at least 2 entries".into());
        }
        // An accel recording sweeps up (positions rise with the rpm), a decel (`_DCL`) recording down (they fall).
        let up = self.rpm_positions.windows(2).all(|w| w[0] <= w[1]);
        let down = self.rpm_positions.windows(2).all(|w| w[0] >= w[1]);
        if !(up || down) || self.rpm_positions.iter().any(|&p| p >= self.frames) {
            return bad("`rpm_positions` must rise or fall all the way and stay below `frames`".into());
        }
        if self.cycle_starts.len() < 3 {
            return bad("`cycle_starts` needs at least 3 entries (2 cycles)".into());
        }
        if self.cycle_starts.windows(2).any(|w| w[0] >= w[1])
            || self.cycle_starts.last().is_some_and(|&c| c > self.frames)
        {
            return bad("`cycle_starts` must increase and end at or before `frames`".into());
        }
        Ok(())
    }
}

/// Reads and checks a GIN file's header and tables (`AUD.5`): `Gnsu20` and two zero bytes, the tables inside the
/// file and exactly ⌈frames / 32⌉ blocks after them.
pub fn gin_header(d: &[u8]) -> Result<GinHeader, Refusal> {
    let bad = |m: &str| Refusal::new(Rule::Aud5, format!("the GIN file: {m}"));
    if d.len() < 0x20 || &d[..8] != b"Gnsu20\0\0" {
        return Err(bad("no `Gnsu20` header"));
    }
    let n = u32_at(d, 0x10) as usize;
    let m = u32_at(d, 0x14) as usize;
    if n == 0 || n > 4096 || m < 2 || m > 65536 {
        return Err(bad(&format!("{n} rpm steps and {m} cycles are outside the format's range")));
    }
    let a = 0x20;
    let b = a + (n + 1) * 4;
    let data = b + (m + 1) * 4;
    if data > d.len() {
        return Err(bad("the tables run past the file's end"));
    }
    let f32_at = |at: usize| f32::from_bits(u32_at(d, at));
    let h = GinHeader {
        min_rpm: f32_at(0x08),
        max_rpm: f32_at(0x0C),
        rate_hz: u32_at(d, 0x1C),
        frames: u32_at(d, 0x18),
        rpm_positions: (0..=n).map(|i| u32_at(d, a + i * 4)).collect(),
        cycle_starts: (0..=m).map(|i| u32_at(d, b + i * 4)).collect(),
    };
    let blocks = (h.frames as usize).div_ceil(32) * BLOCK;
    if d.len() - data != blocks {
        return Err(bad(&format!(
            "{} bytes of blocks after the tables, {} frames need {blocks}",
            d.len() - data,
            h.frames
        )));
    }
    h.check()?;
    Ok(h)
}

/// How a pack's recording file layers (layering.md §3.1; `merge` is refused for this kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// A new name.
    Add,
    /// A recording of the game's by its name.
    Replace,
}

/// One recording file.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub name: String,
    pub op: Op,
    pub format: Format,
    /// The payload (the GIN, or the FLAC of `source`), relative to the TOML file's folder.
    pub file: String,
    /// The GIN file's size (the array descriptor's `count`); 0 for FLAC.
    pub bytes: u64,
    pub header: GinHeader,
}

/// How a recording's samples are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// The original's GIN, passthrough (§3.1.2).
    Gin,
    /// 16-bit mono FLAC (§3.8) with the tables in the TOML file.
    Flac,
}

/// A FLAC recording's stream against its fields and the profile (`AUD.3`): one channel, 16 bits, 8,000–48,000 Hz,
/// the recording's rate, and exactly `frames` samples.
pub fn check_flac(rec: &Recording, channels: usize, bits: u32, rate: u32, frames: u64) -> Result<(), Refusal> {
    let bad = |m: String| Err(Refusal::new(Rule::Aud3, format!("`{}`: {m}", rec.file)));
    if channels != 1 {
        return bad(format!("{channels} channels (an engine recording has 1)"));
    }
    if bits != 16 {
        return bad(format!("{bits} bits per sample (an engine recording has 16)"));
    }
    if !(8_000..=48_000).contains(&rate) || rate != rec.header.rate_hz {
        return bad(format!("{rate} Hz (the file says `rate_hz = {}`; 8000–48000)", rec.header.rate_hz));
    }
    if frames != u64::from(rec.header.frames) {
        return bad(format!("{frames} samples, `frames` says {}", rec.header.frames));
    }
    Ok(())
}

fn get<'a>(doc: &'a toml::Table, k: &str) -> Result<&'a toml::Value, Refusal> {
    doc.get(k).ok_or_else(|| Refusal::new(Rule::Conv5, format!("`{k}` is missing")))
}

fn uint(v: &toml::Value, k: &str) -> Result<u32, Refusal> {
    v.as_integer()
        .and_then(|i| u32::try_from(i).ok())
        .ok_or_else(|| Refusal::new(Rule::Conv6, "a whole number 0–4294967295 was expected").in_field(k))
}

fn uints(v: &toml::Value, k: &str) -> Result<Vec<u32>, Refusal> {
    let a =
        v.as_array().ok_or_else(|| Refusal::new(Rule::Conv6, "a list of whole numbers was expected").in_field(k))?;
    if a.len() > 65537 {
        return Err(Refusal::new(Rule::Conv12, "more than 65537 entries").in_field(k));
    }
    a.iter().enumerate().map(|(i, x)| uint(x, &format!("{k}[{i}]"))).collect()
}

/// A payload file name next to the TOML file: one plain file name, no folder, no `..`.
fn is_payload_name(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && !s.starts_with('.')
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

/// Reads and checks a recording file `audio/engine/recordings/<stem>.toml` (its fields; the GIN is checked against
/// them by [`check_payload`]).
pub fn parse_recording(stem: &str, bytes: &[u8]) -> Result<Recording, Refusal> {
    let text = text::decode(bytes, MAX_FILE, Rule::Conv12)?;
    let doc = text::parse_toml(text)?;
    let schema =
        doc.get("schema").and_then(toml::Value::as_str).ok_or_else(|| Refusal::new(Rule::Conv3, "no `schema`"))?;
    if !schema.starts_with("ob.engine-recording/1.") {
        return Err(Refusal::new(
            Rule::Conv3,
            format!("`{schema}` is not an engine recording schema this reader knows"),
        ));
    }
    const KEYS: [&str; 13] = [
        "schema",
        "op",
        "name",
        "format",
        "data",
        "source",
        "min_rpm",
        "max_rpm",
        "rate_hz",
        "frames",
        "rpm_positions",
        "cycle_starts",
        "extras",
    ];
    if let Some(k) = doc.keys().find(|k| !KEYS.contains(&k.as_str()) && k.as_str() != "ext") {
        return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")));
    }
    let name = get(&doc, "name")?.as_str().unwrap_or_default();
    if !is_recording_name(name) {
        return Err(Refusal::new(Rule::Conv6, "a name of 1–63 letters, digits and `_` was expected").in_field("name"));
    }
    if !name.eq_ignore_ascii_case(stem) {
        return Err(
            Refusal::new(Rule::Conv6, format!("the file is `{stem}.toml` but its name is `{name}`")).in_field("name")
        );
    }
    let op = match doc.get("op").map(|v| v.as_str().unwrap_or("?")) {
        Some("add") => Op::Add,
        Some("replace") => Op::Replace,
        Some("merge") | None => {
            return Err(Refusal::new(Rule::Mrg3, "a pack's recording names `op = \"add\"` or `op = \"replace\"`")
                .in_field("op"));
        }
        Some(o) => return Err(Refusal::new(Rule::Conv6, format!("`{o}` is not an operation")).in_field("op")),
    };
    let format = match get(&doc, "format")?.as_str() {
        Some("gin") => Format::Gin,
        Some("flac") => Format::Flac,
        _ => return Err(Refusal::new(Rule::Conv6, "`gin` or `flac` was expected").in_field("format")),
    };
    let rpm = |k: &str| float::read_f32(get(&doc, k)?, float::Allow::default()).map_err(|e| e.in_field(k));
    let header = GinHeader {
        min_rpm: rpm("min_rpm")?,
        max_rpm: rpm("max_rpm")?,
        rate_hz: uint(get(&doc, "rate_hz")?, "rate_hz")?,
        frames: uint(get(&doc, "frames")?, "frames")?,
        rpm_positions: uints(get(&doc, "rpm_positions")?, "rpm_positions")?,
        cycle_starts: uints(get(&doc, "cycle_starts")?, "cycle_starts")?,
    };
    if format == Format::Flac {
        if doc.contains_key("data") {
            return Err(Refusal::new(Rule::Conv4, "`data` belongs to `format = \"gin\"`").in_field("data"));
        }
        let src = get(&doc, "source")?
            .as_table()
            .ok_or_else(|| Refusal::new(Rule::Conv6, "a table was expected").in_field("source"))?;
        if let Some(k) = src.keys().find(|k| !["file", "format", "digest"].contains(&k.as_str())) {
            return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")).in_field("source"));
        }
        if src.get("format").and_then(toml::Value::as_str) != Some("flac") {
            return Err(Refusal::new(Rule::Conv6, "`format = \"flac\"` was expected").in_field("source.format"));
        }
        let file = src.get("file").and_then(toml::Value::as_str).unwrap_or_default();
        if !is_payload_name(file) {
            return Err(Refusal::new(Rule::Aud12, "`file` must name a file next to this one").in_field("source.file"));
        }
        header.check()?;
        return Ok(Recording { name: name.into(), op, format, file: file.into(), bytes: 0, header });
    }
    if doc.contains_key("source") {
        return Err(Refusal::new(Rule::Conv4, "`source` belongs to `format = \"flac\"`").in_field("source"));
    }
    let data = get(&doc, "data")?
        .as_table()
        .ok_or_else(|| Refusal::new(Rule::Conv6, "an array descriptor was expected").in_field("data"))?;
    for k in data.keys() {
        if !["file", "offset", "count", "layout"].contains(&k.as_str()) {
            return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")).in_field("data"));
        }
    }
    let file = data.get("file").and_then(toml::Value::as_str).unwrap_or_default();
    if !is_payload_name(file) {
        return Err(Refusal::new(Rule::Aud12, "`file` must name a file next to this one").in_field("data.file"));
    }
    if data.get("layout").and_then(toml::Value::as_str) != Some("gin_file") {
        return Err(Refusal::new(Rule::Conv6, "`layout = \"gin_file\"` was expected").in_field("data.layout"));
    }
    if data.get("offset").and_then(toml::Value::as_integer).unwrap_or(0) != 0 {
        return Err(Refusal::new(Rule::Conv6, "a recording's `offset` is 0 (the whole GIN)").in_field("data.offset"));
    }
    let count = uint(
        data.get("count").ok_or_else(|| Refusal::new(Rule::Conv5, "`count` is missing").in_field("data"))?,
        "data.count",
    )?;
    header.check()?;
    Ok(Recording { name: name.into(), op, format, file: file.into(), bytes: u64::from(count), header })
}

/// The GIN `payload` against the recording's fields (`AUD.5`): its size is `count`, its header and tables are the
/// fields'.
pub fn check_payload(rec: &Recording, payload: &[u8]) -> Result<(), Refusal> {
    if payload.len() as u64 != rec.bytes {
        return Err(Refusal::new(
            Rule::Aud5,
            format!("`{}` has {} bytes, `count` says {}", rec.file, payload.len(), rec.bytes),
        ));
    }
    let h = gin_header(payload)?;
    let same =
        h.min_rpm.to_bits() == rec.header.min_rpm.to_bits() && h.max_rpm.to_bits() == rec.header.max_rpm.to_bits();
    if !same || h != rec.header {
        return Err(Refusal::new(Rule::Aud5, format!("the fields differ from `{}`'s header and tables", rec.file)));
    }
    Ok(())
}

/// The recording file for a GIN (`file` its name next to the TOML file), as Studio writes it.
pub fn recording_from_gin(name: &str, op: Op, file: &str, gin: &[u8]) -> Result<Recording, Refusal> {
    if !is_recording_name(name) {
        return Err(Refusal::new(Rule::Conv6, "a name of 1–63 letters, digits and `_` was expected").in_field("name"));
    }
    if !is_payload_name(file) {
        return Err(Refusal::new(Rule::Aud12, "`file` must name a file next to this one").in_field("data.file"));
    }
    if gin.len() > MAX_GIN {
        return Err(Refusal::new(Rule::Conv12, format!("a GIN of {} bytes is over the limit", gin.len())));
    }
    Ok(Recording {
        name: name.into(),
        op,
        format: Format::Gin,
        file: file.into(),
        bytes: gin.len() as u64,
        header: gin_header(gin)?,
    })
}

fn list(v: &[u32]) -> String {
    let parts: Vec<String> = v.iter().map(u32::to_string).collect();
    let mut out = String::from("[");
    for (i, chunk) in parts.chunks(16).enumerate() {
        out += if i == 0 { "" } else { ",\n  " };
        out += &chunk.join(", ");
    }
    out + "]"
}

/// The recording file's text.
pub fn render_recording(r: &Recording) -> String {
    let h = &r.header;
    let payload = match r.format {
        Format::Gin => format!(
            "format = \"gin\"\ndata = {{ file = {}, offset = 0, count = {}, layout = \"gin_file\" }}",
            text::toml_string(&r.file),
            r.bytes
        ),
        Format::Flac => {
            format!("format = \"flac\"\nsource = {{ file = {}, format = \"flac\" }}", text::toml_string(&r.file))
        }
    };
    format!(
        "schema = \"{RECORDING_SCHEMA}\"\nop = \"{}\"\nname = {}\n{payload}\nmin_rpm = {}\nmax_rpm = {}\nrate_hz = {}\nframes = {}\nrpm_positions = {}\ncycle_starts = {}\n",
        if r.op == Op::Add { "add" } else { "replace" },
        text::toml_string(&r.name),
        float::write_f32(h.min_rpm),
        float::write_f32(h.max_rpm),
        h.rate_hz,
        h.frames,
        list(&h.rpm_positions),
        list(&h.cycle_starts),
    )
}

/// One line of the assignment: a car type's recordings at some engine levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    /// The car type's name as the game's car records hold it (`350Z`, `PEUGOT`), matched without regard to case.
    pub car: String,
    /// The engine levels it applies to (0 stock … 3).
    pub levels: Vec<u8>,
    /// The recording the engine plays (the accel layer): a recording's name, a pack's or the game's.
    pub accel: String,
    /// The decel layer's recording (only cars whose engine record has one play it); none: the game's.
    pub decel: Option<String>,
}

/// The assignment file: its lines in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssignmentFile {
    pub cars: Vec<Assignment>,
}

fn recording_ref(v: Option<&toml::Value>, field: &str) -> Result<Option<String>, Refusal> {
    let Some(v) = v else { return Ok(None) };
    v.as_str()
        .and_then(|s| s.strip_prefix("engine-recording:"))
        .filter(|n| is_recording_name(n))
        .map(|n| Some(n.to_string()))
        .ok_or_else(|| Refusal::new(Rule::Aud13, "`engine-recording:<name>` was expected").in_field(field))
}

/// Reads and checks `audio/engine/assign.toml`.
pub fn parse_assignment(bytes: &[u8]) -> Result<AssignmentFile, Refusal> {
    let text = text::decode(bytes, MAX_FILE, Rule::Conv12)?;
    let doc = text::parse_toml(text)?;
    let schema =
        doc.get("schema").and_then(toml::Value::as_str).ok_or_else(|| Refusal::new(Rule::Conv3, "no `schema`"))?;
    if !schema.starts_with("ob.engine-assignment/1.") {
        return Err(Refusal::new(
            Rule::Conv3,
            format!("`{schema}` is not an engine assignment schema this reader knows"),
        ));
    }
    if let Some(k) = doc.keys().find(|k| !["schema", "car", "extras", "ext"].contains(&k.as_str())) {
        return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")));
    }
    let mut out = AssignmentFile::default();
    let mut seen = BTreeSet::new();
    let cars = match doc.get("car") {
        None => return Ok(out),
        Some(v) => v.as_array().ok_or_else(|| Refusal::new(Rule::Conv6, "`car` must be a list of tables"))?,
    };
    for (i, e) in cars.iter().enumerate() {
        let at = format!("car[{i}]");
        let t = e.as_table().ok_or_else(|| Refusal::new(Rule::Conv6, "a table was expected").in_field(&at))?;
        if let Some(k) = t.keys().find(|k| !["type", "levels", "accel", "decel"].contains(&k.as_str())) {
            return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")).in_field(&at));
        }
        let car = t.get("type").and_then(toml::Value::as_str).unwrap_or_default();
        if car.is_empty() || car.len() > 31 || !car.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(Refusal::new(Rule::Aud13, "`type` must name a car type").in_field(&at));
        }
        let levels: Vec<u8> = match t.get("levels") {
            None => (0..LEVELS as u8).collect(),
            Some(v) => {
                let a = v.as_array().ok_or_else(|| {
                    Refusal::new(Rule::Aud13, "a list of levels 0–3").in_field(&format!("{at}.levels"))
                })?;
                let l: Option<Vec<u8>> = a
                    .iter()
                    .map(|x| x.as_integer().filter(|l| (0..LEVELS as i64).contains(l)).map(|l| l as u8))
                    .collect();
                l.filter(|l| !l.is_empty()).ok_or_else(|| {
                    Refusal::new(Rule::Aud13, "engine levels are 0–3").in_field(&format!("{at}.levels"))
                })?
            }
        };
        let accel = recording_ref(t.get("accel"), &format!("{at}.accel"))?
            .ok_or_else(|| Refusal::new(Rule::Conv5, "`accel` is missing").in_field(&at))?;
        let decel = recording_ref(t.get("decel"), &format!("{at}.decel"))?;
        for &l in &levels {
            if !seen.insert((car.to_ascii_uppercase(), l)) {
                return Err(Refusal::new(Rule::Aud13, format!("`{car}` level {l} is assigned twice")).in_field(&at));
            }
        }
        out.cars.push(Assignment { car: car.into(), levels, accel, decel });
    }
    Ok(out)
}

/// The assignment file's text, as Studio writes it.
pub fn render_assignment(f: &AssignmentFile) -> String {
    let mut out = format!("schema = \"{ASSIGNMENT_SCHEMA}\"\n");
    for a in &f.cars {
        out += &format!("\n[[car]]\ntype = {}\n", text::toml_string(&a.car));
        if a.levels.len() != LEVELS {
            let l: Vec<String> = a.levels.iter().map(u8::to_string).collect();
            out += &format!("levels = [{}]\n", l.join(", "));
        }
        out += &format!("accel = {}\n", text::toml_string(&format!("engine-recording:{}", a.accel)));
        if let Some(d) = &a.decel {
            out += &format!("decel = {}\n", text::toml_string(&format!("engine-recording:{d}")));
        }
    }
    out
}

/// What the packs give, weakest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    /// Each pack's recordings: (pack, recording, its GIN file).
    pub recordings: Vec<(String, Recording, PathBuf)>,
    /// Each pack's assignment lines.
    pub assignments: Vec<(String, Assignment)>,
}

impl Loaded {
    pub fn is_empty(&self) -> bool {
        self.recordings.is_empty() && self.assignments.is_empty()
    }

    /// The strongest pack's recording of `name` (case does not matter, as the game finds its own GINs).
    pub fn recording(&self, name: &str) -> Option<&(String, Recording, PathBuf)> {
        self.recordings.iter().rev().find(|r| r.1.name.eq_ignore_ascii_case(name))
    }

    /// The strongest pack's assignment of car type `car` at engine `level`.
    pub fn assigned(&self, car: &str, level: u8) -> Option<&(String, Assignment)> {
        self.assignments.iter().rev().find(|(_, a)| a.car.eq_ignore_ascii_case(car) && a.levels.contains(&level))
    }
}

/// Reads each pack folder's recordings (checked against their GINs) and assignment (weakest first); a refused file
/// is left out and returned with its reason.
pub fn load(roots: &[(String, PathBuf)]) -> (Loaded, Vec<Refusal>) {
    let mut out = Loaded::default();
    let mut refused = Vec::new();
    for (id, root) in roots {
        let dir = root.join(RECORDINGS_DIR);
        if let Ok(entries) = ob_core::dir_order::read_dir(&dir) {
            let mut stems: Vec<String> = entries
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter_map(|n| n.strip_suffix(".toml").map(str::to_string))
                .collect();
            stems.sort();
            for stem in stems {
                let rel = format!("{RECORDINGS_DIR}/{stem}.toml");
                let read = std::fs::read(root.join(&rel))
                    .map_err(|e| Refusal::new(Rule::Conv12, e.to_string()))
                    .and_then(|b| parse_recording(&stem, &b))
                    .and_then(|r| {
                        let gin = dir.join(&r.file);
                        if r.format == Format::Flac {
                            // The FLAC's stream is checked where it is decoded (the game's mount, `check_flac`).
                            if !gin.is_file() {
                                return Err(Refusal::new(Rule::Aud12, format!("`{}` is missing", r.file))
                                    .in_field("source.file"));
                            }
                            return Ok((r, gin));
                        }
                        let payload = std::fs::read(&gin).map_err(|e| {
                            Refusal::new(Rule::Aud12, format!("`{}`: {e}", r.file)).in_field("data.file")
                        })?;
                        check_payload(&r, &payload)?;
                        Ok((r, gin))
                    });
                match read {
                    Ok((r, gin)) => out.recordings.push((id.clone(), r, gin)),
                    Err(e) => refused.push(e.in_pack(id).at_path(&rel)),
                }
            }
        }
        let assign = root.join(ASSIGNMENT_FILE);
        if assign.is_file() {
            match std::fs::read(&assign)
                .map_err(|e| Refusal::new(Rule::Conv12, e.to_string()))
                .and_then(|b| parse_assignment(&b))
            {
                Ok(f) => out.assignments.extend(f.cars.into_iter().map(|a| (id.clone(), a))),
                Err(e) => refused.push(e.in_pack(id).at_path(ASSIGNMENT_FILE)),
            }
        }
    }
    (out, refused)
}

#[cfg(test)]
mod tests;
