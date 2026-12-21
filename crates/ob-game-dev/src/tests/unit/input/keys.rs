//! `input::keys`'s unit tests (were `crates/ob-game/src/input/keys.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use std::collections::BTreeMap;
use winit::keyboard::Key;

const fn typed(c: &'static str) -> Key {
    Key::Character(winit::keyboard::SmolStr::new_static(c))
}

/// Every key of a keyboard that only some layouts have is bindable,
/// under a name of its own; the names saved before are unchanged.
#[test]
fn every_key_has_its_own_name() {
    use KeyCode::*;
    for (code, name) in [
        (Slash, "/"),
        (Semicolon, ";"),
        (Period, "."),
        (Backquote, "Grave"),
        (IntlBackslash, "OEM_102"),
        (IntlRo, "ABNT_C1"),
        (NumpadComma, "ABNT_C2"),
        (IntlYen, "Yen"),
        (KanaMode, "Kana"),
        (Convert, "Convert"),
        (NonConvert, "NoConvert"),
        (Numpad5, "Num 5"),
    ] {
        assert_eq!(key_name(code), Some(name));
    }
    let names: Vec<&str> = LAYOUT_KEYS.iter().map(|k| k.0).collect();
    for (i, n) in names.iter().enumerate() {
        assert!(!n.contains(' ') && !names[..i].contains(n), "{n}");
    }
}

/// The names of an ABNT2 keyboard's keys, learned from their presses.
#[test]
#[cfg(not(windows))]
fn the_layouts_names_are_shown() {
    use KeyCode::*;
    let (mut l, none) = (BTreeMap::new(), BTreeMap::new());
    assert_eq!(shown_name("/", &l, &none), "/", "nothing learned yet");
    for (code, key) in [
        (Slash, typed(";")),
        (IntlRo, typed("/")),
        (Semicolon, typed("ç")),
        (IntlBackslash, typed("\\")),
        (Quote, Key::Dead(Some('~'))),
        (KeyA, typed("a")),
        (KeyB, typed("и")),
        (NumpadComma, typed(".")),
        (Space, typed(" ")),
    ] {
        learn(&mut l, code, &key);
    }
    for (name, shown) in [
        ("/", ";"),
        ("ABNT_C1", "/"),
        (";", "Ç"),
        ("OEM_102", "\\"),
        ("'", "~"),
        ("A", "A"),
        ("B", "B"),
        ("ABNT_C2", "ABNT_C2"),
        ("Space", "Space"),
        ("Left Shift", "Left Shift"),
        ("", ""),
    ] {
        assert_eq!(shown_name(name, &l, &none), shown, "{name}");
    }
    // Saved with the binding, in the next session; then back on a US
    // layout.
    assert_eq!(shown_name("/", &none, &l), ";");
    let mut now = BTreeMap::new();
    learn(&mut now, Slash, &typed("/"));
    assert_eq!(shown_name("/", &now, &l), "/");
}
