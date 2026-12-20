//! The player's own chat word filter (#761): off by default; with "Filter chat words" on, the words of a list the player
//! edits (`chat-words.txt` beside the online key) are drawn as `*` in every chat line this game shows. It runs on this
//! computer only: nothing is sent, the server and the other players never see the list, and the chat log keeps what
//! the box showed.
//!
//! The list: one word per line, `#` starts a comment. A word matches a whole word of a line; `word*` also matches
//! longer words starting with it; `*word*` matches it anywhere inside a word. Matching ignores:
//!
//! - case and accents (`BÄD` is `bad`), and the usual digit and sign stand-ins (`b4d`, `8@d`: `0 o`, `1 ! | i`, `3 e`,
//!   `4 @ a`, `5 $ s`, `7 + t`, `8 b`);
//! - signs inside a word (`b.a.d`, `b-a_d`) and letters spaced out one by one (`b a d`);
//! - repeated letters (`baaaad`), while a word's own double letters still need two (`ass` is not `as`).

/// A word of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    /// The word as runs of (letter, count).
    runs: Vec<(char, usize)>,
    /// `word*`: longer words that start with it match too.
    prefix: bool,
    /// `*word*`: it matches anywhere in a word.
    inside: bool,
}

/// The most words a list holds and the longest word (a longer list or word is cut, so a huge file costs little).
pub const MAX_WORDS: usize = 2000;
pub const MAX_WORD_CHARS: usize = 40;

/// The file the list is in, beside the online key (as the chat log's folder is).
pub fn list_path(identity: &std::path::Path) -> std::path::PathBuf {
    identity.with_file_name("chat-words.txt")
}

/// What a new list file says (the launcher writes it when the player first opens the list).
pub const NEW_LIST: &str = "# Chat words to hide (Overbright): one word per line; lines starting with # are notes.\n\
# A word hides a whole word of a chat line. Write word* to hide longer words starting with it too,\n\
# and *word* to hide it anywhere inside a word. Case, accents, spacing and stand-ins like 4 for a are ignored.\n";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WordFilter {
    entries: Vec<Entry>,
}

/// A character as the filter compares it: lower case, no accent, stand-ins read as their letters; `None` for anything
/// that is not part of a word.
fn fold(c: char) -> Option<char> {
    let c = c.to_lowercase().next().unwrap_or(c);
    Some(match c {
        'a'..='z' => c,
        '0' => 'o',
        '1' | '!' | '|' | 'ì' | 'í' | 'î' | 'ï' | '¡' => 'i',
        '3' | 'è' | 'é' | 'ê' | 'ë' | '€' => 'e',
        '4' | '@' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ª' => 'a',
        '5' | '$' | '§' | 'ß' => 's',
        '7' | '+' => 't',
        '8' => 'b',
        '2' | '6' | '9' => c,
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'º' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'µ' => 'u',
        'ç' | '¢' | '©' => 'c',
        'ñ' => 'n',
        'ý' | 'ÿ' | '¥' => 'y',
        'ð' => 'd',
        'þ' => 'p',
        'æ' => 'a',
        '®' => 'r',
        _ => return None,
    })
}

fn runs(chars: impl Iterator<Item = char>) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = Vec::new();
    for c in chars {
        match out.last_mut() {
            Some((l, n)) if *l == c => *n += 1,
            _ => out.push((c, 1)),
        }
    }
    out
}

/// Whether the word's runs `w` hold the entry's runs `e` from run `at` on, each letter at least as often (a repeated
/// letter is the same letter; a double letter of the entry needs at least two). With `to_end` the entry must end where
/// the word does.
fn runs_match(e: &[(char, usize)], w: &[(char, usize)], at: usize, to_end: bool) -> bool {
    if at + e.len() > w.len() {
        return false;
    }
    e.iter().zip(&w[at..]).all(|((c, n), (wc, wn))| wc == c && wn >= n) && (!to_end || at + e.len() == w.len())
}

impl Entry {
    fn matches(&self, w: &[(char, usize)]) -> bool {
        if self.runs.is_empty() || w.is_empty() {
            return false;
        }
        if self.inside {
            (0..w.len()).any(|at| runs_match(&self.runs, w, at, false))
        } else {
            runs_match(&self.runs, w, 0, !self.prefix)
        }
    }
}

