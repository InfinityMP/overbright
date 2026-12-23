//! `--shot` targets: The front end's menus: main, career and quick race menus, memory card, boot, loading, online and dialogs.
//! One scene setup per target; the table is `TARGETS`.
use super::*;

/// This group's targets, in the old match's order.
pub(super) const TARGETS: &[Target] = &[
    Target::name("main", main_menu),
    Target::name("music_main", music_main),
    Target::name("career", career),
    Target::name("profile", profile),
    Target::name("customize", customize),
    Target::name("qrmode", qrmode),
    Target::name("qrsaved", qrsaved),
    Target::name("online_career_modes", online_career),
    Target::name("online_career_list", online_career),
    Target::name("trial_list", trial_list),
    Target::name("infinity_home", infinity),
    Target::name("infinity_lobbies", infinity),
    Target::name("infinity_lobbies_long", infinity),
    Target::name("infinity_friends", infinity),
    Target::name("infinity_invitations", infinity),
    Target::name("infinity_record", infinity),
    Target::name("trial_board", trial_board),
    Target::name("trial_board_long", trial_board_long),
    Target::name("challenges_list", challenges_list),
    Target::name("rankings_list", rankings_list),
    Target::name("rankings_board", rankings_board),
    Target::name("rankings_board_long", rankings_board_long),
    Target::name("rankings_board_empty", rankings_board_empty),
    Target::name("trial_verdict", trial_verdict),
    Target::name("trial_notice", trial_notice),
    Target::name("trial_notice_kept", trial_notice),
    Target::name("online", online),
    Target::name("ealogin", ealogin),
    Target::name("ealogin_connect", ealogin_connect),
    Target::name("ealogin_lost", ealogin_lost),
    Target::name("onlinemain", onlinemain),
    Target::name("onlinemain_logoff", onlinemain_logoff),
    Target::name("onlinemain_lost", onlinemain_lost),
    Target::name("onlinemain_entering", onlinemain_world),
    Target::name("onlinemain_refused", onlinemain_world),
    Target::name("ealogin_leave", ealogin_leave),
    Target::name("ealogin_cancel", ealogin_cancel),
    Target::name("lan", lan),
    Target::name("lan_list", lan_list),
    Target::name("lobby_results_host", lobby_results),
    Target::name("lobby_results_client", lobby_results),
    Target::name("lobby_results_full", lobby_results),
    Target::name("lobby_results_eight", lobby_results),
    Target::name("lobby_results_drift", lobby_results),
    Target::name("controls", controls),
    Target::name("controls_capture", controls_capture),
    Target::name("controls_pad", controls_pad),
    Target::name("controls_header", controls_header),
    Target::name("jukebox", jukebox),
    Target::name("boot_loading", boot_loading),
    Target::name("loading", loading),
    Target::name("loading_late", loading),
    Target::name("credits", credits),
    Target::name("boot_ealogo", boot_ealogo),
    Target::name("boot_thx", boot_ealogo),
    Target::name("boot_psa", boot_ealogo),
    Target::name("boot_intro", boot_ealogo),
    Target::name("splash", splash),
    Target::name("movie", movie),
    Target::name("mcmain", mcmain),
    Target::name("mcmain_replace", mcmain),
    Target::name("mcmain_name", mcmain),
    Target::name("mcmain_confirm", mcmain),
    Target::name("quit", quit),
    Target::name("mc_main", mc_main),
    Target::name("quitgame", quitgame),
    Target::name("mc_boot", mc_boot),
    Target::name("mc_list", mc_list),
    Target::name("profile_load", profile_load),
    Target::name("mc_save", mc_save),
    Target::name("mc_done", mc_done),
    Target::name("mc_name", mc_name),
    Target::name("mc_name_keys", mc_name_keys),
    Target::name("mc_name_keys_lower", mc_name_keys),
    Target::name("lan_online_choose", lan_online),
    Target::name("lan_online_code", lan_online),
    Target::name("lan_online_code_keys", lan_online),
    Target::name("lan_online_busy", lan_online),
    Target::name("lan_online_notice", lan_online),
    Target::name("lan_online_in_game", lan_online),
    Target::name("online_server_connecting", online_server),
    Target::name("online_server_key_changed", online_server),
    Target::name("online_server_profile", online_server),
    Target::name("online_server_load_ask", online_server),
    Target::name("online_server_key_unusable", online_server),
    Target::name("lan_lobby_refused", lan_lobby),
    Target::name("lan_lobby", lan_lobby),
    Target::name("lan_lobby_empty", lan_lobby),
    Target::name("lan_lobby_list", lan_lobby),
    Target::name("lan_lobby_join", lan_lobby),
    Target::name("lan_lobby_quick", lan_lobby),
    Target::name("lan_lobby_code", lan_lobby),
    Target::name("servers_empty", servers),
    Target::name("servers_list", servers),
    Target::name("servers_add", servers),
    Target::name("servers_add_keys", servers),
    Target::name("servers_add_refused", servers),
    Target::name("servers_remove", servers),
    Target::name("server_lobby_connecting", server_lobby),
    Target::name("server_lobby_empty", server_lobby),
    Target::name("server_lobby_list", server_lobby),
    Target::name("server_lobby_players", server_lobby),
    Target::name("server_lobby_players_empty", server_lobby),
    Target::name("server_lobby_failed", server_lobby),
    Target::name("server_lobby_chat", server_lobby),
    Target::name("server_lobby_chat_long", server_lobby),
    Target::name("server_lobby_chat_typing", server_lobby),
    Target::name("server_lobby_chat_keys", server_lobby),
    Target::name("server_lobby_invited", server_lobby),
    Target::name("server_lobby_invite_dialog", server_lobby),
    Target::name("server_lobby_invite_ask", server_lobby),
    Target::name("server_lobby_invite_gone", server_lobby),
    Target::name("server_lobby_friend_gone", server_lobby),
    Target::name("server_lobby_friend_full", server_lobby),
    Target::name("server_lobby_friend_locked", server_lobby),
    Target::name("server_lobby_report", server_lobby),
    Target::name("lan_create_name", lan_create),
    Target::name("lan_create_name_keys", lan_create),
    Target::name("lan_create_mode", lan_create),
    Target::name("lan_create_track", lan_create),
    Target::name("lan_create_options", lan_create),
    Target::name("lan_create_options_server", lan_create),
    Target::name("lan_lobby_connecting", lan_lobby),
    Target::name("lan_room_code", lan_room),
    Target::name("lan_create_refused", lan_create),
    Target::name("lan_create_track_drag", lan_create),
    Target::name("lan_create_options_drag", lan_create),
    Target::name("lan_room_host", lan_room),
    Target::name("lan_room_host_ready", lan_room),
    Target::name("lan_room_host_drift", lan_room),
    Target::name("lan_room_guest", lan_room),
    Target::name("lan_room_guest_ready", lan_room),
    Target::name("lan_room_full", lan_room),
    Target::name("lan_room_leave", lan_room),
    Target::name("lan_room_car", lan_room),
    Target::name("lan_room_chat", lan_room),
    Target::name("lan_room_chat_long", lan_room),
    Target::name("lan_room_chat_typing", lan_room),
    Target::name("lan_room_chat_keys", lan_room),
    Target::name("lan_room_chat_guest", lan_room),
    Target::name("lan_room_host_options", lan_room),
    Target::name("lan_room_own_options", lan_room),
    Target::name("lan_room_guest_options", lan_room),
    Target::name("lan_room_countdown", lan_room),
    Target::name("lan_room_kicked", lan_room),
    Target::name("lan_room_report_options", lan_room),
    Target::name("lan_room_report", lan_room),
    Target::name("quickrace", quickrace),
    Target::name("qropts", qropts),
    Target::name("online_pick_modes", online_pick_modes),
    Target::name("online_pick_options", online_pick_options),
    Target::name("qrcars", qrcars),
    Target::name("qrsponsor", qrsponsor),
    Target::name("custcars", custcars),
    Target::name("dialog", dialog),
    Target::name("qrtrans", qrtrans),
    Target::name("dialog_sized", dialog_sized),
];

pub(super) fn main_menu(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(game.icon_menu(MenuKind::Main))
}

