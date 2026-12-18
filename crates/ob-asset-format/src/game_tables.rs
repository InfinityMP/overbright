//! The game's tables as it uses them (docs/modding/asset-format/career.md, ai-tuning): the career's records with their
//! names looked up, the race tracks, the part database and the simulation's tables of `GLOBALB.BUN`.
//!
//! The bytes come from [`ob_core::game_fs`]: the file the mounted base set makes from its open items, or the player's
//! original where no set is mounted. The packs' record overlays are the caller's ([`Overlay`]): they apply to a record
//! before it is read here.

use anyhow::{Context, Result};
use ob_formats::formats::bundle::{Chunk, chunks, walk};
use ob_formats::formats::part_data::{CostTable, PartDb};
use ob_formats::formats::reader::{read_cstr, read_f32, read_i16, read_u16, read_u32};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::Path;

/// The part database of `GLOBALB.BUN`.
pub fn part_db(globalb: &[u8]) -> Result<PartDb> {
    ob_formats::formats::parts::PartDb::load(globalb)
}

// ---- the simulation's tables --------------------------------------------------------------------------------------

/// The performance bounds the game copies from chunk 0x34A32 to 0x86B3D0 (30 floats).
pub fn performance_bounds(globalb: &[u8]) -> Option<[f32; 30]> {
    let mut out = None;
    walk(chunks(globalb, 0), &mut |c| {
        if c.id == 0x34A32 && c.body.len() >= 0x78 {
            out = Some(std::array::from_fn(|i| read_f32(c.body, i * 4)));
        }
    });
    out
}

/// One performance class of chunk 0x34A33: the top speed, m/s, and 64 accelerations, m/s², over 0..top speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassCurve {
    pub top: f32,
    pub accel: [f32; 64],
}

/// The racers' top speed and acceleration by performance class (chunk 0x34A33: rows of 0x10C bytes, +0x00 the top speed,
/// +0x0C the accelerations).
pub fn class_curves(globalb: &[u8]) -> Option<[ClassCurve; 4]> {
    let mut out = None;
    walk(chunks(globalb, 0), &mut |c| {
        if c.id == 0x34A33 && c.body.len() >= 4 * 0x10C {
            out = Some(std::array::from_fn(|k| {
                let r = &c.body[k * 0x10C..];
                ClassCurve { top: read_f32(r, 0), accel: std::array::from_fn(|i| read_f32(r, 0x0C + 4 * i)) }
            }));
        }
    });
    out
}

/// The AI tuning record (chunk 0x34B00, 0xAE0 bytes, kept at 0x81CB60 as it is): the reader asks for a field by its
/// place in the record.
pub fn ai_tuning(globalb: &[u8]) -> Option<EngineRecord<'static>> {
    let mut out = None;
    walk(chunks(globalb, 0), &mut |c| {
        if c.id == 0x34B00 && c.body.len() >= AI_TUNING_SIZE {
            out = Some(EngineRecord(Cow::Owned(c.body[..AI_TUNING_SIZE].to_vec())));
        }
    });
    out
}

/// The size of the AI tuning record.
pub const AI_TUNING_SIZE: usize = 0xAE0;

/// A record the engine keeps in memory as the file holds it (the AI tuning, a car type's record) and reads by place.
#[derive(Clone, Debug)]
pub struct EngineRecord<'a>(Cow<'a, [u8]>);

impl<'a> EngineRecord<'a> {
    pub fn of(record: &'a [u8]) -> EngineRecord<'a> {
        EngineRecord(Cow::Borrowed(record))
    }

    /// A record of `size` zero bytes.
    pub fn zeroed(size: usize) -> EngineRecord<'static> {
        EngineRecord(Cow::Owned(vec![0; size]))
    }

    pub fn f32(&self, at: usize) -> f32 {
        read_f32(&self.0, at)
    }

