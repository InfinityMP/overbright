//! The update check and install (docs/launcher.md "Updates"): versions, the release list from a fixture, checksums,
//! install kinds, the swap's states on real temporary folders, and that no request is made unless the player allowed
//! it. No test touches the network: every request goes through a counting fake of [`Http`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ob_testkit::Scratch;
use semver::Version;

use super::font::Fonts;
use super::model::{Env, FakeEnv};
use super::screens::{App, Screen};
use super::ui::Event;
use super::update_check::{self as uc, Found, Http, InstallKind, RELEASES_URL, UpdateState, fake_release};
use super::update_swap::{self as sw, Plan, State};

const FIXTURE: &str = include_str!("update_fixtures/releases.json");

/// A fake network: counts every request, serves the release list and files by URL.
struct FakeHttp {
    calls: AtomicUsize,
    urls: std::sync::Mutex<Vec<String>>,
    files: BTreeMap<String, Vec<u8>>,
}

impl FakeHttp {
    fn new(files: &[(&str, Vec<u8>)]) -> Arc<FakeHttp> {
        Arc::new(FakeHttp {
            calls: AtomicUsize::new(0),
            urls: Default::default(),
            files: files.iter().map(|(u, b)| (u.to_string(), b.clone())).collect(),
        })
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Http for FakeHttp {
    fn get(&self, url: &str, _limit: usize) -> Result<Vec<u8>, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.urls.lock().unwrap().push(url.into());
        self.files.get(url).cloned().ok_or_else(|| format!("{url}: not found"))
    }
    fn download(&self, url: &str, to: &Path, limit: u64) -> Result<(), String> {
        let b = self.get(url, limit as usize)?;
        std::fs::write(to, b).map_err(|e| e.to_string())
    }
}

#[test]
fn versions_compare_as_semver() {
    let v = |s: &str| Version::parse(s).unwrap();
    assert!(uc::is_newer("0.6.2", &v("0.7.0")));
    assert!(uc::is_newer("0.6.2", &v("0.6.10")), "numbers, not text");
    assert!(uc::is_newer("v0.6.2", &v("1.0.0")));
    assert!(!uc::is_newer("0.6.2", &v("0.6.2")));
    assert!(!uc::is_newer("0.7.0", &v("0.6.2")));
    assert!(!uc::is_newer("not a version", &v("1.0.0")), "an unreadable own version offers nothing");
    assert_eq!(uc::tag_version("v0.7.0"), Some(v("0.7.0")));
    assert_eq!(uc::tag_version("0.7.0"), Some(v("0.7.0")));
    assert_eq!(uc::tag_version("nightly"), None);
}

#[test]
fn the_release_list_gives_the_newest_published_release() {
    let r = uc::parse_releases(FIXTURE.as_bytes()).unwrap().expect("a release");
    // Not the draft 9.0.0, the pre-release, the non-version tag or the release whose page is elsewhere.
    assert_eq!(r.version, Version::new(0, 8, 0));
    assert_eq!(r.page, "https://github.com/InfinityMP/overbright/releases/tag/v0.8.0");
    let names: Vec<&str> = r.assets.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["SHA256SUMS", "overbright-0.8.0-linux-x86_64.tar.gz", "overbright-0.8.0-windows-x86_64.zip"]);
    assert!(uc::parse_releases(b"[]").unwrap().is_none());
    assert!(uc::parse_releases(b"{\"message\": \"rate limited\"}").is_err());
    assert!(uc::parse_releases(b"<html>").is_err());
}

#[test]
fn a_check_says_newer_or_up_to_date() {
    let http = FakeHttp::new(&[(RELEASES_URL, FIXTURE.as_bytes().to_vec())]);
    assert!(matches!(uc::check(&*http, "0.6.2"), Ok(Found::Newer(r)) if r.version == Version::new(0, 8, 0)));
    assert_eq!(uc::check(&*http, "0.8.0"), Ok(Found::UpToDate));
    assert_eq!(uc::check(&*http, "1.0.0"), Ok(Found::UpToDate));
    assert_eq!(http.calls(), 3, "one request per check");
    assert!(uc::check(&*FakeHttp::new(&[]), "0.6.2").is_err(), "an unreachable list is an error (only logged)");
    let ua = uc::user_agent();
    assert!(ua.starts_with("overbright-launcher/") && !ua.contains(' '), "{ua}");
}

