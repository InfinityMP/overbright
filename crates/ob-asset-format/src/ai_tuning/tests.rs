use super::*;
use crate::graduate::MemItems;
use crate::roads_text::testkit;

fn items(bin: Vec<u8>) -> MemItems {
    MemItems([(TOML_ITEM.to_string(), tuning_text().into_bytes()), (BIN_ITEM.to_string(), bin)].into())
}

#[test]
fn the_record_is_claimed_and_written_back() {
    let body: Vec<u8> = (0..SIZE).map(|i| (i * 7 + 1) as u8).collect();
    let got = claim("0x00034B00", ID, &body).unwrap();
    assert_eq!(got[0].0, TOML_ITEM);
    assert_eq!(got[1].1, body);
    let mut out = Vec::new();
    encode_chunk(&items(body.clone()), &mut out).unwrap();
    assert_eq!(&out[8..], &body[..]);
    assert_eq!(u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize, SIZE);
    // Not claimed: another size, another place, another id.
    assert!(claim("0x00034B00", ID, &body[..SIZE - 4]).is_none());
    assert!(claim("0x80034A10/0x00034B00", ID, &body).is_none());
    assert!(claim("0x00034B01", 0x34B01, &body).is_none());
}

#[test]
fn damaged_items_are_refused() {
    let t = tuning_text();
    let bin = vec![0u8; SIZE];
    let rule = |t: &str, b: &[u8]| record(t.as_bytes(), b).unwrap_err().rule;
    assert_eq!(rule(&t, &bin[..SIZE - 1]), Rule::Conv10);
    assert_eq!(rule(&t.replace("count = 1", "count = 2"), &bin), Rule::Rte1);
    assert_eq!(rule(&t.replace("ai_tuning", "other"), &bin), Rule::Rte1);
    assert_eq!(rule(&t.replace("offset = 0", "offset = 2"), &[bin.clone(), vec![0; 4]].concat()), Rule::Conv10);
    assert_eq!(rule(&t.replace("tuning = {", "tunin = {"), &bin), Rule::Conv5);
    assert_eq!(rule(&t.replace("ob.ai-tuning/1.0", "ob.ai-tuning/2.0"), &bin), Rule::Ver2);
    assert_eq!(rule(&t.replace("layout", "extra = 1, layout"), &bin), Rule::Conv4);
    assert_eq!(record(&[0xFF], &bin).unwrap_err().rule, Rule::Conv1);
    let mut out = Vec::new();
    assert!(encode_chunk(&items(bin[..10].to_vec()), &mut out).is_err());
}

#[test]
fn globalb_round_trips_with_the_tuning() {
    let Some(root) = testkit::install() else { return };
    let orig = "GLOBAL/GLOBALB.BUN";
    let bytes = std::fs::read(root.join(orig)).unwrap();
    let mut found = None;
    walk(&bytes, &mut |path, id, body| {
        if let Some(e) = claim(path, id, body) {
            found = Some(e);
        }
    });
    let e = found.expect("GLOBALB.BUN holds 0x34B00");
    assert_eq!(e[1].1.len(), SIZE);
    let it = items(e[1].1.clone());
    let (nodes, back) = testkit::round_trip(
        orig,
        &bytes,
        &mut |c| match claim(c.path, c.id, c.body) {
            Some(e) => crate::residual::Claim::Decode {
                count: 1,
                items: e.into_iter().map(|x| x.0).collect(),
                proof: crate::residual::Proof::Bytes,
                patches: vec![],
            },
            None => crate::residual::Claim::Default,
        },
        &|_, out| encode_chunk(&it, out),
    );
    assert!(back == bytes);
    assert_eq!(nodes.iter().filter(|n| n.fate == crate::residual::Fate::Decoded).count(), 1);
}

fn walk(data: &[u8], f: &mut dyn FnMut(&str, u32, &[u8])) {
    crate::cars::walk(data, 0, data.len(), "", &mut |p, id, _c, b| f(p, id, b));
}

#[test]
fn the_kind_graduates_the_record_and_leaves_other_chunks_whole() {
    let body: Vec<u8> = (0..SIZE).map(|i| (i * 7 + 1) as u8).collect();
    let other = vec![5u8; 16];
    let chunk =
        |id: u32, b: &[u8]| [id.to_le_bytes().to_vec(), (b.len() as u32).to_le_bytes().to_vec(), b.to_vec()].concat();
    let file = [chunk(0x34B01, &other), chunk(ID, &body)].concat();
    let (items, decoded) = testkit::kind_round(&AI_TUNING, "global", &[("GLOBAL/GLOBALB.BUN", file)]);
    assert_eq!(decoded, 1);
    assert_eq!(items.0.keys().map(String::as_str).collect::<Vec<_>>(), [BIN_ITEM, TOML_ITEM]);
    // A record of another size is not the kind's: nothing decoded, still byte for byte.
    let short = chunk(ID, &body[..SIZE - 4]);
    assert_eq!(testkit::kind_round(&AI_TUNING, "global", &[("GLOBAL/GLOBALB.BUN", short)]).1, 0);
}