    pub fn i32(&self, at: usize) -> i32 {
        read_u32(&self.0, at) as i32
    }

    pub fn u8(&self, at: usize) -> u8 {
        self.0[at]
    }

    pub fn set_f32(&mut self, at: usize, v: f32) {
        self.0.to_mut()[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// One upgrade preset (chunk 0x34A31, 16 bytes): a rating and the performance parts it fits.
#[derive(Clone, Debug, PartialEq)]
pub struct UpgradePreset {
    pub rating: f32,
    pub parts: BTreeSet<u8>,
}

/// The upgrade presets of every car type, in car-type order (one 0x34A31 chunk each).
pub fn upgrade_presets(globalb: &[u8]) -> Vec<Vec<UpgradePreset>> {
    let mut out = Vec::new();
    walk(chunks(globalb, 0), &mut |c| {
        if c.id == 0x34A31 {
            let n = read_u32(c.body, 0) as usize;
            out.push(
                (0..n)
                    .filter_map(|i| c.body.get(4 + i * 16..4 + i * 16 + 16))
                    .map(|r| UpgradePreset {
                        rating: read_f32(r, 0),
                        parts: (0..0x44u8).filter(|&b| r[5 + b as usize / 8] >> (7 - b % 8) & 1 != 0).collect(),
                    })
                    .collect(),
            );
        }
    });
    out
}

/// A trick of the style table (chunk 0x34A07, 0x30 bytes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trick {
    /// Its name, a language label.
    pub name: u32,
    pub index: u8,
    /// +0x06
    pub continuous: bool,
    /// +0x07
    pub mask: u8,
    /// +0x08
    pub min_time: f32,
    /// +0x0C
    pub timeout: f32,
    /// +0x10
    pub threshold: f32,
    /// +0x14
    pub cap: f32,
    /// +0x18 / +0x1C
    pub max_multiplier: f32,
    pub multiplier_step: f32,
    /// +0x28
    pub points: f32,
    /// +0x2C
    pub max_count: i8,
}

/// The style tricks: chunk 0x34A07, its body 16-byte aligned (0x56C4D0 takes `(header + 0x17) & ~0xF`). `edit` changes
/// each record before it is read (the packs' record overlays).
pub fn tricks(globalb: &[u8], edit: Option<&dyn Fn(&mut [u8])>) -> Vec<Trick> {
    let row = |r: &[u8]| Trick {
        name: read_u32(r, 0),
        index: r[4],
        continuous: r[6] != 0,
        mask: r[7],
        min_time: read_f32(r, 0x08),
        timeout: read_f32(r, 0x0C),
        threshold: read_f32(r, 0x10),
        cap: read_f32(r, 0x14),
        max_multiplier: read_f32(r, 0x18),
        multiplier_step: read_f32(r, 0x1C),
        points: read_f32(r, 0x28),
        max_count: r[0x2C] as i8,
    };
    let mut out = Vec::new();
    walk(chunks(globalb, 0), &mut |c| {
        if c.id != 0x34A07 {
            return;
        }
        let skip = ((c.offset + 0xF) & !0xF) - c.offset;
        let Some(body) = c.body.get(skip..) else { return };
        out = body
            .chunks_exact(0x30)
            .map(|r| match edit {
                Some(edit) => {
                    let mut r = r.to_vec();
                    edit(&mut r);
                    row(&r)
                }
                None => row(r),
            })
            .collect();
    });
    out
}

// ---- the race tracks ----------------------------------------------------------------------------------------------

/// A race track's record (chunk 0x34201, 0x128 bytes); what the fields mean is told at ob-map's `Track`.
#[derive(Clone, Debug)]
pub struct TrackRecord {
    pub number: u16,
    /// +0x88
    pub hidden: bool,
    /// +0x7C
    pub icon: u32,
    /// +0x80
    pub drift_kind: u32,
    /// +0x86
    pub reversible: bool,
    pub name: String,
    pub path: String,
    pub region: String,
    /// +0x94
    pub flags: u32,
    /// +0x98, metres.
    pub length: u32,
    /// +0x9C / +0xA0, ms.
    pub default_record: [f32; 2],
    /// +0xAC, +0xB0, +0xB4, +0xC0: the minimap's left, top, size and zoom.
    pub map: [f32; 4],
    /// +0x118, +0x11C, +0x120
    pub map_window: [f32; 3],
    /// +0x124
    pub map_window_fixed: bool,
    /// +0xEC
    pub traffic: [i8; 8],
    /// +0x108
    pub traffic_with: [f32; 4],
    /// +0xF6
    pub start_kind: i8,
    /// +0xF8, None when the byte at +0xF4 is set; per direction.
    pub start_gap: [Option<f32>; 2],
    /// +0x100, per direction.
    pub drag_fill: [f32; 2],
}

/// The tracks of chunk 0x34201's body, in table order.
pub fn track_records(body: &[u8]) -> Vec<TrackRecord> {
    body.chunks_exact(0x128)
        .map(|r| TrackRecord {
            number: read_u16(r, 0x8A),
            hidden: r[0x88] != 0,
            icon: read_u32(r, 0x7C),
            drift_kind: read_u32(r, 0x80),
            reversible: r[0x86] == 1,
            name: read_cstr(r, 0, 0x20),
            path: read_cstr(r, 0x20, 0x20),
            region: read_cstr(r, 0x40, 8),
            flags: read_u32(r, 0x94),
            length: read_u32(r, 0x98),
            default_record: [read_f32(r, 0x9C), read_f32(r, 0xA0)],
            map: [0xAC, 0xB0, 0xB4, 0xC0].map(|at| read_f32(r, at)),
            map_window: [read_f32(r, 0x118), read_f32(r, 0x11C), read_f32(r, 0x120)],
            map_window_fixed: r[0x124] != 0,
            traffic: std::array::from_fn(|k| r[0xEC + k] as i8),
            traffic_with: std::array::from_fn(|k| read_f32(r, 0x108 + 4 * k)),
            start_kind: r[0xF6] as i8,
            start_gap: std::array::from_fn(|k| (r[0xF4 + k] == 0).then(|| read_f32(r, 0xF8 + 4 * k))),
            drag_fill: std::array::from_fn(|k| read_f32(r, 0x100 + 4 * k)),
        })
        .collect()
}

// ---- the career ---------------------------------------------------------------------------------------------------

/// A career event (chunk 0x34A11, 0x88 bytes); what the fields mean is told at ob-assets' `Event`.
#[derive(Clone, Debug)]
pub struct EventRecord {
    pub name: String,
    pub movie: String,
    pub won_movie: String,
    /// +0x0F
    pub kind: u8,
    /// +0x34
    pub category: u8,
    /// +0x37
    pub stage: u8,
    /// +0x30
    pub reward: u32,
    /// +0x28
    pub marker: u32,
    /// +0x08
    pub unlock: u32,
    /// +0x0C
    pub tier: u8,
    /// +0x0D
    pub suv: bool,
    /// +0x10
    pub requirement: u32,
    /// +0x7F
    pub always: bool,
    /// +0x36
    pub traffic: i8,
    /// +0x7D
    pub throttle: i8,
    /// +0x18: track, variant and laps of all four slots, used or not.
    pub slots: [(u16, u8, u8); 4],
    /// +0x7E, at most 4: how many slots are raced.
    pub races: usize,
    /// +0x40, +0x7C of them (at most 5).
    pub opponents: Vec<OpponentRecord>,
    /// +0x38, +0x35 of them (at most 10): a kind and a hash.
    pub goals: Vec<(u8, u32)>,
    /// +0x84
    pub sender: u32,
}

/// An event's opponent (0xC bytes).
#[derive(Clone, Debug)]
pub struct OpponentRecord {
    pub name: String,
    pub mode: u8,
    pub skill: u8,
    pub car: u32,
    pub difficulty: [u8; 3],
    pub block: i8,
}

/// A career stage (chunk 0x34A18, 0x50 bytes); what the fields mean is told at ob-menus' `StageDef`.
#[derive(Clone, Debug)]
pub struct StageRecord {
    pub stage: u8,
    pub outrun_bank: i16,
    pub cover_cash: i16,
    pub sponsors: Vec<u32>,
    pub final_event: u32,
    pub required: i8,
    pub sponsor_wins: [i16; 5],
    /// +0x30, +0x31, +0x33, +0x34, +0x32, +0x37
    pub caps: [i8; 6],
    pub always_cap: i8,
    pub skill_wins: i16,
    pub skill: (f32, f32),
}

impl StageRecord {
    /// One 0x50-byte record. The sponsor count (+0x01) is clamped to the five hash slots +0x08…+0x1B: a damaged or
    /// modified count does not read past them.
    fn read(r: &[u8]) -> StageRecord {
        StageRecord {
            stage: r[0],
            outrun_bank: read_i16(r, 2),
            cover_cash: read_i16(r, 4),
            sponsors: (0..(r[1] as usize).min(5)).map(|i| read_u32(r, 8 + i * 4)).collect(),
            final_event: read_u32(r, 0x28),
            required: r[0x40] as i8,
            sponsor_wins: std::array::from_fn(|i| read_i16(r, 0x1C + i * 2)),
            caps: [0x30, 0x31, 0x33, 0x34, 0x32, 0x37].map(|o| r[o] as i8),
            always_cap: r[0x41] as i8,
            skill_wins: read_i16(r, 0x42),
            skill: (read_f32(r, 0x44), read_f32(r, 0x48)),
        }
    }
}

/// A brand (chunk 0x34A14, 0x44 bytes): its name, the name shown and its hash.
#[derive(Clone, Debug)]
pub struct BrandRecord {
    pub name: String,
    pub display: String,
    pub hash: u32,
}

/// A sponsor (chunk 0x34A19, 0x10 bytes).
#[derive(Clone, Debug)]
pub struct SponsorRecord {
    pub name: String,
    pub purse: u16,
    pub races: [u8; 4],
    pub hash: u32,
    pub bonus: i16,
    pub reputation: i16,
}

/// A stage milestone (chunk 0x34A16, 0x40 bytes).
#[derive(Clone, Debug)]
pub struct MilestoneRecord {
    pub name: String,
    pub hash: u32,
    pub stage: u8,
    pub required: bool,
    pub kind: u8,
    pub cover: u32,
    pub spot: u32,
    pub rating: f32,
    pub offer: u8,
    pub offer_at: u32,
    pub cash: i16,
}

/// A shop (chunk 0x34A12, 0xA0 bytes).
#[derive(Clone, Debug)]
pub struct ShopRecord {
    pub name: String,
    pub hash: u32,
    pub scene_file: String,
    pub movie: String,
    pub kind: u8,
    pub announced: bool,
    /// +0x9C and +0x74
    pub requirement: (u8, u32),
    pub stage: u8,
    pub trigger: u32,
}

/// An SMS message (chunk 0x34A17, 0x14 bytes).
#[derive(Clone, Debug)]
pub struct MessageRecord {
    pub name: String,
    pub condition: u8,
    pub category: u8,
    pub urgent: bool,
    pub icon: u8,
    pub value: [u32; 2],
    pub sender: u32,
}

/// A world challenge (chunk 0x34A1B, 0x18 bytes).
#[derive(Clone, Debug)]
pub struct ChallengeRecord {
    pub name: String,
    pub marker: String,
    pub stage: i16,
    pub condition: u8,
    pub count: u8,
    pub message: u32,
    pub milestone: u32,
    pub time: i32,
    pub kind: u8,
    /// +0x15 to +0x17
    pub slots: [u8; 3],
}

/// A hidden cash pickup (chunk 0x34A1E, 12 bytes).
#[derive(Clone, Copy, Debug)]
pub struct PickupRecord {
    pub cash: u16,
    pub condition: u8,
    pub flag: u8,
    pub value: u32,
    pub trigger: u32,
}

/// The packs' record overlays: a table's body (by its record kind, [`crate::records`]) with them applied, given the
/// career's string pool. ob-assets' `overlay_career_body` is the game's.
pub type Overlay<'a> = &'a dyn for<'b> Fn(&str, &'b [u8], &[u8]) -> Cow<'b, [u8]>;

/// The file the career tables are read from.
pub struct CareerFile(Vec<u8>);

impl CareerFile {
    /// `GLOBALB.BUN` when the base set holds the career as open files (the layer makes it from them), else the unpacked
    /// `GlobalB.lzc`; the two are the same file otherwise.
    pub fn open(root: &Path) -> Result<CareerFile> {
        if ob_core::game_fs::has_item(crate::career::POOL_ITEM) {
            return Ok(CareerFile(ob_core::game_fs::read(root, "GLOBAL/GLOBALB.BUN")?));
        }
        CareerFile::packed(root)
    }

