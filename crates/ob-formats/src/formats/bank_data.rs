//! The data of a sound bank as the audio engine uses it: its samples, event modules and events. The parser of the
//! original's bank image is [`super::abk`]; the loader is in `ob-asset-format` (`audio::bank_tables`).

/// One sample of a bank (a "PT" header, 0x727A46).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleInfo {
    /// Tag 0x84 (default 22050).
    pub rate: u32,
    /// Tag 0x82 (default 1).
    pub channels: u8,
    /// Tag 0xA0 (default 10: EA-XA, 0x728DF9 class 2).
    pub codec: u8,
    /// Tag 0x85.
    pub samples: u32,
    /// Tag 0x88: the data's offset from the bank (flags tag 0x8C 0 or 4).
    pub data: usize,
    /// Tags 0x86 / 0x87 (not read by 0x727A46).
    pub loop_start: Option<i32>,
    pub loop_length: Option<i32>,
}

/// One event module: its compiled graph and the data after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    /// Record offset (the event table names it as offset + 4).
    pub record: usize,
    pub code: (usize, usize),
    /// Instance size (+0x30): the data from the code's end is its template.
    pub size: usize,
    /// Template offsets (+0x3C on) the loader stores the bank's base at: the sound-player (node 27) states.
    pub players: Vec<usize>,
}

/// One entry of the event table (+0x38): `{record + 4, name block, type}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// The name from the block's +4 (`FX_TURBO_01`, `PlayCommonSample`).
    pub name: String,
    /// The module whose record the entry names (its position among the module records).
    pub module: usize,
    /// The entry's third word. Not read by the library's loader; its meaning is **open** (0 in the sound banks of the
    /// reference install).
    pub kind: u32,
}

/// What the parser reads of a bank image.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    /// The BNKl table's offset in the image (header +0x18).
    pub bank: usize,
    /// One entry per BNKl slot: `None` for a slot whose offset is 0, past the image or whose header is not "PT".
    pub samples: Vec<Option<SampleInfo>>,
    pub modules: Vec<Module>,
    pub events: Vec<Event>,
}