/// `music_main`: the main menu left running for NFSU2_SHOT_MS (default 12000) of ticks, for the music it plays
/// (run with `NFSU2_AUDIO_WAV`: the mix of those seconds; `scripts/checks/pack_media_e2e.sh`).
pub(super) fn music_main(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let &ShotCtx { env, .. } = cx;
    let secs = env.ms.unwrap_or(12000.0) / 1000.0;
    game.mode = game.icon_menu(MenuKind::Main);
    game.advance_for(secs)?;
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

pub(super) fn career(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(game.icon_menu(MenuKind::Career))
}

pub(super) fn profile(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(game.icon_menu(MenuKind::Profile))
}

pub(super) fn customize(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(game.icon_menu(MenuKind::CustomizeCategory))
}

/// The host's Online Race picker with career events (#787): a made-up career in stage 1 with every one of its events
/// open. `online_career_modes` is the mode strip with its Career entry, `online_career_list` the host's open events.
pub(super) fn online_career(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let mut p = career::Profile::new("SHOT");
    p.stage = 1;
    p.open = game.game_data.career.events.iter().filter(|e| e.stage <= 1).map(|e| e.unlock).collect();
    game.profile = Some(p);
    game.online_play.picking = true;
    anyhow::ensure!(!game.online_career_list().is_empty(), "no career event can be raced online");
    if cx.screen == "online_career_list" {
        return Ok(game.online_career_menu());
    }
    // The strip with its Career entry (the last one) selected.
    let mut mode = game.icon_menu(MenuKind::QrMode);
    if let Mode::Menu(Menu::Icons(m, _)) = &mut mode {
        m.selected = m.options.len() - 1;
    }
    Ok(mode)
}

pub(super) fn qrmode(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(game.icon_menu(MenuKind::QrMode))
}

/// The saved-race strip: a mod or pack with a race preset enabled (the strip of the modes without one is `qrmode`).
/// With none, a short sprint over the first three checkpoints of a career sprint's track is written into the data
/// folder as a mod and enabled, only when that folder is under the temp folder (a checks run's sandbox, never the
/// player's own maps).
pub(super) fn qrsaved(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    use ob_map::tools::map::{format::{CustomRace, MapMod, RaceKind}, store};
    if game.saved_races().is_empty() {
        let dir = store::maps_dir();
        anyhow::ensure!(
            dir.starts_with(std::env::temp_dir()),
            "no race preset is enabled, and {} is not a sandbox folder to write the fixture mod into (point XDG_DATA_HOME or NFSU2_DATA_DIR under the temp folder)",
            dir.display()
        );
        let career = &game.game_data.career;
        let event = career
            .events
            .iter()
            .find(|e| e.kind == career::EventKind::Sprint && e.races.first().is_none_or(|r| r.1 & 1 == 0))
            .ok_or_else(|| anyhow::anyhow!("the career has no sprint to build the fixture race from"))?;
        let number = event.races.first().map_or(event.track, |r| r.0);
        let route = career::load_route(&game.game_data.root, &career.tracks[&number], false)?;
        let mut race = CustomRace::new("short", number, RaceKind::Sprint);
        race.name = "Docks sprint".into();
        race.checkpoints = route.checkpoints[..3].to_vec();
        let m = MapMod { name: "Saved races fixture".into(), races: vec![race], ..Default::default() };
        store::save(&dir, "saved-races", &m)?;
        store::set_enabled(&dir, "saved-races", true)?;
        ob_assets::tools::map::reload_active();
    }
    anyhow::ensure!(!game.saved_races().is_empty(), "no race preset is enabled");
    Ok(game.saved_races_menu())
}

pub(super) fn online(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::IspConnect(0.0)))
}

/// UI_OLEALogin after UI_OLISPConnect (with a network), its connect
/// dialog, and the lost-connection notice it ends in.
pub(super) fn ealogin(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::EaLogin(screens::EaLogin::new(0.0), None)))
}

pub(super) fn ealogin_connect(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::EaLogin(screens::EaLogin::new(0.0), Some((0x1448_49C1, 0.0)))))
}

pub(super) fn ealogin_lost(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.mode = Mode::Menu(Menu::EaLogin(
        screens::EaLogin::new(0.0),
        Some((0x1448_49C1, game.now() - screens::EaLogin::CONNECT_MS)),
    ));
    game.menu_tick();
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

pub(super) fn ealogin_leave(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.mode = Mode::Menu(Menu::EaLogin(screens::EaLogin::new(0.0), None));
    let _ = game.menu_key(Key::Back);
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

pub(super) fn ealogin_cancel(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.mode = Mode::Menu(Menu::EaLogin(screens::EaLogin::new(0.0), Some((0x1448_49C1, game.now()))));
    let _ = game.menu_key(Key::Accept);
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

pub(super) fn lan(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::LanServers(4000.0, true)))
}

pub(super) fn lan_list(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::LanServers(0.0, false)))
}

/// Event Results after a race from the LAN lobby (#752), from a recorded results message: `_host` as the original's
/// host frame (docs/evidence/lan-menus/23-results-host.jpg: the host's own row first), `_client` as its client frame
/// (24: the client's row second), `_full` every ending (one that left, no finish, out of time, sat out),
/// `_eight` eight players on the package's six rows. The host's Restart waits for #751, so both help bars show Continue.
pub(super) fn lobby_results(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use crate::menus::lobby_results::{SatOutLine, result_rows};
    use ob_online::net::ResultLine;
    use ob_net_proto::{Activity, FinishStatus, RaceValue};
    let car = |name: &str| game.game_data.car_types.iter().position(|t| t.name == name).map(|i| i as u16);
    let line = |player: u32, name: &str, car: Option<u16>, place: u8, status: FinishStatus, ms: Option<u32>| ResultLine {
        player,
        name: name.into(),
        car,
        place,
        status,
        value: ms.map(RaceValue::Time),
        time_ms: ms,
        flagged: false,
    };
    let score_line = |player: u32, name: &str, car: Option<u16>, place: u8, score: u32| ResultLine {
        value: Some(RaceValue::Score(score)),
        time_ms: None,
        ..line(player, name, car, place, FinishStatus::Finished, None)
    };
    let rx8 = car("RX8");
    let (lines, sat_out, me) = match cx.screen {
        // Every ending on the six rows: a disconnected racer, one with no finish, one out of time, one that sat out.
        "lobby_results_full" => (
            vec![
                line(1, "Night Rider", car("SKYLINE"), 1, FinishStatus::Finished, Some(61_240)),
                line(2, "Apex", car("350Z"), 2, FinishStatus::Finished, Some(63_870)),
                line(0, "NAME", rx8, 3, FinishStatus::DidNotFinish, None),
                line(3, "Ghost", car("SUPRA"), 4, FinishStatus::Left, None),
                line(4, "Rosa", car("GOLF"), 5, FinishStatus::TimedOut, None),
            ],
            vec![SatOutLine { name: "Mia".into(), car: car("COROLLA"), activity: Activity::CareerRace }],
            0,
        ),
        // Eight players on six rows: the local player, seventh, takes the sixth line.
        "lobby_results_eight" => (
            (1..=6u32)
                .map(|p| line(p, &format!("Racer {p}"), car("RX8"), p as u8, FinishStatus::Finished, Some(60_000 + p * 1_250)))
                .chain([line(0, "NAME", rx8, 7, FinishStatus::Finished, Some(69_990))])
                .collect(),
            vec![SatOutLine { name: "Mia".into(), car: car("COROLLA"), activity: Activity::Shop }],
            0,
        ),
        // A Drift (#753): the room's order is by score, highest first, shown in the Score column.
        "lobby_results_drift" => (
            vec![
                score_line(1, "Night Rider", car("SKYLINE"), 1, 54_017),
                score_line(0, "NAME", rx8, 2, 31_880),
                score_line(2, "Apex", car("350Z"), 3, 12_405),
            ],
            Vec::new(),
            0,
        ),
        // The original's frames: two RX-8s in a drag race, both out with blown engines; the protocol carries no reason,
        // so here they are a finish and a race without one.
        _ => (
            vec![line(0, "NAME", rx8, 1, FinishStatus::Finished, Some(13_420)), line(1, "JOIN", rx8, 2, FinishStatus::DidNotFinish, None)],
            Vec::new(),
            if cx.screen == "lobby_results_client" { 1 } else { 0 },
        ),
    };
    let types = &game.game_data.car_types;
    let (rows, player) = result_rows(&lines, &sat_out, Some(me), |c| types.get(usize::from(c)).map(|t| t.name.clone()));
    let host = cx.screen != "lobby_results_client";
    let r = screens::OnlineResults { rows, player, host, restart: crate::menus::lobby_results::RESTART_WIRED, opened: 0.0 };
    Ok(Mode::Menu(Menu::LobbyResults(Box::new(r))))
}

/// The LAN tab's online dialog (online play on): Host Game / Join Game, the join code box with a code typed (with
/// the keys up in `lan_online_code_keys`), the notice a second start gets and the first-use privacy notice
/// (`lan_online_notice`).
pub(super) fn lan_online(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    game.settings.enh.pad.text_entry = true;
    Ok(Mode::Menu(Menu::LanOnline(Box::new(lan_online_shot(cx.screen, shot_ms())))))
}

/// Connecting to a listed server from the Online tab (#768): the key question out (`online_server_connecting`), a
/// changed key's question (`online_server_key_changed`), Choose profile (`online_server_profile`), its load question
/// (`online_server_load_ask`) and the message for a key that could not be made (`online_server_key_unusable`); a connect that goes through lands on
/// the Online Main Menu (`onlinemain`). Made up: no socket opens and no file
/// is read or written.
pub(super) fn online_server(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use crate::menus::online_server::{OnlineServer, ServerEntry, ServerPage};
    let server = ServerEntry { addr: "203.0.113.5:27040".parse().expect("an address"), cert: Some([0x3F; 32]) };
    let at = shot_ms();
    let list = || {
        let mut l = screens::McList::new(screens::McOp::Load, vec!["ANN".into(), "BOB".into(), "CY".into()], lit_dialog_opened(at));
        l.heading = Some(ob_menus::frontend::online_text::get("server.choose_profile").into());
        l.selected = 1;
        l
    };
    let (page, selected) = match cx.screen {
        "online_server_connecting" => (ServerPage::Connecting, 0),
        "online_server_key_changed" => (ServerPage::KeyChanged { pinned: [0x3F; 32], seen: [0xC4; 32] }, 1),
        "online_server_profile" => (ServerPage::Choose(list()), 0),
        "online_server_load_ask" => (ServerPage::LoadAsk("BOB".into(), list()), 1),
        _ => (ServerPage::Said(ob_menus::frontend::online_text::get("server.key_unusable").into()), 0),
    };
    let mut s = OnlineServer::showing(server, page, lit_dialog_opened(at));
    s.selected = selected;
    let _ = game;
    Ok(Mode::Menu(Menu::OnlineServer(Box::new(s))))
}

