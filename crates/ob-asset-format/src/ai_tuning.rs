//! The AI tuning, chunk `0x34B00` of `GLOBAL/GLOBALB.BUN`, as `global/ai/tuning.toml` + `global/ai/tuning.bin`
//! (docs/modding/asset-format/roads-ai.md §3.6, §5.4): kind `ob.ai-tuning`.
//!
//! The record is 0xAE0 bytes and stored as it is (Eq2 by identity); the TOML holds the array descriptor. Unit
//! `global` takes it through the kind [`AI_TUNING`], a plug-in of the cars kind ([`crate::cars`]): the framework asks
//! [`claim`] about every top-level chunk `0x34B00` of `GLOBALB.BUN`. A body of any other size is not claimed and
//! stays whole in the residual.

use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::Tab;
use crate::roads_text::{BytesModel, top_level};
use crate::{Refusal, Rule};
use std::collections::BTreeMap;

pub const SCHEMA: &str = "ob.ai-tuning/1.";
pub const ID: u32 = 0x34B00;
pub const SIZE: usize = 0xAE0;
pub const DIR: &str = "global/ai/";
pub const TOML_ITEM: &str = "global/ai/tuning.toml";
pub const BIN_ITEM: &str = "global/ai/tuning.bin";

/// The descriptor file of a record.
pub fn tuning_text() -> String {
    format!(
        "schema = \"{SCHEMA}0\"\ntuning = {{ file = \"tuning.bin\", offset = 0, count = 1, layout = \"ai_tuning\" }}\n"
    )
}

/// The claim of a top-level chunk `id` at walk path `path`: the items (descriptor first) and their payloads.
pub fn claim(path: &str, id: u32, body: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    (id == ID && path == format!("0x{ID:08X}") && body.len() == SIZE)
        .then(|| vec![(TOML_ITEM.to_string(), tuning_text().into_bytes()), (BIN_ITEM.to_string(), body.to_vec())])
}

/// The record bytes the items stand for. Refused: RTE.1 (descriptor or size does not match the layout), CONV.x
/// (the text's own faults).
pub fn record(toml_text: &[u8], bin: &[u8]) -> Result<Vec<u8>, Refusal> {
    let src = std::str::from_utf8(toml_text).map_err(|_| Refusal::new(Rule::Conv1, "tuning.toml is not UTF-8"))?;
    let doc = crate::text::parse_toml(src)?;
    crate::text::check_schema(&doc, &[crate::text::Supported { kind: "ai-tuning", major: 1, minor: 0 }])?;
    let mut t = Tab::new(&doc, "tuning.toml");
    t.str("schema")?;
    let d = t.table("tuning")?.ok_or_else(|| Refusal::new(Rule::Conv5, "tuning.toml: `tuning` missing"))?;
    let mut dt = Tab::new(d, "tuning");
    let file = dt.str("file")?.unwrap_or("");
    let offset = dt.int("offset", 0, i64::from(u32::MAX), None)? as usize;
    let count = dt.int("count", 0, i64::from(u32::MAX), None)? as usize;
    let layout = dt.str("layout")?.unwrap_or("");
    dt.finish()?;
    t.finish()?;
    if file != "tuning.bin" || layout != "ai_tuning" || count != 1 {
        return Err(Refusal::new(Rule::Rte1, "the descriptor must be tuning.bin, layout ai_tuning, count 1"));
    }
    match bin.get(offset..).and_then(|b| b.get(..SIZE)) {
        Some(r) if offset % 4 == 0 => Ok(r.to_vec()),
        _ => Err(Refusal::new(Rule::Conv10, "the record lies outside tuning.bin or is misaligned")),
    }
}

/// Writes chunk `0x34B00` (header and body) from the items.
pub fn encode_chunk(items: &dyn ItemSet, out: &mut Vec<u8>) -> Result<(), String> {
    let t = items.get(TOML_ITEM).ok_or("no item tuning.toml")?;
    let b = items.get(BIN_ITEM).ok_or("no item tuning.bin")?;
    let body = record(&t, &b).map_err(|r| format!("{} {}", r.rule.id(), r.message))?;
    out.extend_from_slice(&ID.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(())
}

/// The kind: the AI tuning record of the global data, a plug-in of the cars kind.
pub struct AiTuning;
pub static AI_TUNING: AiTuning = AiTuning;

struct TuningSession;

impl Session for TuningSession {
    fn claim(&mut self, _file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        let entries = claim(c.path, c.id, c.body)?;
        let items =
            entries.iter().map(|(p, b)| Item { path: p.clone(), bytes: b.clone(), stored: p == BIN_ITEM }).collect();
        Some(Taken {
            claim: Claim::Decode {
                count: 1,
                items: entries.into_iter().map(|e| e.0).collect(),
                proof: Proof::Bytes,
                patches: vec![],
            },
            items,
        })
    }
}

impl Kind for AiTuning {
    fn name(&self) -> &'static str {
        "ai-tuning"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        4
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        Scope::new(&["global"]).files(&["GLOBAL/GLOBALB.BUN"]).chunks(Chunks::Ids(&[ID])).within("cars")
    }

    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(TuningSession))
    }

    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        _original: &str,
        _node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        encode_chunk(items, out)
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            for (id, body) in top_level(&f.bytes) {
                if claim(&format!("0x{id:08X}"), id, body).is_some() {
                    m.insert("tuning".to_string(), body.to_vec());
                }
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        if let (Some(t), Some(b)) = (items.get(TOML_ITEM), items.get(BIN_ITEM)) {
            m.insert("tuning".to_string(), record(&t, &b).map_err(|r| format!("{} {}", r.rule.id(), r.message))?);
        }
        Ok(Box::new(BytesModel(m)))
    }
}

#[cfg(test)]
mod tests;
