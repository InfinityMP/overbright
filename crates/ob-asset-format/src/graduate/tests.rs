use super::*;
use crate::import::tests::{make_tree, opts};
use crate::import::{Outcome, import, read_record};
use crate::mount::BaseSet;
use crate::residual::{ChunkScaffold, Claim, Proof};
use ob_core::game_fs::Layer;
use ob_testkit::Scratch;

#[derive(PartialEq)]
enum Flaw {
    None,
    /// The loader of the items answers another model than the original's parser.
    Model,
    /// The encoder writes other bytes than the decoder read.
    Encoder,
}

/// A kind over synthetic chunk files: every leaf chunk of id 0x100 is a "part" (an item `<dir>/NNNN.bin` holding
/// the chunk's body); everything else is kept. No game data.
struct Parts {
    units: &'static [&'static str],
    version: u32,
    dir: &'static str,
    flaw: Flaw,
}

static GOOD: Parts = Parts { units: &["cars-PEUGOT"], version: 1, dir: "parts", flaw: Flaw::None };
static GOOD_V2: Parts = Parts { units: &["cars-PEUGOT"], version: 2, dir: "parts2", flaw: Flaw::None };
static BAD_MODEL: Parts = Parts { units: &["cars-PEUGOT"], version: 1, dir: "parts", flaw: Flaw::Model };
static BAD_ENCODER: Parts = Parts { units: &["cars-PEUGOT"], version: 1, dir: "parts", flaw: Flaw::Encoder };

struct Bodies(Vec<Vec<u8>>);

impl Model for Bodies {
    fn hash(&self) -> Digest {
        let mut b = Vec::new();
        for p in &self.0 {
            b.extend_from_slice(&(p.len() as u32).to_le_bytes());
            b.extend_from_slice(p);
        }
        Alg::Xxh3_128.of(&b)
    }
}

/// The 0x100 chunks of a chunk file, in file order.
fn parts_of(bytes: &[u8], out: &mut Vec<Vec<u8>>) {
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let id = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let n = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        if at + 8 + n > bytes.len() {
            break;
        }
        let body = &bytes[at + 8..at + 8 + n];
        if id & 0x8000_0000 != 0 {
            parts_of(body, out);
        } else if id == 0x100 {
            out.push(body.to_vec());
        }
        at += 8 + n;
    }
}

crate::cooked_type! {
    pub struct PartsSum { pub count: u32, pub bytes: u64 }
}

/// The cook of a graduated unit: how many parts and how many bytes (read through the recording handle).
struct PartsCook;

impl crate::cooked::Cook for PartsCook {
    type Model = PartsSum;
    const KIND: &'static str = "parts";
    const COOKER: u32 = 1;
    fn cook(&self, _unit: &str, rec: &crate::cooked::Recorder) -> Result<PartsSum, String> {
        let (mut count, mut bytes) = (0, 0);
        while let Some(b) = rec.read(&format!("parts/{count:04}.bin")) {
            count += 1;
            bytes += b.len() as u64;
        }
        Ok(PartsSum { count, bytes })
    }
}

impl Kind for Parts {
    fn estimate(&self, _unit: &str, file: &estimate::EstFile) -> estimate::Growth {
        estimate::measured(file, &[], 3_000)
    }
    fn cook_jobs(&self, unit: &str) -> Vec<Box<dyn crate::cooked::CookJob>> {
        vec![Box::new(crate::cooked::Job { cook: PartsCook, unit: unit.to_string() })]
    }
    fn name(&self) -> &'static str {
        "parts"
    }
    fn since_epoch(&self) -> u32 {
        2
    }
    fn version(&self) -> u32 {
        self.version
    }
    fn scope(&self) -> multi::Scope {
        multi::Scope::new(self.units)
    }
    fn decode(&self, input: &UnitInput) -> Result<Decoded, String> {
        self.decode_plugged(input, &multi::NoPlug)
    }
    fn decode_plugged(&self, input: &UnitInput, plug: &dyn multi::Plug) -> Result<Decoded, String> {
        let mut d = Decoded::default();
        let mut n = 0;
        for f in &input.files {
            let sc = ChunkScaffold::build(&f.bytes, "kept", &mut |c| {
                if let Some(claim) = plug.claim(f, c) {
                    return claim;
                }
                if c.id == 0x100 && !c.is_container {
                    let item = format!("{}/{n:04}.bin", self.dir);
                    n += 1;
                    d.items.push(Item { path: item.clone(), bytes: c.body.to_vec(), stored: true });
                    Claim::Decode { count: 1, items: vec![item], proof: Proof::Bytes, patches: vec![] }
                } else {
                    Claim::Default
                }
            })
            .map_err(|r| r.to_string())?;
            d.files.push(DecodedFile {
                original: f.path.to_string(),
                container: Container::Chunks,
                content_size: f.bytes.len() as u64,
                content_digest: Alg::Xxh3_128.of(&f.bytes),
                nodes: sc.nodes,
                kept: sc.kept,
            });
        }
        Ok(d)
    }
    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        _file: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let body = items.get(&node.items[0]).ok_or("no item")?;
        out.extend_from_slice(&0x100u32.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        if self.flaw == Flaw::Encoder {
            let last = out.len() - 1;
            out[last] ^= 1;
        }
        Ok(())
    }
    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut v = Vec::new();
        for f in &input.files {
            parts_of(&f.bytes, &mut v);
        }
        Ok(Box::new(Bodies(v)))
    }
    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut v: Vec<Vec<u8>> =
            items.paths().iter().filter(|p| p.starts_with("parts")).map(|p| items.get(p).unwrap().to_vec()).collect();
        if self.flaw == Flaw::Model {
            v.push(vec![0]);
        }
        Ok(Box::new(Bodies(v)))
    }
}

fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
    let mut v = id.to_le_bytes().to_vec();
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

fn geometry() -> Vec<u8> {
    let mut inner = chunk(0x100, b"first part");
    inner.extend(chunk(0x200, b"not a part"));
    inner.extend(chunk(0x100, &[7u8; 300]));
    let mut f = chunk(0x8013_4000, &inner);
    f.extend(chunk(0, &[0; 12]));
    f.extend(chunk(0x100, b"third"));
    f.extend_from_slice(&[1, 2, 3]);
    f
}

/// A fake install whose `CARS/PEUGOT` holds two chunk files, imported at stage 0.
fn fixture(name: &str) -> (Scratch, PathBuf, PathBuf, PathBuf) {
    let s = Scratch::new(name);
    let game = s.path().join("game");
    let base = s.path().join("base");
    make_tree(&game);
    std::fs::write(game.join("CARS/PEUGOT/GEOMETRY.BIN"), geometry()).unwrap();
    std::fs::write(game.join("CARS/PEUGOT/TEXTURES.BIN"), chunk(0x100, b"textures part")).unwrap();
    let Outcome::Done { dir, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    (s, game, base, dir)
}

fn go(kind: &'static dyn Kind) -> GradOptions<'static> {
    GradOptions { kinds: vec![kind], threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() }
}

fn ropts(kind: &'static dyn Kind) -> crate::import::Options<'static> {
    crate::import::Options { kinds: vec![kind], ..opts(vec![]) }
}

#[test]
fn a_registered_kind_is_never_newer_than_the_epoch() {
    for k in builtin() {
        assert!(k.since_epoch() <= import::EPOCH, "{} needs epoch {}", k.name(), k.since_epoch());
    }
}

#[test]
fn the_plan_names_what_graduates() {
    let (_s, _g, _b, set) = fixture("grad-plan");
    let plan = plan(&set, &[&GOOD]).unwrap();
    let of = |u: &str| plan.iter().find(|(n, _)| n == u).unwrap().1.clone();
    assert_eq!(of("cars-PEUGOT"), Step::Graduate { kind: "parts" });
    assert_eq!(of("global"), Step::Kept);
}

#[test]
fn a_unit_graduates_verifies_mounts_and_gives_the_originals_bytes() {
    let (_s, game, _b, set) = fixture("grad-ok");
    let before = std::fs::read(set.join("import.toml")).unwrap();
    let rep = graduate(&set, &go(&GOOD), &|_| {}).unwrap();
    assert_eq!(rep.graduated, ["cars-PEUGOT"]);
    assert!(rep.failed.is_empty());
    let rec = read_record(&set).unwrap();
    let u = &rec.units["cars-PEUGOT"];
    assert!(u.decoded && u.version == 1 && u.kind.as_deref() == Some("parts") && u.model.is_some());
    assert!(!rec.units["global"].decoded);
    assert_eq!(rec.epoch, import::EPOCH);
    let text = std::fs::read_to_string(set.join("import.toml")).unwrap();
    assert!(text.contains("state = \"decoded\"") && text.contains("proof = { bytes = 4,"), "{text}");
    assert_ne!(before, text.as_bytes());
    assert!(crate::import::verify_with(&set, 2, &[&GOOD], &|_| {}).unwrap().is_empty());
    // Items are open files in the bundle; the kept file holds only what no reader claimed.
    let b = open_unit(&set, "cars-PEUGOT").unwrap();
    assert_eq!(b.get("parts/0001.bin").map(|e| e.size), Some(300));
    assert!(b.get(&kept_path("CARS/PEUGOT/GEOMETRY.BIN")).is_some());
    assert!(b.get(&kept_path("CARS/PEUGOT/TEXTURES.BIN")).is_none(), "an all-bytes file keeps nothing");
    // The mounted set answers the original's bytes by rebuilding them.
    let m = BaseSet::open_with(&set, None, &[&GOOD]).unwrap();
    for f in ["CARS/PEUGOT/GEOMETRY.BIN", "CARS/PEUGOT/TEXTURES.BIN"] {
        assert_eq!(&*m.get(f).unwrap(), &std::fs::read(game.join(f)).unwrap()[..], "{f}");
        assert!(m.digest(f).is_some());
    }
    // Nothing of another unit changed.
    assert_eq!(&*m.get("GLOBAL/GLOBALB.LZC").unwrap(), b"global b");
}

#[test]
fn graduation_is_deterministic() {
    let digest = |n: &str| {
        let (_s, _g, _b, set) = fixture(n);
        graduate(&set, &go(&GOOD), &|_| {}).unwrap();
        read_record(&set).unwrap().bundles["cars-PEUGOT"]
    };
    assert_eq!(digest("grad-det-a"), digest("grad-det-b"));
}

#[test]
fn a_failed_proof_leaves_the_unit_as_it_was() {
    for (kind, rule) in [(&BAD_MODEL as &'static dyn Kind, Rule::Imp3), (&BAD_ENCODER, Rule::Imp4)] {
        let (_s, _g, _b, set) = fixture("grad-fail");
        let (rec0, bundle0) = (
            std::fs::read(set.join("import.toml")).unwrap(),
            std::fs::read(set.join("bundles/cars-PEUGOT.obz")).unwrap(),
        );
        let rep = graduate(&set, &go(kind), &|_| {}).unwrap();
        assert!(rep.graduated.is_empty());
        assert_eq!(rep.failed.len(), 1);
        assert_eq!(rep.failed[0].1.rule, rule, "{}", rep.failed[0].1);
        assert_eq!(std::fs::read(set.join("import.toml")).unwrap(), rec0);
        assert_eq!(std::fs::read(set.join("bundles/cars-PEUGOT.obz")).unwrap(), bundle0);
        assert!(!set.join("bundles/cars-PEUGOT.obz.new").exists());
        assert!(!read_record(&set).unwrap().units["cars-PEUGOT"].decoded);
        assert!(crate::import::verify(&set, 2, &|_| {}).unwrap().is_empty());
        assert!(!in_progress(&set));
    }
}

#[test]
fn damage_to_a_graduated_unit_is_found_and_repaired_from_the_game_folder() {
    let (_s, game, _b, set) = fixture("grad-repair");
    graduate(&set, &go(&GOOD), &|_| {}).unwrap();
    let p = set.join("bundles/cars-PEUGOT.obz");
    let good = std::fs::read(&p).unwrap();
    let mut bad = good.clone();
    let i = bad.windows(10).position(|w| w == b"first part").unwrap();
    bad[i] ^= 1;
    std::fs::write(&p, &bad).unwrap();
    let d = crate::import::verify_with(&set, 2, &[&GOOD], &|_| {}).unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].0, "cars-PEUGOT");
    assert_eq!(d[0].1.rule, Rule::Lay3);
    let fixed = crate::import::repair(&set, &game, &ropts(&GOOD), &|_| {}).unwrap();
    assert_eq!(fixed, ["cars-PEUGOT"]);
    assert_eq!(std::fs::read(&p).unwrap(), good, "the re-derived bundle differs");
    // A game folder with other files cannot repair it.
    std::fs::write(&p, &bad).unwrap();
    std::fs::write(game.join("GLOBAL/GlobalB.lzc"), b"changed").unwrap();
    assert_eq!(crate::import::repair(&set, &game, &ropts(&GOOD), &|_| {}).unwrap_err().rule, Rule::Lay3);
}

#[test]
fn a_changed_decoder_re_derives_a_graduated_unit_from_the_set_itself() {
    let (_s, game, _b, set) = fixture("grad-regrad");
    graduate(&set, &go(&GOOD), &|_| {}).unwrap();
    assert_eq!(
        plan(&set, &[&GOOD_V2]).unwrap().iter().find(|(u, _)| u == "cars-PEUGOT").unwrap().1,
        Step::Regraduate { kind: "parts", from: 1, to: 2 }
    );
    // The game folder is not needed: the content is rebuilt from the items and the residual.
    std::fs::remove_dir_all(&game).unwrap();
    let rep = graduate(&set, &go(&GOOD_V2), &|_| {}).unwrap();
    assert_eq!(rep.graduated, ["cars-PEUGOT"], "{:?}", rep.failed);
    let b = open_unit(&set, "cars-PEUGOT").unwrap();
    assert!(b.get("parts2/0000.bin").is_some() && b.get("parts/0000.bin").is_none());
    assert_eq!(read_record(&set).unwrap().units["cars-PEUGOT"].version, 2);
    assert!(crate::import::verify_with(&set, 2, &[&GOOD_V2], &|_| {}).unwrap().is_empty());
    // Current: nothing left to do.
    assert!(graduate(&set, &go(&GOOD_V2), &|_| {}).unwrap().graduated.is_empty());
}

#[test]
fn a_set_graduated_by_an_unknown_kind_is_refused() {
    let (_s, _g, _b, set) = fixture("grad-unknown");
    graduate(&set, &go(&GOOD), &|_| {}).unwrap();
    assert_eq!(BaseSet::open_with(&set, None, &[]).err().unwrap().rule, Rule::Ver4);
    assert_eq!(graduate(&set, &GradOptions { kinds: vec![], ..go(&GOOD) }, &|_| {}).unwrap_err().rule, Rule::Ver4);
}

#[test]
fn a_stop_between_the_renames_is_finished_and_an_unfinished_preparation_removed() {
    let (_s, _g, _b, set) = fixture("grad-crash");
    let rec = read_record(&set).unwrap();
    let files = unit_files(&rec, "cars-PEUGOT");
    let b = open_unit(&set, "cars-PEUGOT").unwrap();
    let input = read_input(&rec, "cars-PEUGOT", &b, None, true).unwrap();
    let p = prepare(&GOOD, &input, &set, &|_| {}).unwrap();
    drop(input);
    drop(b);
    drop(files);
    // Stopped after the preparation: nothing was committed; a mount is not refused and recovery removes the files.
    assert!(!in_progress(&set));
    assert!(recover(&set).unwrap());
    assert!(!p.new_bundle.exists());
    // Stopped after the journal, before any rename: recovery finishes the commit.
    let b = open_unit(&set, "cars-PEUGOT").unwrap();
    let input = read_input(&rec, "cars-PEUGOT", &b, None, true).unwrap();
    let p = prepare(&GOOD, &input, &set, &|_| {}).unwrap();
    drop(input);
    drop(b);
    let text = with_unit(read_text(&set).unwrap(), &p, "test").unwrap();
    std::fs::write(set.join("import.toml.new"), text).unwrap();
    std::fs::write(set.join(JOURNAL), "unit=cars-PEUGOT\n").unwrap();
    assert!(in_progress(&set));
    assert_eq!(BaseSet::open_with(&set, None, &[&GOOD]).err().unwrap().rule, Rule::Lay3);
    assert!(recover(&set).unwrap());
    assert!(!in_progress(&set));
    assert!(read_record(&set).unwrap().units["cars-PEUGOT"].decoded);
    assert!(crate::import::verify_with(&set, 2, &[&GOOD], &|_| {}).unwrap().is_empty());
    // Stopped between the two renames: the bundle is new, import.toml still old.
    let (_s2, _g2, _b2, set2) = fixture("grad-crash2");
    let rec2 = read_record(&set2).unwrap();
    let b = open_unit(&set2, "cars-PEUGOT").unwrap();
    let input = read_input(&rec2, "cars-PEUGOT", &b, None, true).unwrap();
    let p = prepare(&GOOD, &input, &set2, &|_| {}).unwrap();
    drop(input);
    drop(b);
    std::fs::write(set2.join("import.toml.new"), with_unit(read_text(&set2).unwrap(), &p, "test").unwrap()).unwrap();
    std::fs::write(set2.join(JOURNAL), "unit=cars-PEUGOT\n").unwrap();
    std::fs::rename(&p.new_bundle, set2.join("bundles/cars-PEUGOT.obz")).unwrap();
    assert!(recover(&set2).unwrap());
    assert!(crate::import::verify_with(&set2, 2, &[&GOOD], &|_| {}).unwrap().is_empty());
}

#[test]
fn a_second_graduation_of_one_set_is_refused_while_the_first_runs() {
    let (_s, _g, _b, set) = fixture("grad-lock");
    let _l = Lock::take(&set).unwrap();
    assert_eq!(graduate(&set, &go(&GOOD), &|_| {}).unwrap_err().rule, Rule::Lay3);
}

#[test]
fn only_the_asked_units_and_kinds_graduate() {
    let (_s, _g, _b, set) = fixture("grad-only");
    let rep = graduate(&set, &GradOptions { only_kinds: vec!["other".into()], ..go(&GOOD) }, &|_| {}).unwrap();
    assert!(rep.graduated.is_empty());
    let rep = graduate(&set, &GradOptions { only_units: vec!["cars-PEUGOT".into()], ..go(&GOOD) }, &|_| {}).unwrap();
    assert_eq!(rep.graduated.len(), 1);
}

#[test]
fn the_cook_step_makes_the_entries_a_load_would_need() {
    use crate::cooked::{CookedStore, SetView, Target, cook_set};
    let (s, _g, _b, set) = fixture("grad-cook");
    let store = CookedStore::new(s.path().join("cooked"));
    // Nothing graduated: nothing to cook.
    assert_eq!(cook_set(&set, &store, &[&GOOD], Target::Desktop, &|_| {}).unwrap(), (vec![], vec![]));
    graduate(&set, &go(&GOOD), &|_| {}).unwrap();
    let (cooked, hits) = cook_set(&set, &store, &[&GOOD], Target::Desktop, &|_| {}).unwrap();
    assert_eq!((cooked, hits), (vec!["parts/cars-PEUGOT".to_string()], vec![]));
    // The load: a hit, equal to a fresh cook, with nothing read from the items.
    let view = SetView::open(&set).unwrap();
    let m = store.lookup(&PartsCook, "cars-PEUGOT", Target::Desktop, &view, true).unwrap();
    assert_eq!(m, PartsSum { count: 4, bytes: 10 + 300 + 5 + 13 });
    assert_eq!(
        cook_set(&set, &store, &[&GOOD], Target::Desktop, &|_| {}).unwrap().1,
        vec!["parts/cars-PEUGOT".to_string()]
    );
    // A re-derived unit (new item names) is not a hit any more.
    graduate(&set, &go(&GOOD_V2), &|_| {}).unwrap();
    let view = SetView::open(&set).unwrap();
    assert!(store.lookup(&PartsCook, "cars-PEUGOT", Target::Desktop, &view, true).is_err());
}

#[test]
fn a_unit_load_is_timed_on_both_sides_and_gives_the_same_model() {
    let (_s, _g, _b, set) = fixture("grad-bench");
    let before = bench_unit(&set, "cars-PEUGOT", &[&GOOD]).unwrap();
    assert!(!before.open_files);
    graduate(&set, &go(&GOOD), &|_| {}).unwrap();
    let after = bench_unit(&set, "cars-PEUGOT", &[&GOOD]).unwrap();
    assert!(after.open_files);
    assert_eq!(before.model, after.model, "Eq1: the same model from the kept bytes and from the open files");
    assert!(bench_unit(&set, "global", &[&GOOD]).is_err());
}

// ---- several kinds in one unit -------------------------------------------------------------------------------------

use multi::{Chunks, Scope, Session, Taken};

/// A chunk kind over the synthetic files: it takes the leaf chunks of one id into items `<dir>/NNNN.bin`.
struct Pick {
    name: &'static str,
    version: u32,
    dir: &'static str,
    id: u32,
    scope: Scope,
}

const GEO: &[&str] = &["CARS/PEUGOT/GEOMETRY.BIN"];
static PA: Pick = Pick {
    name: "pa",
    version: 1,
    dir: "pa",
    id: 0x100,
    scope: Scope::new(&["cars-PEUGOT"]).files(GEO).chunks(Chunks::Ids(&[0x100])),
};
static PA2: Pick = Pick { version: 2, ..PA };
static PB: Pick = Pick {
    name: "pb",
    version: 1,
    dir: "pb",
    id: 0x200,
    scope: Scope::new(&["cars-PEUGOT"]).files(GEO).chunks(Chunks::Ids(&[0x200])),
};
/// Another kind on the same chunks as `PA`.
static CLASH: Pick = Pick { name: "clash", ..PA };
/// A plug-in of the whole-file kind `Parts`, on the chunks of id 0x200.
static PLUG: Pick = Pick {
    name: "plug",
    version: 1,
    dir: "plug",
    id: 0x200,
    scope: Scope::new(&["cars-PEUGOT"]).files(GEO).chunks(Chunks::Ids(&[0x200])).within("parts"),
};
/// The same, but its scope is wider than its host's.
static PLUG_WIDE: Pick = Pick { scope: Scope::new(&["cars-*"]).files(GEO).chunks(Chunks::Ids(&[0x200])).within("parts"), ..PLUG };

struct PickSession<'a>(&'a Pick, u32);

impl Session for PickSession<'_> {
    fn claim(&mut self, _f: &InputFile, c: &crate::residual::ChunkInfo) -> Option<Taken> {
        if c.id != self.0.id || c.is_container {
            return None;
        }
        let item = format!("{}/{:04}.bin", self.0.dir, self.1);
        self.1 += 1;
        Some(Taken {
            claim: Claim::Decode { count: 1, items: vec![item.clone()], proof: Proof::Bytes, patches: vec![] },
            items: vec![Item { path: item, bytes: c.body.to_vec(), stored: true }],
        })
    }
}

