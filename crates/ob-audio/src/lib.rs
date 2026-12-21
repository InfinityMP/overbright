//! Overbright's audio layer (ARCHITECTURE.md "Layers"): the game's sound banks and engine recordings decoded as
//! SPEED2.EXE does, the car's, the world's and the front end's voices, the music and the speech, the mix map and
//! the software mixer. On ob-core, ob-formats, ob-map, ob-settings, ob-assets and ob-sim; the library (`nfsu2`)
//! re-exports the module at its old path.

/// This crate's build id (build_support/build_id.rs): the caches its code makes are named and checked by it.
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));

#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

pub mod audio;

/// The folders the mod packs' replacement sounds are read from (`ob_assets::mod_packs::overlay_roots`). In this
/// crate's tests a test that needs a pack gives it to its own thread only ([`ThreadPack`]): the mounted packs and the
/// Studio test mod are process-wide, so a test that set them (`set_test_mod`) while the other tests ran in parallel
/// made their speech lines and bank sounds come out as the pack's (the flaky `a_language_suffixed_bank_loads_for_its_language`).
pub(crate) fn pack_roots() -> Vec<(String, std::path::PathBuf)> {
    #[cfg(test)]
    if let Some(r) = THREAD_PACK.with(|t| t.borrow().clone()) {
        return r;
    }
    ob_assets::mod_packs::overlay_roots()
}

#[cfg(test)]
thread_local! {
    static THREAD_PACK: std::cell::RefCell<Option<Vec<(String, std::path::PathBuf)>>> = const { std::cell::RefCell::new(None) };
}

/// A pack (`name`, its folder) in force for the calling test's thread alone, until dropped. Never use
/// `mod_packs::set_test_mod` in this crate's tests (`no_test_sets_the_process_wide_test_mod` checks).
#[cfg(test)]
pub(crate) struct ThreadPack;

#[cfg(test)]
impl ThreadPack {
    pub(crate) fn new(name: &str, dir: std::path::PathBuf) -> Self {
        THREAD_PACK.with(|t| *t.borrow_mut() = Some(vec![(name.to_string(), dir)]));
        ThreadPack
    }
}

#[cfg(test)]
impl Drop for ThreadPack {
    fn drop(&mut self) {
        THREAD_PACK.with(|t| *t.borrow_mut() = None);
    }
}

/// The guard against the shared-state pattern: no test of this crate touches the process-wide mod state (the tests
/// run in parallel in one process).
#[cfg(test)]
#[test]
fn no_test_sets_the_process_wide_test_mod() {
    fn walk(d: &std::path::Path, hits: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, hits);
            } else if p.extension().is_some_and(|x| x == "rs") && p.file_name().is_some_and(|n| n != "lib.rs") {
                let s = std::fs::read_to_string(&p).unwrap();
                for (i, l) in s.lines().enumerate() {
                    let t = l.trim_start();
                    if !t.starts_with("//") && (l.contains("set_test_mod(") || l.contains("mod_packs::mount(")) {
                        hits.push(format!("{}:{}", p.display(), i + 1));
                    }
                }
            }
        }
    }
    let mut hits = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut hits);
    assert!(hits.is_empty(), "process-wide pack state in a parallel test; use crate::ThreadPack: {hits:?}");
}