#[test]
fn a_checksum_mismatch_is_refused_in_plain_words() {
    let s = Scratch::new("sums");
    let f = s.path().join("a.tar.gz");
    std::fs::write(&f, b"archive").unwrap();
    use sha2::{Digest, Sha256};
    let good: String = Sha256::digest(b"archive").iter().map(|b| format!("{b:02x}")).collect();
    let sums = format!("{good}  a.tar.gz\n{}  b.zip\n", "0".repeat(64));
    assert_eq!(uc::verify_file(&f, &sums, "a.tar.gz"), Ok(()));
    assert_eq!(uc::verify_file(&f, &format!("{good} *a.tar.gz\n"), "a.tar.gz"), Ok(()), "the binary-mode form");
    let bad = format!("{}  a.tar.gz\n", "0".repeat(64));
    let e = uc::verify_file(&f, &bad, "a.tar.gz").unwrap_err();
    assert!(e.contains("does not match") && e.contains("Nothing was installed"), "{e}");
    let e = uc::verify_file(&f, &sums, "b.zip").unwrap_err();
    assert!(e.contains("does not match"), "{e}");
    let e = uc::verify_file(&f, &sums, "c.zip").unwrap_err();
    assert!(e.contains("no entry"), "{e}");
}

#[test]
fn package_manager_installs_are_detected() {
    let s = Scratch::new("kind");
    let own = s.path().join("overbright-0.6.2");
    std::fs::create_dir_all(&own).unwrap();
    assert_eq!(uc::install_kind(&own.join("overbright")), InstallKind::Portable);
    std::fs::write(own.join("packaged"), "").unwrap();
    assert_eq!(uc::install_kind(&own.join("overbright")), InstallKind::Packaged, "the marker file beside the program");
    #[cfg(unix)]
    {
        assert_eq!(uc::install_kind(Path::new("/usr/bin/overbright")), InstallKind::Packaged);
        assert_eq!(uc::install_kind(Path::new("/opt/overbright/overbright")), InstallKind::Packaged);
        assert_eq!(uc::install_kind(Path::new("/home/p/Games/overbright-0.6.2/overbright")), InstallKind::Portable);
    }
}

/// A release archive: `overbright-<v>-linux-x86_64/` with a program and a file.
fn tar_gz(version: &str) -> Vec<u8> {
    let top = format!("overbright-{version}-linux-x86_64");
    let mut b = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (name, body, mode) in [("overbright", &b"#!/bin/sh\n"[..], 0o755), ("README.txt", b"hello", 0o644)] {
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(mode);
        h.set_cksum();
        b.append_data(&mut h, format!("{top}/{name}"), body).unwrap();
    }
    b.into_inner().unwrap().finish().unwrap()
}

fn sums_for(name: &str, body: &[u8]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let h: String = Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
    format!("{h}  {name}\n").into_bytes()
}

/// The fake release server for `version`'s archive; `bad_sums` publishes a wrong checksum.
fn server(version: &str, bad_sums: bool) -> Arc<FakeHttp> {
    let rel = fake_release(version);
    let archive = tar_gz(version);
    let name = format!("overbright-{version}-linux-x86_64.tar.gz");
    let sums = if bad_sums { sums_for(&name, b"something else") } else { sums_for(&name, &archive) };
    FakeHttp::new(&[
        (&rel.asset("SHA256SUMS").unwrap().url, sums),
        (&rel.asset(&name).unwrap().url, archive),
        (RELEASES_URL, format!(
            "[{{\"tag_name\":\"v{version}\",\"draft\":false,\"prerelease\":false,\"html_url\":\"{}\",\"assets\":[{}]}}]",
            rel.page,
            rel.assets.iter().map(|a| format!("{{\"name\":\"{}\",\"browser_download_url\":\"{}\"}}", a.name, a.url)).collect::<Vec<_>>().join(",")
        ).into_bytes()),
    ])
}

/// An old install folder with a program, in a scratch parent.
fn old_install(s: &Scratch, portable: bool) -> PathBuf {
    install_in(s, "overbright-0.6.2-linux-x86_64", portable)
}

