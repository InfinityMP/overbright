//! The document tree the menu files are read from: a menu package is up to a megabyte of text and the game reads two
//! hundred of them at its start, so the text goes through [`fast`], a reader of the TOML the writers use (plain keys,
//! decimal and hexadecimal numbers, strings with the usual escapes, arrays, inline tables, `[a.b]` and `[[a.b]]`
//! headers, comments). Anything else, and every text that is not TOML, it gives up on; the general TOML parser then
//! reads the text into the same tree ([`parse`]), with its messages. A text both accept gives the same tree.

use crate::{Refusal, Rule, names, text};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Num {
    Int(i64),
    Float(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum V<'a> {
    Num(Num),
    Bool(bool),
    Str(Cow<'a, str>),
    /// An array of plain numbers: a range of [`Doc::nums`].
    Nums(u32, u32),
    Arr(Vec<V<'a>>),
    Tab(Table<'a>),
    /// The tables of `[[name]]` headers.
    Tabs(Vec<Table<'a>>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Table<'a> {
    entries: Vec<(Cow<'a, str>, V<'a>)>,
    /// Written inline: no header may reach into it.
    inline: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Doc<'a> {
    pub root: Table<'a>,
    pub nums: Vec<Num>,
}

#[cfg(test)]
impl<'a> Table<'a> {
    pub fn entries(&self) -> &[(Cow<'a, str>, V<'a>)] {
        &self.entries
    }
}

/// The tree of `src`.
pub(crate) fn parse(src: &str) -> Result<Doc<'_>, Refusal> {
    match fast(src) {
        Some(d) => Ok(d),
        None => general(src),
    }
}

/// The tree of `src` by the general TOML parser.
pub(crate) fn general<'a>(src: &str) -> Result<Doc<'a>, Refusal> {
    fn value<'a>(v: toml::Value, nums: &mut Vec<Num>) -> V<'a> {
        match v {
            toml::Value::Integer(i) => V::Num(Num::Int(i)),
            toml::Value::Float(f) => V::Num(Num::Float(f)),
            toml::Value::Boolean(b) => V::Bool(b),
            toml::Value::String(s) => V::Str(Cow::Owned(s)),
            toml::Value::Datetime(d) => V::Str(Cow::Owned(d.to_string())),
            toml::Value::Array(a) => {
                let plain = |v: &toml::Value| matches!(v, toml::Value::Integer(_) | toml::Value::Float(_));
                if a.iter().all(plain) {
                    let at = nums.len() as u32;
                    nums.extend(a.iter().map(|v| match v {
                        toml::Value::Integer(i) => Num::Int(*i),
                        v => Num::Float(v.as_float().unwrap_or(0.0)),
                    }));
                    V::Nums(at, a.len() as u32)
                } else {
                    V::Arr(a.into_iter().map(|v| value(v, nums)).collect())
                }
            }
            toml::Value::Table(t) => V::Tab(table(t, nums)),
        }
    }
    fn table<'a>(t: toml::Table, nums: &mut Vec<Num>) -> Table<'a> {
        Table { entries: t.into_iter().map(|(k, v)| (Cow::Owned(k), value(v, nums))).collect(), inline: false }
    }
    let t = text::parse_toml(src)?;
    let mut nums = Vec::new();
    let root = table(t, &mut nums);
    Ok(Doc { root, nums })
}

// ---- the fast reader --------------------------------------------------------------------------------------------

struct P<'a> {
    src: &'a str,
    b: &'a [u8],
    at: usize,
    nums: Vec<Num>,
}

/// The tree of a text in the writers' subset of TOML; None for anything else.
pub(crate) fn fast(src: &str) -> Option<Doc<'_>> {
    let mut p = P { src, b: src.as_bytes(), at: 0, nums: Vec::with_capacity(src.len() / 12) };
    let mut root = Table::default();
    p.body(&mut root)?;
    loop {
        // At a header's `[`, or at the end.
        if p.at >= p.b.len() {
            break;
        }
        p.at += 1;
        let list = p.eat(b'[');
        let mut path: [&str; 4] = [""; 4];
        let mut n = 0;
        loop {
            *path.get_mut(n)? = p.key()?;
            n += 1;
            if !p.eat(b'.') {
                break;
            }
        }
        if !(p.eat(b']') && (!list || p.eat(b']')) && p.line_end()) {
            return None;
        }
        let mut t = &mut root;
        for k in &path[..n - 1] {
            t = match t.entries.iter_mut().rev().find(|e| e.0 == *k)? {
                (_, V::Tabs(v)) => v.last_mut()?,
                (_, V::Tab(s)) if !s.inline => s,
                _ => return None,
            };
        }
        let last = path[n - 1];
        let found = t.entries.iter().rposition(|e| e.0 == last);
        let new = match (found, list) {
            (None, false) => {
                t.entries.push((Cow::Borrowed(last), V::Tab(Table::default())));
                match &mut t.entries.last_mut()?.1 {
                    V::Tab(s) => s,
                    _ => return None,
                }
            }
            (None, true) => {
                t.entries.push((Cow::Borrowed(last), V::Tabs(vec![Table::default()])));
                match &mut t.entries.last_mut()?.1 {
                    V::Tabs(v) => v.last_mut()?,
                    _ => return None,
                }
            }
            (Some(i), true) => match &mut t.entries[i].1 {
                V::Tabs(v) => {
                    v.push(Table::default());
                    v.last_mut()?
                }
                _ => return None,
            },
            (Some(_), false) => return None,
        };
        p.body(new)?;
    }
    Some(Doc { root, nums: p.nums })
}

impl<'a> P<'a> {
    fn eat(&mut self, c: u8) -> bool {
        let hit = self.b.get(self.at) == Some(&c);
        self.at += usize::from(hit);
        hit
    }

    fn blanks(&mut self) {
        while matches!(self.b.get(self.at), Some(b' ' | b'\t')) {
            self.at += 1;
        }
    }

    fn comment(&mut self) -> Option<()> {
        while let Some(&c) = self.b.get(self.at) {
            match c {
                b'\n' | b'\r' => break,
                // A control character in a comment is a TOML error: the general parser's to say.
                0..=8 | 11..=31 | 127 => return None,
                _ => self.at += 1,
            }
        }
        Some(())
    }

    /// Blanks, a comment and the line's end (or the text's).
    fn line_end(&mut self) -> bool {
        self.blanks();
        if self.b.get(self.at) == Some(&b'#') && self.comment().is_none() {
            return false;
        }
        match self.b.get(self.at) {
            None => true,
            Some(b'\n') => {
                self.at += 1;
                true
            }
            Some(b'\r') if self.b.get(self.at + 1) == Some(&b'\n') => {
                self.at += 2;
                true
            }
            _ => false,
        }
    }

    /// Blanks, comments and line ends.
    fn space(&mut self) -> Option<()> {
        loop {
            match self.b.get(self.at) {
                Some(b' ' | b'\t' | b'\n') => self.at += 1,
                Some(b'\r') if self.b.get(self.at + 1) == Some(&b'\n') => self.at += 2,
                Some(b'#') => self.comment()?,
                _ => return Some(()),
            }
        }
    }

    fn key(&mut self) -> Option<&'a str> {
        let from = self.at;
        while matches!(self.b.get(self.at), Some(c) if c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-') {
            self.at += 1;
        }
        (self.at > from).then(|| &self.src[from..self.at])
    }

    /// The `key = value` lines up to the next header or the end.
    fn body(&mut self, t: &mut Table<'a>) -> Option<()> {
        loop {
            self.space()?;
            match self.b.get(self.at) {
                None | Some(b'[') => return Some(()),
                _ => {}
            }
            self.entry(t)?;
            if !self.line_end() {
                return None;
            }
        }
    }

    fn entry(&mut self, t: &mut Table<'a>) -> Option<()> {
        let k = self.key()?;
        self.blanks();
        if !self.eat(b'=') {
            return None;
        }
        self.blanks();
        if t.entries.iter().any(|e| e.0 == k) {
            return None;
        }
        let v = self.value(0)?;
        t.entries.push((Cow::Borrowed(k), v));
        Some(())
    }

    fn value(&mut self, depth: usize) -> Option<V<'a>> {
        if depth > 16 {
            return None;
        }
        match *self.b.get(self.at)? {
            b'"' => self.string().map(V::Str),
            b'[' => self.array(depth),
            b'{' => {
                self.at += 1;
                let mut t = Table { entries: Vec::with_capacity(3), inline: true };
                self.blanks();
                if self.eat(b'}') {
                    return Some(V::Tab(t));
                }
                loop {
                    self.entry(&mut t)?;
                    self.blanks();
                    if self.eat(b'}') {
                        return Some(V::Tab(t));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                    self.blanks();
                }
            }
            b't' if self.b[self.at..].starts_with(b"true") => {
                self.at += 4;
                Some(V::Bool(true))
            }
            b'f' if self.b[self.at..].starts_with(b"false") => {
                self.at += 5;
                Some(V::Bool(false))
            }
            _ => self.number().map(V::Num),
        }
    }

    fn array(&mut self, depth: usize) -> Option<V<'a>> {
        self.at += 1;
        let from = self.nums.len();
        // Numbers only, as most arrays are: straight into the list.
        loop {
            self.space()?;
            if self.eat(b']') {
                return Some(V::Nums(from as u32, (self.nums.len() - from) as u32));
            }
            if !matches!(self.b.get(self.at), Some(b'-' | b'0'..=b'9')) {
                break;
            }
            let n = self.number()?;
            self.nums.push(n);
            self.space()?;
            if !self.eat(b',') {
                return self.eat(b']').then_some(V::Nums(from as u32, (self.nums.len() - from) as u32));
            }
        }
        let mut a: Vec<V<'a>> = self.nums.drain(from..).map(V::Num).collect();
        loop {
            self.space()?;
            if self.eat(b']') {
                return Some(V::Arr(a));
            }
            a.push(self.value(depth + 1)?);
            self.space()?;
            if !self.eat(b',') {
                return self.eat(b']').then_some(V::Arr(a));
            }
        }
    }

    fn string(&mut self) -> Option<Cow<'a, str>> {
        self.at += 1;
        let from = self.at;
        // A multi-line string: the general parser's.
        if self.b[from..].starts_with(b"\"\"") {
            return None;
        }
        let mut owned: Option<String> = None;
        let mut run = from;
        loop {
            match *self.b.get(self.at)? {
                b'"' => {
                    let rest = &self.src[run..self.at];
                    self.at += 1;
                    return Some(match owned {
                        None => Cow::Borrowed(rest),
                        Some(mut s) => {
                            s.push_str(rest);
                            Cow::Owned(s)
                        }
                    });
                }
                b'\\' => {
                    let s = owned.get_or_insert_with(String::new);
                    s.push_str(&self.src[run..self.at]);
                    s.push(match *self.b.get(self.at + 1)? {
                        b'\\' => '\\',
                        b'"' => '"',
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'u' => {
                            let hex = self.src.get(self.at + 2..self.at + 6)?;
                            if !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                                return None;
                            }
                            self.at += 4;
                            char::from_u32(u32::from_str_radix(hex, 16).ok()?)?
                        }
                        _ => return None,
                    });
                    self.at += 2;
                    run = self.at;
                }
                0..=8 | 10..=31 | 127 => return None,
                _ => self.at += 1,
            }
        }
    }

    /// A number as TOML reads it: an integer (decimal or `0x`), or a float rounded to binary64 once.
    fn number(&mut self) -> Option<Num> {
        let from = self.at;
        let neg = self.eat(b'-');
        if !neg && self.b[self.at..].starts_with(b"0x") {
            self.at += 2;
            let (mut v, mut n) = (0u64, 0);
            while let Some(d) = self.b.get(self.at).and_then(|c| (*c as char).to_digit(16)) {
                v = v << 4 | u64::from(d);
                n += 1;
                self.at += 1;
            }
            return (n > 0 && n < 16 && !self.word_goes_on()).then_some(Num::Int(v as i64));
        }
        let (mut mant, mut digits) = (0u64, 0usize);
        let first = self.at;
        while let Some(c @ b'0'..=b'9') = self.b.get(self.at) {
            mant = mant.wrapping_mul(10).wrapping_add(u64::from(c - b'0'));
            digits += 1;
            self.at += 1;
        }
        if digits == 0 || (digits > 1 && self.b[first] == b'0') {
            return None;
        }
        let mut frac = 0usize;
        let mut float = false;
        if self.b.get(self.at) == Some(&b'.') {
            self.at += 1;
            float = true;
            while let Some(c @ b'0'..=b'9') = self.b.get(self.at) {
                mant = mant.wrapping_mul(10).wrapping_add(u64::from(c - b'0'));
                frac += 1;
                self.at += 1;
            }
            if frac == 0 {
                return None;
            }
        }
        let mut exp = false;
        if matches!(self.b.get(self.at), Some(b'e' | b'E')) {
            (float, exp) = (true, true);
            self.at += 1;
            if matches!(self.b.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            let e = self.at;
            while self.b.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
            }
            if self.at == e {
                return None;
            }
        }
        if self.word_goes_on() {
            return None;
        }
        if !float {
            return (digits <= 18).then(|| Num::Int(if neg { -(mant as i64) } else { mant as i64 }));
        }
        // Up to 15 digits and a power of ten up to 10^15 are exact in binary64, so one division rounds once: the
        // correctly rounded value, as the standard parser gives it.
        if !exp && digits + frac <= 15 {
            let v = mant as f64 / POW10[frac];
            return Some(Num::Float(if neg { -v } else { v }));
        }
        self.src[from..self.at].parse::<f64>().ok().filter(|v| v.is_finite()).map(Num::Float)
    }

    fn word_goes_on(&self) -> bool {
        matches!(self.b.get(self.at), Some(c) if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-' | b'+' | b':'))
    }
}