fn bodies_of(bytes: &[u8], id: u32, out: &mut Vec<Vec<u8>>) {
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let cid = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let n = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        if at + 8 + n > bytes.len() {
            break;
        }
        let body = &bytes[at + 8..at + 8 + n];
        if cid & 0x8000_0000 != 0 {
            bodies_of(body, id, out);
        } else if cid == id {
            out.push(body.to_vec());
        }
        at += 8 + n;
    }
}

impl Kind for Pick {
    fn estimate(&self, _unit: &str, file: &estimate::EstFile) -> estimate::Growth {
        estimate::measured(file, &[], 3_000)
    }
    fn name(&self) -> &'static str {
        self.name
    }
    fn since_epoch(&self) -> u32 {
        2
    }
    fn version(&self) -> u32 {
        self.version
    }
    fn scope(&self) -> Scope {
        self.scope
    }
    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(PickSession(self, 0)))
    }
    fn decode(&self, _input: &UnitInput) -> Result<Decoded, String> {
        Err("a chunk kind".into())
    }
    fn encode(&self, _u: &str, items: &dyn ItemSet, _f: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let body = items.get(&node.items[0]).ok_or("no item")?;
        out.extend_from_slice(&self.id.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        Ok(())
    }
    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut v = Vec::new();
        for f in &input.files {
            bodies_of(&f.bytes, self.id, &mut v);
        }
        Ok(Box::new(Bodies(v)))
    }
    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let pre = format!("{}/", self.dir);
        Ok(Box::new(Bodies(items.paths().iter().filter(|p| p.starts_with(&pre)).map(|p| items.get(p).unwrap().to_vec()).collect())))
    }
}