/// An old install in a folder called `name`: a program, a file the release replaces, and optionally the portable
/// marker and data.
fn install_in(s: &Scratch, name: &str, portable: bool) -> PathBuf {
    let own = s.path().join(name);
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("overbright"), "old").unwrap();
    std::fs::write(own.join("README.txt"), "old readme").unwrap();
    if portable {
        std::fs::write(own.join("portable.txt"), "").unwrap();
        std::fs::create_dir_all(own.join("data/saves")).unwrap();
        std::fs::write(own.join("data/saves/profile.sav"), "my save").unwrap();
    }
    own
}

/// The game's files in `own`, as the player's own game folder holds them; returns every file with its bytes.
fn game_files_in(own: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let files: [(&str, &[u8]); 6] = [
        ("SPEED2.EXE", b"game exe"),
        ("dinput8.dll", b"dll"),
        ("_README.txt", b"the game's readme"),
        ("GLOBAL/GlobalB.lzc", b"global"),
        ("FRONTEND/FrontB.lzc", b"front"),
        ("TRACKS/L2RA.bun", b"track"),
    ];
    files
        .iter()
        .map(|(n, b)| {
            let p = own.join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b).unwrap();
            (p, b.to_vec())
        })
        .collect()
}

fn assert_files(files: &[(PathBuf, Vec<u8>)]) {
    for (p, b) in files {
        assert_eq!(&std::fs::read(p).unwrap(), b, "{} changed", p.display());
    }
}