    /// The unpacked `GlobalB.lzc`.
    pub fn packed(root: &Path) -> Result<CareerFile> {
        let file = ob_core::game_fs::read(root, "GLOBAL/GlobalB.lzc")?;
        Ok(CareerFile(ob_formats::formats::jdlz::decompress(&file)?))
    }

    /// The whole file: the other readers of `GLOBALB.BUN` take it.
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// The career's tables; `overlay` applies the packs' record overlays.
    pub fn tables<'a>(&'a self, overlay: Overlay<'a>) -> Result<CareerTables<'a>> {
        let career = chunks(&self.0, 0).find(|c| c.id == 0x8003_4A10).context("no career chunk")?;
        let pool = career.child(0x34A1D).map_or(&[][..], |c| c.body);
        Ok(CareerTables { file: &self.0, career, pool, overlay })
    }
}

/// The tables of a [`CareerFile`]. A table the file does not hold is empty.
pub struct CareerTables<'a> {
    file: &'a [u8],
    career: Chunk<'a>,
    pool: &'a [u8],
    overlay: Overlay<'a>,
}

impl<'a> CareerTables<'a> {
    /// A string of the career's pool.
    fn string(&self, at: u16) -> String {
        let at = at as usize;
        if at >= self.pool.len() {
            return String::new();
        }
        let end = self.pool[at..].iter().position(|&b| b == 0).map_or(self.pool.len(), |e| at + e);
        String::from_utf8_lossy(&self.pool[at..end]).into_owned()
    }

