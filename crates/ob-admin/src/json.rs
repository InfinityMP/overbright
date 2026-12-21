//! The `--json` form of an answer: one JSON object on one line, for scripts and bots (the scripting interface: the
//! socket itself speaks only the protocol's frames).
//!
//! The objects are the protocol's own types (`ob_net_proto::admin`) as serde writes them: an enum is
//! `{"Variant":{…}}`, a unit variant `"Variant"`, an `Option` `null` or the value. One change for people and scripts:
//! every 32-byte key (and the challenge) is 64 lowercase hex digits instead of an array of 32 numbers. No other field
//! of the admin protocol is an array of exactly 32 small numbers, so the rule touches keys only (tested).
//!
//! Studio's fixtures ([`crate::fixture`]) keep the plain serde form, so they read back exactly.

use serde::Serialize;
use serde_json::Value;

fn hexify(v: &mut Value) {
    match v {
        Value::Array(a) => {
            if a.len() == 32 && a.iter().all(|x| x.as_u64().is_some_and(|n| n <= 255)) {
                let s: String = a.iter().map(|x| format!("{:02x}", x.as_u64().unwrap_or(0))).collect();
                *v = Value::String(s);
            } else {
                a.iter_mut().for_each(hexify);
            }
        }
        Value::Object(o) => o.values_mut().for_each(hexify),
        _ => {}
    }
}

/// The value as one JSON line (no line break inside, none at the end), keys in hex.
pub fn line<T: Serialize>(v: &T) -> String {
    let mut j = serde_json::to_value(v).unwrap_or(Value::Null);
    hexify(&mut j);
    j.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_net_proto::admin::*;

    #[test]
    fn keys_print_as_hex_and_everything_else_as_serde_writes_it() {
        let d = AdminDown::Keys {
            id: 3,
            rows: vec![KeyRow {
                key: [0xab; 32],
                role: Role::Moderate,
                until_day: Some(20_000),
                note: "laptop\nof the lead".into(),
                last_used_ms: None,
            }],
        };
        let l = line(&d);
        assert!(!l.contains('\n'));
        assert!(l.contains(&format!("\"key\":\"{}\"", "ab".repeat(32))), "{l}");
        assert!(l.contains("\"role\":\"Moderate\""), "{l}");
        assert!(l.contains("\"last_used_ms\":null"), "{l}");
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["Keys"]["rows"][0]["note"], "laptop\nof the lead");
        // A short list of numbers stays a list.
        assert_eq!(line(&vec![1u8, 2, 3]), "[1,2,3]");
    }
}