/// The names in a folder, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux {
    use super::*;

    fn staged(own: &Path) -> sw::Staged {
        sw::stage(&*server("99.0.0", false), &fake_release("99.0.0"), own).unwrap()
    }

    #[test]
    fn a_bad_checksum_installs_nothing() {
        let s = Scratch::new("badsum");
        let own = old_install(&s, false);
        let before = names(&own);
        let e = sw::stage(&*server("99.0.0", true), &fake_release("99.0.0"), &own).unwrap_err();
        assert!(e.contains("does not match"), "{e}");
        assert_eq!(names(&own), before, "no staging folder, no note: the install is untouched");
        assert_eq!(names(s.path()), ["overbright-0.6.2-linux-x86_64"], "no new folder anywhere");
    }

    /// The reported case: the install shares its folder with the game, and the folder has any name at all (here the
    /// game's, with spaces, in a parent folder that also holds other things). The update replaces the program's files
    /// there; no second install folder appears, and the game's files, the portable data and the player's own files stay.
    #[test]
    fn the_update_replaces_the_files_in_place_whatever_the_folder_is_called() {
        for name in ["Need For Speed Underground 2", "overbright-0.6.2-linux-x86_64", "my install (copy) 1"] {
            let s = Scratch::new("inplace");
            std::fs::create_dir_all(s.path().join("Other Games")).unwrap();
            let own = install_in(&s, name, true);
            let game = game_files_in(&own);
            std::fs::write(own.join("my-notes.txt"), "mine").unwrap();
            let parent_before = names(s.path());

            let st = staged(&own);
            assert!(st.dir.starts_with(own.join(sw::STAGING)), "unpacked inside the install, not beside it");
            assert_eq!(std::fs::read(own.join("overbright")).unwrap(), b"old", "staging changes nothing yet");
            let exe = sw::apply(&own, &st).unwrap();

            assert_eq!(exe, own.join("overbright"), "the program to start is the install's own");
            assert_eq!(std::fs::read(own.join("overbright")).unwrap(), b"#!/bin/sh\n", "the new program");
            assert_eq!(std::fs::read(own.join("README.txt")).unwrap(), b"hello", "the new file");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(std::fs::metadata(own.join("overbright")).unwrap().permissions().mode() & 0o111, 0o111);
            }
            assert_eq!(names(s.path()), parent_before, "no sibling folder, whatever the archive's folder is called");
            assert_files(&game);
            assert_eq!(std::fs::read(own.join("my-notes.txt")).unwrap(), b"mine");
            assert_eq!(std::fs::read(own.join("data/saves/profile.sav")).unwrap(), b"my save");
            assert!(own.join("portable.txt").is_file());
            assert!(!own.join(sw::STAGING).exists(), "the unpacked copy is gone");

            // The new version's first start is not past: the old files wait. After a game started, the next start removes them.
            assert_eq!(sw::plan(&own, false), Plan::Nothing);
            sw::note_started(&own);
            assert_eq!(sw::plan(&own, false), Plan::RemoveBackup);
            sw::finish_remove_backup(&own).unwrap();
            assert!(!own.join(sw::BACKUP).exists() && !own.join(sw::NOTE).exists());
            assert_eq!(sw::plan(&own, false), Plan::Nothing);
            assert_files(&game);
            assert_eq!(std::fs::read(own.join("overbright")).unwrap(), b"#!/bin/sh\n");
        }
    }

    #[test]
    fn a_new_version_that_does_not_start_goes_back() {
        let s = Scratch::new("rollback");
        let own = install_in(&s, "Need For Speed Underground 2", true);
        let game = game_files_in(&own);
        let st = staged(&own);
        sw::apply(&own, &st).unwrap();
        // Its first start did not finish: the way back is offered.
        assert_eq!(sw::plan(&own, true), Plan::OfferRollback { old_version: env!("CARGO_PKG_VERSION").into() });
        assert_eq!(sw::roll_back(&own).unwrap(), own.join("overbright"));
        assert_eq!(std::fs::read(own.join("overbright")).unwrap(), b"old");
        assert_eq!(std::fs::read(own.join("README.txt")).unwrap(), b"old readme");
        assert!(!own.join(sw::BACKUP).exists() && !own.join(sw::NOTE).exists());
        assert_eq!(sw::plan(&own, true), Plan::Nothing);
        assert_files(&game);
        assert_eq!(std::fs::read(own.join("data/saves/profile.sav")).unwrap(), b"my save");
    }

    #[test]
    fn a_swap_that_fails_puts_everything_back() {
        let s = Scratch::new("failswap");
        let own = old_install(&s, true);
        let game = game_files_in(&own);
        // README.txt is swapped first (sorted), then `overbright` meets a folder of that name: the swap stops.
        std::fs::remove_file(own.join("overbright")).unwrap();
        std::fs::create_dir(own.join("overbright")).unwrap();
        std::fs::write(own.join("overbright/inner.txt"), "x").unwrap();
        let st = staged(&own);
        let e = sw::apply(&own, &st).unwrap_err();
        assert!(e.contains("Everything is as it was"), "{e}");
        assert_eq!(std::fs::read(own.join("README.txt")).unwrap(), b"old readme", "the replaced file is back");
        assert!(own.join("overbright/inner.txt").is_file());
        assert!(!own.join(sw::BACKUP).exists() && !own.join(sw::NOTE).exists(), "no state left");
        assert_files(&game);
        assert_eq!(std::fs::read(own.join("data/saves/profile.sav")).unwrap(), b"my save");
    }

    #[test]
    fn a_swap_cut_short_is_undone_at_the_next_start() {
        let s = Scratch::new("crash");
        let own = old_install(&s, false);
        let game = game_files_in(&own);
        sw::apply(&own, &staged(&own)).unwrap();
        // The process died while swapping: the note still says so.
        let mut n = sw::Note::parse(&std::fs::read_to_string(own.join(sw::NOTE)).unwrap()).unwrap();
        n.state = State::Swapping;
        std::fs::write(own.join(sw::NOTE), n.text()).unwrap();
        assert_eq!(sw::plan(&own, false), Plan::Recover);
        sw::finish_recover(&own).unwrap();
        assert_eq!(std::fs::read(own.join("overbright")).unwrap(), b"old");
        assert_eq!(std::fs::read(own.join("README.txt")).unwrap(), b"old readme");
        assert!(!own.join(sw::BACKUP).exists() && !own.join(sw::NOTE).exists());
        assert_files(&game);
    }

    /// The game folder setting and the other settings are not files of the release: after the swap they are the very
    /// same files in the same place, and a path kept relative to the install (the game in the install's own folder is
    /// `.`) still names the game folder.
    #[test]
    fn settings_and_the_game_folder_setting_carry_over() {
        let s = Scratch::new("settings");
        let own = install_in(&s, "Need For Speed Underground 2", true);
        let game = game_files_in(&own);
        let settings = [("data/game-root.txt", "."), ("data/options.txt", "enh.ssao 25\n"), ("data/launcher.txt", "updates on\n")];
        for (f, t) in settings {
            std::fs::write(own.join(f), t).unwrap();
        }
        sw::apply(&own, &staged(&own)).unwrap();
        for (f, t) in settings {
            assert_eq!(std::fs::read_to_string(own.join(f)).unwrap(), t, "{f}");
        }
        let kept = std::fs::read_to_string(own.join("data/game-root.txt")).unwrap();
        let root = ob_core::platform::dirs::join_relative(&own, Path::new(kept.trim()));
        assert!(ob_assets::qol::setup::looks_like_game(&root), "{} is still the game folder", root.display());
        assert_files(&game);
    }

    /// A copy an older updater unpacked beside the old install (its note names the old folder) looks in the old
    /// folder, in the game folder the old install kept, and beside it.
    #[test]
    fn a_copy_an_older_updater_made_finds_the_old_installs_game_folder() {
        let s = Scratch::new("legacy");
        let old = install_in(&s, "Need For Speed Underground 2", true);
        let new = install_in(&s, "overbright-0.8.1-windows-x86_64", true);
        std::fs::write(new.join("update-pending.txt"), "token t\nold Need For Speed Underground 2\nold_version 0.8.0\nstate fresh\n").unwrap();
        std::fs::write(old.join("data/game-root.txt"), "../Elsewhere\n").unwrap();
        let c = ob_assets::qol::setup::previous_install_candidates(Some(&new));
        assert_eq!(c, [old.clone(), s.path().join("Elsewhere"), s.path().to_path_buf()]);
        // A note that names a path, not a folder, is ignored.
        std::fs::write(new.join("update-pending.txt"), "old ../x\n").unwrap();
        assert!(ob_assets::qol::setup::previous_install_candidates(Some(&new)).is_empty());
        assert!(ob_assets::qol::setup::previous_install_candidates(Some(&old)).is_empty());
    }

    #[test]
    fn a_hostile_archive_stays_inside_its_folder() {
        let s = Scratch::new("hostile");
        let mut b = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut h = tar::Header::new_gnu();
        h.set_size(1);
        h.set_mode(0o644);
        h.set_cksum();
        b.append_data(&mut h, "top/ok.txt", &b"x"[..]).unwrap();
        let mut h = tar::Header::new_gnu();
        h.set_size(1);
        h.set_mode(0o644);
        // `append_data` refuses `..` itself; write the raw name.
        h.as_old_mut().name[..9].copy_from_slice(b"../escape");
        h.set_cksum();
        b.append(&h, &b"x"[..]).unwrap();
        let bytes = b.into_inner().unwrap().finish().unwrap();
        let a = s.path().join("a.tar.gz");
        std::fs::write(&a, bytes).unwrap();
        let out = s.path().join("out");
        assert!(sw::unpack(&a, &out).is_err());
        assert!(!s.path().join("escape").exists());
    }

    /// An app with the fake update feature on, for the setting tests.
    fn app_with<'e>(env: &'e FakeEnv, fonts: &Fonts, prefs: Option<bool>, http: &Arc<FakeHttp>, kind: InstallKind, dir: Option<PathBuf>) -> App<'e> {
        FakeEnv::set_update(Some(http.clone()), kind, dir);
        let mut m = env.load();
        m.prefs.updates = prefs;
        m.failure = None;
        let mut a = App::new(env, m, Screen::Main, (1280, 720), 1.0, fonts);
        a.start_background();
        a
    }

    fn wait_update(a: &mut App, fonts: &Fonts) {
        for _ in 0..500 {
            a.poll_jobs(fonts);
            if a.update_rx.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the update worker did not finish");
    }

    #[test]
    fn nothing_is_requested_unless_the_player_allowed_it() {
        let fonts = Fonts::new();
        let env = FakeEnv;
        let http = server("99.0.0", false);
        // Never asked: the question opens over the main page; no request goes out.
        let mut a = app_with(&env, &fonts, None, &http, InstallKind::Portable, None);
        a.poll_jobs(&fonts);
        assert!(a.update_rx.is_none());
        assert_eq!(a.model.ask, Some(super::super::model::Dialog::UpdateCheck));
        // Back (no answer) sends nothing and the question does not return at once.
        a.event(&Event::Back);
        a.poll_jobs(&fonts);
        assert_eq!((http.calls(), a.model.ask.clone()), (0, None));
        // No.
        let mut a = app_with(&env, &fonts, None, &http, InstallKind::Portable, None);
        a.poll_jobs(&fonts);
        a.event(&Event::Activate("update_no"));
        wait_update(&mut a, &fonts);
        assert_eq!((http.calls(), a.model.prefs.updates), (0, Some(false)));
        // Answered no earlier: nothing at start either.
        let mut a = app_with(&env, &fonts, Some(false), &http, InstallKind::Portable, None);
        a.poll_jobs(&fonts);
        assert!(a.model.ask.is_none() && a.update_rx.is_none());
        assert_eq!(http.calls(), 0, "off: no request at all");
        // A render or a run without the feature (no network handed over): nothing, not even a question.
        FakeEnv::set_update(None, InstallKind::Portable, None);
        let mut m = env.load();
        m.prefs.updates = Some(true);
        let mut a = App::new(&env, m, Screen::Main, (1280, 720), 1.0, &fonts);
        a.start_background();
        assert!(a.update_rx.is_none());
        // Yes: one request, then the notice.
        let mut a = app_with(&env, &fonts, None, &http, InstallKind::Portable, None);
        a.poll_jobs(&fonts);
        a.event(&Event::Activate("update_yes"));
        wait_update(&mut a, &fonts);
        assert_eq!((http.calls(), a.model.prefs.updates), (1, Some(true)));
        assert!(matches!(&a.model.update.state, UpdateState::Available(r) if r.version == Version::new(99, 0, 0)));
        assert_eq!(*http.urls.lock().unwrap(), [RELEASES_URL]);
        // On at start: one request per start; the settings row turns it off again and drops the notice.
        let mut a = app_with(&env, &fonts, Some(true), &http, InstallKind::Portable, None);
        wait_update(&mut a, &fonts);
        assert_eq!(http.calls(), 2);
        a.model.update.kind = Some(InstallKind::Portable);
        a.screen = Screen::Advanced;
        a.event(&Event::Step("updates", 1));
        assert_eq!(a.model.prefs.updates, Some(false));
        assert!(a.model.update.state == UpdateState::Idle);
        assert_eq!(http.calls(), 2);
        // Every answer is said beside the setting; the main page stays quiet when there is nothing to do.
        let text = |a: &App| a.ui.widgets.iter().flat_map(|w| w.texts.iter().map(|t| t.text.clone())).collect::<Vec<_>>().join(" ");
        for (s, says) in [
            (UpdateState::Checking, "Checking…"),
            (UpdateState::UpToDate, "newest version"),
            (UpdateState::CheckFailed, "Check the internet connection"),
        ] {
            a.model.update.state = s;
            a.screen = Screen::Advanced;
            a.rebuild(&fonts);
            assert!(text(&a).contains(says), "{}", text(&a));
            a.screen = Screen::Main;
            a.rebuild(&fonts);
            assert!(!text(&a).contains(says), "{}", text(&a));
        }
        // An older release only: this version is the newest.
        let mut a = app_with(&env, &fonts, Some(true), &server("0.0.1", false), InstallKind::Portable, None);
        wait_update(&mut a, &fonts);
        assert_eq!(a.model.update.state, UpdateState::UpToDate);
    }

    #[test]
    fn a_package_install_is_only_told() {
        let fonts = Fonts::new();
        let env = FakeEnv;
        let http = server("99.0.0", false);
        let mut a = app_with(&env, &fonts, Some(true), &http, InstallKind::Packaged, None);
        wait_update(&mut a, &fonts);
        a.rebuild(&fonts);
        let text: String = a.ui.widgets.iter().flat_map(|w| w.texts.iter().map(|t| t.text.clone())).collect::<Vec<_>>().join(" ");
        assert!(text.contains("Overbright 99.0.0 is available") && text.contains("package manager"), "{text}");
        assert!(a.ui.get("update_notes").is_some() && a.ui.get("update_install").is_none(), "no install button");
        // Even a forged click replaces nothing.
        a.event(&Event::Activate("update_install"));
        assert!(matches!(a.model.update.state, UpdateState::Available(_)) && http.calls() == 1);
        a.event(&Event::Activate("update_notes"));
        assert_eq!(FakeEnv::opened(), ["https://github.com/InfinityMP/overbright/releases/tag/v99.0.0"]);
    }

    #[test]
    fn download_and_install_swaps_in_place() {
        let fonts = Fonts::new();
        let env = FakeEnv;
        let s = Scratch::new("app-install");
        let own = old_install(&s, false);
        let http = server("99.0.0", false);
        let mut a = app_with(&env, &fonts, Some(true), &http, InstallKind::Portable, Some(own.clone()));
        wait_update(&mut a, &fonts);
        a.rebuild(&fonts);
        assert!(a.ui.get("update_install").is_some());
        a.event(&Event::Activate("update_install"));
        assert!(matches!(a.model.update.state, UpdateState::Installing(_)));
        wait_update(&mut a, &fonts);
        let UpdateState::Installed(staged) = a.model.update.state.clone() else { panic!("{:?}", a.model.update.state) };
        assert!(staged.dir.join("overbright").is_file() && own.join("overbright").is_file());
        assert_eq!(std::fs::read(own.join("overbright")).unwrap(), b"old", "nothing is swapped before Start");
        a.rebuild(&fonts);
        assert!(a.ui.get("update_start").is_some());
        a.event(&Event::Activate("update_start"));
        assert_eq!(FakeEnv::started(), [own.join("overbright")], "the install's own program is started");
        assert_eq!(std::fs::read(own.join("overbright")).unwrap(), b"#!/bin/sh\n", "swapped in place");
        assert_eq!(names(s.path()), ["overbright-0.6.2-linux-x86_64"]);
        // A bad download shows the message and keeps the release offered.
        let bad = server("99.0.0", true);
        let mut a = app_with(&env, &fonts, Some(true), &bad, InstallKind::Portable, Some(own));
        wait_update(&mut a, &fonts);
        a.event(&Event::Activate("update_install"));
        wait_update(&mut a, &fonts);
        assert!(matches!(&a.model.update.state, UpdateState::Failed(_, why) if why.contains("does not match")));
        a.rebuild(&fonts);
        assert!(a.ui.get("update_install").is_some(), "try again");
    }
}