/// The dialog state a `lan_online_*` shot draws at `at` ms: opened by `lit_dialog_opened`, so the selected button's
/// label is lit in the frame.
pub(crate) fn lan_online_shot(screen: &str, at: f32) -> crate::menus::lan_online::LanOnline {
    use crate::menus::lan_online::{LanOnline, LanPage};
    let mut l = match screen {
        "lan_online_choose" => LanOnline::new(0.0, LanPage::Choose),
        "lan_online_notice" => {
            let mut l = LanOnline::new(0.0, LanPage::Notice);
            l.pending = Some(ob_net::session::Room::Host);
            l
        }
        // A session of this game's own is held: Leave Game, no notice (#754).
        "lan_online_in_game" => LanOnline::new(0.0, LanPage::InGame),
        "lan_online_busy" => {
            let mut l = LanOnline::new(0.0, LanPage::InGame);
            l.notice = Some("A game started from the launcher is hosting a game. Leave it first.".into());
            l
        }
        _ => {
            let mut l = LanOnline::new(0.0, LanPage::Code);
            l.field.paste("K7Q2-9XMB-RT47-AB");
            if screen == "lan_online_code_keys" {
                l.field.toggle_keys();
            }
            l
        }
    };
    l.opened = lit_dialog_opened(at);
    l
}

/// The Servers screen (#766) with made-up servers (no socket opens): the empty list (`servers_empty`), six servers
/// after a Refresh (answered, other version, no answer, not asked) with one selected (`servers_list`), the address box
/// (`servers_add`, with the on-screen keys `servers_add_keys`), its refusal of a name (`servers_add_refused`) and Remove's
/// question (`servers_remove`).
pub(super) fn servers(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use crate::menus::lan_online::{LanOnline, LanPage};
    use ob_menus::frontend::screens::{Mark, ServerRow, Servers, ServersFocus};
    use ob_menus::frontend::text_entry::{TextField, TextRules};
    let at = shot_ms();
    let mut s = Servers::new(0.0, Vec::new());
    s.panel.focus_since = lit_dialog_opened(at);
    if cx.screen != "servers_empty" && cx.screen != "servers_add" && cx.screen != "servers_add_keys" && cx.screen != "servers_add_refused" {
        let row = |a: &str, name: Option<&str>, players: Option<(u16, u16)>, ping: Option<u32>, mark: Mark| ServerRow {
            addr: a.into(),
            shown: ob_net::display_server_addr(a),
            name: name.map(Into::into),
            players,
            ping_ms: ping,
            mark,
            cert: None,
        };
        s.set_rows(vec![
            row("203.0.113.5:27040", Some("Bayview Nights"), Some((12, 64)), Some(23), Mark::Fits),
            row("198.51.100.7:27040", Some("Old Town Club"), Some((3, 16)), Some(88), Mark::Other("it speaks an older version".into())),
            row("[2001:db8::10]:27040", None, None, None, Mark::NoAnswer("No answer".into())),
            row("192.0.2.44:27041", None, None, None, Mark::Unknown),
        ]);
        s.panel.focus = ServersFocus::List;
        s.panel.selected = 1;
    }
    let mode = Mode::Menu(Menu::Servers(Box::new(s.clone())));
    Ok(match cx.screen {
        "servers_add" | "servers_add_keys" | "servers_add_refused" => {
            game.mode = mode;
            let mut o = LanOnline::new(lit_dialog_opened(at), LanPage::Address);
            o.field = TextField::new(TextRules::ADDRESS);
            o.field.paste(if cx.screen == "servers_add_refused" { "play.example:27040" } else { "203.0.113.9:27040" });
            if cx.screen == "servers_add_keys" {
                o.field.toggle_keys();
            }
            o.servers = Some(Box::new(s));
            game.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
            if cx.screen == "servers_add_refused" {
                let _ = game.menu_key(Key::Accept);
                if let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode {
                    d.opened = lit_dialog_opened(at);
                }
            }
            take_mode(game)
        }
        "servers_remove" => {
            let mut o = LanOnline::new(lit_dialog_opened(at), LanPage::Remove);
            o.servers = Some(Box::new(s));
            Mode::Menu(Menu::LanOnline(Box::new(o)))
        }
        _ => mode,
    })
}

/// The Server Lobby (#773) with made-up lobbies and players (no socket opens): connecting (`server_lobby_connecting`),
/// entered with nothing in it (`server_lobby_empty`), twenty lobbies with the selection low in the list
/// (`server_lobby_list`), the players page (`server_lobby_players`) and an empty one (`server_lobby_players_empty`), and
/// a server that could not be entered (`server_lobby_failed`).
pub(super) fn server_lobby(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use ob_menus::frontend::screens::{Dialog, HubGame, HubPlayer, HubState, HubWhere, LobbyMode, LobbyPage, PanelFocus, ServerLobby};
    let at = shot_ms();
    let mut s = ServerLobby::new(0.0);
    s.panel.focus_since = lit_dialog_opened(at);
    let screen = cx.screen;
    if screen != "server_lobby_connecting" {
        s.state = HubState::In;
        s.ping_ms = Some(23);
    }
    if screen == "server_lobby_failed" {
        s.state = HubState::Failed(ob_menus::frontend::online_text::fill("internet.unreachable", &[("why", "no answer")]));
    }
    let modes = [LobbyMode::Circuit, LobbyMode::Sprint, LobbyMode::Drag, LobbyMode::Drift, LobbyMode::StreetX];
    let tracks = ["Resort Loop", "Bayview Run", "Beacon Hill", "City Center", "Airport Strip"];
    let chat = screen.starts_with("server_lobby_chat");
    let dialogs = ["server_lobby_invite_dialog", "server_lobby_invite_ask", "server_lobby_invite_gone", "server_lobby_friend_gone", "server_lobby_friend_full", "server_lobby_friend_locked", "server_lobby_report"];
    if chat || dialogs.contains(&screen) || screen == "server_lobby_invited" {
        // The lobby page with a few players and lobbies, the chat box (#774) on.
        s.games = (0..3)
            .map(|i| HubGame {
                id: 100 + i as u32,
                name: format!("Night {}", i + 1),
                mode: modes[i % 5],
                racers: 1 + (i % 4) as u8,
                max_players: 4,
                course: tracks[i % 5].into(),
                locked: i == 1,
                racing: false,
            })
            .collect();
        s.players = (0..5)
            .map(|i| HubPlayer {
                id: i,
                name: ["Rook", "Juno", "Vex", "Mako", "Sable"][i as usize].into(),
                at: if i % 2 == 0 { HubWhere::InHub } else { HubWhere::InGame(Some("Night 2".into())) },
                game: (i % 2 == 1).then_some(101),
                invited_me: screen == "server_lobby_invited" && i == 1,
                muted: screen == "server_lobby_invited" && i == 4,
            })
            .collect();
        s.changed();
    }
    if screen == "server_lobby_invited" {
        s.set_page(LobbyPage::Players, 0.0);
        s.panel.focus_since = lit_dialog_opened(at);
        s.panel.focus = PanelFocus::List;
        s.panel.selected = 1;
    }
    if chat {
        use ob_menus::frontend::screens::ChatKind::*;
        game.online_play.chat.shot = true;
        let c = &mut game.online_play.chat.chat;
        c.push(Say, "Rook", "who is up for a sprint round Bayview?");
        c.push(Mine, "You", "me, give me a minute");
        c.push(Say, "Juno", "join Night 2, it is open");
        if screen == "server_lobby_chat_long" {
            c.push(Say, "Nightrider", "this is a very long line to see how the lobby chat wraps it onto the next rows of the box without running over the edge");
            c.push(Say, "Eddie", &"W".repeat(70));
            c.push(Note, "", "Sable is hidden");
            c.scroll_by(true, 2);
        }
        if screen == "server_lobby_chat_typing" {
            c.focused = true;
            "see you on the grid".chars().for_each(|ch| {
                c.field.type_char(ch);
            });
        }
        if screen == "server_lobby_chat_keys" {
            c.focused = true;
            "gl hf".chars().for_each(|ch| {
                c.field.type_char(ch);
            });
            c.toggle_keys();
        }
    }
    if dialogs.contains(&screen) {
        let hub = s.clone();
        let words = match screen {
            "server_lobby_invite_dialog" => ob_menus::frontend::online_text::fill("invite.received", &[("name", "Juno"), ("game", "Night 2")]),
            "server_lobby_invite_ask" => ob_menus::frontend::online_text::fill("invite.ask", &[("name", "Vex")]),
            "server_lobby_invite_gone" => ob_menus::frontend::online_text::get("invite.gone").to_string(),
            "server_lobby_friend_gone" => ob_menus::frontend::online_text::fill("friend.gone", &[("name", "Juno")]),
            "server_lobby_friend_full" => ob_menus::frontend::online_text::fill("friend.full", &[("name", "Juno")]),
            // #761: the Report question over the players page, Cancel focused.
            "server_lobby_report" => crate::online_report::report_words("Vex"),
            _ => ob_menus::frontend::online_text::fill("friend.locked", &[("name", "Juno")]),
        };
        let back = Mode::Menu(Menu::ServerLobby(Box::new(hub.clone())));
        let tx = ob_menus::frontend::online_text::get;
        let ok = game.label(0x0639, "OK");
        let buttons: Vec<&str> = match screen {
            "server_lobby_invite_dialog" => vec![tx("invite.accept"), tx("invite.decline")],
            "server_lobby_invite_ask" => vec![tx("invite.make"), tx("invite.cancel")],
            "server_lobby_report" => vec![tx("report.send"), tx("report.cancel")],
            _ => vec![ok.as_str()],
        };
        let d = Dialog::new(screens::dialog_package(&game.game_data.assets, &words), &words, &buttons, lit_dialog_opened(at));
        let outcomes = if buttons.len() == 2 { vec![back, Mode::Menu(Menu::ServerLobby(Box::new(hub)))] } else { vec![back] };
        let m = crate::menus::dialogs::dialog_over(Mode::Menu(Menu::Dialog(d, outcomes)), false, None);
        return Ok(if matches!(screen, "server_lobby_invite_dialog" | "server_lobby_report") { crate::menus::dialogs::focus_no(m) } else { m });
    }
    if matches!(screen, "server_lobby_list" | "server_lobby_players") {
        s.games = (0..20)
            .map(|i| HubGame {
                id: 100 + i as u32,
                name: format!("Night {}", i + 1),
                mode: modes[i % 5],
                racers: 1 + (i % 4) as u8,
                max_players: 4,
                course: tracks[i % 5].into(),
                locked: i % 4 == 1,
                racing: i % 7 == 3,
            })
            .collect();
        s.players = (0..7)
            .map(|i| HubPlayer {
                id: i,
                name: ["Rook", "Juno", "Vex", "Mako", "Sable", "Dax", "Echo"][i as usize].into(),
                at: match i % 4 {
                    0 => HubWhere::InHub,
                    1 => HubWhere::InGame(Some("Night 2".into())),
                    2 => HubWhere::Racing(Some("Night 4".into())),
                    _ => HubWhere::FreeRoam(1 + (i / 4) as u16),
                },
                game: None,
                invited_me: false,
                muted: false,
            })
            .collect();
        s.changed();
    }
    if screen == "server_lobby_list" {
        s.panel.focus = PanelFocus::List;
        s.panel.selected = 17;
        s.changed();
    }
    if matches!(screen, "server_lobby_players" | "server_lobby_players_empty") {
        s.set_page(LobbyPage::Players, 0.0);
        s.panel.focus_since = lit_dialog_opened(at);
        if screen == "server_lobby_players" {
            s.panel.focus = PanelFocus::List;
            s.panel.selected = 2;
        }
    }
    Ok(Mode::Menu(Menu::ServerLobby(Box::new(s))))
}

