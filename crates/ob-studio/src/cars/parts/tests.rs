use super::*;

fn cars() -> Vec<String> {
    ["PEUGOT", "TAXI"].iter().map(|s| s.to_string()).collect()
}

fn spec(name: &str) -> Spec {
    Spec { car: "PEUGOT".into(), slot: 9, name: name.into(), copy_of: "0x1A2B3C4D".into(), level: Some(2) }
}

#[test]
fn an_added_part_reads_back_through_the_loaders_reader() {
    let t = add(None, &spec("OB HOOD"), &cars()).unwrap();
    let d = read_declarations(&t, "this mod").unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].car.as_str(), d[0].slot, d[0].name.as_str(), d[0].copy_of, d[0].level), ("PEUGOT", 9, "OB HOOD", 0x1A2B3C4D, Some(2)));
}

#[test]
fn other_entries_and_comments_stay() {
    let old = "# my parts\n\n[[part]]\ncar = \"TAXI\"\nslot = 12\nname = \"WING\"\ncopy_of = \"SOME_WING\"  # note\nsolids = [\"A\"]\n";
    let t = add(Some(old), &spec("OB HOOD"), &cars()).unwrap();
    assert!(t.starts_with(old.trim_end()), "{t}");
    assert_eq!(read_declarations(&t, "x").unwrap().len(), 2);
    let (back, gone) = remove(&t, "OB HOOD").unwrap();
    assert_eq!(gone.slot, 9);
    assert_eq!(back.unwrap(), old);
}

#[test]
fn removing_the_last_part_takes_the_file() {
    let t = add(None, &spec("ONLY"), &cars()).unwrap();
    assert_eq!(remove(&t, "ONLY").unwrap().0, None);
    assert!(remove(&t, "OTHER").is_none());
}

#[test]
fn a_comment_above_a_part_goes_with_it_not_with_its_neighbour() {
    let t = "[[part]]\ncar = \"TAXI\"\nslot = 9\nname = \"A\"\ncopy_of = \"X\"\n\n# for b\n[[part]]\ncar = \"TAXI\"\nslot = 9\nname = \"B\"\ncopy_of = \"X\"\n";
    let (back, _) = remove(t, "B").unwrap();
    assert_eq!(back.unwrap(), "[[part]]\ncar = \"TAXI\"\nslot = 9\nname = \"A\"\ncopy_of = \"X\"\n");
}

#[test]
fn the_loaders_refusals_are_the_forms() {
    let c = cars();
    let bad = |s: Spec| add(None, &s, &c).unwrap_err().join(" ");
    assert!(bad(Spec { car: "NOPE".into(), ..spec("A") }).contains("there is no car NOPE"));
    assert!(bad(Spec { level: Some(4), ..spec("A") }).contains("level is 1 to 3"));
    assert!(bad(Spec { level: Some(0), ..spec("A") }).contains("level is 1 to 3"));
    assert!(bad(spec("")).contains("plain characters"));
    assert!(bad(spec(&"N".repeat(41))).contains("plain characters"));
    assert!(bad(spec("caf\u{e9}")).contains("plain characters"));
    assert!(bad(Spec { slot: 0xAA, ..spec("A") }).contains("slot 170"));
    assert!(bad(Spec { copy_of: " ".into(), ..spec("A") }).contains("starts from"));
    assert!(add(None, &Spec { car: "*".into(), ..spec("A") }, &c).is_ok());
}

#[test]
fn a_name_declared_twice_and_a_broken_file_are_refused() {
    let t = add(None, &spec("TWICE"), &cars()).unwrap();
    assert!(add(Some(&t), &spec("TWICE"), &cars()).unwrap_err().join(" ").contains("declared twice"));
    assert!(add(Some("[[part"), &spec("A"), &cars()).unwrap_err().join(" ").contains("does not read"));
}

#[test]
fn odd_characters_in_a_name_are_quoted() {
    let t = add(None, &spec("A \"B\" \\C"), &cars()).unwrap();
    assert_eq!(read_declarations(&t, "x").unwrap()[0].name, "A \"B\" \\C");
}
