//! The words of the LAN tab's online screens, kept in one shared text file (`online_text.txt`, key = text) so the
//! lobby, its dialogs and the slices that follow (#748–#752) say things the same way and the words can be read and
//! changed in one place. Words the original's own string table has stay in the game's language file.

use std::collections::HashMap;
use std::sync::OnceLock;

/// The file, built in.
pub const FILE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/frontend/online_text.txt"));

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| parse(FILE))
}

/// The `key = text` lines of `file` (blank lines and `#` lines skipped).
fn parse(file: &'static str) -> HashMap<&'static str, &'static str> {
    file.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim(), v.trim())))
        .collect()
}

/// The text of `key` (the key itself when the file lacks it; the test below keeps that from shipping).
pub fn get(key: &'static str) -> &'static str {
    table().get(key).copied().unwrap_or(key)
}

/// The text of `key` with each `{name}` replaced by its value.
pub fn fill(key: &'static str, values: &[(&str, &str)]) -> String {
    values.iter().fold(get(key).to_string(), |t, (k, v)| t.replace(&format!("{{{k}}}"), v))
}

/// Every key the screens use (the test checks the file has each).
pub const KEYS: &[&str] = &[
    "hub.title",
    "hub.create",
    "hub.join",
    "hub.quick",
    "hub.quick_wait",
    "hub.quick_join",
    "hub.quick_create",
    "hub.quick_failed",
    "hub.quick_name",
    "hub.free_roam",
    "hub.players",
    "hub.lobbies",
    "hub.connecting",
    "hub.empty.1",
    "hub.empty.2",
    "hub.players_empty.1",
    "hub.players_empty.2",
    "hub.status.lobby",
    "hub.status.game",
    "hub.status.racing",
    "hub.status.roam",
    "hub.where.roam",
    "hub.col_status",
    "hub.col_where",
    "hub.failed",
    "hub.dropped",
    "hub.no_hub",
    "hub.retry",
    "hub.no_server",
    "hub.status.invited",
    "hub.muted",
    "hub.join_friend",
    "hub.invite",
    "hub.chat_here",
    "hub.no_chat",
    "hub.pick_player",
    "hub.pick_friend",
    "friend.not_in_lobby",
    "friend.gone",
    "friend.full",
    "friend.locked",
    "friend.self",
    "invite.received",
    "invite.received_plain",
    "invite.accept",
    "invite.decline",
    "invite.gone",
    "invite.ask",
    "invite.make",
    "invite.cancel",
    "invite.not_in_hub",
    "invite.self",
    "invite.too_many",
    "servers.col_version",
    "servers.col_players",
    "servers.col_address",
    "servers.col_ping",
    "servers.listed",
    "servers.title",
    "servers.add",
    "servers.remove",
    "servers.connect",
    "servers.mark_ok",
    "servers.mark_other",
    "servers.mark_none",
    "servers.mark_asking",
    "servers.mark_no_answer",
    "servers.unknown",
    "servers.empty.1",
    "servers.empty.2",
    "servers.address",
    "servers.removed_q",
    "servers.remove_yes",
    "servers.pick_row",
    "servers.refresh_none",
    "servers.connect_bad",
    "servers.other_version",
    "servers.ok",
    "lobby.join_code",
    "lobby.searching",
    "lobby.empty.1",
    "lobby.empty.2",
    "lobby.racing",
    "lobby.pick_row",
    "lobby.quick_wait",
    "lobby.search_failed",
    "lobby.ping_unknown",
    "dialog.choose",
    "dialog.host",
    "dialog.join",
    "dialog.leave",
    "dialog.back",
    "dialog.join_button",
    "dialog.hosting_code",
    "dialog.hosting",
    "dialog.joined",
    "dialog.no_game",
    "dialog.code",
    "dialog.code_for",
    "create.name_empty",
    "create.name_glyphs",
    "create.refused",
    "create.no_track",
    "create.not_for_mode",
    "create.no_reverse",
    "create.mode",
    "create.laps",
    "create.players",
    "create.other",
    "room.mute",
    "room.unmute",
    "server.connecting",
    "server.cancel",
    "server.key_changed",
    "server.connect_anyway",
    "server.back",
    "server.choose_profile",
    "server.no_profile",
    "server.key_unusable",
    "server.ok",
    "lobby.server_failed",
    "internet.connecting",
    "internet.cancel",
    "internet.no_server",
    "internet.code_line",
    "internet.unreachable",
    "internet.create_failed",
    "internet.no_answer",
    "internet.dropped",
    "internet.off",
    "internet.no_such_game",
    "internet.needs_code",
    "internet.locked_out",
    "internet.busy",
    "internet.too_fast",
    "internet.too_many_games",
    "internet.setup",
    "internet.setup_other",
    "internet.server_full",
    "internet.room_full",
    "internet.name_taken",
    "internet.bad_name",
    "internet.bad_car",
    "internet.removed",
    "internet.refused",
    "online_main.status",
    "online_main.status_count",
    "online_main.lost",
    "boards.label",
    "boards.none",
    "world.entering",
    "world.cancel",
    "world.ok",
    "world.failed",
    "world.no_server",
    "world.lost",
    "world.offline",
    "world.no_answer",
    "world.chat_hint",
    "world.chat_prompt",
    "world.chat_off",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_the_screens_use_is_here() {
        let t = parse(FILE);
        for k in KEYS {
            assert!(t.get(k).is_some_and(|v| !v.is_empty()), "online_text.txt lacks {k}");
        }
        // Every word in the file is one the native font draws (Latin-1).
        for v in t.values() {
            assert!(v.chars().all(|c| u32::from(c) < 0x100), "{v:?} has a character the native font lacks");
        }
    }

    #[test]
    fn values_are_filled_in() {
        assert_eq!(fill("dialog.hosting_code", &[("code", "AB-CD")]), "Hosting a game. Players join with AB-CD");
        assert_eq!(get("lobby.join_code"), "Join code");
    }
}
