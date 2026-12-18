use super::*;
use crate::roads_text::testkit;

fn sections(list: &[u16], after: &[u16]) -> Sections {
    Sections { list: list.to_vec(), after: after.to_vec() }
}

fn made() -> Records {
    let outline = |section| OutlineRec {
        section,
        bbox: [0.0, 0.0, 10.0, -0.0],
        inside: [5.0, 4.0],
        points: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]],
    };
    Records {
        outlines: vec![outline(101), outline(102)],
        lists: vec![(101, sections(&[101, 102], &[])), (102, sections(&[102], &[0, 7]))],
        tracks: vec![(4001, sections(&[2601], &[]))],
        groups: vec![("CC1".into(), sections(&[101], &[9]))],
    }
}

/// A track file with the container and its four chunks behind the detail limit's.
fn file(r: &Records) -> Vec<u8> {
    let src = to_text(r);
    let mut body = Vec::new();
    ri::put_chunk(0x0003_4151, &20u32.to_le_bytes(), &mut body);
    for &id in IDS {
        encode(&src, id, 0, 8 + body.len() as u64, &mut body).unwrap();
    }
    let mut f = Vec::new();
    ri::put_chunk(0x0003_4107, &[1, 2, 3, 4], &mut f);
    ri::put_chunk(CONTAINER, &body, &mut f);
    f
}

#[test]
fn the_kind_graduates_the_chunks_inside_the_container_and_keeps_odd_ones_whole() {
    let r = made();
    assert_eq!(parse_text(&to_text(&r)).unwrap(), r);
    let empty = Records::default();
    assert_eq!(parse_text(&to_text(&empty)).unwrap(), empty);
    let f = file(&r);
    let round = |f: Vec<u8>| testkit::kind_round(&VISIBILITY, "world-L4RA", &[("TRACKS/L4RA.BUN", f)]);
    let (items, decoded) = round(f.clone());
    assert_eq!((decoded, items.0.keys().map(String::as_str).collect::<Vec<_>>()), (4, vec!["world/L4RA/visibility.toml"]));
    // The last byte belongs to the room behind a group's sections: a field. A link word is none.
    let mut behind = f.clone();
    *behind.last_mut().unwrap() = 1;
    assert_eq!(round(behind).1, 4);
    let mut odd = f.clone();
    let group = odd.len() - GROUP;
    odd[group] = 12;
    let (items, decoded) = round(odd);
    assert_eq!((decoded, items.0.len()), (0, 0));
}

#[test]
fn damaged_text_is_refused() {
    let good = to_text(&made());
    let bad = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        parse_text(&good.replacen(from, to, 1)).unwrap_err().rule
    };
    assert!(parse_text(&good.replacen("visibility/1.0", "visibility/2.0", 1)).is_err());
    assert_eq!(bad("section = 101", "section = 65536"), Rule::Conv6);
    assert_eq!(bad("section = 101\n", ""), Rule::Conv5);
    assert_eq!(bad("sections = [101, 102]", "sections = [101, 70000]"), Rule::Conv6);
    assert_eq!(bad("number = 4001", "number = 4001\nbogus = 1"), Rule::Conv4);
    assert_eq!(parse_text("schema = \"ob.visibility/1.0\"\noutline = []\n").unwrap_err().rule, Rule::Conv5);
    let long = format!("sections = {:?}", vec![1; LIST_ROOM + 1]);
    assert_eq!(bad("sections = [101, 102]", &long), Rule::Conv12);
}

#[test]
fn a_pack_changes_one_list_and_one_outline() {
    let r = made();
    let below = Visibility { boundaries: r.boundaries(), lists: r.visible(), detail_limit: 20 };
    let on = |src: &str| {
        let mut v = below.clone();
        let out = merge::visibility(&format!("schema = \"ob.visibility/1.0\"\n{src}"), &mut v).unwrap();
        (v, out.into_iter().map(|r| (r.rule, r.field.unwrap_or_default())).collect::<Vec<_>>())
    };
    let (v, out) = on("[[list]]\nsection = 101\nadd_sections = [103, 102]\nremove_sections = [101]\n");
    assert_eq!((v.visible_from(101).unwrap(), v.visible_from(102).unwrap(), out.len()), (&[102, 103][..], &[102][..], 0));
    let (v, out) = on("[[outline]]\nsection = 102\npoints = [[0.0, 0.0], [4.0, 0.0], [4.0, 2.0]]\n");
    assert_eq!((v.boundaries[1].bbox_max, v.boundaries[1].points.len(), out.len()), (Vec2::new(4.0, 2.0), 3, 0));
    assert_eq!(format!("{:?}", v.boundaries[0]), format!("{:?}", below.boundaries[0]));
    // Wrong entries are left out alone.
    let (v, out) = on("[[list]]\nsection = 9\n[[list]]\nsection = 102\nsections = [5]\n[[list]]\nop = \"add\"\nsection = 101\n\
         [[outline]]\nsection = 101\npoints = [[0.0, 0.0]]\n[[track]]\nnumber = 1\n");
    assert_eq!(v.visible_from(102).unwrap(), [5]);
    let want = [(Rule::Wld8, "outline[0].points"), (Rule::Mrg1, "list[0]"), (Rule::Mrg2, "list[2]"), (Rule::Mrg3, "track")];
    assert_eq!(out, want.map(|(r, f)| (r, f.to_string())));
    // The printed file says what is there.
    let mut same = below.clone();
    assert!(merge::visibility(&merge::visibility_file(&below), &mut same).unwrap().is_empty());
    assert_eq!(format!("{same:?}"), format!("{below:?}"));
    assert!(merge::visibility("schema = \"ob.visibility/1.0\"\nbogus = 1\n", &mut same).is_err());
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_reference_install_round_trips_every_region() {
    let Some(root) = testkit::install() else { return };
    let mut sum = [0; 4];
    for r in ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"] {
        let track = format!("TRACKS/{r}.BUN");
        let bytes = std::fs::read(root.join(&track)).unwrap();
        let (items, decoded) = testkit::kind_round(&VISIBILITY, &format!("world-{r}"), &[(&track, bytes)]);
        assert_eq!((decoded, items.0.len()), (4, 1), "{r}");
        let t = parse_text(std::str::from_utf8(items.0.values().next().unwrap()).unwrap()).unwrap();
        for (s, n) in sum.iter_mut().zip([t.outlines.len(), t.lists.len(), t.tracks.len(), t.groups.len()]) {
            *s += n;
        }
    }
    assert_eq!(sum, [802, 599, 74, 193]);
}
