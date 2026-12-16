//! A folder's file listing, and the order it comes in (#702, docs/developing/determinism.md).
//!
//! `std::fs::read_dir` lists in the file system's own order, which differs between file systems, machines and
//! even runs. A result that depends on it (which of two packs wins, which file a case-blind name finds first, the
//! order loaded items are numbered in) differs between PCs. The rule: no code that loads data or builds the
//! simulation's world calls `std::fs::read_dir`; it calls [`read_dir`] here (the same entries in the same way,
//! `scripts/checks/dir_order.sh` fails on a direct call in those crates), and whatever it does with the entries
//! does not depend on their order: it sorts them, or takes the smallest name ([`find_ci`]). The check that this
//! holds is a run with the listing reversed or shuffled (`NFSU2_DIR_ORDER=reverse` or `shuffle:<seed>`), which
//! must leave every hash of the world unchanged.
//!
//! Case: names are folded with ASCII rules only (as [`crate::game_fs`] does and as the original's file names
//! need). Two names that differ only in case (possible on Linux) resolve to the exact spelling when asked for it,
//! else to the smallest name by byte order.

use std::fs::DirEntry;
use std::io;
use std::path::{Path, PathBuf};

/// How listings are ordered for the whole process (a test aid; the default is the file system's own order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// The file system's order, as `std::fs::read_dir` gives it.
    Native,
    /// The reverse of it.
    Reverse,
    /// A permutation from the seed.
    Shuffle(u64),
}

impl Order {
    /// `reverse`, `shuffle:<seed>` or anything else (native).
    pub fn parse(s: &str) -> Order {
        match s.trim() {
            "reverse" => Order::Reverse,
            t => match t.strip_prefix("shuffle:").and_then(|n| n.parse().ok()) {
                Some(seed) => Order::Shuffle(seed),
                None => Order::Native,
            },
        }
    }
}

// 0 = not read yet; else 1 native, 2 reverse, 3 + 4 * seed shuffle (the seed's top two bits are dropped).
static MODE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn code(o: Order) -> u64 {
    match o {
        Order::Native => 1,
        Order::Reverse => 2,
        Order::Shuffle(seed) => 3 | seed << 2,
    }
}

/// The process's order: `NFSU2_DIR_ORDER`'s unless [`set_order`] changed it.
pub fn mode() -> Order {
    use std::sync::atomic::Ordering::Relaxed;
    let mut c = MODE.load(Relaxed);
    if c == 0 {
        c = code(std::env::var("NFSU2_DIR_ORDER").map_or(Order::Native, |v| Order::parse(&v)));
        let _ = MODE.compare_exchange(0, c, Relaxed, Relaxed);
        c = MODE.load(Relaxed);
    }
    match c & 3 {
        1 => Order::Native,
        2 => Order::Reverse,
        _ => Order::Shuffle(c >> 2),
    }
}

/// Sets the process's order, for every thread (tests that run the loaders under each order; a test that does it
/// holds a lock of its own, and puts [`Order::Native`] back).
pub fn set_order(o: Order) {
    MODE.store(code(o), std::sync::atomic::Ordering::Relaxed);
}

/// Puts `v` in `order` (native: untouched).
pub fn arrange<T>(v: &mut [T], order: Order) {
    match order {
        Order::Native => {}
        Order::Reverse => v.reverse(),
        Order::Shuffle(seed) => {
            // splitmix64 into a Fisher-Yates shuffle.
            let mut s = seed;
            let mut next = move || {
                s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = s;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                z ^ (z >> 31)
            };
            for i in (1..v.len()).rev() {
                v.swap(i, (next() % (i as u64 + 1)) as usize);
            }
        }
    }
}

/// `std::fs::read_dir` with the process's [`Order`] applied: the same entries, in the same item type.
pub fn read_dir(dir: impl AsRef<Path>) -> io::Result<std::vec::IntoIter<io::Result<DirEntry>>> {
    read_dir_in(dir, mode())
}

/// [`read_dir`] under an explicit order (the tests').
pub fn read_dir_in(dir: impl AsRef<Path>, order: Order) -> io::Result<std::vec::IntoIter<io::Result<DirEntry>>> {
    let mut v: Vec<io::Result<DirEntry>> = std::fs::read_dir(dir)?.collect();
    arrange(&mut v, order);
    Ok(v.into_iter())
}

/// What [`find_ci`] looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    Any,
}

/// The entry of `dir` named `name` without regard to ASCII case: the exact spelling when there is one, else the
/// smallest name (byte order) of the ones that match, whatever order the file system lists them in.
pub fn find_ci(dir: &Path, name: &str, kind: Kind) -> Option<PathBuf> {
    find_ci_in(dir, name, kind, mode())
}

/// [`find_ci`] under an explicit listing order (the tests').
pub fn find_ci_in(dir: &Path, name: &str, kind: Kind, order: Order) -> Option<PathBuf> {
    let mut best: Option<(std::ffi::OsString, PathBuf)> = None;
    for e in read_dir_in(dir, order).ok()?.flatten() {
        let n = e.file_name();
        let Some(s) = n.to_str() else { continue };
        if !s.eq_ignore_ascii_case(name) {
            continue;
        }
        let ok = match (kind, e.file_type()) {
            (Kind::Any, _) => true,
            (Kind::File, Ok(t)) => t.is_file() || (t.is_symlink() && e.path().is_file()),
            (Kind::Dir, Ok(t)) => t.is_dir() || (t.is_symlink() && e.path().is_dir()),
            (_, Err(_)) => false,
        };
        if !ok {
            continue;
        }
        if s == name {
            return Some(e.path());
        }
        if best.as_ref().is_none_or(|(b, _)| n < *b) {
            best = Some((n, e.path()));
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests;
