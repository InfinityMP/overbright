//! The Career board: on the rail with its own key, walked by keys and the pad, its list of links, its jump to the
//! Data grid, drawn at the review sizes, and read from the game's own career data.

use std::path::PathBuf;

use ob_look::legends::InputKind;
use ob_studio::career_board::{Board, Card, DATA_KIND, Link, LinkKind, StageColumn};

use super::Studio;
use super::career::Ask;
use super::matrix;
use super::nav::Pad;
use super::shot::{frames, raw_input};
use super::workspace::{Section, Workspace};

fn card(id: usize, stage: u8, links: Vec<Link>) -> Card {
    Card {
        id,
        name: format!("S{stage}_CIRCUIT_{id}"),
        kind: "Circuit".into(),
        category: "Plain".into(),
        track: 4000 + id as u16,
        track_name: format!("Harbour {id}"),
        laps: 3,
        reward: 1500 * (id as u32 + 1),
        row: format!("S{stage}_CIRCUIT_{id}"),
        links,
    }
}

fn board() -> Board {
    let mut stages = vec![];
    let mut id = 0;
    for (stage, n) in [(1u8, 14usize), (2, 9), (3, 3), (4, 1)] {
        let mut cards = vec![];
        for k in 0..n {
            let mut links = vec![];
            if stage == 2 && k == 1 {
                links.push(Link { kind: LinkKind::Needs, text: "win S1_CIRCUIT_3".into(), to: Some(3) });
                links.push(Link { kind: LinkKind::Unlocks, text: "car PEUGEOT".into(), to: None });
            }
            if stage == 1 && k == 0 {
                links.push(Link { kind: LinkKind::Ends, text: "ends stage 1".into(), to: None });
            }
            cards.push(card(id, stage, links));
            id += 1;
        }
        stages.push(StageColumn { stage, cards });
    }
    Board { stages }
}

fn page() -> Studio {
    let d = std::env::temp_dir().join(format!("ob-studio-career-{}", std::process::id()));
    let mut s = Studio::new(d, None);
    s.career.feed(Ok(board()));
    s.career_tried = true;
    s.nav.workspace = Workspace::Career;
    s
}

#[test]
fn the_board_has_its_place_on_the_rail_and_a_free_key() {
    assert!(Workspace::ALL.contains(&Workspace::Career));
    assert_eq!(Workspace::Career.section(), Section::Make);
    assert_eq!(Workspace::Career.ctrl_key(), "W");
    assert_eq!(Workspace::from_view("@career"), Some(Workspace::Career));
    assert_eq!(Workspace::Career.on_rail(), Workspace::Career);
    let others: Vec<_> =
        Workspace::ALL.into_iter().chain(Workspace::PAGES).filter(|w| *w != Workspace::Career).collect();
    assert!(others.iter().all(|w| w.ctrl_key() != "W"));
}

#[test]
fn find_lists_the_board_and_goes_to_it() {
    let mut s = page();
    s.nav.workspace = Workspace::Home;
    s.find_text = "career".into();
    let items = s.find_items();
    assert!(items.contains(&super::inside::FindItem::Go(Workspace::Career)), "{items:?}");
    s.find_run(super::inside::FindItem::Go(Workspace::Career));
    assert_eq!(s.nav.workspace, Workspace::Career);
}

#[test]
fn the_keys_walk_the_stages_the_cards_and_the_links() {
    let mut s = page();
    let size = (1280, 800);
    frames(&mut s, size, 1.0, 2);
    // Down two cards, right to stage 2 (the row stays), down one: the card with the links.
    s.career.vertical(1);
    s.career.vertical(1);
    s.career.horizontal(1);
    assert_eq!((s.career.col, s.career.row), (1, 2));
    s.career.vertical(-1);
    assert_eq!(s.career.card().map(|c| c.id), Some(15));
    // To the narrower stage: the row is held to its last card.
    s.career.horizontal(2);
    assert_eq!((s.career.col, s.career.row), (3, 0));
    s.career.horizontal(-1);
    s.career.horizontal(-1);
    assert_eq!((s.career.col, s.career.row), (1, 0), "the row was held to the narrow stage's last card");
    s.career.vertical(1);
    // Enter opens the list; ↓ walks it; the first link goes to its event; Esc goes back to the cards.
    assert!(s.career.activate().is_none());
    assert_eq!(s.career.list, Some(0));
    s.career.vertical(1);
    assert_eq!(s.career.list, Some(1));
    assert!(s.career.activate().is_none());
    assert_eq!((s.career.col, s.career.row, s.career.list), (0, 3, None));
    s.career.activate();
    assert!(s.career.back());
    assert!(!s.career.back());
}

