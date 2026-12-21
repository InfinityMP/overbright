use std::collections::BTreeMap;

use winit::keyboard::Key;

use crate::*;

/// A physical key's name in the settings (`key.<row>.<col>`): DirectInput's
/// English name of the key at that place on a US keyboard, whatever the
/// layout prints on it ([`shown_name`] is what the Controls page shows).
/// The original binds every key of the keyboard (0x5B8560 stores the
/// DirectInput object, so the scan code); these are the keys the clone
/// can bind, with the ones a US keyboard lacks by their DIK_ names: the key
/// beside Left Shift on ISO keyboards (DIK_OEM_102 0x56), the ABNT2
/// keyboard's key beside Right Shift, JIS's Ro (DIK_ABNT_C1 0x73), its
/// numpad's point (DIK_ABNT_C2 0x7E) and the JIS keys. No name in
/// [`LAYOUT_KEYS`] has a space: `key_label` lines use them.
pub(crate) fn key_name(code: KeyCode) -> Option<&'static str> {
    use KeyCode::*;
    Some(match code {
        KeyA => "A",
        KeyB => "B",
        KeyC => "C",
        KeyD => "D",
        KeyE => "E",
        KeyF => "F",
        KeyG => "G",
        KeyH => "H",
        KeyI => "I",
        KeyJ => "J",
        KeyK => "K",
        KeyL => "L",
        KeyM => "M",
        KeyN => "N",
        KeyO => "O",
        KeyP => "P",
        KeyQ => "Q",
        KeyR => "R",
        KeyS => "S",
        KeyT => "T",
        KeyU => "U",
        KeyV => "V",
        KeyW => "W",
        KeyX => "X",
        KeyY => "Y",
        KeyZ => "Z",
        Digit0 => "0",
        Digit1 => "1",
        Digit2 => "2",
        Digit3 => "3",
        Digit4 => "4",
        Digit5 => "5",
        Digit6 => "6",
        Digit7 => "7",
        Digit8 => "8",
        Digit9 => "9",
        F1 => "F1",
        F2 => "F2",
        F3 => "F3",
        F4 => "F4",
        F5 => "F5",
        F6 => "F6",
        F7 => "F7",
        F8 => "F8",
        F9 => "F9",
        F10 => "F10",
        F11 => "F11",
        F12 => "F12",
        ArrowUp => "Up",
        ArrowDown => "Down",
        ArrowLeft => "Left",
        ArrowRight => "Right",
        ShiftLeft => "Left Shift",
        ShiftRight => "Right Shift",
        ControlLeft => "Left Ctrl",
        ControlRight => "Right Ctrl",
        AltLeft => "Left Alt",
        AltRight => "Right Alt",
        Space => "Space",
        Enter => "Enter",
        NumpadEnter => "Num Enter",
        Escape => "Esc",
        Tab => "Tab",
        Backspace => "Backspace",
        Insert => "Insert",
        Delete => "Delete",
        Home => "Home",
        End => "End",
        PageUp => "Page Up",
        PageDown => "Page Down",
        Semicolon => ";",
        Period => ".",
        Comma => ",",
        Slash => "/",
        Backslash => "\\",
        Quote => "'",
        Minus => "-",
        Equal => "=",
        BracketLeft => "[",
        BracketRight => "]",
        Backquote => "Grave",
        IntlBackslash => "OEM_102",
        IntlRo => "ABNT_C1",
        NumpadComma => "ABNT_C2",
        IntlYen => "Yen",
        KanaMode => "Kana",
        Convert => "Convert",
        NonConvert => "NoConvert",
        Numpad0 => "Num 0",
        Numpad1 => "Num 1",
        Numpad2 => "Num 2",
        Numpad3 => "Num 3",
        Numpad4 => "Num 4",
        Numpad5 => "Num 5",
        Numpad6 => "Num 6",
        Numpad7 => "Num 7",
        Numpad8 => "Num 8",
        Numpad9 => "Num 9",
        NumpadDecimal => "Num Del",
        NumpadAdd => "Num +",
        NumpadSubtract => "Num -",
        NumpadMultiply => "Num *",
        NumpadDivide => "Num /",
        CapsLock => "Caps Lock",
        NumLock => "Num Lock",
        ScrollLock => "Scroll Lock",
        Pause => "Pause",
        ContextMenu => "Application",
        _ => return None,
    })
}