const POW10: [f64; 16] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15];

// ---- reading a table --------------------------------------------------------------------------------------------

/// The reader of one table: every key taken is marked, [`Rd::finish`] refuses the rest (CONV.4).
pub(crate) struct Rd<'d, 'a> {
    t: &'d Table<'a>,
    nums: &'d [Num],
    used: u64,
    next: usize,
}

fn no(rule: Rule, key: &str, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg).in_field(key)
}

pub(crate) fn missing(key: &str) -> Refusal {
    no(Rule::Conv5, key, "required field missing")
}

impl<'d, 'a> Rd<'d, 'a> {
    pub fn new(t: &'d Table<'a>, nums: &'d [Num]) -> Rd<'d, 'a> {
        Rd { t, nums, used: 0, next: 0 }
    }

    /// The value of `key`, None when absent. The writers keep one key order, so the search starts after the key taken
    /// last.
    pub fn get(&mut self, key: &str) -> Option<&'d V<'a>> {
        let e = &self.t.entries;
        let i = (self.next..e.len()).chain(0..self.next.min(e.len())).find(|&i| e[i].0 == key)?;
        self.next = i + 1;
        if i < 64 {
            self.used |= 1 << i;
        }
        Some(&e[i].1)
    }

    pub fn int(&mut self, key: &str, lo: i64, hi: i64) -> Result<Option<i64>, Refusal> {
        match self.get(key) {
            None => Ok(None),
            Some(V::Num(Num::Int(i))) if (lo..=hi).contains(i) => Ok(Some(*i)),
            Some(V::Num(Num::Int(i))) => Err(no(Rule::Conv6, key, format!("{i} is outside {lo}..={hi}"))),
            Some(_) => Err(no(Rule::Conv6, key, "a whole number was expected")),
        }
    }

