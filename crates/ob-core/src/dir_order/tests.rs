use super::*;

fn folder(tag: &str, names: &[&str]) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-dir-order-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    for n in names {
        std::fs::write(d.join(n), n).unwrap();
    }
    d
}

fn names(it: impl Iterator<Item = io::Result<DirEntry>>) -> Vec<String> {
    it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

#[test]
fn reverse_and_shuffle_keep_the_entries() {
    let d = folder("entries", &["a", "b", "c", "d", "e", "f"]);
    let mut native = names(read_dir_in(&d, Order::Native).unwrap());
    let rev = names(read_dir_in(&d, Order::Reverse).unwrap());
    let mut again = native.clone();
    again.reverse();
    assert_eq!(rev, again);
    let shuf = names(read_dir_in(&d, Order::Shuffle(7)).unwrap());
    assert_eq!(shuf, names(read_dir_in(&d, Order::Shuffle(7)).unwrap()), "a seed is one permutation");
    let mut sorted = shuf.clone();
    sorted.sort();
    native.sort();
    assert_eq!(sorted, native);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_order_names_parse() {
    assert_eq!(Order::parse("reverse"), Order::Reverse);
    assert_eq!(Order::parse("shuffle:12"), Order::Shuffle(12));
    assert_eq!(Order::parse("shuffle:x"), Order::Native);
    assert_eq!(Order::parse(""), Order::Native);
}

#[test]
fn a_case_blind_name_resolves_the_same_in_every_listing_order() {
    // Two spellings of one name (a Linux folder can hold both), and a folder of the same name.
    let d = folder("case", &["Readme.TXT", "README.txt", "readme.txt", "other"]);
    std::fs::create_dir(d.join("Cars")).unwrap();
    let want = |n: &str| d.join(n);
    for order in [Order::Native, Order::Reverse, Order::Shuffle(1), Order::Shuffle(2), Order::Shuffle(3)] {
        let f = |n: &str, k: Kind| find_ci_in(&d, n, k, order);
        assert_eq!(f("README.txt", Kind::File), Some(want("README.txt")), "the exact spelling ({order:?})");
        // No exact spelling: the smallest by bytes ("README.txt" < "Readme.TXT" < "readme.txt").
        assert_eq!(f("ReadMe.txt", Kind::File), Some(want("README.txt")), "{order:?}");
        assert_eq!(f("cars", Kind::Dir), Some(want("Cars")), "{order:?}");
        assert_eq!(f("cars", Kind::File), None, "{order:?}");
        assert_eq!(f("missing", Kind::Any), None, "{order:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn only_ascii_case_is_folded() {
    // "É" / "é" are different names: the original's files are ASCII, and Windows and Linux must agree.
    let d = folder("ascii", &["\u{c9}a.txt"]);
    assert_eq!(find_ci(&d, "\u{e9}a.txt", Kind::File), None);
    assert_eq!(find_ci(&d, "\u{c9}A.TXT", Kind::File), Some(d.join("\u{c9}a.txt")));
    let _ = std::fs::remove_dir_all(&d);
}