impl WordFilter {
    /// Reads a list (see the module's docs). Lines that hold no letter are left out.
    pub fn parse(text: &str) -> WordFilter {
        let mut entries: Vec<Entry> = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if entries.len() >= MAX_WORDS {
                break;
            }
            let line: String = line.chars().take(MAX_WORD_CHARS + 2).collect();
            let inside = line.len() > 2 && line.starts_with('*') && line.ends_with('*');
            let prefix = !inside && line.ends_with('*');
            let core = line.trim_matches('*');
            let r = runs(core.chars().filter_map(fold));
            if r.is_empty() {
                continue;
            }
            let e = Entry { runs: r, prefix, inside };
            if !entries.contains(&e) {
                entries.push(e);
            }
        }
        WordFilter { entries }
    }

    /// Reads the list file; a missing or unreadable file is an empty list.
    pub fn load(path: &std::path::Path) -> WordFilter {
        std::fs::read_to_string(path).map(|t| WordFilter::parse(&t)).unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The words of the list.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    fn hit(&self, folded: &[char]) -> bool {
        let w = runs(folded.iter().copied());
        self.entries.iter().any(|e| e.matches(&w))
    }

    /// `line` with every matched word drawn as `*` (one for each of its characters; the spaces of a spaced-out word
    /// stay). A line with no match comes back as it was.
    pub fn apply(&self, line: &str) -> String {
        if self.entries.is_empty() {
            return line.to_string();
        }
        let chars: Vec<char> = line.chars().collect();
        // Words: runs of characters that are not whitespace, each with its folded letters.
        let mut words: Vec<(usize, usize, Vec<char>, Vec<char>)> = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i].is_whitespace() {
                i += 1;
                continue;
            }
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            let f: Vec<char> = chars[start..i].iter().copied().filter_map(fold).collect();
            // A sign that stands in for a letter (`!`, `$`, `@`) at either end may also be just a sign: "bad!" is "bad".
            let sign = |c: &char| !c.is_alphanumeric() && fold(*c).is_some();
            let core = &chars[start..i];
            let lead = core.iter().take_while(|c| sign(c) || fold(**c).is_none()).count();
            let trail = core[lead..].iter().rev().take_while(|c| sign(c) || fold(**c).is_none()).count();
            let trimmed: Vec<char> = core[lead..core.len() - trail].iter().copied().filter_map(fold).collect();
            words.push((start, i, f, trimmed));
        }
        let mut hide = vec![false; chars.len()];
        let mark = |a: usize, b: usize, hide: &mut Vec<bool>| {
            for (k, h) in hide.iter_mut().enumerate().take(b).skip(a) {
                *h = !chars[k].is_whitespace();
            }
        };
        for (a, b, f, t) in &words {
            if self.hit(f) || (t != f && self.hit(t)) {
                mark(*a, *b, &mut hide);
            }
        }
        // Letters spaced out one by one ("b a d"): each run of one-letter words is read as one word too, and every
        // stretch of it that is a word of the list is hidden.
        let mut k = 0;
        while k < words.len() {
            if words[k].2.len() != 1 {
                k += 1;
                continue;
            }
            let mut end = k;
            while end + 1 < words.len() && words[end + 1].2.len() == 1 {
                end += 1;
            }
            if end > k {
                for s in k..=end {
                    for e in s + 1..=end {
                        let f: Vec<char> = words[s..=e].iter().map(|w| w.2[0]).collect();
                        if self.hit(&f) {
                            mark(words[s].0, words[e].1, &mut hide);
                        }
                    }
                }
            }
            k = end + 1;
        }
        chars.iter().zip(hide).map(|(c, h)| if h { '*' } else { *c }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f() -> WordFilter {
        WordFilter::parse("# my list\n\nbad\nass\nnoob*\n*heck*\n  \n#bad2\n!!!\n")
    }

    #[test]
    fn whole_words_prefixes_and_inside() {
        let f = f();
        assert_eq!(f.len(), 5, "'!!!' reads as 'iii', a word of its own; '#bad2' is a note");
    }

    #[test]
    fn a_plain_match_hides_the_word_and_nothing_else() {
        let f = WordFilter::parse("bad\nass\nnoob*\n*heck*\n");
        assert_eq!(f.apply("you are bad at this"), "you are *** at this");
        assert_eq!(f.apply("bad, really"), "**** really", "the sign belongs to the word");
        assert_eq!(f.apply("badge and badly"), "badge and badly", "a whole word only");
        assert_eq!(f.apply("as I said, pass the class"), "as I said, pass the class", "no Scunthorpe: ass is not in pass");
        assert_eq!(f.apply("noob noobs n00bz"), "**** ***** *****");
        assert_eq!(f.apply("what the heck, heckler and checking"), "what the ***** ******* and ********");
        assert_eq!(f.apply("nothing here"), "nothing here");
        assert_eq!(WordFilter::default().apply("bad"), "bad", "an empty list hides nothing");
    }

    /// Filter bypass attempts: case, accents, stand-ins, signs inside, spacing, repeated letters.
    #[test]
    fn bypass_attempts_are_caught() {
        let f = WordFilter::parse("bad\nass\n");
        for (typed, shown) in [
            ("BAD", "***"),
            ("BäD", "***"),
            ("b4d", "***"),
            ("8@d", "***"),
            ("b.a.d", "*****"),
            ("b-a_d!", "******"),
            ("b a d", "* * *"),
            ("so b  a d man", "so *  * * man"),
            ("baaaaad", "*******"),
            ("BBaaDD", "******"),
            ("a$$", "***"),
            ("4ss", "***"),
            ("áss", "***"),
        ] {
            assert_eq!(f.apply(typed), shown, "{typed}");
        }
        // A word's own double letter still needs two: 'as' is not 'ass'.
        assert_eq!(f.apply("as a s"), "as a s");
    }

    #[test]
    fn a_huge_or_odd_list_costs_little_and_breaks_nothing() {
        let big: String = (0..5000).map(|i| format!("w{i}\n")).collect();
        assert_eq!(WordFilter::parse(&big).len(), MAX_WORDS);
        let long = WordFilter::parse(&"x".repeat(10_000));
        assert_eq!(long.entries[0].runs, vec![('x', MAX_WORD_CHARS + 2)]);
        let odd = WordFilter::parse("*\n**\n***\n\u{1F600}\n");
        assert!(odd.is_empty(), "{odd:?}");
        // Lines of every length and character the chat carries go through unharmed.
        let g = WordFilter::parse("bad");
        let line: String = (0x20u8..=0x7E).chain(0xA1..=0xFF).map(char::from).collect();
        assert_eq!(g.apply(&line).chars().count(), line.chars().count());
        assert_eq!(g.apply(&"a ".repeat(60)), "a ".repeat(60));
    }
}