#[test]
fn the_pad_walks_the_board_and_a_returns_to_the_data_jump() {
    let mut s = page();
    let size = (1280, 800);
    frames(&mut s, size, 1.0, 2);
    s.nav.input = InputKind::Xbox;
    s.nav.area = super::nav::Area::View;
    for b in [Pad::Right, Pad::Down] {
        s.pad(b, InputKind::Xbox);
    }
    assert_eq!((s.career.col, s.career.row), (1, 1));
    s.pad(Pad::A, InputKind::Xbox);
    assert_eq!(s.career.list, Some(0));
    s.pad(Pad::B, InputKind::Xbox);
    assert_eq!(s.career.list, None);
}

#[test]
fn rows_in_data_asks_for_the_events_row_and_says_so_when_the_grid_has_no_career_table() {
    let mut s = page();
    s.career.activate();
    let ask = s.career.activate();
    assert_eq!(ask, Some(Ask::Data { kind: DATA_KIND, row: "S1_CIRCUIT_0".into() }));
    s.career_ask(ask.unwrap());
    let has_kind = ob_studio::data::all_kinds().contains(&DATA_KIND);
    if has_kind {
        assert_eq!(s.nav.workspace, Workspace::Data);
    } else {
        assert_eq!(s.nav.workspace, Workspace::Career, "no table to open yet");
        assert!(s.career.note.as_deref().is_some_and(|n| n.contains("#607")));
    }
}

#[test]
fn a_click_on_a_card_and_on_a_line_of_its_list() {
    let mut s = page();
    let size = (1280, 800);
    frames(&mut s, size, 1.0, 2);
    let at = s.career.last.cards[1].center();
    let ev = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    s.frame(raw_input(size, 1.0, 0, vec![egui::Event::PointerMoved(at)]));
    s.frame(raw_input(size, 1.0, 0, vec![ev(true)]));
    s.frame(raw_input(size, 1.0, 0, vec![ev(false)]));
    assert_eq!((s.career.col, s.career.row), (0, 1));
}