    fn body(&self, id: u32) -> Option<&'a [u8]> {
        self.career.child(id).map(|c| c.body)
    }

    /// The rows of table `id`, `size` bytes each, with the overlays of `kind` when the packs may change the table.
    fn rows<T>(&self, id: u32, kind: Option<&str>, size: usize, row: impl Fn(&[u8]) -> T) -> Vec<T> {
        let Some(body) = self.body(id) else { return Vec::new() };
        let body = kind.map_or(Cow::Borrowed(body), |k| (self.overlay)(k, body, self.pool));
        body.chunks_exact(size).map(row).collect()
    }

    /// The events; an error when the file has no event table.
    pub fn events(&self) -> Result<Vec<EventRecord>> {
        self.body(0x34A11).context("no events")?;
        Ok(self.rows(0x34A11, Some(crate::records::EVENT), 0x88, |r| EventRecord {
            name: self.string(read_u16(r, 0)),
            movie: self.string(read_u16(r, 2)),
            won_movie: self.string(read_u16(r, 4)),
            kind: r[0x0F],
            category: r[0x34],
            stage: r[0x37],
            reward: read_u32(r, 0x30),
            marker: read_u32(r, 0x28),
            unlock: read_u32(r, 0x08),
            tier: r[0x0C],
            suv: r[0x0D] == 1,
            requirement: read_u32(r, 0x10),
            always: r[0x7F] != 0,
            traffic: r[0x36] as i8,
            throttle: r[0x7D] as i8,
            slots: std::array::from_fn(|k| (read_u16(r, 0x18 + k * 4), r[0x1A + k * 4], r[0x1B + k * 4])),
            races: (r[0x7E] as usize).min(4),
            opponents: (0..(r[0x7C] as usize).min(5))
                .map(|k| {
                    let o = &r[0x40 + k * 0xC..];
                    OpponentRecord {
                        name: self.string(read_u16(o, 0)),
                        mode: o[2],
                        skill: o[3],
                        car: read_u32(o, 4),
                        difficulty: [o[8], o[9], o[10]],
                        block: o[11] as i8,
                    }
                })
                .collect(),
            goals: (0..(r[0x35] as i8).clamp(0, 10) as usize).map(|k| (r[0x38 + k * 8], read_u32(r, 0x3C + k * 8))).collect(),
            sender: read_u32(r, 0x84),
        }))
    }

    /// The race tracks' table body with the overlays applied ([`track_records`] reads it); an error when the file has
    /// none.
    pub fn track_table(&self) -> Result<Cow<'a, [u8]>> {
        let c = chunks(self.file, 0).find(|c| c.id == 0x34201).context("no track table")?;
        Ok((self.overlay)(crate::records::TRACK, c.body, self.pool))
    }

    /// The car unlocks (0x34A1F, 12 bytes): the car type's hash and the event unlock hash at +8.
    pub fn unlocks(&self) -> Vec<(u32, u32)> {
        self.rows(0x34A1F, None, 12, |r| (read_u32(r, 0), read_u32(r, 8)))
    }

    pub fn stages(&self) -> Vec<StageRecord> {
        self.rows(0x34A18, Some(crate::records::STAGE), 0x50, StageRecord::read)
    }

    pub fn brands(&self) -> Vec<BrandRecord> {
        self.rows(0x34A14, None, 0x44, |r| BrandRecord {
            name: read_cstr(r, 0, 0x20),
            display: read_cstr(r, 0x20, 0x20),
            hash: read_u32(r, 0x40),
        })
    }

    pub fn sponsors(&self) -> Vec<SponsorRecord> {
        self.rows(0x34A19, Some(crate::records::SPONSOR), 0x10, |r| SponsorRecord {
            name: self.string(read_u16(r, 0)),
            purse: read_u16(r, 2),
            races: [r[4], r[5], r[6], r[7]],
            hash: read_u32(r, 8),
            bonus: read_i16(r, 0xC),
            reputation: read_i16(r, 0xE),
        })
    }

    pub fn milestones(&self) -> Vec<MilestoneRecord> {
        self.rows(0x34A16, Some(crate::records::MILESTONE), 0x40, |r| MilestoneRecord {
            name: read_cstr(r, 0, 0x20),
            hash: read_u32(r, 0x20),
            stage: r[0x25],
            required: r[0x35] != 0,
            kind: r[0x24],
            cover: read_u32(r, 0x28),
            spot: read_u32(r, 0x2C),
            rating: read_f32(r, 0x3C),
            offer: r[0x34],
            offer_at: read_u32(r, 0x38),
            cash: read_i16(r, 0x26),
        })
    }

    pub fn shops(&self) -> Vec<ShopRecord> {
        self.rows(0x34A12, None, 0xA0, |r| ShopRecord {
            name: read_cstr(r, 0, 0x20),
            hash: read_u32(r, 0x38),
            scene_file: read_cstr(r, 0x40, 0x10),
            movie: read_cstr(r, 0x20, 0x18),
            kind: r[0x50],
            announced: r[0x51] != 0,
            requirement: (r[0x9C], read_u32(r, 0x74)),
            stage: r[0x9D],
            trigger: read_u32(r, 0x3C),
        })
    }

    pub fn messages(&self) -> Vec<MessageRecord> {
        self.rows(0x34A17, None, 0x14, |r| MessageRecord {
            name: self.string(read_u16(r, 0)),
            condition: r[2],
            category: r[3],
            urgent: r[4] == 1,
            icon: r[5],
            value: [read_u32(r, 8), read_u32(r, 0xC)],
            sender: read_u32(r, 0x10),
        })
    }

    pub fn challenges(&self) -> Vec<ChallengeRecord> {
        self.rows(0x34A1B, Some(crate::records::CHALLENGE), 0x18, |r| ChallengeRecord {
            name: self.string(read_u16(r, 0)),
            marker: self.string(read_u16(r, 2)),
            stage: read_i16(r, 4),
            condition: r[6],
            count: r[7],
            message: read_u32(r, 8),
            milestone: read_u32(r, 0xC),
            time: read_u32(r, 0x10) as i32,
            kind: r[0x14],
            slots: [r[0x15], r[0x16], r[0x17]],
        })
    }

    pub fn pickups(&self) -> Vec<PickupRecord> {
        self.rows(0x34A1E, Some(crate::records::PICKUP), 12, |r| PickupRecord {
            cash: read_u16(r, 0),
            condition: r[2],
            flag: r[3],
            value: read_u32(r, 4),
            trigger: read_u32(r, 8),
        })
    }

    /// The part cost table (0x34A1C).
    pub fn costs(&self) -> CostTable {
        self.body(0x34A1C).map(ob_formats::formats::parts::CostTable::parse).unwrap_or_default()
    }

    /// The performance packages' records (0x34A15), which ob-assets' `performance` reads.
    pub fn package_records(&self) -> Option<&'a [u8]> {
        self.body(0x34A15)
    }

    /// The tuning unlocks' records (0x34A1A), which ob-assets' `tuning` reads.
    pub fn tuning_records(&self) -> Option<&'a [u8]> {
        self.body(0x34A1A)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sponsor count above the five hash slots is clamped instead of reading past the 0x50-byte record.
    #[test]
    fn a_stage_clamps_the_sponsor_count() {
        let mut r = [0u8; 0x50];
        r[1] = 0xFF;
        for i in 0..5 {
            r[8 + 4 * i] = i as u8 + 1;
        }
        assert_eq!(StageRecord::read(&r).sponsors, [1, 2, 3, 4, 5]);
        r[1] = 2;
        assert_eq!(StageRecord::read(&r).sponsors, [1, 2]);
    }

    fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
        [&id.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), body].concat()
    }

    /// Names come from the pool, the overlay sees the table's kind and body, and a missing table is empty or an error.
    #[test]
    fn career_tables_look_names_up_and_take_the_overlay() {
        let mut sponsor = [0u8; 0x10];
        sponsor[0] = 2;
        let file = CareerFile(chunk(0x8003_4A10, &[chunk(0x34A1D, b"x\0NAME\0"), chunk(0x34A19, &sponsor)].concat()));
        fn overlay<'a>(kind: &str, body: &'a [u8], _: &[u8]) -> Cow<'a, [u8]> {
            if kind != crate::records::SPONSOR {
                return Cow::Borrowed(body);
            }
            let mut b = body.to_vec();
            b[2] = 9;
            Cow::Owned(b)
        }
        let t = file.tables(&overlay).unwrap();
        let s = &t.sponsors()[0];
        assert_eq!((s.name.as_str(), s.purse), ("NAME", 9));
        assert!(t.brands().is_empty() && t.events().is_err() && t.track_table().is_err());
        assert!(CareerFile(Vec::new()).tables(&overlay).is_err());
    }
}
