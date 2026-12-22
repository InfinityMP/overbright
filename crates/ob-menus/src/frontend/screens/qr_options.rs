use crate::frontend::fe_ids;
use crate::frontend::career::CareerData;
use crate::frontend::options::{
    Kind, LOBBY_ACCESS, LOBBY_BY_CODE, LOBBY_ON_SERVER, LOBBY_OPEN, LOBBY_OPEN_WITH_CODE, LOBBY_THIS_NETWORK, LOBBY_WHERE, Row, RowId, Value,
    draw_rows,
};
use crate::frontend::quick_race::race_setup::*;
use crate::frontend::screens::QrMode;
use ob_core::input::Key;
use crate::frontend::{Assets, Quad, ScreenState, layout};

/// What a key on UI_QRModeOptions asks of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrOptionsKey {
    None,
    /// Continue: UI_QRCarSelect (0x498220).
    Continue,
    /// Back: UI_QRTrackSelect (0x4B2AF0).
    Back,
}

/// UI_QRModeOptions (class 0x4EF3F0 on the option list 0x552790, vtable
/// 0x79801C, factory 0x4FA550): titled "Quick Race Game Options"
/// (0x47597606) in game mode 2, 0x4FD28546 hidden; the type's rows.
#[derive(Clone, Debug)]
pub struct QrOptions {
    pub mode: QrMode,
    pub selected: usize,
    pub top: usize,
    pub opened: f32,
    pub moved: f32,
    /// The row that lost the highlight at `moved`.
    pub left: Option<usize>,
    pub blink: Option<(bool, f32)>,
    /// The host's pick of an online race: only the rows an online race has (direction and laps), shown as for a
    /// record with Lap KO off. Never set outside the online pick.
    pub online: bool,
    /// Create Game's Race Mode Options (#748): the online rows with Access first and Maximum Players last, titled
    /// "Race Mode Options" as the original's LAN Create Game (observed under Wine, docs/notes/front-end/lan-online-flow.md
    /// frame 10). Never set outside Create Game.
    pub lobby: Option<LobbyRows>,
}

/// Create Game's own values (not in the Quick Race record): who may join, and how many players the game takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LobbyRows {
    pub by_code: bool,
    /// 2 to [`LOBBY_MAX_PLAYERS`].
    pub max_players: u8,
    /// The player has a lobby server set up (#764): the "Play On" row is shown. Off (the default): the rows are the
    /// ones of #748.
    pub server_offered: bool,
    /// "Play On" is the server (only counts with `server_offered`).
    pub on_server: bool,
    /// Hosted by this game: "Open" says that a guest needs the room code all the same.
    pub code_asked: bool,
}

/// The most players a lobby game takes (the room's limit, ob-net-proto's `MAX_ROOM_PLAYERS`).
pub const LOBBY_MAX_PLAYERS: u8 = 8;
/// "Maximum Players" (the original's Race Mode Options row label).
pub const MAXIMUM_PLAYERS: u32 = 0xA409_67B0;
/// "Race Mode Options" (the original's LAN Create Game options title).
pub const RACE_MODE_OPTIONS: u32 = 0x2454_48DB;

impl Default for LobbyRows {
    /// Open, four players (the original's Maximum Players default, frame 10).
    fn default() -> LobbyRows {
        LobbyRows { by_code: false, max_players: 4, server_offered: false, on_server: false, code_asked: false }
    }
}

impl LobbyRows {
    /// Access, then the race's rows, then Maximum Players (the original's order: Password protected?, Track Direction,
    /// Laps, Maximum Players).
    pub fn rows(self, race: Vec<Row>) -> Vec<Row> {
        let cycle = |id, label, value| Row { id, label, kind: Kind::Cycle, value: Some(value), enabled: true };
        let mut v = vec![cycle(
            RowId::LobbyAccess,
            LOBBY_ACCESS,
            Value::Label(match self.by_code {
                true => LOBBY_BY_CODE,
                false if self.code_asked && !(self.server_offered && self.on_server) => LOBBY_OPEN_WITH_CODE,
                false => LOBBY_OPEN,
            }),
        )];
        if self.server_offered {
            v.push(cycle(
                RowId::LobbyWhere,
                LOBBY_WHERE,
                Value::Label(if self.on_server { LOBBY_ON_SERVER } else { LOBBY_THIS_NETWORK }),
            ));
        }
        v.extend(race);
        v.push(cycle(RowId::LobbyMaxPlayers, MAXIMUM_PLAYERS, Value::Owned(self.max_players.to_string())));
        v
    }

    /// Left / Right on one of its rows: Access toggles, Maximum Players steps 2 to 8 and wraps. False for another row.
    pub fn change(&mut self, id: RowId, right: bool) -> bool {
        match id {
            RowId::LobbyAccess => self.by_code = !self.by_code,
            RowId::LobbyWhere if self.server_offered => self.on_server = !self.on_server,
            RowId::LobbyMaxPlayers => {
                let n = self.max_players.clamp(2, LOBBY_MAX_PLAYERS);
                self.max_players = match (right, n) {
                    (true, LOBBY_MAX_PLAYERS) => 2,
                    (true, n) => n + 1,
                    (false, 2) => LOBBY_MAX_PLAYERS,
                    (false, n) => n - 1,
                };
            }
            _ => return false,
        }
        true
    }
}