/// The keys whose print the keyboard layout decides, by their name in the
/// settings, with their scan code (DIK_ code).
const LAYOUT_KEYS: [(&str, u8); 51] = [
    ("1", 0x02),
    ("2", 0x03),
    ("3", 0x04),
    ("4", 0x05),
    ("5", 0x06),
    ("6", 0x07),
    ("7", 0x08),
    ("8", 0x09),
    ("9", 0x0A),
    ("0", 0x0B),
    ("-", 0x0C),
    ("=", 0x0D),
    ("Q", 0x10),
    ("W", 0x11),
    ("E", 0x12),
    ("R", 0x13),
    ("T", 0x14),
    ("Y", 0x15),
    ("U", 0x16),
    ("I", 0x17),
    ("O", 0x18),
    ("P", 0x19),
    ("[", 0x1A),
    ("]", 0x1B),
    ("A", 0x1E),
    ("S", 0x1F),
    ("D", 0x20),
    ("F", 0x21),
    ("G", 0x22),
    ("H", 0x23),
    ("J", 0x24),
    ("K", 0x25),
    ("L", 0x26),
    (";", 0x27),
    ("'", 0x28),
    ("Grave", 0x29),
    ("\\", 0x2B),
    ("Z", 0x2C),
    ("X", 0x2D),
    ("C", 0x2E),
    ("V", 0x2F),
    ("B", 0x30),
    ("N", 0x31),
    ("M", 0x32),
    (",", 0x33),
    (".", 0x34),
    ("/", 0x35),
    ("OEM_102", 0x56),
    ("ABNT_C1", 0x73),
    ("Yen", 0x7D),
    ("ABNT_C2", 0x7E),
];

/// The key `name` (its name in the settings) as the Controls page shows
/// it. The original shows DirectInput's name of the bound key (0x5B8DA0:
/// GetObjectInfo by the object's id), which Windows takes from the
/// keyboard layout: on an ABNT2 keyboard the key beside Right Shift is
/// "/" and the one before it ";" (the layouts' own names, "LEER" and
/// "BLANKSTEG", are in 0x5B8DA0's German and Swedish tables; that Windows'
/// DirectInput takes them from GetKeyNameText is **inferred**). So the
/// keys whose print the layout decides show the layout's name
/// (Windows' own, else one `learned` from this session's presses
/// ([`learn`]), else the one `saved` with the binding); one the game's
/// fonts cannot draw (they hold Latin letters) keeps the settings' name,
/// as the other keys do.
pub(crate) fn shown_name(name: &str, learned: &BTreeMap<String, String>, saved: &BTreeMap<String, String>) -> String {
    let Some(&(_, scan)) = LAYOUT_KEYS.iter().find(|k| k.0 == name) else {
        return name.to_string();
    };
    let label = system_name(scan).or_else(|| learned.get(name).or_else(|| saved.get(name)).cloned());
    label.filter(|l| drawable(l)).unwrap_or_else(|| name.to_string())
}

/// A name the game's fonts can draw (Windows-1252's Latin-1 part).
fn drawable(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().all(|c| matches!(c, ' '..='~' | '\u{A1}'..='\u{FF}'))
}

/// The layout's name of the key with scan code `scan` (Windows only).
#[cfg(windows)]
fn system_name(scan: u8) -> Option<String> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyNameTextW(lparam: i32, text: *mut u16, size: i32) -> i32;
    }
    let mut text = [0u16; 64];
    // SAFETY: the call writes at most `size` UTF-16 units into `text`.
    let n = unsafe { GetKeyNameTextW(i32::from(scan) << 16, text.as_mut_ptr(), text.len() as i32) };
    (n > 0).then(|| String::from_utf16_lossy(&text[..n as usize]))
}

#[cfg(not(windows))]
fn system_name(_: u8) -> Option<String> {
    None
}

/// The layout's name of a pressed key, learned from its press: what it
/// types alone (`typed`: winit's key without modifiers), in upper case, as
/// Windows names it. Where the system has no name to ask for (X11,
/// Wayland), this is how the Controls page knows the layout; binding a key
/// keeps its label in the settings (`key_label` lines).
pub(crate) fn learn(labels: &mut BTreeMap<String, String>, code: KeyCode, typed: &Key) {
    // The numpad's point types what the point key does.
    let Some(name) = key_name(code).filter(|n| *n != "ABNT_C2" && LAYOUT_KEYS.iter().any(|k| k.0 == *n)) else {
        return;
    };
    let typed = match typed {
        Key::Character(c) => c.to_string(),
        Key::Dead(Some(c)) => c.to_string(),
        _ => return,
    };
    let upper = typed.to_uppercase();
    let label = if upper.chars().count() == 1 { upper } else { typed };
    labels.insert(name.to_string(), if drawable(&label) { label } else { name.to_string() });
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
