//! Create Game (#748): the LAN lobby's Create Game with online play on, through the original's own screens.
//!
//! The original's LAN Create Game (observed under Wine, docs/notes/front-end/lan-online-flow.md screens 2 and 5) is the
//! name box (UI_PC_LAN, "Enter name:"), then the Quick Race packages run in online mode: **Race Mode Select** (the mode
//! strip), **Track Select** (the track list) and **Race Mode Options** (a list). Overbright runs the same: the name box
//! relabelled "Game name" (the original's own string 0xFD820BF3), the Quick Race mode strip, track list and options
//! screens with the LAN titles (0x47B276EF, 0x766A0EDF, 0x245448DB), and the options list with the rows a lobby game
//! has: Access (open on this network, or only with the game's join code), the race's Track Direction and Laps, and
//! Maximum Players (2 to 8, 4 first as in the original). Continue checks the game with the rules the server checks
//! (the track is in this game and runs the mode, the laps fit the mode, the players fit a room) and hosts it through
//! the one session path (#745); a game the player's game cannot run is refused with a dialog saying why, over the
//! options it came from.
//!
//! The modes are the ones that race online: Circuit, Sprint, Drag, Drift, Street X and URL (Drag and Drift joined with
//! #753; the original's strip also lists Outrun, which has no online race here). The track list is Quick Race's own: the tracks this game has that run the mode (the Quick Race list's
//! flags, 0x4987C0, the same test the server's track table makes).
//!
//! Changed from the original (by the issue's spec): the original's password rows (Password protected?, Enter
//! password, Confirm password) are one Access row, because the join code is made by the game (its secret proves the
//! host); Collision Detection, Car Performance Restrictions and Race Breaker are not offered (an online race has no
//! collisions with others' cars and no restrictions). The first-use privacy notice (#746) comes before the name box,
//! so nothing is set up before the player knows what others see.

use crate::menus::lan_online::{LanOnline, LanPage};
use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::qr_options::LobbyRows;
use ob_menus::frontend::text_entry::{TextField, TextRules};
use ob_net_proto::{Access, ErrorCode, LobbySetup, Validate};

/// "Game name" (the original's string), the name box's label in Create Game.
pub(crate) const GAME_NAME: u32 = 0xFD82_0BF3;
/// "Race Mode Select" and "Track Select": the LAN Create Game titles of the Quick Race mode strip and track list.
pub const RACE_MODE_SELECT: u32 = 0x47B2_76EF;
pub const TRACK_SELECT: u32 = 0x766A_0EDF;

/// The modes a lobby game races in: every mode that races online (Drag and Drift joined with #753).
pub(crate) fn lobby_mode(mode: screens::QrMode) -> bool {
    crate::online_race::race_mode(mode).is_some()
}

/// What Create Game has gathered so far, kept while its screens are up.
#[derive(Clone, Debug)]
pub struct CreateGame {
    /// The game's name as confirmed in the name box (the online name until the player types another).
    pub name: String,
    pub rows: LobbyRows,
    /// The lobby Create Game was opened from, and where Back and the created game return.
    pub(crate) lobby: Box<screens::LanLobby>,
    /// The Game Room whose game the host edits (#750: Online Race Mode Options): Back on the name box and the
    /// finished game return there, and the game is staged instead of hosted.
    pub(crate) room: Option<Box<screens::GameRoom>>,
}

impl Game {
    /// The name the name box starts with: the name the player goes by online, cut to what a game's name takes.
    pub(crate) fn lan_create_default_name(&self) -> String {
        let name: String = self
            .online_play
            .settings
            .as_ref()
            .map(|s| {
                s.name.chars().filter(|&c| TextRules::GAME_NAME.accepts(c)).take(TextRules::GAME_NAME.max).collect()
            })
            .unwrap_or_default();
        name.trim().to_string()
    }

    /// The lobby's Create Game: the first-use notice when it is due, else the name box. A session already held shows
    /// that instead (one session at a time, #745).
    pub(crate) fn lan_create_open(&mut self, lobby: screens::LanLobby, now: f32) {
        let held = self.online_session_view().is_some() || self.online_play.net.is_some();
        if held {
            let mut o = LanOnline::new(now, LanPage::InGame);
            o.lobby = Some(Box::new(lobby));
            self.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
            return;
        }
        if self.lan_notice_due() {
            let mut o = LanOnline::new(now, LanPage::Notice);
            o.lobby = Some(Box::new(lobby));
            o.create = true;
            o.pending = Some(ob_net::session::Room::Host);
            self.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
            return;
        }
        self.lan_create_name(Box::new(lobby), now);
    }