#[test]
fn the_board_is_drawn_inside_the_view_at_the_review_sizes() {
    let drawn = matrix::page(
        "Career board",
        3,
        |_, _| page(),
        |s, l, size, _| {
            let mut p = matrix::inside_view(l, &s.career.last.cards);
            p.extend(matrix::inside_view(l, &s.career.last.lines));
            if s.career.last.cards.is_empty() {
                p.push(format!("{}: no cards drawn", size.label()));
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
}

#[test]
fn without_a_game_folder_the_page_says_so() {
    let d = std::env::temp_dir().join(format!("ob-studio-career-none-{}", std::process::id()));
    let mut s = Studio::new(d, None);
    s.game = Some(None);
    s.nav.workspace = Workspace::Career;
    frames(&mut s, (1280, 800), 1.0, 2);
    assert!(!s.career.has_board());
    assert!(s.career.missing.is_some());
}

/// The game's own career as the board has it: every stage of the career has its column, every link to an event
/// names an event that is on the board, and the stage-ending events are marked.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_games_career_reads_into_a_board_with_every_link_pointing_at_a_card() {
    use ob_studio::career_board::{CareerSource, GameCareer};
    let root: PathBuf = crate::testkit::game_root();
    let b = GameCareer::load(&root).unwrap().board();
    let stages: Vec<u8> = b.stages.iter().map(|s| s.stage).collect();
    assert!(stages.windows(2).all(|w| w[0] < w[1]), "{stages:?}");
    for want in 1..=5u8 {
        assert!(stages.contains(&want), "stage {want} in {stages:?}");
    }
    assert!(b.events() > 100, "{}", b.events());
    for st in &b.stages {
        for c in &st.cards {
            assert!(!c.name.is_empty() && !c.kind.is_empty());
            for l in &c.links {
                if let Some(to) = l.to {
                    assert!(b.find(to).is_some(), "{} -> {to}", c.name);
                }
            }
        }
    }
    assert!(
        b.stages.iter().flat_map(|s| &s.cards).any(|c| c.links.iter().any(|l| l.kind == LinkKind::Ends)),
        "stage ends"
    );
    assert!(
        b.stages.iter().flat_map(|s| &s.cards).any(|c| c.links.iter().any(|l| l.kind == LinkKind::Unlocks)),
        "unlocks"
    );
}

fn report() -> ob_studio::career_check::Report {
    use ob_studio::career_check::{Problem, Report, Severity};
    Report {
        problems: vec![Problem {
            limit: Some(1),
            severity: Severity::Error,
            stage: Some(2),
            event: Some(15),
            place: "S2_CIRCUIT_15".into(),
            title: "The event can never be opened".into(),
            detail: "stage 2 allows 0 circuit events at once".into(),
        }],
        not_checked: vec!["Stage 0 and the intro's flags".into()],
    }
}

fn checked_page() -> Studio {
    let mut s = page();
    s.career.feed_report(&report());
    s
}

#[test]
fn the_check_column_is_the_last_one_and_is_reached_by_keys_and_the_pad() {
    let mut s = checked_page();
    frames(&mut s, (1280, 800), 1.0, 2);
    assert!(!s.career.on_check());
    s.career.horizontal(10);
    assert!(s.career.on_check());
    assert_eq!(s.career.card().map(|c| c.name.as_str()), Some("The event can never be opened"));
    // The list: Rows in Data, then why; Enter on the line goes to the event it is about.
    s.career.activate();
    s.career.vertical(1);
    assert!(s.career.card().unwrap().links[0].text.contains("0 circuit"));
    assert!(s.career.activate().is_none());
    assert_eq!(s.career.card().map(|c| c.id), Some(15));
    assert!(!s.career.on_check());
    // The pad reaches it with the D-pad too.
    s.nav.input = InputKind::Xbox;
    s.nav.area = super::nav::Area::View;
    for _ in 0..10 {
        s.pad(Pad::Right, InputKind::Xbox);
    }
    assert!(s.career.on_check());
    // The last card lists what is not checked.
    s.career.vertical(1);
    assert_eq!(s.career.card().map(|c| c.name.as_str()), Some("Not checked"));
}

#[test]
fn the_check_column_is_drawn_inside_the_view_at_the_review_sizes() {
    let drawn = matrix::page(
        "Career check",
        3,
        |_, _| {
            let mut s = checked_page();
            s.career.horizontal(10);
            s
        },
        |s, l, size, _| {
            let mut p = matrix::inside_view(l, &s.career.last.cards);
            p.extend(matrix::inside_view(l, &s.career.last.lines));
            if s.career.last.cards.is_empty() {
                p.push(format!("{}: no cards drawn", size.label()));
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
}

/// The game's career: the board's cards carry why-locked lines and the check column is built from the same rules.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_games_career_has_a_clean_check_column_and_no_locked_card() {
    use ob_studio::career_board::{CareerSource, GameCareer};
    let g = GameCareer::load(&crate::testkit::game_root()).unwrap();
    let b = g.board();
    assert!(b.stages.iter().flat_map(|s| &s.cards).all(|c| c.links.iter().all(|l| l.kind != LinkKind::Locked)));
    assert!(b.stages.iter().flat_map(|s| &s.cards).any(|c| c.links.iter().any(|l| l.text.contains("is reached when"))));
    assert_eq!(g.report().errors(), 0);
}

/// The game's own goal places read by name: the intro's car lot and garage, no hash left on any card.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_games_goal_places_are_named_not_hashed() {
    use ob_studio::career_board::{CareerSource, GameCareer};
    let b = GameCareer::load(&crate::testkit::game_root()).unwrap().board();
    let goals: Vec<&str> = b
        .stages
        .iter()
        .flat_map(|s| &s.cards)
        .flat_map(|c| &c.links)
        .filter(|l| l.kind == LinkKind::Goal)
        .map(|l| l.text.as_str())
        .collect();
    assert!(goals.iter().any(|t| t.contains("CC_CAR_LOT_1")), "{goals:?}");
    assert!(goals.iter().any(|t| t.contains("CRIB_1")), "{goals:?}");
    assert!(goals.iter().all(|t| !t.contains("0x")), "{goals:?}");
}
