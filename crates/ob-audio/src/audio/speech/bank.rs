use ob_formats::formats::viv::Viv;
pub use ob_formats::formats::speech_data::{
    Alternative, Constraint, Entry, Event, Step, parse_csi, parse_evt, parse_evt_switches, parse_idx,
};

#[derive(Clone, Debug, Default)]
pub struct Bank {
    pub big: String,
    pub entries: Vec<Entry>,
    pub events: Vec<Event>,
    /// Switch name → id (`.csi`).
    pub switches: Vec<(String, u32)>,
    /// The `.evt`'s switch table (0x7386A0): switch i fires event i.
    pub event_switches: Vec<String>,
}

impl Bank {
    /// The in-game speech bank for the game language `language` (0x484250:
    /// the language's bank of the table 0x7ECFA8, else English's, else the
    /// first in table order whose `.big` the archive or a loose file holds;
    /// `ob_formats::formats::speech_banks`), with its name.
    pub fn load_in_game(viv: &Viv, language: &str) -> Option<(&'static str, Bank)> {
        let name = ob_formats::formats::speech_banks::pick(language, |n| viv.find(n).is_some())?;
        Some((name, Bank::load(viv, name)?))
    }

    /// Load `speech/<name>.{evt,idx,csi}` from the archive.
    pub fn load(viv: &Viv, name: &str) -> Option<Bank> {
        let idx = viv.read(&format!("speech/{name}.idx"))?;
        let evt = viv.read(&format!("speech/{name}.evt"))?;
        let csi = viv.read(&format!("speech/{name}.csi"))?;
        let (events, event_switches) = parse_evt_switches(&evt);
        Some(Bank {
            big: format!("speech/{name}.big"),
            entries: parse_idx(&idx),
            events,
            switches: parse_csi(&csi),
            event_switches,
        })
    }

    /// Resolved entry key: low word id, high word selector (zero for an
    /// unqualified lookup). Keeping the selector here preserves the entry
    /// selected by 0x737030 through stream decoding at 0x737DD8/0x738A20.
    pub fn entry(&self, key: u32) -> Option<&Entry> {
        self.entry_index(key).map(|index| &self.entries[index])
    }

