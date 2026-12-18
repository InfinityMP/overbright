use crate::*;
use ob_world::player::Drive;
use ob_world::race::ShopRun;

/// The view leaves the player's own car out (bumper and driver always, the
/// hood while looking back: `ChaseCamera::hides_car`, the chase mover's
/// camera +0x280 that the car list's draw 0x60D584 skips) only while the
/// chase mover is the view's. Under a scene's own camera (`scene`: a race's
/// start scene up to its cut, an ending) the car is drawn whatever the
/// player's view and the Look Back key (**observed** under Wine, a Quick
/// Race start scene: in the bumper view the player's car is in every shot;
/// in the hood view, Look Back tapped through the scene, it never blinks).
/// The NIS leaves the player no camera mover (type 0, 0x430490), so no
/// chase update runs to change +0x280 there (**inferred** as the reason).
pub fn player_car_hidden(mode: &Mode, drive: &Drive, scene: Option<&ShopRun>) -> bool {
    native_mover_type(mode, Some(drive)) == 1
        && !scene.is_some_and(ShopRun::camera_holds_view)
        && drive.chase.hides_car()
}

/// The draw's test for the view's own car (view +0x280): its body (the
/// car list, 0x60D584) and its shadow and neon (0x6316E0's per-car block,
/// 0x63179C) are left out together; the photo mode's free camera always
/// shows the car.
pub fn view_leaves_out_player(mode: &Mode, drive: &Drive, scene: Option<&ShopRun>, photo_open: bool) -> bool {
    player_car_hidden(mode, drive, scene) && !photo_open
}

/// The type of the first player's camera mover (player +0x238 → +0x0C, the
/// type Camera_Factory 0x5F1FE0 built) for the views the clone has: the
/// showcase's 0x14 (0x501290), a replay's track camera 0x12 (0x5FB5B2; a
/// route track or a typed one, both are the director's `was` shot),
/// else the chase camera 1. (The game's others: 0x0D / 0x0E the look-back
/// and nearby-object keys 0x7F / 0x80 (0x602BE0), 0x0F / 0x10 the jump
/// cameras of racer +0x58 = 6 / 7 (0x604750), 0x11 input mode 5
/// (0x605C80), 0x13 the target camera (0x5FABD0), 0x15 the dyno (0x600600);
/// type 0, e.g. an NIS (0x430490), leaves no mover.)
pub fn native_mover_type(mode: &Mode, drive: Option<&Drive>) -> u32 {
    match mode {
        // Free roam's crash / jump camera (its director's, `event_shot`).
        Mode::Explore if drive.is_some_and(|d| d.event_mover != 0) => drive.map_or(1, |d| d.event_mover),
        Mode::Menu(Menu::Showcase(_)) => 0x14,
        // The extra replay cameras, each its own mover (a switch is a
        // cut; Cinematic depth of field runs on them, `dof_scene`).
        Mode::Race(r) if r.replay.playback.as_ref().is_some_and(|p| p.camera.index >= 6) => {
            0x200 + r.replay.playback.as_ref().map_or(0, |p| p.camera.index as u32)
        }
        Mode::Race(r) if r.replay.playback.as_ref().is_some_and(|p| p.track.shot.is_some() || p.typed_shot.is_some()) => 0x12,
        // The crash / jump camera (Camera_Factory 0x0F / 0x10).
        Mode::Race(r) if r.camera.shot.as_ref().is_some_and(|s| s.visible) && r.replay.playback.is_none() => {
            if r.camera.events.kind == 7 {
                0x10
            } else {
                0x0F
            }
        }
        _ => 1,
    }
}
