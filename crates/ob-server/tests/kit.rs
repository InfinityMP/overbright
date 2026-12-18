//! The operator kit's commands on a store file (#735): list, export, delete, ban, prune, backup.
use ob_server::kit;
use ob_server::run_store::{RunStore, StoreLimits};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kit").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// A store with Ann (key 0x11..) and Bob (0x22..), each with one run, and an old player Cy.
fn make(d: &Path) -> PathBuf {
    let path = d.join("store.sqlite");
    let mut s = RunStore::open(&path, StoreLimits::default()).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    for (k, name, at) in [(0x11u8, "Ann", now - 10), (0x22, "Bob", now - 20), (0x33, "Cy", now - 400 * 86_400)] {
        let key = [k; 32];
        s.sign_in(&key, name, at).unwrap();
        let body = format!("OBSIM 1 schema=ob.run/1.2\nT {k}\nEND\n").into_bytes();
        let hash: [u8; 32] = Sha256::digest(&body).into();
        s.put_run(&key, &hash, &[k; 64], &body, at).unwrap();
    }
    path
}

#[test]
fn players_lists_fingerprints_names_and_run_counts() {
    let d = dir("players");
    let store = make(&d);
    let out = kit::run("players", &args(&["--store", store.to_str().unwrap()])).unwrap();
    assert!(out.contains("Ann") && out.contains("Bob") && out.contains("Cy") && out.contains("3 players"), "{out}");
    let one = kit::run("players", &args(&["--store", store.to_str().unwrap(), "--name", "bo"])).unwrap();
    assert!(one.contains("Bob") && !one.contains("Ann") && one.contains("1 players"), "{one}");
}

#[test]
fn export_writes_the_players_data_and_run_files_and_delete_needs_yes_and_removes_it() {
    let d = dir("export");
    let store = make(&d);
    let st = store.to_str().unwrap();
    let fp = ob_net::player_key::fingerprint_of(&[0x11; 32]);
    let out = d.join("out");
    kit::run("export", &args(&[&fp, "--store", st, "--out", out.to_str().unwrap()])).unwrap();
    let text = std::fs::read_to_string(out.join("player.txt")).unwrap();
    assert!(text.contains("name Ann") && !text.contains("Bob"), "{text}");
    assert_eq!(std::fs::read_dir(out.join("runs")).unwrap().count(), 1);

    let e = kit::run("delete", &args(&[&fp, "--store", st])).unwrap_err();
    assert!(e.contains("--yes"), "{e}");
    assert_eq!(
        RunStore::open(&store, StoreLimits::default()).unwrap().players().unwrap(),
        3,
        "nothing went without --yes"
    );
    let said = kit::run("delete", &args(&[&fp, "--store", st, "--yes"])).unwrap();
    assert!(said.contains("1 player, 1 run files"), "{said}");
    let s = RunStore::open(&store, StoreLimits::default()).unwrap();
    assert_eq!((s.players().unwrap(), s.runs().unwrap()), (2, 2));
    assert!(kit::run("delete", &args(&[&fp, "--store", st, "--yes"])).is_err(), "gone: nobody matches any more");
}

#[test]
fn a_name_that_matches_nobody_or_too_many_is_an_error_not_a_guess() {
    let d = dir("match");
    let store = make(&d);
    let st = store.to_str().unwrap();
    assert!(
        kit::run("export", &args(&["deadbeef", "--store", st, "--out", d.join("o").to_str().unwrap()]))
            .unwrap_err()
            .contains("no player")
    );
    assert!(kit::run("ban", &args(&["1111", "--store", st])).unwrap_err().contains("at least 8"));
    assert!(kit::run("ban", &args(&["--store", st])).is_err());
    assert!(kit::run("bogus", &args(&["--store", st])).is_err());
    assert!(
        kit::run("players", &args(&["--store", d.join("nope").to_str().unwrap()]))
            .unwrap_err()
            .contains("no such store")
    );
}

#[test]
fn ban_unban_and_the_list() {
    let d = dir("ban");
    let store = make(&d);
    let st = store.to_str().unwrap();
    let k = "22222222";
    assert!(kit::run("ban", &args(&[k, "--store", st, "--note", "cheating"])).unwrap().contains("banned"));
    assert!(kit::run("ban", &args(&[k, "--store", st])).unwrap().contains("already"));
    let list = kit::run("bans", &args(&["--store", st])).unwrap();
    assert!(list.contains(&"22".repeat(32)) && list.contains("cheating") && list.contains("1 banned"), "{list}");
    assert!(kit::run("players", &args(&["--store", st])).unwrap().contains("BANNED"));
    // A key the store never saw can be banned by its whole key.
    assert!(kit::run("ban", &args(&[&"44".repeat(32), "--store", st])).unwrap().contains("banned"));
    assert!(kit::run("unban", &args(&[k, "--store", st])).unwrap().contains("no longer"));
}

#[test]
fn prune_drops_players_past_the_retention_and_backup_copies_without_overwriting() {
    let d = dir("prune");
    let store = make(&d);
    let st = store.to_str().unwrap();
    assert!(kit::run("prune", &args(&["--store", st, "--retain-days", "0"])).is_err());
    let said = kit::run("prune", &args(&["--store", st, "--retain-days", "365"])).unwrap();
    assert!(said.contains("1 players and 1 run files"), "{said}");
    let copy = d.join("copy.sqlite");
    kit::run("backup", &args(&["--store", st, "--to", copy.to_str().unwrap()])).unwrap();
    let b = RunStore::open(&copy, StoreLimits::default()).unwrap();
    assert_eq!((b.players().unwrap(), b.runs().unwrap()), (2, 2));
    assert!(
        kit::run("backup", &args(&["--store", st, "--to", copy.to_str().unwrap()]))
            .unwrap_err()
            .contains("never overwrites")
    );
}