/// The LAN tab's lobby (online play on, #747): searching (`lan_lobby`), nothing found (`lan_lobby_empty`), a list with
/// an open, a racing and a code game and a row selected (`lan_lobby_list`), the join code box for a picked game over it
/// (`lan_lobby_join`), the Join code box (`lan_lobby_code`) and Join Game as Quick match, nothing chosen (`lan_lobby_quick`, #777). The games are made up: no socket opens.
pub(super) fn lan_lobby(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let at = shot_ms();
    let lobby = lan_lobby_shot(game, cx.screen, at);
    Ok(match cx.screen {
        // The status dialog over the lobby while a server game is being made (#764).
        "lan_lobby_connecting" => {
            use crate::menus::lan_online::{LanOnline, LanPage};
            let mut l = LanOnline::new(lit_dialog_opened(at), LanPage::Server);
            l.lobby = Some(Box::new(lobby));
            Mode::Menu(Menu::LanOnline(Box::new(l)))
        }
        "lan_lobby_join" | "lan_lobby_code" => {
            use crate::menus::lan_online::{LanOnline, LanPage};
            let mut l = LanOnline::new(lit_dialog_opened(at), LanPage::Code);
            if cx.screen == "lan_lobby_join" {
                let row = &lobby.rows[lobby.panel.selected];
                l.target = row.addr.map(|a| (a, row.name.clone()));
            }
            l.field.paste("K7Q2-9XMB-RT47");
            l.lobby = Some(Box::new(lobby));
            Mode::Menu(Menu::LanOnline(Box::new(l)))
        }
        _ => Mode::Menu(Menu::LanLobby(Box::new(lobby))),
    })
}

/// Create Game (#748), each screen as the player reaches it from the lobby: the name box (`lan_create_name`; with the
/// on-screen keys up, `lan_create_name_keys`), Race Mode Select (`lan_create_mode`), Track Select on a Sprint
/// (`lan_create_track`), Race Mode Options of a Circuit with Access "Join Code" and six players (`lan_create_options`)
/// and the dialog refusing a race the game cannot run (`lan_create_refused`). No socket opens.
pub(super) fn lan_create(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use ob_menus::frontend::screens::qr_options::LobbyRows;
    let at = shot_ms();
    let lobby = Box::new(lan_lobby_shot(game, "lan_lobby_empty", at));
    // The name as the player would have it: the online name, then typed over.
    game.online_play.notice_seen = true;
    game.lan_create_name(lobby, 0.0);
    if let Some(c) = game.online_play.create.as_mut() {
        c.name = "Bayview Night".into();
    }
    if let Mode::Menu(Menu::LanOnline(l)) = &mut game.mode {
        l.field.text = "Bayview Night".into();
        if cx.screen == "lan_create_name_keys" {
            l.field.toggle_keys();
        }
    }
    match cx.screen {
        "lan_create_name" | "lan_create_name_keys" => return Ok(take_mode(game)),
        _ => {}
    }
    game.online_play.picking = true;
    if cx.screen == "lan_create_mode" {
        return Ok(game.icon_menu(MenuKind::QrMode));
    }
    if matches!(cx.screen, "lan_create_track" | "lan_create_track_drag") {
        let mode = if cx.screen == "lan_create_track_drag" { screens::QrMode::Drag } else { screens::QrMode::Sprint };
        let mut qr = game.quick_track_select(mode, 0.0).context("no track for the mode")?;
        qr.title = Some(game.label(crate::menus::lan_create::TRACK_SELECT, "Track Select"));
        return Ok(Mode::Menu(Menu::QuickRace(qr)));
    }
    if cx.screen == "lan_create_options_drag" {
        // Race Mode Options of a Drag: no Laps row, Access and Maximum Players as for every lobby game.
        let t = game.quick_track_select(screens::QrMode::Drag, 0.0).context("no drag track")?.tracks[0].number;
        game.settings.qr[ob_menus::frontend::quick_race::race_type(screens::QrMode::Drag)].track = t;
        let mut options = game.lan_create_options(screens::QrMode::Drag, 0.0);
        if let Mode::Menu(Menu::QrOptions(o)) = &mut options {
            o.opened = lit_dialog_opened(at);
            o.moved = o.opened;
        }
        return Ok(options);
    }
    let mut qr = game.quick_track_select(screens::QrMode::Circuit, 0.0).context("no circuit track")?;
    qr.title = Some(game.label(crate::menus::lan_create::TRACK_SELECT, "Track Select"));
    game.quick.tracks = Some(qr);
    if let Some(c) = game.online_play.create.as_mut() {
        c.rows = LobbyRows { by_code: true, max_players: 6, ..Default::default() };
    }
    if cx.screen == "lan_create_options_server" {
        // A lobby server is set up: Race Mode Options has the "Play On" row, set to Server (#764). No socket opens.
        let code = ob_net::JoinCode::new("203.0.113.7:27020".parse()?, [7; ob_net::FINGERPRINT_LEN]).to_text();
        use ob_net::session::env;
        game.online_play.settings = ob_net::session::Settings::from_vars(|k| match k {
            env::ON => Some("1".into()),
            env::NAME => Some("Host".into()),
            env::LOBBY_SERVER => Some(code.clone()),
            _ => None,
        });
        if let Some(c) = game.online_play.create.as_mut() {
            c.rows.on_server = true;
        }
    }
    let mut options = game.lan_create_options(screens::QrMode::Circuit, 0.0);
    if matches!(cx.screen, "lan_create_options" | "lan_create_options_server") {
        // The selected row's highlight pulses as a dialog's button does: lit 400 ms after the focus came.
        if let Mode::Menu(Menu::QrOptions(o)) = &mut options {
            o.opened = lit_dialog_opened(at);
            o.moved = o.opened;
        }
        return Ok(options);
    }
    // A Circuit on a track this game does not have (as a record from another game's data would name).
    let ty = ob_menus::frontend::quick_race::race_type(screens::QrMode::Circuit);
    game.settings.qr[ty].track = 9999;
    let Mode::Menu(Menu::QrOptions(o)) = options else { anyhow::bail!("no options screen") };
    game.lan_create_finish(screens::QrMode::Circuit, o);
    if let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode {
        d.opened = lit_dialog_opened(at);
    }
    Ok(take_mode(game))
}

