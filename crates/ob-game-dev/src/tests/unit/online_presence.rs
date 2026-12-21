//! `online_presence`'s unit tests (were `crates/ob-game/src/online_presence.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::online_presence::*;
use ob_net_proto::Activity;
use ob_presence::Feed;
use ob_render::render::display::Place;
use ob_render::render::display::UiFrame;

#[test]
fn labels_land_on_their_pixel_at_every_aspect() {
    // A pixel's label place and canvas point map back to the same pixel for any screen shape.
    for size in [(640, 480), (1920, 1080), (2560, 1080), (3440, 1440), (1280, 1024), (1080, 1920), (5120, 1440)] {
        let frame = UiFrame::new(size);
        for fx in [0.02_f32, 0.2, 0.5, 0.8, 0.98] {
            for fy in [0.05_f32, 0.5, 0.95] {
                let px = Vec2::new(fx * size.0 as f32, fy * size.1 as f32);
                let place = label_place(&frame, px);
                let back = frame.to_pixels(frame.from_pixels(px, place), place);
                assert!((back - px).length() < 0.01, "{size:?} {px:?}");
                let c = frame.from_pixels(px, place);
                assert!(c.x.is_finite() && c.y.is_finite());
                if place == Place::CENTRE {
                    assert!((0.0..=640.0).contains(&c.x) && (0.0..=480.0).contains(&c.y), "{size:?} {c:?}");
                }
            }
        }
    }
}

#[test]
fn a_remote_car_gets_a_drawn_state_with_its_brake_lamps() {
    let mut o = RemoteCars::default();
    assert!(!o.active(), "nothing attached: inert");
    let (tx, rx) = ob_presence::feed();
    o.attach(rx);
    tx.send(Feed::Join { id: 7, name: "Ann".into() });
    for i in 0..6u32 {
        let sample = ob_presence::PoseSample {
            time_s: 1.0 + f64::from(i) * 0.05,
            position: [i as f32, 0.0, 0.0],
            velocity: [20.0, 0.0, 0.0],
            lights: ob_presence::Lights::new(true, true),
            ..Default::default()
        };
        tx.send(Feed::Pose { id: 7, sample });
    }
    o.step_at(0.4, Vec3::ZERO, false);
    let c = &o.cars[&7];
    assert!(c.state.brake_lights(false), "the brake lamps follow the sender's lights");
    assert!(c.state.position.is_finite());
    assert_eq!(o.map_dots(Vec3::ZERO).len(), 1, "on the minimap");
    tx.send(Feed::Gone { id: 7 });
    o.step_at(0.5, Vec3::ZERO, false);
    assert!(o.map_dots(Vec3::ZERO).is_empty());
}

/// What the local player sees of each activity (#785): tags, the car hidden in a shop or scene (name and tag
/// kept, no car, dot or engine), nobody at all during its own career race, and every player again after it.
#[test]
fn each_activity_is_tagged_hidden_in_shops_and_scenes_and_nobody_shows_in_the_own_race() {
    let all = [
        (Activity::FreeRoam, false, None),
        (Activity::Racing, false, None),
        (Activity::Paused, false, Some("Paused")),
        (Activity::CareerRace, false, Some("Career race")),
        (Activity::Shop, true, Some("In a shop")),
        (Activity::Scene, true, Some("In a scene")),
        (Activity::Menus, false, None),
    ];
    for (a, hidden, tag) in all {
        assert_eq!(seen_as(a as u8), (hidden, tag), "{a:?}");
    }
    // An unknown number (untrusted): a car with no tag.
    for n in 7..=u8::MAX {
        assert_eq!(seen_as(n), (false, None));
    }
    let mut o = RemoteCars::default();
    let (tx, rx) = ob_presence::feed();
    o.attach(rx);
    for (i, (a, ..)) in all.iter().enumerate() {
        let id = i as u32;
        tx.send(Feed::Join { id, name: format!("P{i}") });
        tx.send(Feed::Car { id, car: "COROLLA".into() });
        for k in 0..6u32 {
            let sample = ob_presence::PoseSample {
                time_s: 1.0 + f64::from(k) * 0.05,
                position: [i as f32 * 10.0, 0.0, 0.0],
                activity: *a as u8,
                ..Default::default()
            };
            tx.send(Feed::Pose { id, sample });
        }
    }
    // No model is loaded here (the shot `online_tags` draws them): the cars themselves are not drawn, the
    // hidden players' names are, and the minimap dots need no model.
    let shown = |o: &RemoteCars| {
        let hidden = o.cars.values().filter(|c| c.hidden).count();
        let tags = o.cars.values().filter(|c| c.tag.is_some()).count();
        (o.cars.len(), hidden, o.labelled().count(), o.map_dots(Vec3::ZERO).len(), tags)
    };
    o.step_at(0.4, Vec3::ZERO, false);
    assert_eq!(shown(&o), (7, 2, 2, 5, 4), "free roam: everybody, two hidden, five dots, four tags");
    assert!(o.map_dots(Vec3::ZERO).iter().all(|d| d.2 != "P4" && d.2 != "P5"), "no dot for a hidden car");
    o.step_at(0.45, Vec3::ZERO, true);
    assert_eq!(shown(&o), (0, 0, 0, 0, 0), "the own career race: nobody");
    assert!(o.audible.is_empty() && o.voices().is_empty() && o.drawn().count() == 0);
    o.step_at(0.5, Vec3::ZERO, false);
    assert_eq!(shown(&o).0, 7, "back in free roam: shown again");
}

#[test]
fn without_a_feed_nothing_happens() {
    let o = RemoteCars::default();
    assert!(!o.active());
    assert!(o.cars.is_empty() && o.audible.is_empty() && o.models.is_empty());
    assert!(o.map_dots(Vec3::ZERO).is_empty());
    assert!(o.voices().is_empty());
}
