//! `render::frame::scene`'s unit tests (were `crates/ob-game/src/render/frame/scene.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::render::enh::post::blur_dof_idle;

fn at(pass: WorldPass) -> usize {
    WORLD_PASSES.iter().position(|&p| p == pass).unwrap()
}

/// The scene's order (the window's frame and the shots alike, one
/// sequence): the lit scene, then the ambient occlusion and the
/// clone's motion blur and depth of field, then the additive
/// layers. Replaces the source-text checks that were in
/// `render::ssao` and `render::blur_dof`.
#[test]
fn occlusion_blur_and_dof_run_before_the_additive_layers() {
    for p in WORLD_PASSES {
        assert_eq!(WORLD_PASSES.iter().filter(|&&q| q == p).count(), 1, "{p:?} once");
    }
    let additive = [WorldPass::Shadows, WorldPass::Particles, WorldPass::Glows, WorldPass::HorizonFog];
    // SSAO multiplies the lit scene: the world, the cars and the
    // characters drawn under it, before every additive layer.
    for lit in [WorldPass::World, WorldPass::Cars, WorldPass::CharactersUnderAo] {
        assert!(at(lit) < at(WorldPass::Ssao), "{lit:?} before the occlusion");
    }
    for a in additive {
        assert!(at(WorldPass::Ssao) < at(a), "the occlusion before {a:?}");
    }
    // Without the occlusion the characters come after the shadows.
    assert!(at(WorldPass::Shadows) < at(WorldPass::CharactersOverShadows));
    // Motion blur and depth of field: after the shadows and the
    // characters, before the particles, glows and horizon fog.
    assert!(at(WorldPass::Shadows) < at(WorldPass::BlurDof));
    assert!(
        at(WorldPass::CharactersUnderAo) < at(WorldPass::BlurDof)
            && at(WorldPass::CharactersOverShadows) < at(WorldPass::BlurDof)
    );
    for a in [WorldPass::Particles, WorldPass::Glows, WorldPass::HorizonFog] {
        assert!(at(WorldPass::BlurDof) < at(a), "motion blur / DOF before {a:?}");
    }
    // The native speed blur (in the world pass) before the cars.
    assert!(at(WorldPass::World) < at(WorldPass::Cars));
}

/// The native speed blur: under Customize Display's switch, left out
/// only for the clone's motion blur tiers; the tier is not read with
/// the switch off.
#[test]
fn native_speed_blur_is_under_its_switch() {
    let on = Switches::from_detail(5);
    let off = Switches { motion_blur: false, ..on };
    assert!(on.motion_blur);
    assert!(native_speed_blur(on, || 0));
    assert!(!native_speed_blur(on, || 1));
    assert!(!native_speed_blur(on, || 2));
    assert!(!native_speed_blur(off, || unreachable!("the tier is read only with the switch on")));
}

/// The Original tier without depth of field is the native path:
/// `blur_and_dof` returns before it makes or draws anything.
#[test]
fn original_tier_without_dof_draws_nothing() {
    use ob_render::render::blur_dof::MotionMode;
    assert!(blur_dof_idle(MotionMode::Original, false));
    assert!(!blur_dof_idle(MotionMode::Original, true));
    assert!(!blur_dof_idle(MotionMode::Camera, false));
    assert!(!blur_dof_idle(MotionMode::PerObject, false));
}