/// The Game Room (#749) with a made-up room (no socket opens): the host's view with a guest not ready, Start Race
/// greyed and the host's own row focused as frame 11 (`lan_room_host`); the same once the guest is ready, Start Race
/// focused (`lan_room_host_ready`); a guest's view, its own row focused (`lan_room_guest`); a ready guest, Cancel Ready
/// focused as frame 13 (`lan_room_guest_ready`); eight players, scrolled to the last (`lan_room_full`); the host's leave
/// question (`lan_room_leave`); the car select opened from the room (`lan_room_car`). #750: the host's options on the
/// guest's row, Kick Player focused (`lan_room_host_options`), on its own row (`lan_room_own_options`), a guest's
/// options on the host's row with the host muted (`lan_room_guest_options`), the Start's countdown running
/// (`lan_room_countdown`), and a kicked game's dialog over the lobby (`lan_room_kicked`).
pub(super) fn lan_room(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use ob_menus::frontend::screens::{GameRoom, RoomFocus};
    use ob_net_proto::{Access, Lobby, LobbySetup, LobbyState, PlayerInfo, Profile, RaceMode, RaceSetup, RoomState};
    let at = shot_ms();
    let lobby = Box::new(lan_lobby_shot(game, "lan_lobby_list", at));
    let car = |name: &str| game.game_data.car_types.iter().position(|t| t.name == name).unwrap_or(0) as u16;
    let names = ["Host", "Guest", "Nightrider", "Kenji", "Rachel", "Caleb", "Samantha", "Eddie"];
    let cars = ["RX8", "350Z", "SKYLINE", "LANCEREVO8", "IMPREZAWRX", "CIVIC", "ECLIPSE", "G35"];
    let full = cx.screen == "lan_room_full";
    let n = if full { 8 } else { 2 };
    let guest_ready = matches!(cx.screen, "lan_room_host_ready" | "lan_room_guest_ready" | "lan_room_countdown");
    let players = (0..n)
        .map(|i| PlayerInfo {
            id: 10 + i as u32,
            profile: Profile { name: names[i].into(), car: car(cars[i]), color: 0 },
            slot: i as u8,
            activity: Default::default(),
            state: if i > 0 && (guest_ready || full) { LobbyState::Ready } else { LobbyState::NotReady },
        })
        .collect();
    let track = {
        #[allow(clippy::disallowed_methods, reason = "sorted right after")]
        let mut t: Vec<u16> = game.game_data.career.tracks.keys().copied().filter(|&t| game.game_data.career.tracks[&t].reversible).collect();
        t.sort_unstable();
        t.first().copied().unwrap_or(0)
    };
    let setup = LobbySetup {
        name: "Bayview Night".into(),
        race: if cx.screen == "lan_room_host_drift" {
            // The lowest-numbered drift track: the tracks sit in a HashMap, whose order changes from run to run.
            #[allow(clippy::disallowed_methods, reason = "min over every match: order-free")]
            let drift = game.game_data.career.tracks.values().filter(|t| !t.hidden && t.runs_race_type(3));
            let t = drift.map(|t| t.number).min().unwrap_or(track);
            RaceSetup { mode: RaceMode::Drift, track: u32::from(t), laps: 1, options: 0 }
        } else {
            RaceSetup { mode: RaceMode::Circuit, track: u32::from(track), laps: 3, options: 0 }
        },
        max_players: if full { 8 } else { 4 },
        access: Access::Open,
    };
    let room = RoomState { room: "lan".into(), host: 10, players, race: Default::default(), lobby: Some(Lobby { setup, countdown: None }) };
    let guest = cx.screen.starts_with("lan_room_guest") || cx.screen == "lan_room_car";
    if cx.screen == "lan_room_countdown" {
        // Four seconds left of the room's countdown (the game follows it on its ticks).
        let c = crate::online_lobby::LobbyCountdown { number: 1, release_us: 0, ticks_left: 240, released: false };
        game.online_play.lobby_countdown = Some(c);
    }
    game.online_play.room_shot = Some((room, if guest { 11 } else { 10 }));
    // #761: a server that takes reports (the guest's options end with Report Player).
    game.online_play.report_shot = matches!(cx.screen, "lan_room_report_options" | "lan_room_report");
    if cx.screen == "lan_room_code" {
        // A game made on a lobby server shows the code the server made (#764).
        game.online_play.room_shot_code = Some("7K2QM-X94DF".into());
    }
    let mut r = GameRoom::new(lobby, 0.0);
    r.focus_since = lit_dialog_opened(at);
    r.focus = match cx.screen {
        "lan_room_host" => RoomFocus::Row(0),
        "lan_room_guest" => RoomFocus::Row(1),
        "lan_room_full" => RoomFocus::Row(7),
        "lan_room_host_options" | "lan_room_report_options" | "lan_room_report" => RoomFocus::Row(1),
        "lan_room_own_options" | "lan_room_guest_options" => RoomFocus::Row(0),
        _ => RoomFocus::Button,
    };
    if full {
        r.top = 2;
    }
    game.mode = Mode::Menu(Menu::LanRoom(Box::new(r)));
    if cx.screen.starts_with("lan_room_chat") {
        lan_room_chat_shot(game, cx.screen);
    }
    match cx.screen {
        "lan_room_leave" => {
            // The room's frame is up first, so the garage's scene stays under the question (as in play).
            game.garage_update();
            game.menu_key(Key::Back)?;
            if let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode {
                d.opened = lit_dialog_opened(at);
            }
        }
        "lan_room_car" => {
            if let Mode::Menu(Menu::LanRoom(r)) = &mut game.mode {
                r.focus = RoomFocus::Row(1);
            }
            game.menu_key(Key::Accept)?;
        }
        "lan_room_host_options" | "lan_room_own_options" | "lan_room_guest_options" => {
            if cx.screen == "lan_room_guest_options" {
                // The shot has no session: the guest's mute is set on the room's options as the view would show it.
                game.menu_key(Key::Accept)?;
                if let Mode::Menu(Menu::LanRoom(r)) = &mut game.mode
                    && let Some(o) = r.options.as_mut()
                {
                    o.items = vec![ob_menus::frontend::screens::RoomOption::Mute(true)];
                }
            } else {
                game.menu_key(Key::Accept)?;
            }
            if let Mode::Menu(Menu::LanRoom(r)) = &mut game.mode
                && let Some(o) = r.options.as_mut()
            {
                o.since = lit_dialog_opened(at);
            }
        }
        "lan_room_report_options" | "lan_room_report" => {
            // The host's options on the guest's row, Report Player focused; then (`lan_room_report`) its question.
            game.menu_key(Key::Accept)?;
            game.menu_key(Key::Up)?;
            if cx.screen == "lan_room_report" {
                let Mode::Menu(Menu::LanRoom(r)) = &game.mode else { anyhow::bail!("the room") };
                let back = Mode::Menu(Menu::LanRoom(r.clone()));
                game.online_report_ask(11, "Guest", crate::online_report::ReportVia::Session, back);
                if let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode {
                    d.opened = lit_dialog_opened(at);
                }
            } else if let Mode::Menu(Menu::LanRoom(r)) = &mut game.mode
                && let Some(o) = r.options.as_mut()
            {
                anyhow::ensure!(o.items.last() == Some(&ob_menus::frontend::screens::RoomOption::Report), "Report is listed");
                o.since = lit_dialog_opened(at);
            }
        }
        "lan_room_kicked" => {
            // The lobby the room returns to, with the dialog over it (no search is started for the shot).
            let back = Mode::Menu(Menu::LanLobby(Box::new(lan_lobby_shot(game, "lan_lobby_list", at))));
            game.mode = game.lan_room_kicked_dialog(back);
            if let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode {
                d.opened = lit_dialog_opened(at);
            }
        }
        _ => {}
    }
    Ok(take_mode(game))
}

/// The Game Room's chat box (#757) filled for a shot: a short talk with a join and a mute note (`lan_room_chat`), a long
/// one with wrapped lines, the history scrolled and text that holds control characters and `^` (`lan_room_chat_long`), a
/// line being typed (`lan_room_chat_typing`), the on-screen keys up (`lan_room_chat_keys`), a guest's view
/// (`lan_room_chat_guest`).
fn lan_room_chat_shot(game: &mut Game, screen: &str) {
    use ob_menus::frontend::screens::ChatKind::*;
    game.online_play.chat.shot = true;
    let c = &mut game.online_play.chat.chat;
    c.push(Join, "", "Kenji joined");
    c.push(Say, "Kenji", "anyone up for a sprint round Bayview?");
    c.push(Mine, "Host", "yes, pick your car and press Ready");
    c.push(Say, "Guest", "ready in a moment");
    if screen == "lan_room_chat_long" {
        c.push(Say, "Nightrider", "this is a very long line to see how the chat wraps it onto the next rows of the box without running over the edge of the panel at all");
        c.push(Say, "Eddie", &"W".repeat(70));
        c.push(Say, "Rachel", "hi^there\u{1b}[31m control characters and the caret never reach the screen\u{7}");
        c.push(Note, "", "Samantha is muted");
        c.push(Leave, "", "Caleb left");
        c.scroll_by(true, 2);
    }
    if screen == "lan_room_chat_typing" {
        c.focused = true;
        "see you on the grid".chars().for_each(|ch| {
            c.field.type_char(ch);
        });
    }
    if screen == "lan_room_chat_keys" {
        c.focused = true;
        "gl hf".chars().for_each(|ch| {
            c.field.type_char(ch);
        });
        c.toggle_keys();
    }
    if screen == "lan_room_chat_guest" {
        game.online_play.chat.hidden.insert(12);
    }
}

/// The screen a shot's set-up left up (the shot puts it back as its mode).
fn take_mode(game: &mut Game) -> Mode {
    let placeholder = game.icon_menu(MenuKind::Main);
    std::mem::replace(&mut game.mode, placeholder)
}

/// The lobby a `lan_lobby_*` shot draws at `at` ms (the focused button's pulse started 400 ms before).
pub(crate) fn lan_lobby_shot(game: &Game, screen: &str, at: f32) -> screens::LanLobby {
    use ob_net::discovery::{FoundGame, LanGame, LanPhase};
    use ob_net_proto::{Access, RaceMode};
    let mut l = screens::LanLobby::new(0.0);
    l.panel.focus_since = lit_dialog_opened(at);
    if screen == "lan_lobby" {
        return l;
    }
    // The empty list with a refusal's words over it (#754): what a joiner reads after a full room or a wrong code.
    if screen == "lan_lobby_refused" {
        l.found(Vec::new());
        l.notice = Some("The room is full (2 players at most).".into());
        return l;
    }
    let tracks: Vec<u32> = {
        #[allow(clippy::disallowed_methods, reason = "sorted right after")]
        let mut t: Vec<u16> = game.game_data.career.tracks.keys().copied().collect();
        t.sort_unstable();
        t.into_iter().map(u32::from).collect()
    };
    let track = |i: usize| tracks.get(i * 7 % tracks.len().max(1)).copied().unwrap_or(0);
    let game_at = |i: u8, name: &str, mode, racers, phase, access| FoundGame {
        addr: std::net::SocketAddr::from(([192, 168, 1, 20 + i], 27020)),
        game: LanGame { name: name.into(), mode, track: track(usize::from(i)), racers, max_players: 4, phase, access },
        answer_ms: Some(1 + u32::from(i)),
    };
    let found = if screen == "lan_lobby_empty" {
        Vec::new()
    } else {
        vec![
            game_at(0, "Bayview Night", RaceMode::Circuit, 1, LanPhase::Waiting, Access::Open),
            game_at(1, "Drift Kings", RaceMode::Drift, 3, LanPhase::Racing, Access::Open),
            game_at(2, "Friends only", RaceMode::Sprint, 2, LanPhase::Waiting, Access::Code),
            game_at(3, "Street X", RaceMode::StreetX, 4, LanPhase::Countdown, Access::Open),
        ]
    };
    l.found(game.lan_lobby_rows(&found));
    if screen == "lan_lobby_quick" {
        // Join Game with no game chosen yet: the button reads Quick match (#777).
        l.panel.focus = screens::LobbyFocus::Button(1);
    } else if screen != "lan_lobby_empty" {
        l.panel.focus = screens::LobbyFocus::List;
        l.panel.visited = true;
        l.panel.selected = 2.min(l.rows.len().saturating_sub(1));
    }
    l
}

