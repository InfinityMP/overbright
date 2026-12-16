use glam::Vec3;
use ob_studio::places::{self, DataRow, Kind, Place};

use super::places::{Ask, Layer};

/// The record the game builds for a place at `at` (no marker, GPS point 4 m ahead).
pub(crate) fn built(name: &str, at: Vec3) -> Vec<u8> {
    use ob_assets::frontend::career::triggers::Trigger;
    let t = Trigger {
        name: 1,
        position: at,
        gps: at + Vec3::new(4.0, 0.0, 0.0),
        min: glam::Vec2::ZERO,
        max: glam::Vec2::ZERO,
        polygon: [glam::Vec2::ZERO; 16],
        points: 0,
    };
    ob_assets::frontend::career::places::original_record(&t, None, name)
}

/// [`sample`] with the garage and the event start movable and the event start's events answered (one open, one
/// locked by a rule), as `load` makes them from an install.
pub(crate) fn sample_movable() -> Vec<Place> {
    let mut v = sample();
    for p in v.iter_mut().filter(|p| matches!(p.kind, Kind::Garage | Kind::EventStart)) {
        p.record = Some(if p.kind == Kind::Garage { "CRIB_1".into() } else { "EV_01".into() });
        p.original = Some(built(p.record.as_deref().unwrap(), p.at));
    }
    v[2].locks = vec![
        places::Lock {
            event: "S1_SPRINT_1".into(),
            reachable: true,
            lines: vec!["it opens as a sprint event of stage 1 (up to 2 at once)".into()],
        },
        places::Lock {
            event: "S1_SPRINT_2".into(),
            reachable: false,
            lines: vec![format!(
                "stage 1 allows 0 sprint events at once · rule: {}",
                ob_studio::career_check::rule::SLOT_CAP
            )],
        },
    ];
    v
}

pub(crate) fn sample() -> Vec<Place> {
    let p = |kind, name: &str, at: Vec3, data: Option<DataRow>, events: Vec<&str>| Place {
        kind,
        name: name.into(),
        at,
        data,
        events: events.into_iter().map(String::from).collect(),
        trigger: 0,
        record: None,
        original: None,
        marker: false,
        locks: vec![],
    };
    vec![
        p(Kind::Garage, "CRIB_1", Vec3::new(-6.0, 30.0, 0.0), None, vec![]),
        p(Kind::CarLot, "CC_CAR_LOT_1", Vec3::new(6.0, 36.0, 0.0), None, vec![]),
        p(
            Kind::EventStart,
            "S1_SPRINT_1 +1",
            Vec3::new(0.0, 45.0, 0.0),
            Some(DataRow { kind: "event", row: "S1_SPRINT_1".into() }),
            vec!["S1_SPRINT_1", "S1_SPRINT_2"],
        ),
        p(
            Kind::CashPickup,
            "Cash pickup 7 ($500)",
            Vec3::new(14.0, 40.0, 0.0),
            Some(DataRow { kind: "cash-pickup", row: "7".into() }),
            vec![],
        ),
    ]
}

#[test]
fn a_click_asks_for_the_data_row_and_a_place_without_one_says_why() {
    let mut l = Layer::default();
    l.feed(sample());
    l.pick(2);
    assert_eq!(l.selected, Some(2));
    assert_eq!(l.ask, Some(Ask::Data(DataRow { kind: "event", row: "S1_SPRINT_1".into() })));
    l.ask = None;
    l.pick(0);
    assert!(l.ask.is_none());
    assert!(l.note.as_deref().is_some_and(|n| n.starts_with("CRIB_1") && n.contains("no Data rows")));
    l.pick(3);
    assert_eq!(l.ask, Some(Ask::Data(DataRow { kind: "cash-pickup", row: "7".into() })));
    assert!(l.note.is_none());
}

#[test]
fn the_boards_selected_event_lights_the_place_it_starts_at() {
    let mut l = Layer::default();
    l.feed(sample());
    l.board_event = Some("S1_SPRINT_2".into());
    let lit: Vec<&str> = l.places().iter().filter(|p| l.lit(p)).map(|p| p.name.as_str()).collect();
    assert_eq!(lit, ["S1_SPRINT_1 +1"]);
}

#[test]
fn another_region_has_no_places_and_says_so() {
    let mut l = Layer::default();
    l.ensure(std::path::Path::new("/nonexistent"), "L4RG");
    assert!(l.places().is_empty());
    assert!(l.problem().is_some_and(|p| p.contains("L4RA") && p.contains("L4RG")));
}