/// Rows shown at once (the option list's default).
const VISIBLE: usize = 8;

impl QrOptions {
    /// On the first enabled row (0x539660(0)).
    pub fn new(mode: QrMode, rows: &[Row], now: f32) -> QrOptions {
        let selected = rows.iter().position(|r| r.enabled).unwrap_or(0);
        QrOptions { mode, selected, top: 0, opened: now, moved: now, left: None, blink: None, online: false, lobby: None }
    }

    /// The options of an online race pick: the same screen with the rows an online race has (see [`online_rows`]).
    pub fn new_online(mode: QrMode, rows: &[Row], now: f32) -> QrOptions {
        QrOptions { online: true, ..QrOptions::new(mode, rows, now) }
    }

    /// Create Game's Race Mode Options: the online rows with Access and Maximum Players; the focus on Access.
    pub fn new_lobby(mode: QrMode, lobby: LobbyRows, now: f32) -> QrOptions {
        QrOptions { online: true, lobby: Some(lobby), ..QrOptions::new(mode, &[], now) }
    }

    /// The rows now shown for the record `r` (of the track `data` has).
    pub fn rows(&self, data: &CareerData, r: &QrRecord, open: bool) -> Vec<Row> {
        let ty = race_type(self.mode);
        if let Some(lobby) = self.lobby {
            lobby.rows(online_rows(ty, data.tracks.get(&r.track), open, r))
        } else if self.online {
            online_rows(ty, data.tracks.get(&r.track), open, r)
        } else {
            rows(ty, data.tracks.get(&r.track), open, r)
        }
    }

    /// Up / Down move between enabled rows without wrapping (0x5390F0);
    /// Left / Right change the row; Accept continues, Back goes back.
    pub fn key(&mut self, key: Key, data: &CareerData, r: &mut QrRecord, open: bool, now: f32) -> QrOptionsKey {
        let ty = race_type(self.mode);
        let rows = self.rows(data, r, open);
        match key {
            Key::Up | Key::Down => {
                let down = key == Key::Down;
                let mut i = self.selected;
                loop {
                    let next = if down { i + 1 } else { i.wrapping_sub(1) };
                    if next >= rows.len() {
                        break;
                    }
                    i = next;
                    if rows[i].enabled {
                        break;
                    }
                }
                if rows.get(i).is_some_and(|r| r.enabled) && i != self.selected {
                    self.left = Some(self.selected);
                    self.selected = i;
                    self.moved = now;
                }
                if self.selected < self.top {
                    self.top = self.selected;
                } else if self.selected >= self.top + VISIBLE {
                    self.top = self.selected + 1 - VISIBLE;
                }
                QrOptionsKey::None
            }
            Key::Left | Key::Right => {
                if let Some(row) = rows.get(self.selected).filter(|r| r.enabled) {
                    let right = key == Key::Right;
                    if !self.lobby.as_mut().is_some_and(|l| l.change(row.id, right)) {
                        change(row.id, ty, r, right);
                    }
                    self.blink = Some((key == Key::Right, now));
                }
                QrOptionsKey::None
            }
            Key::Accept => QrOptionsKey::Continue,
            Key::Back => QrOptionsKey::Back,
            _ => QrOptionsKey::None,
        }
    }

    pub fn quads(&self, assets: &Assets, data: &CareerData, r: &QrRecord, open: bool, now: f32) -> Vec<Quad> {
        let Some(package) = assets.package("UI_QRModeOptions") else { return Vec::new() };
        let mut state = ScreenState::default();
        crate::frontend::screens::footer(&mut state, package, "Select");
        for hidden in ["EA Messenger", "$JOY_EVENT_FENG_BUTTON1$", "PLAYER NAME", "$999999999"] {
            for o in package.objects.iter().filter(|o| o.text == hidden) {
                state.hidden.insert(o.hash);
            }
        }
        let title = match self.lobby {
            Some(_) => assets.strings.get(RACE_MODE_OPTIONS).unwrap_or("Race Mode Options"),
            None => assets.strings.get(0x4759_7606).unwrap_or("Quick Race Game Options"),
        };
        state.text.insert(fe_ids::UI_MAIN_TITLE, title.to_string());
        state.hidden.insert(0x4FD2_8546);
        // The list's masters only place the rows.
        state.hidden.insert(fe_ids::TITLE_MASTER);
        state.hidden.insert(fe_ids::DATA_MASTER);
        let rows = self.rows(data, r, open);
        draw_rows(
            assets,
            package,
            &mut state,
            &rows,
            self.top,
            self.selected,
            self.moved - self.opened,
            self.left,
            self.blink.map(|(r, at)| (r, at - self.opened)),
        );
        // The list's scroll bar (option list +0x6C, 0x539337 …):
        // 0x538090(1, the row count, 0x520030's 1-based position), as
        // UI_Options'. Wine (menus15, Circuit's 7 rows): the handle at the
        // top on row 1, 5/6 of the way on row 6, at the end on row 7 (the
        // clone took count − 1 and sat at the end from row 6).
        crate::frontend::screens::scroll_bar_at(
            &mut state,
            package,
            "ScrollBar",
            false,
            1,
            rows.len(),
            self.selected + 1,
        );
        layout(assets, package, &state, now - self.opened)
    }
}
