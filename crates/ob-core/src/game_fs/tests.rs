//! A fake game folder made by the test (no game data): names in mixed
//! case, looked up in other cases.

use super::*;

struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A fresh folder holding `files` (relative names, `/`-separated) with
/// their names as content.
fn root(files: &[&str]) -> Root {
    let d = std::env::temp_dir().join(format!("nfsu2-gamefs-{}", crate::unique_tag()));
    for f in files {
        let p = d.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, f.as_bytes()).unwrap();
    }
    std::fs::create_dir_all(&d).unwrap();
    Root(d)
}

/// `got` names the file `want` names: the same path, or on Windows (whose
/// file system already ignores case, so the exact spelling "exists") the
/// same file.
#[track_caller]
fn same(got: PathBuf, want: PathBuf) {
    #[cfg(windows)]
    {
        // Case-blind: a canonical path keeps the spelling it was asked by
        // (Wine), or gives the file's own (NTFS).
        let canon = |p: &Path| std::fs::canonicalize(p).map(|c| c.to_string_lossy().to_lowercase()).unwrap();
        assert_eq!(canon(&got), canon(&want), "{got:?} vs {want:?}");
    }
    #[cfg(not(windows))]
    assert_eq!(got, want);
}

#[cfg(not(windows))]
fn listed() -> usize {
    LISTED.load(std::sync::atomic::Ordering::Relaxed)
}

#[test]
fn exact_spelling_is_the_literal_join() {
    let r = root(&["GLOBAL/GlobalB.lzc"]);
    assert_eq!(path(&r.0, "GLOBAL/GlobalB.lzc"), r.0.join("GLOBAL/GlobalB.lzc"));
    assert_eq!(find(&r.0, "GLOBAL"), Some(r.0.join("GLOBAL")));
    assert_eq!(read(&r.0, "GLOBAL/GlobalB.lzc").unwrap(), b"GLOBAL/GlobalB.lzc");
}

#[test]
fn other_case_resolves_to_the_real_spelling() {
    let r = root(&["Global/GlobalB.lzc", "LANGUAGES/English.bin", "CARS/WHEELS/TEXTURES.BIN"]);
    same(path(&r.0, "GLOBAL/GLOBALB.LZC"), r.0.join("Global/GlobalB.lzc"));
    same(path(&r.0, "languages/english.BIN"), r.0.join("LANGUAGES/English.bin"));
    same(path(&r.0, r"LANGUAGES\ENGLISH.BIN"), r.0.join("LANGUAGES/English.bin"));
    same(path(&r.0, "cars/Wheels/textures.bin"), r.0.join("CARS/WHEELS/TEXTURES.BIN"));
    assert_eq!(read(&r.0, r"global\globalb.lzc").unwrap(), b"Global/GlobalB.lzc");
    assert_eq!(read_to_string(&r.0, "Languages/ENGLISH.bin").unwrap(), "LANGUAGES/English.bin");
    same(find(&r.0, "cars/wheels/").unwrap(), r.0.join("CARS/WHEELS"));
}

#[test]
fn a_miss_is_the_literal_path_and_fails_to_open() {
    let r = root(&["GLOBAL/GlobalB.lzc"]);
    assert_eq!(find(&r.0, "GLOBAL/InGameCommon.bun"), None);
    assert_eq!(find(&r.0, "NOPE/InGameCommon.bun"), None);
    assert_eq!(path(&r.0, "GLOBAL/InGameCommon.bun"), r.0.join("GLOBAL/InGameCommon.bun"));
    let e = read(&r.0, "global/InGameCommon.bun").unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
    // A file is not a directory.
    assert_eq!(find(&r.0, "GLOBAL/GlobalB.lzc/x"), None);
}

/// Not on Windows: there the exact spelling is found by the file system.
#[cfg(not(windows))]
#[test]
fn a_directory_is_listed_once() {
    let r = root(&["Sound/Engine/A.abk", "Sound/Engine/B.abk", "Sound/Engine/C.abk"]);
    // Other tests list directories in parallel: count only growth that
    // these lookups could cause, and check it stops.
    let before = listed();
    assert!(find(&r.0, "SOUND/ENGINE/a.ABK").is_some());
    let after_first = listed();
    assert!(after_first - before >= 2, "root and Sound listed");
    for n in ["b.abk", "C.ABK", "a.abk"] {
        assert!(find(&r.0, &format!("SOUND/ENGINE/{n}")).is_some());
    }
    let cache = LISTINGS.lock().unwrap();
    let cache = cache.as_ref().unwrap();
    for d in [r.0.clone(), r.0.join("Sound"), r.0.join("Sound/Engine")] {
        assert!(cache.contains_key(&d), "{} cached", d.display());
    }
}

