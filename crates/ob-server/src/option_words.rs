//! What is wrong with an option's value, for a person: the setting, the value and what it takes, and the line of the
//! config file it stands on. Printed instead of the whole help text.

use std::sync::{Mutex, MutexGuard};

/// How far the reading of one option is.
#[derive(Clone)]
enum Step {
    /// Its name was read.
    Name,
    /// It takes a value and the command line ended.
    NoValue,
    Value(String),
}

/// The option being read.
static NOW: Mutex<Option<(String, Step)>> = Mutex::new(None);

fn now() -> MutexGuard<'static, Option<(String, Step)>> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// The command line's next option is this one.
pub fn reading(option: &str) {
    *now() = Some((option.to_string(), Step::Name));
}

/// The option's value (None: the command line ended before it).
pub fn value(v: Option<String>) -> Option<String> {
    if let Some((_, step)) = now().as_mut() {
        *step = v.clone().map_or(Step::NoValue, Step::Value);
    }
    v
}

/// The options are all read: what is wrong now is not one value.
pub fn read_all() {
    *now() = None;
}

/// The words for the option being read; None: help was asked for, or no single option is wrong.
pub fn problem() -> Option<String> {
    let (option, step) = now().clone()?;
    if matches!(option.as_str(), "--help" | "-h") {
        return None;
    }
    let key = option.strip_prefix("--").unwrap_or(&option);
    Some(match step {
        Step::Name => format!("unknown option {option} (ob-server --help lists them)"),
        Step::NoValue => format!("{option} needs a value: {}", takes(key)),
        Step::Value(v) => format!("{}{key}: '{v}' is not a value it takes: {}", place(key, &v), takes(key)),
    })
}

/// "FILE, line N: " when a config file of this command line holds the setting with this value.
fn place(key: &str, value: &str) -> String {
    let args: Vec<String> = std::env::args().collect();
    // The command line wins over the files.
    if args.windows(2).any(|w| w[0].strip_prefix("--") == Some(key) && w[1] == value) {
        return String::new();
    }
    let files = args.windows(2).filter(|w| w[0] == "--config").map(|w| w[1].clone());
    files
        .filter_map(|f| Some((line_of(&std::fs::read_to_string(&f).ok()?, key, value)?, f)))
        .map(|(n, f)| format!("{f}, line {n}: "))
        .next()
        .unwrap_or_default()
}

/// The line of a config text that sets `key` to `value`.
fn line_of(text: &str, key: &str, value: &str) -> Option<usize> {
    text.lines()
        .position(|l| {
            l.trim().split_once('=').is_some_and(|(k, v)| k.trim() == key && v.trim().trim_matches('"') == value)
        })
        .map(|i| i + 1)
}

/// What a setting takes.
fn takes(key: &str) -> &'static str {
    match key {
        "port" => "a port number, 0 to 65535",
        "bind" | "advertise" => "an IP address such as 192.0.2.10",
        "traffic" => "shared, ghost or local",
        "ban" | "chat-ban" => "a key's fingerprint such as 0123-4567-89ab-cdef",
        "countdown" => "seconds, 1 to 120",
        "accept-build" => "a build's name as the game shows it",
        "admin-sessions" => "a whole number, 1 to 64",
        "admin-undo-minutes" => "minutes, 1 to 1440",
        "world-key-wait" => "seconds, 0 to 600",
        "world-capacity" | "world-instances" => "a whole number, 1 to 65535",
        "daily-seed" => "64 hex digits",
        "name" | "identity" | "game-dir" | "store" | "worker" => "see ob-server --help",
        _ => "a whole number in its range (see ob-server --help)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_a_setting_is_found() {
        let text = "# a\nport = 27020\n\nmax-players = \"abc\"\nmax-players = 8\n";
        assert_eq!(line_of(text, "max-players", "abc"), Some(4));
        assert_eq!(line_of(text, "max-players", "9"), None);
    }
}