    pub fn u32(&mut self, key: &str) -> Result<Option<u32>, Refusal> {
        Ok(self.int(key, 0, i64::from(u32::MAX))?.map(|v| v as u32))
    }

    pub fn i32(&mut self, key: &str) -> Result<Option<i32>, Refusal> {
        Ok(self.int(key, i64::from(i32::MIN), i64::from(i32::MAX))?.map(|v| v as i32))
    }

    pub fn f32(&mut self, key: &str) -> Result<Option<f32>, Refusal> {
        self.get(key).map(|v| f32_of(v).map_err(|m| no(Rule::Conv6, key, m))).transpose()
    }

    pub fn bool(&mut self, key: &str) -> Result<Option<bool>, Refusal> {
        match self.get(key) {
            None => Ok(None),
            Some(V::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(no(Rule::Conv6, key, "true or false was expected")),
        }
    }

    pub fn str(&mut self, key: &str) -> Result<Option<&'d str>, Refusal> {
        match self.get(key) {
            None => Ok(None),
            Some(V::Str(s)) => Ok(Some(s)),
            Some(_) => Err(no(Rule::Conv6, key, "a string was expected")),
        }
    }

    /// A `hash32` string (`0x` and eight upper-case hex digits).
    pub fn hash(&mut self, key: &str) -> Result<Option<u32>, Refusal> {
        self.str(key)?.map(|s| names::parse_hash32(s).map_err(|r| no(r.rule, key, r.message))).transpose()
    }