    /// Stable identity for the recent-line ring. Native candidate +4 is
    /// the resolved entry index, so different selectors must not collide.
    pub fn entry_index(&self, key: u32) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| u32::from(e.id) == key & 0xFFFF && (key >> 16 == 0 || u32::from(e.selector) == key >> 16))
    }

    /// The event switch `name` fires (0x7386A0: switch i → event i).
    pub fn switch_event(&self, name: &str) -> Option<&Event> {
        let i = self.event_switches.iter().position(|s| s == name)?;
        self.events.get(i)
    }

    /// 0x737030: a step's entry key for the request values.
    pub fn resolve_entry(&self, step: &Step, values: &[u32]) -> Option<u32> {
        let entry = u32::from(step.entry);
        match step.entry_mode {
            0 => self.entry(entry).map(|_| entry),
            1 => {
                let component = usize::from(step.entry_component).checked_sub(1)?;
                // 0x73709A reads a word, not a bit mask or log2.
                let selector = *values.get(component)? as u16;
                self.entries.iter().find(|e| u32::from(e.id) == entry && e.selector == selector)?;
                Some(entry | (u32::from(selector) << 16))
            }
            // Mode 2 addresses variants within one entry. Neither shipped
            // speech bank uses it; do not silently interpret it as mode 0.
            _ => None,
        }
    }

    /// 0x737230's record test for one step, without the recently played
    /// ring: 0x7371C0 (every key the step constrains by a request value
    /// must meet the entry's union of that key) and per record 0x736F30
    /// (constraint j against key j: the key a bit of the mask and, for a
    /// component 1.., of request value component − 1; 0 and 0xFE: any)
    /// and 0x737140 (the record enabled).
    pub fn fitting(&self, step: &Step, key: u32, values: &[u32]) -> Vec<usize> {
        let Some(entry) = self.entry(key) else {
            return Vec::new();
        };
        let value = |c: u8| values.get(c as usize - 1).copied().unwrap_or(0);
        let real = |c: u8| c != 0 && c != 0xFE && c != 0xFF;
        let quick = entry.unions.iter().enumerate().all(|(i, &u)| {
            step.constraints.get(i).is_none_or(|c| !real(c.component) || u & value(c.component) != 0)
        });
        if !quick {
            return Vec::new();
        }
        entry
            .records
            .iter()
            .enumerate()
            .filter(|(r, (_, keys))| {
                entry.enabled(*r)
                    && step.constraints.iter().enumerate().all(|(j, c)| {
                        let Some(&k) = keys.get(j) else { return false };
                        k < 32
                            && c.mask & (1 << k) != 0
                            && (!real(c.component) || value(c.component) & (1 << k) != 0)
                            && c.component != 0xFF
                    })
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// The records of event `event`'s first alternative that fit a
    /// request (no ring, no draws): the candidate set of 0x737230.
    pub fn select(&self, event: u16, values: &[u32]) -> Vec<usize> {
        let Some(ev) = self.events.iter().find(|e| e.id == event) else {
            return Vec::new();
        };
        self.event_candidates(ev, values).map_or_else(Vec::new, |c| c.1)
    }

    /// The first alternative's first step: its entry key and fitting
    /// records.
    pub fn event_candidates(&self, ev: &Event, values: &[u32]) -> Option<(u32, Vec<usize>)> {
        let step = ev.alternatives.first()?.steps.first()?;
        let key = self.resolve_entry(step, values)?;
        Some((key, self.fitting(step, key, values)))
    }

    /// The candidates of a switch tuple the game sets (`lines`): the event
    /// of the switch whose setter built it (0x7386A0 / 0x738630), its
    /// entry and the records that fit. `None` when the tuple is no
    /// setter's, or nothing fits.
    pub fn fit(&self, tuple: &[u32]) -> Option<(u32, Vec<usize>)> {
        let ev = self.switch_event(super::lines::switch_of(tuple)?)?;
        let (key, r) = self.event_candidates(ev, tuple)?;
        (!r.is_empty()).then_some((key, r))
    }

    /// The bank's name (`UG2_Speech`): the stem of its `.big`.
    pub fn name(&self) -> &str {
        let n = self.big.rsplit('/').next().unwrap_or(&self.big);
        n.rsplit_once('.').map_or(n, |x| x.0)
    }

    /// A mod pack's replacement for record `record` of the entry `id` (`audio/speech/<bank>/<id>_<record>.<ext>`,
    /// docs/modding/pack-sounds.md): the file's samples in −1..1, mono or stereo, at its rate. The line is picked as
    /// the original picks it (selection runs on the original's records); only what is played changes. None with no pack
    /// that has the line, or a file that does not decode (logged once).
    fn pack_line(&self, id: u16, record: usize) -> Option<crate::audio::schl::Pcm> {
        use ob_assets::mod_packs::sounds;
        let roots = ob_assets::mod_packs::overlay_roots();
        if roots.is_empty() {
            return None;
        }
        let name = self.name();
        let (pack, file) = sounds::speech_files(&roots, name).remove(&(u32::from(id), record as u32))?;
        match sounds::load(&file) {
            Ok(l) => {
                static SAID: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());
                let mut said = SAID.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if !said.contains(&file) {
                    said.push(file.clone());
                    log::info!("speech {name} {id:#x}/{record}: replaced by {} from mod pack {pack}", file.display());
                }
                Some(crate::audio::schl::Pcm { rate: l.rate, channels: l.channels as u8, samples: l.samples.to_vec() })
            }
            Err(e) => {
                log::warn!("speech {name} {id:#x}/{record}: {} of mod pack {pack} cannot be played ({e}); the original line plays", file.display());
                None
            }
        }
    }

    /// Read and decode record `r` of entry `entry`.
    pub fn decode(&self, viv: &Viv, entry: u32, r: usize) -> Option<crate::audio::schl::Pcm> {
        let e = self.entry(entry)?;
        if let Some(p) = self.pack_line(e.id, r) {
            return Some(p);
        }
        let (off, size) = e.range(r)?;
        let ve = viv.find(&self.big)?;
        let data = viv.read_range(ve, off as u64, size as usize)?;
        let len = crate::audio::schl::stream_len(&data)?;
        crate::audio::schl::decode(&data[..len])
    }
}
