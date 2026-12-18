//! What the text forms of the route kinds share (docs/modding/asset-format/roads-ai.md §3): a field reader that
//! names the field it refused and refuses keys it does not know, the writers of floats and vectors, and the
//! importer's dictionary of game names ([`names`]).

use crate::float::{self, Allow};
use crate::names::NameRef;
use crate::{Refusal, Rule};
use ob_formats::formats::hash::bin_hash;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::OnceLock;

/// Floats in the original's data are kept exactly, whatever they hold.
pub(crate) const ANY: Allow = Allow { infinite: true, nan: true };

/// The reader of one TOML table: every key taken is marked; [`Tab::finish`] refuses the rest (CONV.4).
pub(crate) struct Tab<'a> {
    t: &'a toml::Table,
    what: String,
    used: Vec<&'a str>,
}

impl<'a> Tab<'a> {
    pub fn new(t: &'a toml::Table, what: impl Into<String>) -> Tab<'a> {
        Tab { t, what: what.into(), used: Vec::new() }
    }

    fn err(&self, rule: Rule, key: &str, msg: impl std::fmt::Display) -> Refusal {
        Refusal::new(rule, format!("{}: {msg}", self.what)).in_field(key)
    }

    /// The value of `key` as it stands.
    pub fn value(&mut self, key: &'a str) -> Option<&'a toml::Value> {
        self.get(key)
    }

    fn get(&mut self, key: &'a str) -> Option<&'a toml::Value> {
        self.used.push(key);
        self.t.get(key)
    }

    pub fn has(&self, key: &str) -> bool {
        self.t.contains_key(key)
    }

    /// An integer in `lo..=hi`; `default` when the key is absent (None: required).
    pub fn int(&mut self, key: &'a str, lo: i64, hi: i64, default: Option<i64>) -> Result<i64, Refusal> {
        match self.get(key) {
            None => default.ok_or_else(|| self.err(Rule::Conv5, key, "required field missing")),
            Some(v) => int_value(v, lo, hi).map_err(|m| self.err(Rule::Conv6, key, m)),
        }
    }

    pub fn f32(&mut self, key: &'a str, default: Option<f32>) -> Result<f32, Refusal> {
        match self.get(key) {
            None => default.ok_or_else(|| self.err(Rule::Conv5, key, "required field missing")),
            Some(v) => float::read_f32(v, ANY).map_err(|r| self.err(r.rule, key, r.message)),
        }
    }

    pub fn str(&mut self, key: &'a str) -> Result<Option<&'a str>, Refusal> {
        match self.get(key) {
            None => Ok(None),
            Some(toml::Value::String(s)) => Ok(Some(s)),
            Some(v) => Err(self.err(Rule::Conv6, key, format!("a string was expected, found {}", v.type_str()))),
        }
    }

    pub fn bool(&mut self, key: &'a str, default: bool) -> Result<bool, Refusal> {
        match self.get(key) {
            None => Ok(default),
            Some(toml::Value::Boolean(b)) => Ok(*b),
            Some(v) => Err(self.err(Rule::Conv6, key, format!("true or false was expected, found {}", v.type_str()))),
        }
    }

    /// An array of exactly `n` floats.
    pub fn floats<const N: usize>(&mut self, key: &'a str, default: Option<[f32; N]>) -> Result<[f32; N], Refusal> {
        match self.get(key) {
            None => default.ok_or_else(|| self.err(Rule::Conv5, key, "required field missing")),
            Some(v) => floats_value::<N>(v).map_err(|r| self.err(r.rule, key, r.message)),
        }
    }

    /// An array of exactly `N` integers in `lo..=hi`.
    pub fn ints<const N: usize>(
        &mut self,
        key: &'a str,
        lo: i64,
        hi: i64,
        default: Option<[i64; N]>,
    ) -> Result<[i64; N], Refusal> {
        match self.get(key) {
            None => default.ok_or_else(|| self.err(Rule::Conv5, key, "required field missing")),
            Some(toml::Value::Array(a)) if a.len() == N => {
                let mut o = [0i64; N];
                for (d, v) in o.iter_mut().zip(a) {
                    *d = int_value(v, lo, hi).map_err(|m| self.err(Rule::Conv6, key, m))?;
                }
                Ok(o)
            }
            Some(_) => Err(self.err(Rule::Conv6, key, format!("an array of {N} integers was expected"))),
        }
    }

    pub fn array(&mut self, key: &'a str, max: usize) -> Result<Option<&'a Vec<toml::Value>>, Refusal> {
        match self.get(key) {
            None => Ok(None),
            Some(toml::Value::Array(a)) if a.len() <= max => Ok(Some(a)),
            Some(toml::Value::Array(a)) => {
                Err(self.err(Rule::Conv12, key, format!("{} elements, at most {max}", a.len())))
            }
            Some(v) => Err(self.err(Rule::Conv6, key, format!("an array was expected, found {}", v.type_str()))),
        }
    }

    /// The elements of an array of tables.
    pub fn tables(&mut self, key: &'a str, max: usize) -> Result<Vec<&'a toml::Table>, Refusal> {
        let Some(a) = self.array(key, max)? else { return Ok(Vec::new()) };
        a.iter()
            .map(|v| v.as_table().ok_or_else(|| self.err(Rule::Conv6, key, "an array of tables was expected")))
            .collect()
    }

    pub fn table(&mut self, key: &'a str) -> Result<Option<&'a toml::Table>, Refusal> {
        match self.get(key) {
            None => Ok(None),
            Some(toml::Value::Table(t)) => Ok(Some(t)),
            Some(v) => Err(self.err(Rule::Conv6, key, format!("a table was expected, found {}", v.type_str()))),
        }
    }

    /// A `nameref` (§3.1): the hash it stands for (RTE.7).
    pub fn name(&mut self, key: &'a str) -> Result<Option<u32>, Refusal> {
        match self.str(key)? {
            None => Ok(None),
            Some(s) => nameref(s).map(Some).map_err(|r| self.err(r.rule, key, r.message)),
        }
    }

    /// A `hex:` run of exactly `n` bytes.
    pub fn hex(&mut self, key: &'a str, n: usize) -> Result<Option<Vec<u8>>, Refusal> {
        match self.str(key)? {
            None => Ok(None),
            Some(s) => match crate::cars::unhex(s) {
                Some(b) if b.len() == n => Ok(Some(b)),
                _ => Err(self.err(Rule::Conv6, key, format!("`hex:` text of exactly {n} bytes was expected"))),
            },
        }
    }

    /// Refuses the keys nothing took (outside `extras` and `ext`).
    pub fn finish(self) -> Result<(), Refusal> {
        self.done()
    }

    /// [`Tab::finish`] for a reader that is still needed.
    pub fn done(&self) -> Result<(), Refusal> {
        for k in self.t.keys() {
            if !self.used.contains(&k.as_str()) && k != "extras" && k != "ext" {
                return Err(Refusal::new(Rule::Conv4, format!("{}: unknown key", self.what)).in_field(k));
            }
        }
        Ok(())
    }
}

pub(crate) fn int_value(v: &toml::Value, lo: i64, hi: i64) -> Result<i64, String> {
    match v {
        toml::Value::Integer(i) if (lo..=hi).contains(i) => Ok(*i),
        toml::Value::Integer(i) => Err(format!("{i} is outside {lo}..={hi}")),
        other => Err(format!("an integer was expected, found {}", other.type_str())),
    }
}

pub(crate) fn floats_value<const N: usize>(v: &toml::Value) -> Result<[f32; N], Refusal> {
    match v {
        toml::Value::Array(a) if a.len() == N => {
            let mut o = [0f32; N];
            for (d, x) in o.iter_mut().zip(a) {
                *d = float::read_f32(x, ANY)?;
            }
            Ok(o)
        }
        _ => Err(Refusal::new(Rule::Conv6, format!("an array of {N} floats was expected"))),
    }
}

/// A `nameref` string as its hash: a name is hashed, `0x` + 8 upper-case hex digits is the hash (RTE.7).
pub(crate) fn nameref(s: &str) -> Result<u32, Refusal> {
    NameRef::parse(s).map(|n| n.hash()).map_err(|r| Refusal::new(Rule::Rte7, r.message))
}

// ---- writing ----------------------------------------------------------------------------------------------------

pub(crate) fn f(x: f32) -> String {
    float::write_f32(x)
}

pub(crate) fn vec<const N: usize>(v: &[f32; N]) -> String {
    let parts: Vec<String> = v.iter().map(|x| f(*x)).collect();
    format!("[{}]", parts.join(", "))
}

pub(crate) fn is_zero<const N: usize>(v: &[f32; N]) -> bool {
    v.iter().all(|x| x.to_bits() == 0)
}

/// The text of a name hash: the name when the dictionary knows it, else the hash.
pub(crate) fn name_text(h: u32) -> String {
    match names().get(&h) {
        Some(n) => crate::text::toml_string(n),
        None => crate::text::toml_string(&crate::names::format_hash32(h)),
    }
}

pub(crate) fn line(out: &mut String, args: std::fmt::Arguments<'_>) {
    out.write_fmt(args).expect("writing to a String");
    out.push('\n');
}

// ---- the dictionary ---------------------------------------------------------------------------------------------

/// The importer's dictionary of names (roads-ai.md §3.1), fixed per importer version: the barrier group names for
/// every track number, the marker names, `PCDEMO`, the neighbourhoods and `EV_nn`.
pub(crate) fn names() -> &'static HashMap<u32, String> {
    static NAMES: OnceLock<HashMap<u32, String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut d: HashMap<u32, String> = HashMap::new();
        let mut add = |s: String| {
            // A name that reads back as itself: a game name that does not start with `0x`.
            if crate::names::is_name(&s)
                && !s.starts_with("0x")
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                d.entry(bin_hash(&s)).or_insert(s);
            }
        };
        for n in 0..10_000 {
            add(format!("BARRIERS_{n}"));
            add(format!("PLAYER_BARRIERS_{n}"));
        }
        for n in 0..=255 {
            add(format!("BARRIERS_CAREER{n}"));
            add(format!("EV_{n:02}"));
        }
        add("PCDEMO".into());
        for dir in ["Forward", "Backward"] {
            for what in ["StartingPosition", "StartLine", "FinishLine"] {
                add(format!("{dir}{what}"));
            }
        }
        for k in 1..=3 {
            add(format!("SplitTimeBoundary{k}"));
        }
        for n in [
            "JACKSON_HEIGHTS",
            "PIGEON_PARK",
            "BEACON_HILL_EAST",
            "BEACON_HILL_WEST",
            "HOTELS",
            "FINANCE",
            "FORT_UNION",
            "EL_NORTE",
            "SOUTH_MARKET",
            "STADIUM",
            "AIRPORT",
            "COAL_HARBOUR_EAST",
            "COAL_HARBOUR_WEST",
        ] {
            add(n.into());
        }
        d
    })
}

/// Little-endian reads.
pub(crate) fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

pub(crate) fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

pub(crate) fn put_f32(out: &mut Vec<u8>, x: f32) {
    out.extend_from_slice(&x.to_bits().to_le_bytes());
}

pub(crate) fn put_u32(out: &mut Vec<u8>, x: u32) {
    out.extend_from_slice(&x.to_le_bytes());
}

pub(crate) fn put_u16(out: &mut Vec<u8>, x: u16) {
    out.extend_from_slice(&x.to_le_bytes());
}

/// Helpers of the kinds' tests: the reference install and the rebuild of a scaffolded file.
/// The model of a kind of this family: the bytes the engine's parser would be given, by name. Eq1 compares the
/// map made from the original with the map made from the items.
pub(crate) struct BytesModel(pub std::collections::BTreeMap<String, Vec<u8>>);

impl crate::graduate::Model for BytesModel {
    fn hash(&self) -> crate::digest::Digest {
        let mut buf = Vec::new();
        for (k, v) in &self.0 {
            buf.extend_from_slice(k.as_bytes());
            buf.push(0);
            buf.extend_from_slice(&(v.len() as u64).to_le_bytes());
            buf.extend_from_slice(v);
        }
        crate::digest::Alg::Xxh3_128.of(&buf)
    }
}

/// The chunks at the top level of `file`: `(id, body)`; stops at the first that does not fit.
pub(crate) fn top_level(file: &[u8]) -> Vec<(u32, &[u8])> {
    let mut v = Vec::new();
    let mut at = 0;
    while at + 8 <= file.len() {
        let (id, size) = (u32_at(file, at), u32_at(file, at + 4) as usize);
        let Some(body) = file.get(at + 8..at + 8 + size) else { break };
        v.push((id, body));
        at += 8 + size;
    }
    v
}

/// The id of a chunk path's last component (`0x80034147/0x0003414A`, `0x00034027#3` for a repeated id).
pub(crate) fn last_id(path: &str) -> Option<u32> {
    let last = path.rsplit('/').next()?.strip_prefix("0x")?;
    u32::from_str_radix(last.split('#').next()?, 16).ok()
}

#[cfg(test)]
pub(crate) mod testkit {
    use crate::Refusal;
    use crate::digest::Alg;
    #[allow(unused_imports)]
    use crate::graduate::Model as _;
    use crate::residual::{ChunkScaffold, Container, FileMap, Node, Source};
    use std::path::PathBuf;

    /// The game folder (`NFSU2_ROOT`) when this machine has one.
    pub fn install() -> Option<PathBuf> {
        let p = PathBuf::from(std::env::var_os("NFSU2_ROOT")?);
        p.join("TRACKS").is_dir().then_some(p)
    }

    /// The `ROUTES<R>` folders: (region, folder).
    pub fn regions(root: &std::path::Path) -> Vec<(String, PathBuf)> {
        let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(root.join("TRACKS"))
            .unwrap()
            .filter_map(|e| {
                let e = e.ok()?;
                let n = e.file_name().to_string_lossy().into_owned();
                n.strip_prefix("ROUTES").map(|r| (r.to_string(), e.path()))
            })
            .collect();
        v.sort();
        v
    }

    /// Decodes `files` of `unit` through `kind`'s composite, rebuilds every file from its map, the items and the kept
    /// bytes, and checks Eq1 (the original's model equals the open files'); returns (items, decoded nodes).
    pub fn kind_round(
        kind: &'static dyn crate::graduate::Kind,
        unit: &str,
        files: &[(&str, Vec<u8>)],
    ) -> (crate::graduate::MemItems, usize) {
        use crate::graduate::{Form, InputFile, MemItems, UnitInput};
        let input = UnitInput {
            unit,
            form: Form::Original,
            files: files
                .iter()
                .map(|(p, b)| InputFile {
                    path: p,
                    bytes: std::borrow::Cow::Borrowed(b),
                    original_size: b.len() as u64,
                    sha256: [0; 32],
                })
                .collect(),
        };
        let composite = crate::graduate::multi::compose(vec![kind]).unwrap();
        let d = composite.decode(&input).unwrap();
        let items = MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
        let mut decoded = 0;
        for (f, (_, orig)) in d.files.iter().zip(files) {
            let map = FileMap {
                original: f.original.clone(),
                original_size: orig.len() as u64,
                original_digest: Alg::Sha256.of(orig),
                container: f.container,
                content_size: f.content_size,
                content_digest: f.content_digest,
                nodes: f.nodes.clone(),
            };
            let enc = |n: &Node, out: &mut Vec<u8>| composite.encode(unit, &items, &f.original, n, out);
            let back = crate::residual::rebuild(&map, &Src { kept: &f.kept, enc: &enc }).unwrap();
            assert!(back == *orig, "{} rebuilds exactly", f.original);
            decoded += f.nodes.iter().filter(|n| n.fate == crate::residual::Fate::Decoded).count();
        }
        assert_eq!(composite.load_original(&input).unwrap().hash(), composite.load_open(unit, &items).unwrap().hash());
        (items, decoded)
    }

    pub fn chunk_id(path: &str) -> u32 {
        let last = path.rsplit('/').next().unwrap();
        u32::from_str_radix(last.trim_start_matches("0x").split('#').next().unwrap(), 16).unwrap()
    }

    struct Src<'a> {
        kept: &'a [u8],
        enc: &'a dyn Fn(&Node, &mut Vec<u8>) -> Result<(), String>,
    }

    impl Source for Src<'_> {
        fn kept(&self, _file: &str) -> Option<&[u8]> {
            Some(self.kept)
        }
        fn encode(&self, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
            (self.enc)(node, out)
        }
        fn copy_of(&self, _o: &str, _off: u64, _size: u64) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(crate::Rule::Res5, "no copies in this test"))
        }
    }

    /// Scaffolds `bytes` with `decide`, rebuilds it with `enc` and returns (the nodes, the rebuilt bytes).
    pub fn round_trip(
        name: &str,
        bytes: &[u8],
        decide: &mut dyn FnMut(&crate::residual::ChunkInfo) -> crate::residual::Claim,
        enc: &dyn Fn(&Node, &mut Vec<u8>) -> Result<(), String>,
    ) -> (Vec<Node>, Vec<u8>) {
        let sc = ChunkScaffold::build(bytes, "kept", decide).unwrap();
        let d = Alg::Xxh3_128.of(bytes);
        let map = FileMap {
            original: name.into(),
            original_size: bytes.len() as u64,
            original_digest: Alg::Sha256.of(bytes),
            container: Container::Chunks,
            content_size: bytes.len() as u64,
            content_digest: d,
            nodes: sc.nodes.clone(),
        };
        let back = crate::residual::rebuild(&map, &Src { kept: &sc.kept, enc }).unwrap();
        (sc.nodes, back)
    }
}