    pub fn strings(&mut self, key: &str) -> Result<Option<Vec<String>>, Refusal> {
        match self.get(key) {
            None => Ok(None),
            Some(V::Nums(_, 0)) => Ok(Some(Vec::new())),
            Some(V::Arr(a)) => a
                .iter()
                .map(|v| match v {
                    V::Str(s) => Ok(s.to_string()),
                    _ => Err(no(Rule::Conv6, key, "an array of strings was expected")),
                })
                .collect::<Result<_, _>>()
                .map(Some),
            Some(_) => Err(no(Rule::Conv6, key, "an array of strings was expected")),
        }
    }

    /// The numbers of an array, as they are written.
    pub fn numbers(&mut self, key: &str) -> Result<Option<Cow<'d, [Num]>>, Refusal> {
        self.get(key).map(|v| numbers_of(v, self.nums).ok_or_else(|| no(Rule::Conv6, key, "an array of numbers was expected"))).transpose()
    }

    /// An array of `N` floats.
    pub fn floats<const N: usize>(&mut self, key: &str) -> Result<Option<[f32; N]>, Refusal> {
        let nums = self.nums;
        let Some(v) = self.get(key) else { return Ok(None) };
        let bad = || no(Rule::Conv6, key, format!("an array of {N} numbers was expected"));
        let mut o = [0f32; N];
        match v {
            V::Nums(at, n) if *n as usize == N => {
                for (d, x) in o.iter_mut().zip(&nums[*at as usize..]) {
                    *d = to_f32(*x).map_err(|m| no(Rule::Conv6, key, m))?;
                }
            }
            V::Arr(a) if a.len() == N => {
                for (d, x) in o.iter_mut().zip(a) {
                    *d = f32_of(x).map_err(|m| no(Rule::Conv6, key, m))?;
                }
            }
            _ => return Err(bad()),
        }
        Ok(Some(o))
    }

    /// The tables of an array of tables, however it is written.
    pub fn tables(&mut self, key: &str, max: usize) -> Result<Option<Vec<Rd<'d, 'a>>>, Refusal> {
        let nums = self.nums;
        let v: Vec<Rd<'d, 'a>> = match self.get(key) {
            None => return Ok(None),
            Some(V::Tabs(v)) => v.iter().map(|t| Rd::new(t, nums)).collect(),
            Some(V::Nums(_, 0)) => Vec::new(),
            Some(V::Arr(a)) => a
                .iter()
                .map(|v| match v {
                    V::Tab(t) => Ok(Rd::new(t, nums)),
                    _ => Err(no(Rule::Conv6, key, "an array of tables was expected")),
                })
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(no(Rule::Conv6, key, "an array of tables was expected")),
        };
        if v.len() > max {
            return Err(no(Rule::Conv12, key, format!("{} elements, at most {max}", v.len())));
        }
        Ok(Some(v))
    }

    /// The rows of an array of number arrays.
    pub fn rows(&mut self, key: &str) -> Result<Option<Vec<Cow<'d, [Num]>>>, Refusal> {
        let nums = self.nums;
        let bad = || no(Rule::Conv6, key, "an array of number arrays was expected");
        match self.get(key) {
            None => Ok(None),
            Some(V::Nums(_, 0)) => Ok(Some(Vec::new())),
            Some(V::Arr(a)) => {
                a.iter().map(|v| numbers_of(v, nums).ok_or_else(bad)).collect::<Result<_, _>>().map(Some)
            }
            Some(_) => Err(bad()),
        }
    }

    pub fn table(&mut self, key: &str) -> Result<Option<Rd<'d, 'a>>, Refusal> {
        let nums = self.nums;
        match self.get(key) {
            None => Ok(None),
            Some(V::Tab(t)) => Ok(Some(Rd::new(t, nums))),
            Some(_) => Err(no(Rule::Conv6, key, "a table was expected")),
        }
    }

    /// Refuses the keys nothing took (outside `extras` and `ext`).
    pub fn finish(self) -> Result<(), Refusal> {
        for (i, (k, _)) in self.t.entries.iter().enumerate() {
            if (i >= 64 || self.used >> i & 1 == 0) && k != "extras" && k != "ext" {
                return Err(no(Rule::Conv4, k, "unknown key"));
            }
        }
        Ok(())
    }
}

