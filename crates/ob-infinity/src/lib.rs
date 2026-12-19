//! Overbright on the Infinity network (docs/playing/infinity.md, docs/developing/infinity.md).
//!
//! The game is started by the Infinity Launcher, which signs the player in and keeps the account in one protected file
//! every Infinity game of this device reads ([`account`]). With that account this crate
//!
//! - signs in at the Identity Provider for friends, invitations and identity tokens ([`identity`]);
//! - lists this game's public lobbies and announces the one this game hosts ([`beholder`]);
//! - checks the identity token a joiner brings, so a name in a lobby is that player's own ([`token`]);
//! - tells the records server of the races and lobby visits ([`records`]).
//!
//! [`service::Service`] runs all of it on threads of its own: the game reads a [`service::Snapshot`] and sends commands,
//! and never waits on a socket.
pub mod account;
pub mod beholder;
pub mod http;
pub mod identity;
pub mod records;
pub mod service;
pub mod token;

/// This game's id on the network (Beholder's list, the friends' "playing", the invitations).
pub const GAME: &str = "overbright";

/// The Infinity Identity Provider.
pub const IDENTITY: &str = "https://id.anarqz.dev";
/// Its other public address: the same accounts and the same keys.
pub const IDENTITY_ALIAS: &str = "https://id.infinitymp.dev";
/// The Infinity directory of public games.
pub const BEHOLDER: &str = "https://beholder.anarqz.dev";
/// This game's records server on Infinity (`crates/ob-records`): the address players' tokens for it are made for.
pub const RECORDS: &str = "https://overbright.infinitymp.dev";
/// This game's meeting server and relay on Infinity (UDP).
pub const MEETING: &str = "overbright.infinitymp.dev:27021";

/// An Identity Provider's address as the account store and the tokens are compared by: no trailing slash, no
/// `#identity` tag, lower case, and the official one under its first name.
pub fn canonical(address: &str) -> String {
    let a = address.trim();
    let a = a.strip_suffix("#identity").unwrap_or(a).trim_end_matches('/').to_ascii_lowercase();
    if a == IDENTITY_ALIAS { IDENTITY.to_string() } else { a }
}

/// Text from the network as the menus may show it: no control characters, no edge spaces, at most `max` characters.
pub fn clean(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

/// Seconds since 1970.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_official_addresses_are_one() {
        for a in ["https://id.anarqz.dev", "https://id.infinitymp.dev/", " HTTPS://ID.infinitymp.dev#identity "] {
            assert_eq!(canonical(a), IDENTITY);
        }
        assert_eq!(canonical("http://127.0.0.1:7999/"), "http://127.0.0.1:7999");
    }

    #[test]
    fn shown_text_is_cleaned() {
        assert_eq!(clean(" a\u{7}b\n ", 10), "ab");
        assert_eq!(clean("abcdef", 3), "abc");
    }
}