/// The shot's front-end time, ms (NFSU2_SHOT_MS, default 5000).
fn shot_ms() -> f32 {
    std::env::var("NFSU2_SHOT_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(5000.0)
}

/// When a dialog shot at `at` ms opens its dialog. The selected button's label runs the dialog's HIGHLIGHT script
/// (GenericDialog_* labels, 0x249DB7B7: 1200 package ms, looping): its alpha goes 0 → 255 by 440, holds to 760 and
/// fades back to 0 at 1200, once a second of real time. The original does the same (observed under Wine on the
/// Quick Race Transmission question: "Auto" is gone at the trough). Opened at 0, the default 5000 ms is 6000 package
/// ms = 5 × 1200, exactly the trough, and the label is not drawn; opened 400 ms before the frame (480 package ms) it
/// is fully lit whatever NFSU2_SHOT_MS is.
pub(crate) fn lit_dialog_opened(at: f32) -> f32 {
    (at - 400.0).max(0.0)
}

pub(super) fn controls(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::Controls(screens::ControlsScreen::new(0.0))))
}

/// The first row's primary cell awaiting a key (Wine menus113 o6).
pub(super) fn controls_capture(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::Controls(screens::ControlsScreen { capturing: true, ..screens::ControlsScreen::new(0.0) })))
}

/// A controller's page (with `NFSU2_PAD_SCRIPT` attaching one) and the
/// header selected.
pub(super) fn controls_pad(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::Controls(screens::ControlsScreen { device: 1, ..screens::ControlsScreen::new(0.0) })))
}

pub(super) fn controls_header(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::Controls(screens::ControlsScreen { header: true, ..screens::ControlsScreen::new(0.0) })))
}

pub(super) fn jukebox(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::Jukebox(screens::Jukebox::new(0.0))))
}

/// PC_Loading as a track load opens it (`loading`: the controls
/// list at the start; `loading_late`: 2 s on, "LOADING" and dots).
/// The boot variant: the game start's PC_Loading as `run` puts it up (over the
/// boot's first screen), 2 s after it opened ("LOADING" and its
/// dots), drawn with the same quads `present_loading` draws.
pub(super) fn boot_loading(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let &ShotCtx { env, .. } = cx;
    let at: f32 = env.ms.unwrap_or(5000.0);
    game.loads.loading = Some(BootLoading::new(at - 2000.0).loading);
    Ok(game.boot_screen(BootStep::Blank))
}

pub(super) fn loading(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let &ShotCtx { screen, env, .. } = cx;
    let at: f32 = env.ms.unwrap_or(5000.0);
    let opened = if screen == "loading" { at } else { at - 2000.0 };
    game.loads.loading = Some(screens::Loading { package: screens::Loading::PC, opened });
    Ok(game.icon_menu(MenuKind::Main))
}

pub(super) fn credits(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::Credits(screens::Credits::load(&game.game_data.root, 0.0))))
}

/// The boot screens: `boot_<step>` a movie some seconds in, `splash`
/// with its prompt up.
pub(super) fn boot_ealogo(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let &ShotCtx { screen, .. } = cx;
    let (step, at) = match screen {
        "boot_ealogo" => (BootStep::EaLogo, 3.0),
        "boot_thx" => (BootStep::Thx, 2.0),
        "boot_psa" => (BootStep::Psa, 12.0),
        _ => (BootStep::Intro, 30.0),
    };
    // BOOT_AT=<s>: another moment of the movie.
    let at = std::env::var("BOOT_AT").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(at);
    let mut mode = game.boot_screen(step);
    if let Mode::Menu(Menu::Movie(m)) = &mut mode
        && let Some(p) = m.player.as_mut()
    {
        // A pack's AV1 movie waits for its decoder, so the picture is the one due at that moment.
        p.set_lockstep(true);
        p.advance(at);
    }
    Ok(mode)
}

pub(super) fn splash(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    let now = game.now();
    let mut s = screens::Splash::new(now, game.real_now(), false);
    s.ready = Some(now);
    s.age(3000.0);
    s.opened -= 5000.0;
    Ok(Mode::Menu(Menu::Splash(s)))
}

/// The career intro 83.5 s in (frame 2087, twelve after a key frame).
pub(super) fn movie(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    let mut m = MovieScreen::new(&game.game_data.root, 6, &["scene01"]);
    if let Some(p) = m.player.as_mut() {
        p.advance(83.5);
    }
    Ok(Mode::Menu(Menu::Movie(m)))
}

/// MC_Main for Start New Career: `mcmain` the first Yes/No,
/// `mcmain_name` the editor, `mcmain_confirm` the save question.
pub(super) fn mcmain(_game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let &ShotCtx { screen, .. } = cx;
    let mut m = McMain::new(screen == "mcmain_replace", 0.0);
    if screen == "mcmain_name" || screen == "mcmain_confirm" {
        m.key(Key::Left, 0.0);
        m.key(Key::Accept, 0.0);
    }
    if screen == "mcmain_confirm" {
        m.key(Key::Accept, 0.0);
        m.key(Key::Accept, 0.0);
    }
    Ok(Mode::Menu(Menu::McMain(m)))
}

pub(super) fn quit(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.act(Action::MainMenu, MenuKind::Crib)?;
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

pub(super) fn mc_main(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::McMain(McMain::new(false, 0.0))))
}

/// 'Q' on UI_Main: "Are you sure you want to quit?" (0x558B80).
pub(super) fn quitgame(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.mode = game.icon_menu(MenuKind::Main);
    game.garage_request();
    game.key(winit::keyboard::KeyCode::KeyQ, &mut || {})?;
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

/// The boot's create question over MC_Background (no profile yet).
pub(super) fn mc_boot(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.fe.boot_profiles = Some(ob_menus::frontend::profiles::Boot::None);
    Ok(game.boot_profile_step())
}

pub(super) fn mc_list(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::McList(McList::new(McOp::Load, vec!["CLONE".into(), "NAME".into()], 0.0))))
}

/// The Profile Manager's Load: MC_List over the dimmed Profile
/// Manager (0x4A3100 mode 0xC11; Wine menus13 profile_load_list).
pub(super) fn profile_load(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.mode = game.icon_menu(MenuKind::Profile);
    game.act(Action::ProfileLoad, MenuKind::Profile)?;
    anyhow::ensure!(game.fe.mc_under.is_some(), "the Profile Manager under the list");
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

pub(super) fn mc_save(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(game.mc_save_question("NAME", MenuKind::Profile))
}

pub(super) fn mc_done(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(game.mc_tell(&game.mc_text(ob_menus::frontend::profiles::mc_text::LOAD_DONE, ""), McAct::To(MenuKind::Main)))
}

pub(super) fn mc_name(_game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    let mut m = McMain::new(false, 0.0);
    m.key(Key::Left, 0.0);
    m.key(Key::Accept, 0.0);
    "Ray".chars().for_each(|c| m.char(c));
    Ok(Mode::Menu(Menu::McMain(m)))
}

/// The name editor with On-Screen Keys and Paste on and the keys up (`mc_name_keys_lower`: Shift pressed, the
/// focus on the second row).
pub(super) fn mc_name_keys(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    game.settings.enh.pad.text_entry = true;
    let Mode::Menu(Menu::McMain(mut m)) = mc_name(game, cx)? else { anyhow::bail!("MC_Main") };
    m.toggle_osk();
    if cx.screen == "mc_name_keys_lower" {
        m.key(Key::Down, 0.0);
        m.key(Key::Right, 0.0);
        m.osk.as_mut().context("the keys")?.upper = false;
    }
    Ok(Mode::Menu(Menu::McMain(m)))
}

/// Circuit's track list, as capture.py reaches it in the original.
pub(super) fn quickrace(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(Mode::Menu(Menu::QuickRace(game.quick_track_select(screens::QrMode::Circuit, 0.0).context("no circuit track")?)))
}

/// The Game Options on the first circuit, as capture.py reaches it.
pub(super) fn qropts(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.quick.tracks = game.quick_track_select(screens::QrMode::Circuit, 0.0);
    Ok(game.quick_options_screen(screens::QrMode::Circuit, 0.0))
}

/// The host's Online Race pick, first screen: the Quick Race mode strip cut to the modes that race online.
pub(super) fn online_pick_modes(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.online_play.picking = true;
    Ok(game.icon_menu(MenuKind::QrMode))
}

/// The host's Online Race pick, last screen: the laps (and the direction of a track that runs both ways) of a circuit.
pub(super) fn online_pick_options(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.online_play.picking = true;
    game.quick.tracks = game.quick_track_select(screens::QrMode::Circuit, 0.0);
    game.online_options_screen(screens::QrMode::Circuit, 0.0).context("no options for the circuit pick")
}

pub(super) fn qrcars(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    // Reached from the main menu (Wine): its car stood on the
    // platform first (the boot's swing, 0x8363F0 0 → 120), so the
    // car select's car of another type swings in once more
    // (120 → 240) and the floor's tiles stand as natively. The main
    // menu's car is asked a second before the shot's clock.
    // No profile (the original's fresh one has no car): the main
    // menu's D-Day 350Z.
    game.fe.help_name = game.profile.take().map(|p| p.name);
    let clock = game.pacing.clock;
    game.pacing.clock = Some(clock.unwrap_or_else(|| game.seconds() as f64) - 1.0);
    game.mode = game.icon_menu(MenuKind::Main);
    let _ = game.garage_request();
    game.pacing.clock = clock;
    game.quick.tracks = game.quick_track_select(screens::QrMode::Circuit, 0.0);
    let e = game.quick_event(screens::QrMode::Circuit);
    Ok(match game.quick_car_select(Some(e)) {
        Mode::Menu(Menu::CarLot(mut lot)) => {
            lot.opened = 0.0;
            // NFSU2_SHOT_QRCAR=240SX: that car type on the platform
            // as the list opens (no swing), for still comparisons
            // with the original's car select (docs/notes/graphics/car-look.md "Car paint, reflections and rims against the original").
            // A stock car type the no-profile list does not hold
            // (the original's profile had it unlocked, e.g. the finished-career save's
            // TIBURON) is put at the list's end.
            if let Ok(want) = std::env::var("NFSU2_SHOT_QRCAR") {
                if !lot.cars.iter().any(|c| c.name.eq_ignore_ascii_case(&want))
                    && let Some(t) = game.game_data.car_types.iter().find(|t| t.stock_car && t.name.eq_ignore_ascii_case(&want))
                {
                    lot.cars.push(CarChoice::new(&game.game_data.assets, &t.name, None));
                }
                lot.selected = lot
                    .cars
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(&want))
                    .with_context(|| format!("NFSU2_SHOT_QRCAR: no car {want}"))?;
            }
            Mode::Menu(Menu::CarLot(lot))
        }
        m => m,
    })
}