fn numbers_of<'d>(v: &V, nums: &'d [Num]) -> Option<Cow<'d, [Num]>> {
    match v {
        V::Nums(at, n) => Some(Cow::Borrowed(&nums[*at as usize..(*at + *n) as usize])),
        // Numbers with an exact-bits escape among them.
        V::Arr(a) => a
            .iter()
            .map(|v| match v {
                V::Num(n) => Some(*n),
                V::Str(_) => f32_of(v).ok().map(|x| Num::Float(f64::from(x))),
                _ => None,
            })
            .collect::<Option<Vec<Num>>>()
            .map(Cow::Owned),
        _ => None,
    }
}

/// A number as an `f32` field takes it (conventions.md §3.4).
pub(crate) fn to_f32(n: Num) -> Result<f32, &'static str> {
    match n {
        Num::Int(i) => Ok(i as f64 as f32),
        Num::Float(f) => {
            let x = f as f32;
            if f.is_finite() && x.is_infinite() { Err("outside the range of a 32-bit float") } else { Ok(x) }
        }
    }
}

fn f32_of(v: &V) -> Result<f32, &'static str> {
    match v {
        V::Num(n) => to_f32(*n),
        V::Str(s) => s
            .strip_prefix("bits:0x")
            .filter(|h| h.len() == 8 && h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'A'..=b'F')))
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .map(f32::from_bits)
            .ok_or("a string that is not a `bits:0xXXXXXXXX` escape"),
        _ => Err("a number was expected"),
    }
}