    /// The name box over nothing but the garage (UI_PC_LAN), with the name kept from an earlier visit or the online
    /// name.
    pub fn lan_create_name(&mut self, lobby: Box<screens::LanLobby>, now: f32) {
        self.mode = self.lan_create_name_mode(lobby, now);
    }

    /// The name box's screen (and Create Game's state set up for it).
    fn lan_create_name_mode(&mut self, lobby: Box<screens::LanLobby>, now: f32) -> Mode {
        let name = match &self.online_play.create {
            Some(c) => c.name.clone(),
            None => self.lan_create_default_name(),
        };
        let rows = self.online_play.create.as_ref().map(|c| c.rows).unwrap_or_default();
        let room = self.online_play.create.as_ref().and_then(|c| c.room.clone());
        self.online_play.create = Some(CreateGame { name: name.clone(), rows, lobby: lobby.clone(), room });
        self.online_play.picking = false;
        let mut o = LanOnline::new(now, LanPage::Name);
        o.field = TextField::new(TextRules::GAME_NAME);
        o.field.text = name;
        o.lobby = Some(lobby);
        o.create = true;
        Mode::Menu(Menu::LanOnline(Box::new(o)))
    }

    /// Continue on the name box: a name the game's font draws goes on to Race Mode Select.
    pub(crate) fn lan_create_named(&mut self, now: f32) {
        let Mode::Menu(Menu::LanOnline(l)) = &self.mode else { return };
        let name = l.field.text.trim().to_string();
        let why = if name.is_empty() {
            Some("create.name_empty")
        } else if !name.chars().all(ob_net_proto::native_glyph) {
            Some("create.name_glyphs")
        } else {
            None
        };
        if let Some(why) = why {
            let back = Mode::Menu(Menu::LanOnline(l.clone()));
            self.mode = self.lan_create_refused(tx::get(why), back);
            return;
        }
        if let Some(c) = self.online_play.create.as_mut() {
            c.name = name;
        }
        self.online_play.picking = true;
        let _ = now;
        self.mode = self.icon_menu(MenuKind::QrMode);
    }

    /// Whether Create Game's screens are up (the Quick Race screens then run as Race Mode Select, Track Select and
    /// Race Mode Options).
    pub fn lan_creating(&self) -> bool {
        self.online_play.picking && self.online_play.create.is_some()
    }

    /// Back on Race Mode Select: the name box again, with the name typed.
    pub(crate) fn lan_create_back_to_name(&mut self, now: f32) -> Mode {
        let lobby = self.online_play.create.as_ref().map(|c| c.lobby.clone());
        match lobby {
            Some(lobby) => self.lan_create_name_mode(lobby, now),
            None => self.icon_menu(MenuKind::Main),
        }
    }

    /// Race Mode Options for the mode's Quick Race record, with Create Game's own rows.
    pub fn lan_create_options(&self, mode: screens::QrMode, now: f32) -> Mode {
        let mut rows = self.online_play.create.as_ref().map(|c| c.rows).unwrap_or_default();
        // "Play On" only with a lobby server set up (#764), and not when the host edits its room's game.
        rows.server_offered = self.lan_server_offered() && self.online_play.create.as_ref().is_some_and(|c| c.room.is_none());
        // A lobby made from the Server Lobby (#773) is made on that server: no "Play On" row.
        if self.online_play.create.as_ref().is_some_and(|c| c.lobby.hub.is_some()) {
            rows.server_offered = false;
        }
        rows.code_asked = self.lan_create_hosted_here();
        Mode::Menu(Menu::QrOptions(ob_menus::frontend::quick_race::QrOptions::new_lobby(mode, rows, now)))
    }

    /// Whether the game Create Game makes or edits is hosted by this game (not made on a server): its guests always need
    /// the room code, which is what proves the host to them.
    fn lan_create_hosted_here(&self) -> bool {
        let Some(c) = self.online_play.create.as_ref() else { return false };
        c.lobby.hub.is_none() && !(c.room.is_some() && self.online_play.net.as_ref().is_some_and(|n| n.on_server))
    }

    /// The lobby game the screens set up, or why this game cannot create it (the server's own checks: the track is in
    /// this game and runs the mode and direction; the laps fit the mode; 2 to 8 players; the name).
    pub fn lan_create_setup(&self, mode: screens::QrMode, rows: LobbyRows) -> Result<LobbySetup, String> {
        let name = self.online_play.create.as_ref().map(|c| c.name.clone()).unwrap_or_default();
        self.lan_create_setup_named(name, mode, rows)
    }