fn kinds(k: &[&'static dyn Kind]) -> GradOptions<'static> {
    GradOptions { kinds: k.to_vec(), threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() }
}

fn unit_of_set(set: &Path) -> crate::import::UnitRecord {
    read_record(set).unwrap().units["cars-PEUGOT"].clone()
}

#[test]
fn two_kinds_share_one_unit_and_one_file() {
    let (_s, game, _b, set) = fixture("multi-two");
    let k: [&'static dyn Kind; 2] = [&PB, &PA];
    assert_eq!(plan(&set, &k).unwrap().iter().find(|(u, _)| u == "cars-PEUGOT").unwrap().1, Step::Graduate { kind: "pa+pb" });
    let rep = graduate(&set, &kinds(&k), &|_| {}).unwrap();
    assert_eq!(rep.graduated, ["cars-PEUGOT"], "{:?}", rep.failed);
    let u = unit_of_set(&set);
    assert_eq!((u.kind.as_deref(), u.version), (Some("pa+pb"), 1));
    assert_eq!(u.recorded(), [("pa".to_string(), 1), ("pb".to_string(), 1)]);
    let text = std::fs::read_to_string(set.join("import.toml")).unwrap();
    assert!(text.contains("kind = \"pa+pb\"\nparts = \"pa:1,pb:1\"\nstate"), "{text}");
    // One bundle holds both kinds' items and one map per file.
    let b = open_unit(&set, "cars-PEUGOT").unwrap();
    assert!(b.get("pa/0002.bin").is_some() && b.get("pb/0000.bin").is_some() && b.get("pb/0001.bin").is_none());
    assert!(b.get(&map_path("CARS/PEUGOT/GEOMETRY.BIN")).is_some() && b.get(&map_path("CARS/PEUGOT/TEXTURES.BIN")).is_some());
    drop(b);
    // The original's bytes come back, from the registered kinds or from the record alone.
    assert!(crate::import::verify_with(&set, 2, &k, &|_| {}).unwrap().is_empty());
    let m = BaseSet::open_with(&set, None, &k).unwrap();
    for f in ["CARS/PEUGOT/GEOMETRY.BIN", "CARS/PEUGOT/TEXTURES.BIN"] {
        assert_eq!(&*m.get(f).unwrap(), &std::fs::read(game.join(f)).unwrap()[..], "{f}");
    }
    // The textures file is outside both scopes: kept whole.
    let b = open_unit(&set, "cars-PEUGOT").unwrap();
    assert!(b.get(&kept_path("CARS/PEUGOT/TEXTURES.BIN")).is_some());
    drop(b);
    // The claim order is the kinds' names, not the registration order: the same bundle either way.
    let d1 = read_record(&set).unwrap().bundles["cars-PEUGOT"];
    let (_s2, _g2, _b2, set2) = fixture("multi-two-b");
    graduate(&set2, &kinds(&[&PA, &PB]), &|_| {}).unwrap();
    assert_eq!(read_record(&set2).unwrap().bundles["cars-PEUGOT"], d1);
    // Current now.
    assert_eq!(plan(&set, &k).unwrap().iter().find(|(u, _)| u == "cars-PEUGOT").unwrap().1, Step::Current { kind: "pa+pb" });
    assert!(bench_unit(&set, "cars-PEUGOT", &k).unwrap().open_files);
}

#[test]
fn a_changed_version_or_a_changed_set_of_kinds_re_derives_the_unit() {
    let (_s, _g, _b, set) = fixture("multi-versions");
    graduate(&set, &kinds(&[&PA]), &|_| {}).unwrap();
    // One kind so far: the record is the plain one.
    let text = std::fs::read_to_string(set.join("import.toml")).unwrap();
    assert!(!text.contains("parts = "), "{text}");
    let step = |k: &[&'static dyn Kind]| plan(&set, k).unwrap().iter().find(|(u, _)| u == "cars-PEUGOT").unwrap().1.clone();
    assert_eq!(step(&[&PA]), Step::Current { kind: "pa" });
    // A second kind joins: the unit is re-derived from itself.
    assert_eq!(step(&[&PA, &PB]), Step::Regraduate { kind: "pa+pb", from: 1, to: 1 });
    graduate(&set, &kinds(&[&PA, &PB]), &|_| {}).unwrap();
    assert_eq!(step(&[&PA, &PB]), Step::Current { kind: "pa+pb" });
    // One kind's version rises: re-derived. Lower than recorded, or a kind missing: the set is newer.
    assert_eq!(step(&[&PA2, &PB]), Step::Regraduate { kind: "pa+pb", from: 1, to: 2 });
    graduate(&set, &kinds(&[&PA2, &PB]), &|_| {}).unwrap();
    assert_eq!(unit_of_set(&set).recorded(), [("pa".to_string(), 2), ("pb".to_string(), 1)]);
    assert!(matches!(step(&[&PA, &PB]), Step::Unknown { .. }));
    assert!(matches!(step(&[&PA2]), Step::Unknown { .. }));
    assert!(crate::import::verify_with(&set, 2, &[&PA2, &PB], &|_| {}).unwrap().is_empty());
    assert_eq!(BaseSet::open_with(&set, None, &[&PA2]).err().unwrap().rule, Rule::Ver4);
}

#[test]
fn overlapping_kinds_are_refused_at_registration() {
    let (_s, _g, _b, set) = fixture("multi-overlap");
    for k in [[&PA as &'static dyn Kind, &CLASH], [&PA, &PA]] {
        let e = plan(&set, &k).unwrap_err();
        assert_eq!(e.rule, Rule::Imp3);
        assert!(e.message.contains("kind registration"), "{}", e.message);
        assert_eq!(graduate(&set, &kinds(&k), &|_| {}).unwrap_err().rule, Rule::Imp3);
    }
    // A whole-file kind overlaps a chunk kind in its files; in other files they do not meet.
    assert!(multi::check_registry(&[&GOOD, &PA]).is_err());
    assert!(multi::check_registry(&[&GOOD, &PB]).is_err());
    assert!(multi::check_registry(&[&PA, &PB]).is_ok());
}

#[test]
fn a_plug_in_takes_its_chunks_from_a_host_that_decodes_whole_files() {
    let (_s, game, _b, set) = fixture("multi-plug");
    let k: [&'static dyn Kind; 2] = [&GOOD, &PLUG];
    multi::check_registry(&k).unwrap();
    let rep = graduate(&set, &kinds(&k), &|_| {}).unwrap();
    assert_eq!(rep.graduated, ["cars-PEUGOT"], "{:?}", rep.failed);
    assert_eq!(unit_of_set(&set).recorded(), [("parts".to_string(), 1), ("plug".to_string(), 1)]);
    let b = open_unit(&set, "cars-PEUGOT").unwrap();
    assert!(b.get("plug/0000.bin").is_some() && b.get("parts/0002.bin").is_some());
    drop(b);
    assert!(crate::import::verify_with(&set, 2, &k, &|_| {}).unwrap().is_empty());
    let m = BaseSet::open_with(&set, None, &k).unwrap();
    for f in ["CARS/PEUGOT/GEOMETRY.BIN", "CARS/PEUGOT/TEXTURES.BIN"] {
        assert_eq!(&*m.get(f).unwrap(), &std::fs::read(game.join(f)).unwrap()[..], "{f}");
    }
    // A plug-in must lie inside its host, claim chunks, and have a registered host.
    assert!(multi::check_registry(&[&GOOD, &PLUG_WIDE]).is_err());
    assert!(multi::check_registry(&[&PLUG]).is_err());
    assert!(multi::check_registry(&[&GOOD, &PLUG, &PB]).is_err(), "two kinds on the plug-in's chunks");
}

#[test]
fn a_unit_of_one_whole_kind_is_not_wrapped() {
    let one = multi::compose(multi::members(&[&GOOD], "cars-PEUGOT")).unwrap();
    assert_eq!(one.name(), "parts");
    assert!(one.parts().is_empty());
    assert!(multi::compose(multi::members(&[&GOOD], "global")).is_none());
}

#[test]
fn the_registered_kinds_do_not_overlap() {
    multi::check_registry(&builtin()).unwrap();
}

// ---- the space check (import.md §10) --------------------------------------------------------------------------

/// Makes `write_bundle` of this unit fail as a full disk does.
pub(crate) static FULL_AT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

static WIDE: Parts =
    Parts { units: &["cars-PEUGOT", "cars-GOLF", "cars-CELICA"], version: 1, dir: "parts", flaw: Flaw::None };

/// A fake install with three car units a kind takes, imported at stage 0.
fn three(name: &str) -> (Scratch, PathBuf) {
    let s = Scratch::new(name);
    let game = s.path().join("game");
    let base = s.path().join("base");
    make_tree(&game);
    for car in ["PEUGOT", "GOLF", "CELICA"] {
        std::fs::create_dir_all(game.join(format!("CARS/{car}"))).unwrap();
        std::fs::write(game.join(format!("CARS/{car}/GEOMETRY.BIN")), geometry()).unwrap();
    }
    let Outcome::Done { dir, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    (s, dir)
}

fn one_thread(free: fn(&Path) -> Option<u64>) -> GradOptions<'static> {
    GradOptions { kinds: vec![&WIDE], threads: 1, free_space: free, ..GradOptions::default() }
}

fn leftovers(set: &Path) -> Vec<String> {
    let mut v: Vec<String> = ob_core::dir_order::read_dir(&set.join("bundles"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".new"))
        .collect();
    for n in ["import.toml.new", JOURNAL, LOCK] {
        if set.join(n).exists() {
            v.push(n.to_string());
        }
    }
    v
}

fn decoded(set: &Path) -> Vec<String> {
    read_record(set).unwrap().units.iter().filter(|(_, u)| u.decoded).map(|(n, _)| n.clone()).collect()
}

#[test]
fn the_estimate_names_the_growth_and_the_peak() {
    let (_s, set) = three("grad-est");
    let e = estimate::plan_estimate(&set, &[&WIDE], 1, &[], &[]).unwrap();
    assert_eq!(e.units.len(), 3);
    assert!(e.growth > 0 && e.peak > e.growth, "{e:?}");
    assert_eq!(e.by_kind["parts"].0, 3);
    assert_eq!(e.basis, Some(estimate::Basis::Measured));
    // Two units in flight hold two old bundles beside the growth.
    let e2 = estimate::plan_estimate(&set, &[&WIDE], 2, &[], &[]).unwrap();
    assert!(e2.peak > e.peak);
}

#[test]
fn the_plans_estimate_honours_kind_and_unit_as_graduate_does() {
    let (_s, set) = three("grad-est-filter");
    let all = estimate::plan_estimate(&set, &[&WIDE], 1, &[], &[]).unwrap();
    let one = estimate::plan_estimate(&set, &[&WIDE], 1, &[], &["cars-GOLF".to_string()]).unwrap();
    assert_eq!((all.units.len(), one.units.len()), (3, 1));
    assert_eq!(one.units[0].unit, "cars-GOLF");
    let kind = estimate::plan_estimate(&set, &[&WIDE], 1, &["parts".to_string()], &[]).unwrap();
    assert_eq!(kind.units.len(), 3);
    let none = estimate::plan_estimate(&set, &[&WIDE], 1, &["nothing".to_string()], &[]).unwrap();
    assert!(none.units.is_empty() && none.growth == 0);
    // What `graduate` would run is the same set of units.
    let ran = graduate(&set, &GradOptions { only_units: vec!["cars-GOLF".into()], ..one_thread(|_| Some(u64::MAX)) }, &|_| {}).unwrap();
    assert_eq!(ran.graduated, ["cars-GOLF"]);
}

#[test]
fn the_estimate_is_never_below_the_bundle_a_graduation_writes() {
    let (_s, set) = three("grad-est-real");
    let e = estimate::plan_estimate(&set, &[&WIDE], 1, &[], &[]).unwrap();
    graduate(&set, &one_thread(|_| Some(u64::MAX)), &|_| {}).unwrap();
    let rec = read_record(&set).unwrap();
    for u in &e.units {
        let actual = rec.bundles[&u.unit].0;
        assert!(u.new >= actual, "{}: estimated {}, written {actual}", u.unit, u.new);
    }
    let cmp = estimate::compare(&set, &set, &[&WIDE]).unwrap();
    assert_eq!(cmp.len(), 3);
    assert!(cmp.iter().all(|c| c.estimate >= c.actual));
}

#[test]
fn too_little_room_is_refused_before_anything_is_written() {
    let (_s, set) = three("grad-nospace");
    let e = estimate::plan_estimate(&set, &[&WIDE], 1, &[], &[]).unwrap();
    static LOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    LOW.store(e.peak - 1, std::sync::atomic::Ordering::SeqCst);
    let before = std::fs::read(set.join("import.toml")).unwrap();
    let r = graduate(&set, &one_thread(|_| Some(LOW.load(std::sync::atomic::Ordering::SeqCst))), &|_| {}).unwrap_err();
    assert_eq!(r.rule, Rule::Imp2);
    // The import's words: what is needed, what is free, where.
    assert!(r.message.contains("needs") && r.message.contains("free on"), "{}", r.message);
    assert_eq!(std::fs::read(set.join("import.toml")).unwrap(), before);
    assert!(decoded(&set).is_empty() && leftovers(&set).is_empty());
    // Exactly enough runs.
    LOW.store(e.peak, std::sync::atomic::Ordering::SeqCst);
    graduate(&set, &one_thread(|_| Some(LOW.load(std::sync::atomic::Ordering::SeqCst))), &|_| {}).unwrap();
    assert_eq!(decoded(&set).len(), 3);
}

#[test]
fn a_disk_that_fills_meanwhile_stops_cleanly_with_the_finished_units_usable() {
    let (_s, set) = three("grad-running-out");
    // Calls in order with one thread: the first check, then for the first unit its start check, the room for the
    // record and the check of the rest; the disk reads as nearly full from the fourth call on.
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    CALLS.store(0, std::sync::atomic::Ordering::SeqCst);
    let r = graduate(
        &set,
        &one_thread(|_| {
            let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(if n < 3 { u64::MAX } else { 100_000 })
        }),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(r.rule, Rule::Imp2);
    assert!(r.message.contains("1 of 3 units are done"), "{}", r.message);
    assert_eq!(decoded(&set).len(), 1);
    assert!(leftovers(&set).is_empty(), "{:?}", leftovers(&set));
    // What is finished is usable; the rest graduates in a later run.
    assert!(crate::import::verify_with(&set, 1, &[&WIDE], &|_| {}).unwrap().is_empty());
    graduate(&set, &one_thread(|_| Some(u64::MAX)), &|_| {}).unwrap();
    assert_eq!(decoded(&set).len(), 3);
}

#[test]
fn a_write_error_in_the_middle_leaves_no_half_file() {
    let (_s, set) = three("grad-write-error");
    *FULL_AT.lock().unwrap() = Some("cars-GOLF".into());
    let r = graduate(&set, &one_thread(|_| Some(u64::MAX)), &|_| {});
    *FULL_AT.lock().unwrap() = None;
    let r = r.unwrap_err();
    assert_eq!(r.rule, Rule::Imp2, "{r}");
    assert!(r.message.contains("units are done"), "{}", r.message);
    // CELICA (first in order) finished; GOLF and PEUGOT are as they were; no `.new`, no journal, no lock.
    assert_eq!(decoded(&set), ["cars-CELICA"]);
    assert!(leftovers(&set).is_empty(), "{:?}", leftovers(&set));
    assert!(crate::import::verify_with(&set, 1, &[&WIDE], &|_| {}).unwrap().is_empty());
}

#[test]
fn every_kind_states_its_growth() {
    // A required method keeps a kind from compiling without one; this holds the answers to account: for a
    // synthetic file of every registered kind's scope the estimate is a size, never nothing.
    fn sample(p: &str) -> String {
        p.replace('*', "X")
    }
    for k in builtin() {
        let sc = k.scope();
        let unit = sample(sc.units.first().expect("a kind names its units"));
        let file = sample(sc.files.first().unwrap());
        let f = estimate::EstFile { path: &file, size: 1 << 20 };
        let g = k.estimate(&unit, &f);
        assert!(g.bytes >= estimate::PER_FILE, "{} says {} bytes for a 1 MiB file", k.name(), g.bytes);
        assert!(g.bytes < 200 << 20, "{} says {} bytes for a 1 MiB file", k.name(), g.bytes);
        // Whatever the kind answers, its unit's estimate sums files and the bundle's own overhead.
        let members = multi::members(&builtin(), &unit);
        let (total, ..) = estimate::estimate_unit(&members, &unit, &[f]);
        assert!(total > estimate::PER_BUNDLE, "{}", k.name());
    }
}

#[test]
fn the_biggest_growth_is_the_vinyl_pack_and_the_estimate_knows_it() {
    let vinyl = estimate::EstFile { path: "CARS/240SX/VINYLS.BIN", size: 13_971_328 };
    let members = multi::members(&builtin(), "cars-240SX");
    let (total, ..) = estimate::estimate_unit(&members, "cars-240SX", &[vinyl]);
    // A reference unit's vinyl pack made 22 MB of KTX 2.0 images beside its 14 MB shadow (import.md §10).
    assert!(total > 30_000_000 && total < 60_000_000, "{total}");
}

/// Compares the estimate with an existing fully graduated set: `OB_EST_SET=<set dir>`
/// (`cargo test -p ob-asset-format estimate_matches_the_open_set -- --ignored --nocapture`). Reads sizes only.
#[test]
#[ignore]
fn estimate_matches_the_open_set() {
    let Ok(set) = std::env::var("OB_EST_SET") else { panic!("OB_EST_SET names a graduated set folder") };
    let set = PathBuf::from(set);
    let rows = estimate::compare(&set, &set, &builtin()).unwrap();
    let (mut est, mut act) = (0u64, 0u64);
    let mut low = Vec::new();
    for c in &rows {
        println!("{:<14} {:>12} {:>12}  {}", c.unit, c.estimate, c.actual, c.kinds);
        if c.estimate + (1 << 20) < c.actual {
            low.push(format!("{}: estimated {} for {}", c.unit, c.estimate, c.actual));
        }
        est += c.estimate;
        act += c.actual;
    }
    println!("total estimate {est}, actual {act}, ratio {:.3}", est as f64 / act as f64);
    assert!(low.is_empty(), "units the estimate is below: {low:#?}");
    assert!(est as f64 <= act as f64 * 1.35, "the estimate is more than 35% above the set");
}
