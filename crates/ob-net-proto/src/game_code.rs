//! A game room's join code (version 5, #762): the code a server makes for a lobby game a host creates on it, and that
//! only that server resolves.
//!
//! 45 random bits as nine characters, then one check character: ten characters written in two blocks of five,
//! `XXXXX-XXXXX`. The alphabet is Crockford's base32 (`0-9`, `A-Z` without I, L, O and U), the one of the room code:
//! no two characters look alike, and a reader takes `O` as 0 and `I` / `L` as 1, any case, with or without the dash
//! and spaces. The check is a weighted sum over GF(32): it catches every single wrong character and every swap of
//! two neighbours, so a typo is told at once and does not cost one of the server's tries (it is no secret: it is made from
//! the other nine). The length (ten) tells it apart from a room code (eleven) and the join codes of a host (14 and
//! longer).
//!
//! The wire carries the 45 bits only ([`crate::ClientMsg::JoinGame`], [`crate::ServerMsg::GameCreated`]); the text is
//! the games' business. The server draws the bits from the system's randomness and keeps a code for as long as its
//! game's room is open.

/// The random bits of a code.
pub const CODE_BITS: u32 = 45;
/// Characters of a code's text without the dash: nine of the code, one check.
pub const CODE_CHARS: usize = 10;

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A game room's join code: [`CODE_BITS`] bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GameCode(u64);

/// Why a text is not a game code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameCodeError {
    /// A character outside the alphabet.
    BadChar,
    /// Not ten characters.
    BadLength,
    /// A typo: the check character does not match.
    BadCheck,
}

impl std::fmt::Display for GameCodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            GameCodeError::BadChar => "the game code has a character it cannot contain",
            GameCodeError::BadLength => "a game code has ten characters",
            GameCodeError::BadCheck => "the game code has a typo (its check failed)",
        })
    }
}

impl std::error::Error for GameCodeError {}

/// Multiplication in GF(32) (the polynomial x^5 + x^2 + 1).
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0;
    while b != 0 {
        if b & 1 != 0 {
            r ^= a;
        }
        b >>= 1;
        a <<= 1;
        if a & 32 != 0 {
            a ^= 0x25;
        }
    }
    r
}

/// The check character: the sum over GF(32) of each digit times x^(position + 1). A changed digit changes the sum by
/// a non-zero multiple; two swapped neighbours change it by x^i (1 + x) times their difference, never zero.
fn check_digit(digits: &[u8]) -> u8 {
    let mut weight = 1u8;
    digits.iter().fold(0u8, |sum, &d| {
        weight = gf_mul(weight, 2);
        sum ^ gf_mul(weight, d)
    })
}

fn digits(bits: u64) -> [u8; CODE_CHARS - 1] {
    let mut d = [0u8; CODE_CHARS - 1];
    for (i, x) in d.iter_mut().enumerate() {
        *x = ((bits >> (5 * (CODE_CHARS - 2 - i))) & 31) as u8;
    }
    d
}

impl GameCode {
    /// The code of these bits; `None` past [`CODE_BITS`].
    pub fn new(bits: u64) -> Option<Self> {
        (bits <= crate::limits::MAX_GAME_CODE).then_some(Self(bits))
    }

    /// The code made of the low [`CODE_BITS`] of `random` (the server's draw).
    pub fn from_random(random: u64) -> Self {
        Self(random & crate::limits::MAX_GAME_CODE)
    }

    pub fn bits(self) -> u64 {
        self.0
    }

    /// The text a player reads out or pastes: `XXXXX-XXXXX`.
    pub fn text(self) -> String {
        let d = digits(self.0);
        let mut s = String::with_capacity(CODE_CHARS + 1);
        for (i, &x) in d.iter().chain(std::iter::once(&check_digit(&d))).enumerate() {
            if i == 5 {
                s.push('-');
            }
            s.push(ALPHABET[usize::from(x)] as char);
        }
        s
    }