    /// [`Game::lan_create_setup`] for a game of this name (Quick match makes one without the name box).
    pub fn lan_create_setup_named(&self, name: String, mode: screens::QrMode, rows: LobbyRows) -> Result<LobbySetup, String> {
        let refused = |why: &str| tx::fill("create.refused", &[("why", why)]);
        if !lobby_mode(mode) {
            return Err(refused(tx::get("create.mode")));
        }
        let ty = ob_menus::frontend::quick_race::race_type(mode);
        let r = self.settings.qr[ty];
        let kind = crate::online_race::race_mode(mode).ok_or_else(|| refused(tx::get("create.mode")))?;
        let Some(track) = self.game_data.career.tracks.get(&r.track) else {
            return Err(refused(tx::get("create.no_track")));
        };
        let race = ob_net_proto::RaceSetup {
            mode: kind,
            track: u32::from(r.track),
            laps: if kind.lapped() { r.laps.min(255) as u8 } else { 1 },
            // As the online pick reads the record (`online_setup`): the direction only of a track that runs both ways.
            options: if r.reversed && track.reversible { ob_net_proto::race_options::REVERSE } else { 0 },
        };
        if let Err(e) = self.online_track_table().check(&race) {
            return Err(refused(tx::get(match e {
                ErrorCode::TrackNotInstalled => "create.no_track",
                ErrorCode::TrackNotForMode => "create.not_for_mode",
                _ => "create.no_reverse",
            })));
        }
        let setup = LobbySetup {
            name,
            race,
            max_players: rows.max_players,
            access: if rows.by_code { Access::Code } else { Access::Open },
        };
        setup.validate().map_err(|e| {
            refused(&match e {
                "laps" => tx::get("create.laps").to_string(),
                "max players" => tx::get("create.players").to_string(),
                other => tx::fill("create.other", &[("why", other)]),
            })
        })?;
        Ok(setup)
    }

    /// Continue on Race Mode Options: the game is hosted with its lobby game, or refused with a dialog over the options.
    pub fn lan_create_finish(
        &mut self,
        mode: screens::QrMode,
        options: ob_menus::frontend::quick_race::QrOptions,
    ) {
        let rows = options.lobby.unwrap_or_default();
        if let Some(l) = ob_menus::frontend::screens::LobbyMode::from_qr(mode) {
            self.online_play.quick_last = Some((l, rows));
        }
        if let Some(c) = self.online_play.create.as_mut() {
            c.rows = rows;
        }
        let setup = match self.lan_create_setup(mode, rows) {
            Ok(s) => s,
            Err(why) => {
                self.mode = self.lan_create_refused(&why, Mode::Menu(Menu::QrOptions(options)));
                return;
            }
        };
        let Some(create) = self.online_play.create.take() else { return };
        self.online_play.picking = false;
        let now = self.now();
        if let Some(mut room) = create.room {
            // The host's edit of its room's game (#750): staged, and back to the room.
            self.online_lobby_stage(setup);
            room.opened = now;
            room.focus_since = now;
            self.mode = Mode::Menu(Menu::LanRoom(room));
            return;
        }
        // "Play On: Server" (#764): the game is made on the lobby server, not hosted here.
        let from_hub = create.lobby.hub.is_some();
        if (rows.server_offered && rows.on_server) || from_hub {
            self.lan_server_go(create.lobby, ob_online::internet::ServerAsk::Create(setup), now);
            return;
        }
        let mut o = LanOnline::new(now, LanPage::Choose);
        o.lobby = Some(create.lobby);
        o.create = true;
        o.setup = Some(setup);
        self.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
        self.lan_online_host();
    }

    /// UI_PC_LAN as the name box: the original's "Enter name:" box relabelled "Game name", the name with the caret,
    /// and what to fix under it.
    pub(crate) fn lan_create_name_quads(&self, l: &LanOnline, now: f32) -> Vec<Quad> {
        let label = self.label(GAME_NAME, "Game name");
        let mut quads = screens::lan_name_quads(&self.game_data.assets, &label, &l.field.text, l.opened, now);
        if let Some(keys) = &l.field.keys {
            quads.extend(keys.quads(&self.game_data.assets));
        }
        quads
    }

    /// A one-button dialog saying why Create Game cannot go on, over the screen it came from (OK returns there).
    pub(crate) fn lan_create_refused(&self, why: &str, back: Mode) -> Mode {
        let ok = self.label(0x0639, "OK");
        let d = Dialog::new(screens::dialog_package(&self.game_data.assets, why), why, &[&ok], self.now());
        crate::menus::dialogs::dialog_over(Mode::Menu(Menu::Dialog(d, vec![back])), true, None)
    }
}
