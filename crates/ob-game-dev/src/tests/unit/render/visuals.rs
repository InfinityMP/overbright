//! `render::visuals`'s unit tests (were `crates/ob-game/src/render/visuals.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_assets::fog::FogSample;
use ob_assets::motion_blur::BlurSnapshot;
use ob_game::render::visuals::*;
use ob_render::render::postfx::OverbrightLevel;
use ob_sim::screen_tint::TintSample;

fn vis(x: f32, blink: bool) -> DriveVis {
    DriveVis {
        key: 7,
        tint: Some(TintSample { f: [x; 7], grey: x }),
        fog: Some(FogSample { row: [x, 10.0 * x, 1.0, 2.0, 3.0], rain_color: [x; 3] }),
        horizon: Some(x),
        blur: BlurSnapshot { level: x, velocity: Vec3::splat(x) },
        blink,
    }
}

/// α = 0 draws S_{n−1} bit for bit; between, every continuous value lies
/// within the two and the discrete ones are S_{n−1}'s (§1.3).
#[test]
fn between_is_prev_at_zero_and_bounded() {
    let (p, c) = (vis(0.25, false), vis(0.75, true));
    let ob = (OverbrightLevel(0.3), OverbrightLevel(0.5));
    let a = FrameVis::between(&p, &c, ob, 0.0);
    let l = FrameVis::live(Some(&p), ob.0);
    assert_eq!(a.tint, l.tint);
    assert_eq!(
        a.fog.map(|f| (f.value.map(f32::to_bits), f.color.map(f32::to_bits))),
        l.fog.map(|f| (f.value.map(f32::to_bits), f.color.map(f32::to_bits)))
    );
    assert_eq!(a.horizon.map(f32::to_bits), l.horizon.map(f32::to_bits));
    assert_eq!(a.blur, l.blur);
    assert_eq!(a.overbright, ob.0);
    for k in 1..100 {
        let al = k as f32 / 100.0;
        let m = FrameVis::between(&p, &c, ob, al);
        assert!(m.tint.grey >= 0.25 && m.tint.grey <= 0.75);
        assert!(m.horizon.unwrap() >= 0.25 && m.horizon.unwrap() <= 0.75);
        assert!(m.blur.level >= 0.25 && m.blur.level <= 0.75);
        assert!(m.overbright.0 >= 0.3 && m.overbright.0 <= 0.5);
        assert!(!m.blink, "the blink is held at S_n−1");
        assert_eq!(m.rain_color, [0.25; 3], "the rain colour is held at S_n−1");
    }
}

/// Unsampled, the tint is off with the front end's grey (0x5CB8E6).
#[test]
fn unsampled_tint_is_off() {
    let v = FrameVis::live(None, OverbrightLevel::default());
    assert!(!v.tint.enabled);
    assert_eq!(v.tint.bleach, 0.0);
    assert_eq!(v.tint.grey, 0.2);
}