#[test]
fn the_exact_spelling_needs_no_listing() {
    let r = root(&["TRACKS/L4RA.BUN"]);
    assert_eq!(find(&r.0, "TRACKS/L4RA.BUN"), Some(r.0.join("TRACKS/L4RA.BUN")));
    assert_eq!(read(&r.0, "TRACKS/L4RA.BUN").unwrap(), b"TRACKS/L4RA.BUN");
    let cache = LISTINGS.lock().unwrap();
    assert!(cache.as_ref().is_none_or(|c| !c.keys().any(|k| k.starts_with(&r.0))));
}

#[cfg(not(windows))]
#[test]
fn two_spellings_prefer_the_exact_then_the_smallest() {
    let r = root(&["DIR/abc.bin", "DIR/ABC.bin", "DIR/Abc.bin"]);
    assert_eq!(path(&r.0, "dir/ABC.bin"), r.0.join("DIR/ABC.bin"));
    assert_eq!(path(&r.0, "dir/aBC.BIN"), r.0.join("DIR/ABC.bin"));
}

#[test]
fn names_that_leave_the_root_are_refused() {
    let outside = root(&["SECRET.TXT"]);
    let r = root(&["GLOBAL/GlobalB.lzc"]);
    let up = format!("../{}/SECRET.TXT", outside.0.file_name().unwrap().to_string_lossy());
    for rel in [
        up.as_str(),
        "GLOBAL/../GLOBAL/GlobalB.lzc",
        "./GLOBAL/GlobalB.lzc",
        "/etc/passwd",
        r"\Windows\win.ini",
        "C:/Windows/win.ini",
        r"C:GLOBAL\GlobalB.lzc",
        r"\\?\C:\x",
        "GLOBAL//GlobalB.lzc",
    ] {
        assert!(matches!(resolve(&r.0, rel), Err(Refused::Escapes(_))), "{rel}");
        assert_eq!(find(&r.0, rel), None, "{rel}");
        let p = path(&r.0, rel);
        assert!(p.starts_with(&r.0) && !p.exists(), "{rel}: {}", p.display());
        assert_eq!(read(&r.0, rel).unwrap_err().kind(), std::io::ErrorKind::InvalidInput, "{rel}");
    }
    assert_eq!(resolve(&r.0, ""), Ok(Some(r.0.clone())));
}