/// The car select on the SPONSOR CARS filter with every code typed
/// at the title (`NFSU2_CHEATS`, default all): the first sponsor car,
/// or NFSU2_SHOT_KEYS to step along.
pub(super) fn qrsponsor(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    if std::env::var("NFSU2_CHEATS").is_err() {
        type_cheats("all");
    }
    game.quick.tracks = game.quick_track_select(screens::QrMode::Circuit, 0.0);
    let e = game.quick_event(screens::QrMode::Circuit);
    game.fe.help_name = game.profile.take().map(|p| p.name);
    game.quick.filter = 8;
    Ok(match game.quick_car_select(Some(e)) {
        Mode::Menu(Menu::CarLot(mut lot)) => {
            lot.opened = 0.0;
            Mode::Menu(Menu::CarLot(lot))
        }
        m => m,
    })
}

/// Main-menu Customize's car select (UI_QRCarSelect in game mode 0x20).
pub(super) fn custcars(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.mode = game.icon_menu(MenuKind::Main);
    let _ = game.act(Action::Customize, MenuKind::Main);
    if let Mode::Menu(Menu::CarLot(lot)) = &mut game.mode {
        lot.opened = 0.0;
    }
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

pub(super) fn dialog(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    Ok(game.dialog("Welcome to Bayview.^Your Peugeot 206 is ready.", Mode::Explore))
}

/// Quick race's Transmission question over its car select (the
/// Ask for Transmission path, 0x4FC2E5).
pub(super) fn qrtrans(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    game.quick.tracks = game.quick_track_select(screens::QrMode::Circuit, 0.0);
    let e = game.quick_event(screens::QrMode::Circuit);
    game.fe.help_name = game.profile.take().map(|p| p.name);
    game.mode = game.quick_car_select(Some(e));
    if let Mode::Menu(Menu::CarLot(lot)) = &mut game.mode {
        lot.opened = 0.0;
    }
    // The garage up under the car select, then its Accept (the
    // real path: the question over the dimmed select, 0x4FC2E5).
    game.settings.players[0].ask_transmission = true;
    game.garage_request();
    game.menu_key(Key::Accept)?;
    anyhow::ensure!(matches!(game.mode, Mode::Menu(Menu::Dialog(..))), "the Transmission question");
    // The selected button's label blinks: see `lit_dialog_opened`.
    if let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode {
        d.opened = lit_dialog_opened(shot_ms());
    }
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

/// The car lot's swap question (0x1231C38F with two car names, no
/// package named at 0x4DFEC6): sized by 0x526C50.
pub(super) fn dialog_sized(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    // `dialog_sized`: the longest of these no-name questions.
    let q = [
        0xD76E_0B5A,
        0x22BC_94AF,
        0xF356_8B86,
        0xA232_3032,
        0x5D33_6F96,
        0xEC94_88BB,
        0xF0A6_E6B5,
        0x6347_7036,
        0x3000_3D27,
    ]
    .into_iter()
    .max_by_key(|&h| game.label(h, "").chars().count())
    .unwrap();
    let m = game.ask(q, Mode::Explore, Mode::Explore);
    if let Mode::Menu(Menu::Dialog(d, _)) = &m {
        println!("{} characters: {}", d.text.chars().count(), d.package);
    }
    Ok(m)
}

/// A game with verified play set up and a made-up server answer (no socket): the trials, a board and a verdict, to
/// look at the Time Trials screens (docs/playing/online.md).
fn trials_sample(game: &mut Game) {
    use ob_net_proto::verified::{BoardRow, CarClass, Mark, TrialInfo};
    use crate::trials::{Board, Listing, Trials, config::{Config, Server}};
    let mk = |track: u16, backward: bool, class: u8, daily: bool| TrialInfo {
        id: if daily { "daily-20261216".into() } else { format!("tt-{track}-{}.c{class}", if backward { 'b' } else { 'f' }) },
        route: ob_operator::trial_id(track, backward),
        track,
        backward,
        laps: 1,
        class,
        clock: None,
        settings: String::new(),
        opens: 0,
        closes: 0,
        daily,
    };
    let mut t = Trials::new(Config {
        servers: vec![Server { addr: "127.0.0.1:27030".parse().unwrap(), cert: None }],
        keys: std::env::temp_dir().join("ob-shot-keys"),
        name: "Ann".into(),
        key: None,
        patience: None,
    });
    t.listing = Some(Listing {
        trials: vec![mk(4014, false, 2, true), mk(4701, false, 3, false), mk(4701, true, 3, false), mk(4705, false, 2, false)],
        classes: vec![CarClass { class: 3, cars: vec!["240SX".into()] }],
    });
    t.picked = Some(1);
    let row = |place: u32, name: &str, ms: u64, mark: Mark, k: u8| BoardRow { place, name: name.into(), key: [k; 8], ms, mark, run: [k; 32] };
    t.board = Some(Board {
        trial: "tt-4701-f.c3".into(),
        rows: vec![
            row(1, "Bea", 47_912, Mark::Witnessed, 1),
            row(2, "Ann", 48_866, Mark::Verified, 7),
            row(3, "Cid", 51_204, Mark::Verified, 3),
        ],
        me: [7; 8],
    });
    game.trials = Some(t);
}

/// Infinity's strips, of a made-up player.
pub(super) fn infinity(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use crate::infinity::{Infinity, Page, config::Config};
    use ob_infinity::beholder::Lobby;
    use ob_infinity::records::{ModeStats, Stats};
    use ob_infinity::service::{Friend, Invite, Snapshot, Status};
    let code = "R7KQ-2XMB-T4A";
    let version = ob_core::build_info::VERSION;
    let lobby = |name: &str, players: u32, racing: bool, version: &str| Lobby {
        name: name.into(),
        players,
        capacity: 8,
        code: code.into(),
        racing,
        version: version.into(),
    };
    let friend = |name: &str, online: bool, playing: Option<&str>, lobby: Option<&str>| Friend {
        name: name.into(),
        online,
        playing: playing.map(Into::into),
        lobby: lobby.map(Into::into),
    };
    let mode = |mode: &str, wins, losses, disconnects| ModeStats { mode: mode.into(), wins, losses, disconnects };
    let cfg = Config::from_vars(|k| (k == "OVERBRIGHT_INFINITY").then(|| "1".into())).expect("switched on");
    let mut i = Infinity::new(cfg, None);
    i.seen = Snapshot {
        status: Status::Online,
        name: Some("Ann".into()),
        friends: vec![
            friend("Bob", true, Some("Overbright"), Some(code)),
            friend("Cid", true, Some("MKWRecompMP"), None),
            friend("Dee", false, None, None),
        ],
        requests: vec!["LongestGamertag1".into()],
        invites: vec![Invite { from: "Bob".into(), code: code.into(), until: std::time::Instant::now() }],
        lobbies: vec![
            lobby("Bob's lobby", 3, false, version),
            lobby("LongestGamertag1's lobby", 5, true, version),
            lobby("Cid's lobby", 8, false, version),
            lobby("Dee's lobby", 2, false, "0.11.0"),
        ],
        records: true,
        stats: Some(Ok(Stats {
            name: "Ann".into(),
            online: vec![mode("circuit", 12, 7, 1), mode("drift", 3, 4, 0)],
            races: 41,
            laps: 96,
            distance: 214_300.0,
            lobby_seconds: 9000,
            month_points: 37,
            month_place: Some(4),
        })),
        ..Snapshot::default()
    };
    let long = cx.screen.ends_with("_long");
    if long {
        i.seen.lobbies = (1..=24).map(|n| lobby(&format!("Racer{n}'s lobby"), n % 8 + 1, n % 3 == 0, version)).collect();
    }
    game.infinity = Some(i);
    let page = match cx.screen.trim_start_matches("infinity_") {
        "lobbies" | "lobbies_long" => Page::Lobbies,
        "friends" => Page::Friends,
        "invitations" => Page::Invitations,
        "record" => Page::Record,
        _ => Page::Home,
    };
    let mut m = game.infinity_page(page);
    if let (true, Mode::Menu(Menu::InfinityList(l))) = (long, &mut m) {
        l.fill(l.rows.clone(), 19);
    }
    Ok(m)
}

/// The Quick Race strip's Time Trials list (a made-up server answer).
pub(super) fn trial_list(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    trials_sample(game);
    Ok(game.icon_menu(MenuKind::Trials))
}

/// A trial's board, the player's own row selected.
pub(super) fn trial_board(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    trials_sample(game);
    let mut m = game.trial_board_mode();
    // Opened at the shot's clock zero, so the highlight has run when the frame is taken.
    if let Mode::Menu(Menu::TrialBoard(b)) = &mut m {
        b.opened = 0.0;
    }
    Ok(m)
}

/// The Online Main Menu's server (a made-up one, as `onlinemain`'s) with the trials' sample answer, opened from `entry`.
fn online_trials_sample(game: &mut Game, cx: &ShotCtx, entry: crate::trials::Entry) -> Result<()> {
    trials_sample(game);
    // The menu the Online Main shot builds, then its state stays for the trials' Back.
    let _ = onlinemain(game, cx)?;
    let t = game.trials.as_mut().unwrap();
    t.entry = entry;
    t.from_online = true;
    Ok(())
}

/// Challenges: the server's trials, the daily run first, reached from the Online Main Menu.
pub(super) fn challenges_list(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    online_trials_sample(game, cx, crate::trials::Entry::Challenges)?;
    Ok(game.icon_menu(MenuKind::Trials))
}

/// Rankings: the same trials as a strip, each opening its board.
pub(super) fn rankings_list(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    online_trials_sample(game, cx, crate::trials::Entry::Rankings)?;
    Ok(game.icon_menu(MenuKind::RankTrials))
}

/// A server board in the original's rankings screen, the player's own row selected.
pub(super) fn rankings_board(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    online_trials_sample(game, cx, crate::trials::Entry::Rankings)?;
    let mut m = game.trial_board_mode();
    // Opened at the shot's clock zero, so the highlight has run when the frame is taken.
    if let Mode::Menu(Menu::TrialBoard(b)) = &mut m {
        b.opened = 0.0;
    }
    Ok(m)
}

/// A board longer than the ten rows the screen shows: the player's own row (12th) selected, the title naming the rows up.
pub(super) fn rankings_board_long(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use ob_net_proto::verified::{BoardRow, Mark};
    online_trials_sample(game, cx, crate::trials::Entry::Rankings)?;
    let b = game.trials.as_mut().and_then(|t| t.board.as_mut()).unwrap();
    b.rows = (0..14u32)
        .map(|i| BoardRow {
            place: i + 1,
            name: if i == 11 { "Ann".into() } else { format!("Racer{}", i + 1) },
            key: [if i == 11 { 7 } else { 20 + i as u8 }; 8],
            ms: 47_000 + 700 * u64::from(i),
            mark: if i % 3 == 0 { Mark::Witnessed } else { Mark::Verified },
            run: [i as u8; 32],
        })
        .collect();
    let mut m = game.trial_board_mode();
    if let Mode::Menu(Menu::TrialBoard(b)) = &mut m {
        b.opened = 0.0;
    }
    Ok(m)
}

/// A board nobody is on yet: the dialog over the Rankings strip.
pub(super) fn rankings_board_empty(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    online_trials_sample(game, cx, crate::trials::Entry::Rankings)?;
    game.trials.as_mut().and_then(|t| t.board.as_mut()).unwrap().rows.clear();
    let text = "Nobody has a verified time on this trial yet.";
    let ok = game.label(0x0639, "OK");
    let d = Dialog::new(screens::dialog_package(&game.game_data.assets, text), text, &[&ok], lit_dialog_opened(shot_ms()));
    Ok(dialog_over(Mode::Menu(Menu::Dialog(d, vec![game.icon_menu(MenuKind::RankTrials)])), true, None))
}

/// The verdict dialog over the Quick Race strip.
pub(super) fn trial_verdict(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    trials_sample(game);
    let text = "Your time 0:48.866 is on the board, verified: the server re-drove your inputs and got the same run.";
    let ok = game.label(0x0639, "OK");
    // The selected button's label blinks: see `lit_dialog_opened`.
    let d = Dialog::new(screens::dialog_package(&game.game_data.assets, text), text, &[&ok], lit_dialog_opened(shot_ms()));
    Ok(dialog_over(Mode::Menu(Menu::Dialog(d, vec![game.trial_board_mode()])), true, None))
}

/// The privacy notice's two dialogs (#735) over the Quick Race strip: `trial_notice` is the first (what is sent),
/// `trial_notice_kept` the second (what a server keeps).
pub(super) fn trial_notice(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    trials_sample(game);
    let mut m = if cx.screen.ends_with("_kept") { game.notice_second() } else { game.notice_first() };
    // The selected button's label blinks: see `lit_dialog_opened`.
    if let Mode::Menu(Menu::Dialog(d, _)) = &mut m {
        d.opened = lit_dialog_opened(shot_ms());
    }
    Ok(m)
}

/// A board longer than the six rows the screen shows: the player's own row (8th) selected, the title naming the rows up.
pub(super) fn trial_board_long(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    use ob_net_proto::verified::{BoardRow, Mark};
    trials_sample(game);
    let b = game.trials.as_mut().and_then(|t| t.board.as_mut()).unwrap();
    b.rows = (0..11u32)
        .map(|i| BoardRow {
            place: i + 1,
            name: if i == 7 { "Ann".into() } else { format!("Racer{}", i + 1) },
            key: [if i == 7 { 7 } else { 20 + i as u8 }; 8],
            ms: 47_000 + 700 * u64::from(i),
            mark: if i % 3 == 0 { Mark::Witnessed } else { Mark::Verified },
            run: [i as u8; 32],
        })
        .collect();
    let mut m = game.trial_board_mode();
    if let Mode::Menu(Menu::TrialBoard(b)) = &mut m {
        b.opened = 0.0;
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The strongest alpha of a dialog's quads in its highlight colour (HIGHLIGHT's base, B 0x8A G 0xF4 R 0xCC):
    /// the selected button's label.
    fn highlight_alpha(quads: &[Quad]) -> f32 {
        let near = |a: f32, b: u8| (a - b as f32 / 255.0).abs() < 0.02;
        quads
            .iter()
            .filter(|q| near(q.color[0], 0xCC) && near(q.color[1], 0xF4) && near(q.color[2], 0x8A))
            .map(|q| q.color[3])
            .fold(0.0, f32::max)
    }

    /// Every `lan_online_*` shot draws its selected button's label lit, at the default moment and others: the
    /// label blinks fully out once a second as in the original (`lit_dialog_opened`), and a dialog opened at the
    /// shot's clock zero met the default 5000 ms exactly at the trough (the Host Game button drawn without its label).
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn lan_online_shots_show_the_selected_label() {
        let game = Game::new().unwrap();
        for screen in ["lan_online_choose", "lan_online_notice", "lan_online_code", "lan_online_code_keys", "lan_online_busy", "lan_online_in_game"] {
            for at in [5000.0, 2000.0, 12345.0] {
                let l = lan_online_shot(screen, at);
                let a = highlight_alpha(&game.lan_online_dialog(&l, at).quads(&game.game_data.assets, at));
                assert!(a > 0.95, "{screen} at {at} ms: the selected label's alpha {a}");
            }
        }
        // The native trough the shots avoid: opened at 0, 5000 ms is 5 × 1200 package ms into HIGHLIGHT.
        let mut l = lan_online_shot("lan_online_choose", 5000.0);
        l.opened = 0.0;
        let a = highlight_alpha(&game.lan_online_dialog(&l, 5000.0).quads(&game.game_data.assets, 5000.0));
        assert!(a < 0.05, "the trough's alpha {a}");
    }
}

/// The Online Main Menu (#769) for a server with a player count, its Logoff question, and the lost-connection notice.
/// The server has an address (a documentation one; showing the screen opens no connection), so the strip holds the
/// shared world's Free Run (#771).
pub(super) fn onlinemain(game: &mut Game, _cx: &ShotCtx) -> Result<Mode> {
    let link = crate::menus::online_main::ServerLink { addr: "203.0.113.5:27040".parse()?, cert: [0; 32], key: None };
    let state = crate::menus::online_main::OnlineMainState {
        server: "Test Track".into(),
        players: Some(12),
        profile: "ANN".into(),
        connected: true,
        link: Some(link),
    };
    Ok(game.online_main_enter(state))
}

pub(super) fn onlinemain_logoff(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    game.mode = onlinemain(game, cx)?;
    let _ = game.menu_key(Key::Back);
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

/// The shared world's entry dialogs over the Online Main Menu (#771, #775): "Entering the shared world on ..." with its
/// Cancel (`onlinemain_entering`) and the server's refusal in the words of a server with no world
/// (`onlinemain_refused`), made up with no socket (the entry's own dialogs, drawn without a connection).
pub(super) fn onlinemain_world(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    use ob_menus::frontend::online_text as tx;
    game.mode = onlinemain(game, cx)?;
    let server = game.fe.online_main.as_ref().map(|s| s.server.clone()).unwrap_or_default();
    let back = game.icon_menu(MenuKind::OnlineMain);
    let (text, button) = if cx.screen == "onlinemain_entering" {
        (tx::fill("world.entering", &[("server", &server)]), tx::get("world.cancel"))
    } else {
        (tx::fill("world.failed", &[("server", &server), ("why", "this server has no shared world")]), tx::get("world.ok"))
    };
    let package = screens::dialog_package(&game.game_data.assets, &text);
    let mut d = Dialog::new(package, &text, &[button], lit_dialog_opened(shot_ms()));
    d.under = Some(0);
    Ok(Mode::Menu(Menu::Dialog(d, vec![back])))
}

pub(super) fn onlinemain_lost(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    game.mode = onlinemain(game, cx)?;
    game.online_main_connection_lost();
    game.menu_tick();
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}
