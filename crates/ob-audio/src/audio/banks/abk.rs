//! The game's sound banks (`.abk`, "ABKC"): event modules (compiled
//! AEMS graphs) followed by a "BNKl" bank of EA-XA samples. Parsed as
//! the audio library does (0x7212E5 for the modules, 0x727669 / 0x727A46
//! / 0x72AAF8 for the bank), decoded by 0x734AFF.
//!
//! Header: +0x00 "ABKC", +0x0A u16 module count, +0x14 file size, +0x18
//! the bank's offset, +0x1C the first module record, +0x30 / +0x34 / +0x38
//! the call relocations, the pointer relocations and the event table.

pub use crate::audio::codec::eaxa::decode_eaxa;
use ob_formats::formats::bundle::read_u32;

pub use ob_formats::formats::abk::{Module, SampleInfo, tags};

#[derive(Clone, Debug, Default)]
pub struct Bank {
    pub data: Vec<u8>,
    pub bank: usize,
    pub samples: Vec<Option<SampleInfo>>,
    pub modules: Vec<Module>,
    /// Event name → module index.
    pub events: Vec<(String, usize)>,
    /// Sounds of mod packs laid over the bank's slots (`replace_slot`): the samples at the 16-bit scale, one channel.
    pub replaced: std::collections::HashMap<usize, std::sync::Arc<[f32]>>,
}

impl Bank {
    pub fn parse(data: Vec<u8>) -> Option<Bank> {
        let i = ob_formats::formats::abk::Index::parse(&data)?;
        Some(Bank {
            bank: i.bank,
            samples: i.samples,
            modules: i.modules,
            events: i.events.into_iter().map(|e| (e.name, e.module)).collect(),
            data,
            replaced: Default::default(),
        })
    }

    pub fn module(&self, event: &str) -> Option<&Module> {
        self.events.iter().find(|e| e.0 == event).map(|e| &self.modules[e.1])
    }

    /// The sound list a module's first sound player picks from (node 27,
    /// 0x720D57: its state's +4, a bank-relative pointer the loader
    /// relocates): count, then 12-byte entries {u8 kind, …, u32 bank
    /// sample at +4, …}. The state sits at the template's player offset
    /// (the instance is the template copied from the code's end).
    pub fn sound_list(&self, m: &Module) -> Vec<(u8, u32)> {
        let Some(&player) = m.players.first() else { return Vec::new() };
        let at = m.code.1 + player + 4;
        let Some(list) = self.data.get(at..at + 4).map(|w| read_u32(w, 0) as usize) else { return Vec::new() };
        if list + 4 > self.data.len() {
            return Vec::new();
        }
        // (fuzz: no more entries than the file holds, not 4 G iterations)
        let n = (read_u32(&self.data, list) as usize).min((self.data.len() - list - 4) / 12);
        (0..n)
            .filter_map(|i| {
                let e = list + 4 + i * 12;
                (e + 12 <= self.data.len()).then(|| (self.data[e], read_u32(&self.data, e + 4)))
            })
            .collect()
    }

    /// Puts a mod pack's sound in place of slot `slot` (docs/modding/pack-sounds.md): one channel at `rate`, samples at the
    /// 16-bit scale. The voice that plays the slot is unchanged (its volume, positioning and envelope come from the
    /// event); the slot loops whole when the original slot loops. False when the bank has no such sound.
    pub fn replace_slot(&mut self, slot: usize, rate: u32, pcm: std::sync::Arc<[f32]>) -> bool {
        let Some(Some(info)) = self.samples.get_mut(slot) else { return false };
        let loops = info.loop_length.is_some();
        let n = pcm.len().min(i32::MAX as usize);
        info.rate = rate;
        info.channels = 1;
        info.codec = 10;
        info.samples = n as u32;
        info.data = 0;
        (info.loop_start, info.loop_length) = if loops { (Some(0), Some(n as i32)) } else { (None, None) };
        self.replaced.insert(slot, pcm);
        true
    }

    /// A sample decoded to floats at 16-bit scale.
    pub fn decode(&self, index: usize) -> Option<(SampleInfo, Vec<f32>)> {
        if let Some(pcm) = self.replaced.get(&index) {
            return Some((self.samples.get(index)?.clone()?, pcm.to_vec()));
        }
        let s = self.samples.get(index)?.clone()?;
        if s.codec != 10 || s.channels != 1 {
            return None;
        }
        let at = self.bank + s.data;
        Some((s.clone(), decode_eaxa(self.data.get(at..)?, s.samples as usize)))
    }
}