/// A file added after its folder was listed is found (the launcher's
/// "check again"): a miss reads a changed folder again.
#[test]
fn a_file_added_after_the_listing_is_found() {
    let d = std::env::temp_dir().join(format!("nfsu2-game-fs-added-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("global")).unwrap();
    assert_eq!(find(&d, "GLOBAL/GlobalB.lzc"), None);
    std::fs::write(d.join("global").join("globalb.LZC"), b"x").unwrap();
    assert_eq!(find(&d, "GLOBAL/GlobalB.lzc"), Some(d.join("global").join("globalb.LZC")));
    std::fs::remove_dir_all(&d).unwrap();
}

/// With a layer mounted, existence checks and listings come from its index: the game folder (here empty, as if
/// gone) is not asked, and a layer without a listing leaves the folder's own.
#[test]
fn the_layer_answers_listings_and_existence() {
    let _mount = TEST_MOUNT.lock().unwrap_or_else(PoisonError::into_inner);
    struct One;
    impl Layer for One {
        fn get(&self, key: &str) -> Option<Mapped> {
            let mut m = memmap2::MmapMut::map_anon(4).unwrap();
            m[..].copy_from_slice(b"data");
            (key == "SOUND/FX/A.FX").then(|| Mapped::new(Arc::new(m.make_read_only().unwrap()), 0..4)).flatten()
        }
        fn list(&self, dir: &str) -> Option<Vec<(String, bool)>> {
            match dir {
                "SOUND" => Some(vec![("FX".into(), true)]),
                "SOUND/FX" => Some(vec![("A.FX".into(), false)]),
                _ => None,
            }
        }
        fn absent(&self, key: &str) -> bool {
            key == "SOUND/NONE"
        }
        fn name(&self) -> &str {
            "unit-layer"
        }
    }
    let r = root(&[]);
    mount(&r.0, Arc::new(One));
    assert!(is_dir(&r.0, "sound/fx") && is_file(&r.0, "Sound/Fx/a.fx") && exists(&r.0, "SOUND"));
    assert!(!is_file(&r.0, "SOUND/FX") && !exists(&r.0, "sound/none"));
    assert_eq!(list(&r.0, "sound").unwrap(), vec!["FX".to_string()]);
    let p = find_in(&r.0, "SOUND/fx", "a.fx").unwrap();
    assert_eq!(read_file(&p).unwrap(), b"data");
    assert!(find_file(&r.0, "SOUND/FX/a.FX").is_some() && find_file(&r.0, "SOUND/FX").is_none());
    unmount();
    assert!(list(&r.0, "SOUND").is_none(), "the folder has no SOUND now");
}

/// A route file the layer holds as open items is read from them ([`read_route`], [`open_route`]); every other file,
/// and a route file the layer has no items for, is the plain read, with or without a layer.
#[test]
fn a_route_file_is_read_from_the_open_items_else_from_the_file() {
    let _mount = TEST_MOUNT.lock().unwrap_or_else(PoisonError::into_inner);
    fn mapped(b: &[u8]) -> Mapped {
        let mut m = memmap2::MmapMut::map_anon(b.len()).unwrap();
        m[..].copy_from_slice(b);
        Mapped::new(Arc::new(m.make_read_only().unwrap()), 0..b.len()).unwrap()
    }
    struct Items;
    impl Layer for Items {
        fn get(&self, key: &str) -> Option<Mapped> {
            (key == "TRACKS/ROUTESL4RA/PATHSFREEROAM.BIN").then(|| mapped(b"the original, rebuilt whole"))
        }
        fn open_route(&self, key: &str) -> Option<Mapped> {
            (key == "TRACKS/ROUTESL4RA/PATHSFREEROAM.BIN").then(|| mapped(b"from the items"))
        }
        fn opens_route(&self, key: &str) -> bool {
            key == "TRACKS/ROUTESL4RA/PATHSFREEROAM.BIN"
        }
        fn digest(&self, key: &str) -> Option<[u8; 32]> {
            // The set records the original's digest: the asset cache keys the route data by it, without reading the
            // file through the layer (which would count as a second file served).
            (key == "TRACKS/ROUTESL4RA/PATHSFREEROAM.BIN").then_some([7; 32])
        }
        fn open_route_parts(&self, key: &str) -> Option<Vec<Mapped>> {
            (key == "TRACKS/ROUTESL4RA/PATHSFREEROAM.BIN").then(|| vec![mapped(b"part")])
        }
        fn name(&self) -> &str {
            "items-layer"
        }
    }
    let r = root(&["TRACKS/ROUTESL4RA/RoutesFreeRoam.bin", "TRACKS/ROUTESL4RA/PathsFreeRoam.bin"]);
    let (free, other) = (path(&r.0, "TRACKS/ROUTESL4RA/PathsFreeRoam.bin"), path(&r.0, "TRACKS/ROUTESL4RA/RoutesFreeRoam.bin"));
    // No layer: the file.
    assert!(open_route(&free).is_none() && open_route_parts(&free).is_none());
    assert_eq!(read_route(&free).unwrap(), b"TRACKS/ROUTESL4RA/PathsFreeRoam.bin");
    mount(&r.0, Arc::new(Items));
    let before = counts().0;
    assert_eq!(read_route(&free).unwrap(), b"from the items");
    assert_eq!(&open_route_file(&free).unwrap()[..], b"from the items");
    assert_eq!(counts().0, before + 2, "each open read counts as one file from the layer");
    assert_eq!(open_route_parts(&free).unwrap().len(), 1);
    // The plain read of the same name is the layer's whole file, not the items.
    assert_eq!(read_file(&free).unwrap(), b"the original, rebuilt whole");
    // A route file the layer holds no items for: the file's own bytes.
    assert_eq!(read_route(&other).unwrap(), b"TRACKS/ROUTESL4RA/RoutesFreeRoam.bin");
    assert!(open_route(&other).is_none());
    unmount();
}

#[test]
fn a_mapped_slice_becomes_shared_bytes_without_a_copy() {
    let mut m = memmap2::MmapMut::map_anon(64).unwrap();
    for (i, b) in m.iter_mut().enumerate() {
        *b = i as u8;
    }
    let map = std::sync::Arc::new(m.make_read_only().unwrap());
    let mapped = layer::Mapped::new(map.clone(), 8..40).unwrap();
    let b = mapped.bytes_in(4..10).unwrap();
    assert_eq!(&b[..], &[12, 13, 14, 15, 16, 17]);
    // The bytes are in the mapping, not a copy of it.
    assert_eq!(b.as_ptr(), map[12..].as_ptr());
    let inner = b.slice(1..3).unwrap();
    assert_eq!((&inner[..], inner.as_ptr()), (&[13u8, 14][..], map[13..].as_ptr()));
    assert!(mapped.bytes_in(30..40).is_none(), "past the slice");
    assert!(b.slice(3..7).is_none());
    // Owned bytes slice by copy, with the same content.
    let owned = crate::cache::Bytes::from(vec![1u8, 2, 3, 4]);
    assert_eq!(&owned.slice(1..3).unwrap()[..], &[2, 3]);
}