#[test]
fn the_screens_for_the_update_state_say_it_in_words() {
    let fonts = Fonts::new();
    let env = FakeEnv;
    let text = |name: &str| {
        let a = super::headless::named_app(&env, &fonts, name, 1280, 720, 1.0).unwrap();
        a.ui.widgets.iter().flat_map(|w| w.texts.iter().map(|t| t.text.clone())).collect::<Vec<_>>().join(" ")
    };
    assert!(text("update-ask").contains("Check for new versions when Overbright starts?"));
    let t = text("update-available");
    assert!(t.contains("Overbright 0.7.0 is available") && t.contains("Release notes") && t.contains("Download and install"), "{t}");
    let t = text("update-packaged");
    assert!(t.contains("is available") && t.contains("package manager") && !t.contains("Download and install"), "{t}");
    assert!(text("update-installed").contains("Start the new version"));
    assert!(text("update-failed").contains("does not match"));
    assert!(text("update-rollback").contains("Go back to Overbright 0.6.2"));
    assert!(!text("main").contains("available"), "no notice by default");
}

/// The test hook of the developer harness: the shipping launcher ignores `OVERBRIGHT_UPDATE_TEST_URL` and the
/// harness one takes it only for a plain-HTTP loopback address.
#[test]
fn the_test_url_is_ignored_by_the_shipping_launcher_and_loopback_only_in_the_harness() {
    let local = "http://127.0.0.1:8080/good/releases".to_string();
    if cfg!(feature = "dev-harness") {
        assert_eq!(uc::releases_url_from(Some(local.clone())), local);
        for other in [
            "http://127.0.0.1.example.org:80/releases",
            "http://127.0.0.1:80@example.org/releases",
            "http://127.0.0.1/releases",
            "http://127.0.0.1:/releases",
            "http://localhost:8080/releases",
            "http://10.0.0.1:8080/releases",
            "https://127.0.0.1:8080/releases",
            "https://example.org/releases",
        ] {
            assert_eq!(uc::releases_url_from(Some(other.into())), RELEASES_URL, "{other}");
        }
    } else {
        assert_eq!(uc::releases_url_from(Some(local.clone())), RELEASES_URL);
        assert!(!uc::loopback_test(&local));
        assert!(fake_release("9.9.9").page.starts_with("https://github.com/"));
    }
    assert_eq!(uc::releases_url_from(None), RELEASES_URL);
}
