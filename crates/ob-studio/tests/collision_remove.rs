//! `collision remove` of a face of the original's collision from the command line (needs the player's game files):
//! the tool loads the region's collision to find the face, so a real face is taken out and a made-up one is refused.

use std::path::Path;

use ob_assets::world::World;
use ob_studio::cli::{self, Env};

mod testkit {
    #![allow(dead_code)]
    ob_testkit::bind!();
}

fn run(args: &[&str]) -> (i32, String) {
    let argv: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = cli::run(&argv, &Env::system(), &mut out, &mut err);
    (code, String::from_utf8_lossy(&err).into_owned() + &String::from_utf8_lossy(&out))
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_original_collision_face_can_be_taken_out_from_the_command_line() {
    let root = testkit::game_root();
    // The tool's asset cache is a folder of our own, not the player's.
    let tmp = ob_testkit::temp_dir(format!("ob-studio-colrm-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let _cache = ob_core::cache::override_dir(tmp.join("cache"));
    let world = World::load(&root, "L4RA").unwrap();
    let face = world.ground.faces().find(|f| f.group == 0 && f.is_wall()).expect("the region has a barrier wall");
    let corners: Vec<[f32; 3]> = face.vertices[..face.corners.clamp(3, 4)].iter().map(|v| v.to_array()).collect();
    let target = serde_json::json!({ "original": corners }).to_string();
    let maps = tmp.join("maps");
    let game = root.to_string_lossy().into_owned();
    let maps_s = maps.to_string_lossy().into_owned();
    assert_eq!(
        run(&["pack", "create", "--name", "Walls", "--folder", "walls", "--maps", &maps_s, "--game", &game]).0,
        cli::OK
    );
    let dir = maps.join("walls");
    let dir_s = dir.to_string_lossy().into_owned();
    let (code, text) =
        run(&["collision", "remove", "--mod", &dir_s, "--region", "L4RA", "--target", &target, "--game", &game]);
    assert_eq!(code, cli::OK, "{text}");
    let file = std::fs::read_to_string(Path::new(&dir).join("map.obmap")).unwrap();
    assert!(file.contains("[collision.remove]"), "{file}");
    // A face the region does not have is still refused.
    let none = serde_json::json!({ "original": [[1.0e4, 1.0e4, 0.0], [1.0e4, 1.0e4, 5.0], [1.0e4 + 1.0, 1.0e4, 5.0]] })
        .to_string();
    let (code, text) =
        run(&["collision", "remove", "--mod", &dir_s, "--region", "L4RA", "--target", &none, "--game", &game]);
    assert_eq!(code, cli::FAILED, "{text}");
    let _ = std::fs::remove_dir_all(&tmp);
}