    /// Reads a code a player typed: any case, `O` as 0, `I` and `L` as 1, dashes and spaces ignored.
    pub fn parse(text: &str) -> Result<Self, GameCodeError> {
        let mut d = Vec::with_capacity(CODE_CHARS);
        for c in text.chars().filter(|c| *c != '-' && !c.is_whitespace()) {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            let v = ALPHABET.iter().position(|&a| a as char == c).ok_or(GameCodeError::BadChar)?;
            if d.len() == CODE_CHARS {
                return Err(GameCodeError::BadLength);
            }
            d.push(v as u8);
        }
        if d.len() != CODE_CHARS {
            return Err(GameCodeError::BadLength);
        }
        if check_digit(&d[..CODE_CHARS - 1]) != d[CODE_CHARS - 1] {
            return Err(GameCodeError::BadCheck);
        }
        Ok(Self(d[..CODE_CHARS - 1].iter().fold(0u64, |acc, &x| acc << 5 | u64::from(x))))
    }
}

impl std::fmt::Display for GameCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips_and_has_its_shape() {
        for bits in [0, 1, 31, 32, 0x1234_5678_9AB, crate::limits::MAX_GAME_CODE] {
            let c = GameCode::new(bits).unwrap();
            let t = c.text();
            assert_eq!(t.len(), 11, "{t}");
            assert_eq!(t.as_bytes()[5], b'-');
            assert_eq!(GameCode::parse(&t), Ok(c));
            assert_eq!(GameCode::parse(&t.to_lowercase().replace('-', " ")), Ok(c));
        }
        assert_eq!(GameCode::new(crate::limits::MAX_GAME_CODE + 1), None);
        assert_eq!(GameCode::from_random(u64::MAX).bits(), crate::limits::MAX_GAME_CODE);
        // The example the release notes show is a real code.
        assert_eq!(GameCode::parse("7K2QM-X94DF").map(GameCode::text).as_deref(), Ok("7K2QM-X94DF"));
    }

    #[test]
    fn look_alikes_read_as_the_digit() {
        let c = GameCode::new(0).unwrap();
        assert_eq!(c.text(), "00000-00000");
        assert_eq!(GameCode::parse("ooooo-oooo0"), Ok(c));
        let one = GameCode::new(0b00001_00001_00001_00001_00001_00001_00001_00001_00001).unwrap();
        let t = one.text();
        assert_eq!(GameCode::parse(&t.replacen('1', "I", 1).replacen('1', "l", 1)), Ok(one));
        // U is in no reading.
        assert_eq!(GameCode::parse("U0000-00000"), Err(GameCodeError::BadChar));
    }

    #[test]
    fn every_single_typo_and_every_neighbour_swap_is_caught() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..200 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let c = GameCode::from_random(seed);
            let t: Vec<char> = c.text().chars().filter(|&ch| ch != '-').collect();
            for i in 0..t.len() {
                for &a in ALPHABET {
                    if a as char == t[i] {
                        continue;
                    }
                    let mut m = t.clone();
                    m[i] = a as char;
                    assert_eq!(GameCode::parse(&m.iter().collect::<String>()), Err(GameCodeError::BadCheck));
                }
                if i + 1 < t.len() && t[i] != t[i + 1] {
                    let mut m = t.clone();
                    m.swap(i, i + 1);
                    assert_eq!(
                        GameCode::parse(&m.iter().collect::<String>()),
                        Err(GameCodeError::BadCheck),
                        "{t:?} {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn wrong_lengths_are_refused() {
        assert_eq!(GameCode::parse(""), Err(GameCodeError::BadLength));
        assert_eq!(GameCode::parse("00000-0000"), Err(GameCodeError::BadLength));
        assert_eq!(GameCode::parse("00000-000000"), Err(GameCodeError::BadLength));
        // A room code (eleven characters) is not a game code.
        assert_eq!(GameCode::parse("RRRR-SSSS-SSC").map(|_| ()), Err(GameCodeError::BadLength));
    }
}
