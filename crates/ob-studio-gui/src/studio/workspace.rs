//! Studio's workspaces and the rail that lists them (docs/modding/studio.md, "The rail").
//!
//! Home sits at the top; the MAKE workspaces follow in the order they shipped; SHARE (Mod), RUN (Live) and Settings
//! sit at the bottom. Only the workspaces this version has are listed (no greyed slots); a shipped workspace never moves and
//! its Ctrl+number is never given to another.

use super::words;

/// One workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Workspace {
    Home,
    World,
    Races,
    /// The mod's textures, painted in the modder's own program: before and after, and where each is used.
    Looks,
    /// The game's assets by name: models and textures, where each is used.
    Browser,
    /// The mod's recorded runs: play one back, its telemetry, compare two.
    Runs,
    /// The in-game HUD on every screen shape, with the mod's HUD layout.
    Hud,
    /// A car on a turntable, its launch test, the dyno and a second car beside it.
    Bench,
    /// A new car made from a copy of one the game has: its name, its checks, its preview on the Bench.
    Cars,
    /// The career as stages of events and what links them: read-only.
    Career,
    /// The save editor (Ctrl+F): a profile's career, cars and unlocks, edited on a copy. A player's tool, not a mod's.
    Saves,
    /// Live (Ctrl+.): watch and moderate a server you run (#1079). Not a mod's: like Saves it works with or without
    /// an open mod.
    Live,
    Mod,
    Settings,
    /// The Changes page (Ctrl+D): not on the rail; it opens over World and goes back to where it was opened.
    Changes,
    /// The Data page (Ctrl+G): not on the rail either; it opens over World and goes back to where it was opened.
    Data,
    /// The Agents page (Ctrl+J): connect an agent, what it did, its suggestions; not on the rail either.
    Agents,
    /// The Conflicts page (Ctrl+M): what a git merge left to decide; not on the rail either.
    Conflicts,
    /// The Extensions page (Ctrl+E): install, turn off and remove; not on the rail either.
    Extensions,
    /// The Automation page (Ctrl+U): tools, templates, forms, check rules and script lines; not on the rail either.
    Automation,
}

/// Where a workspace sits on the rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Home, at the top.
    Top,
    /// MAKE: the workspaces that make things, in the order they shipped.
    Make,
    /// SHARE, anchored at the bottom.
    Share,
    /// RUN, between SHARE and Settings: what runs now (a server you moderate; events and operation join later).
    Run,
    /// Settings, last.
    Bottom,
}

/// What a workspace's main area is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A page on the slab, without toolbar or docks (Home, Mod, Settings).
    Page,
    /// A tool workspace: toolbar, left panel, a view, the right and bottom docks.
    Tool,
}

impl Workspace {
    /// Every workspace in rail order (top to bottom).
    pub const ALL: [Workspace; 14] = [
        Workspace::Home,
        Workspace::World,
        Workspace::Races,
        Workspace::Looks,
        Workspace::Browser,
        Workspace::Runs,
        Workspace::Hud,
        Workspace::Bench,
        Workspace::Cars,
        Workspace::Career,
        Workspace::Saves,
        Workspace::Mod,
        Workspace::Live,
        Workspace::Settings,
    ];

    /// Its name on the rail, in the address bar and in Find.
    pub fn name(self) -> &'static str {
        match self {
            Workspace::Home => words::t(words::HOME),
            Workspace::World => words::t(words::WORLD_2),
            Workspace::Looks => words::t(words::LOOKS),
            Workspace::Races => words::t(words::RACES),
            Workspace::Browser => words::t(words::BROWSER),
            Workspace::Runs => words::t(words::RUNS),
            Workspace::Hud => words::t(words::HUD),
            Workspace::Bench => words::t(words::BENCH),
            Workspace::Cars => words::t(words::CARS),
            Workspace::Career => words::t(words::SAVES_CAREER),
            Workspace::Mod => words::t(words::MOD),
            Workspace::Settings => words::t(words::SETTINGS),
            Workspace::Changes => words::t(words::CHANGES),
            Workspace::Data => words::t(words::DATA),
            Workspace::Agents => words::t(words::AGENTS),
            Workspace::Conflicts => words::t(words::CONFLICTS),
            Workspace::Extensions => words::t(words::EXTENSIONS),
            Workspace::Automation => words::t(words::AUTOMATION),
            Workspace::Saves => words::t(words::SAVES),
            Workspace::Live => words::t(words::LIVE),
        }
    }

    /// The key after Ctrl that opens it (never reused for another workspace).
    pub fn ctrl_key(self) -> &'static str {
        match self {
            Workspace::Home => "1",
            Workspace::World => "2",
            Workspace::Races => "3",
            Workspace::Browser => "4",
            Workspace::Runs => "5",
            Workspace::Looks => "6",
            Workspace::Hud => "7",
            Workspace::Bench => "8",
            Workspace::Cars => "9",
            Workspace::Career => "W",
            Workspace::Mod => "0",
            Workspace::Settings => ",",
            Workspace::Changes => "D",
            Workspace::Data => "G",
            Workspace::Agents => "J",
            Workspace::Conflicts => "M",
            Workspace::Extensions => "H",
            Workspace::Automation => "U",
            Workspace::Saves => "F",
            Workspace::Live => ".",
        }
    }

    /// What it is for, in one line (Home's "what each place does").
    pub fn what(self) -> &'static str {
        match self {
            Workspace::Home => words::t(words::YOUR_MODS_AND_WHERE_TO_START),
            Workspace::World => words::t(words::MOVE_ADD_AND_HIDE_PROPS_IN),
            Workspace::Races => words::t(words::MAKE_A_RACE_START_CHECKPOINTS_FINISH),
            Workspace::Looks => words::t(words::PAINT_THE_GAME_S_TEXTURES_IN_YOUR),
            Workspace::Browser => words::t(words::FIND_THE_GAME_S_MODELS_AND),
            Workspace::Runs => words::t(words::PLAY_A_RECORDED_RUN_BACK_READ),
            Workspace::Hud => words::t(words::SEE_THE_HUD_ON_EVERY_SCREEN_SHAPE),
            Workspace::Bench => words::t(words::TEST_A_CAR_SPIN_IT_LAUNCH),
            Workspace::Cars => words::t(words::CARS_WHAT),
            Workspace::Career => words::t(words::CAREER_WHAT),
            Workspace::Changes => words::t(words::EVERYTHING_YOUR_MOD_CHANGES_AND_WHICH),
            Workspace::Data => words::t(words::YOUR_PROPS_AND_RACES_AS_A),
            Workspace::Agents => words::t(words::CONNECT_AN_AGENT_SEE_WHAT),
            Workspace::Conflicts => words::t(words::CONFLICTS_WHAT),
            Workspace::Extensions => words::t(words::EXTENSIONS_WHAT),
            Workspace::Automation => words::t(words::AUTOMATION_WHAT),
            Workspace::Saves => words::t(words::SAVES_WHAT),
            Workspace::Live => words::t(words::LIVE_WHAT),
            Workspace::Mod => words::t(words::ITS_DETAILS_WHETHER_IT_IS_READY),
            Workspace::Settings => words::t(words::STUDIO_S_OWN_SETTINGS),
        }
    }

    pub fn section(self) -> Section {
        match self {
            Workspace::Home => Section::Top,
            Workspace::World
            | Workspace::Looks
            | Workspace::Races
            | Workspace::Browser
            | Workspace::Runs
            | Workspace::Hud
            | Workspace::Bench
            | Workspace::Cars
            | Workspace::Career
            | Workspace::Saves
            | Workspace::Changes
            | Workspace::Data => Section::Make,
            Workspace::Mod | Workspace::Agents | Workspace::Conflicts | Workspace::Extensions | Workspace::Automation => Section::Share,
            Workspace::Live => Section::Run,
            Workspace::Settings => Section::Bottom,
        }
    }

    pub fn kind(self) -> Kind {
        match self {
            Workspace::World | Workspace::Races | Workspace::Runs => Kind::Tool,
            _ => Kind::Page,
        }
    }

    /// The pages that are tables or boards: they use the window's whole width.
    pub fn wide(self) -> bool {
        matches!(self, Workspace::Data | Workspace::Changes | Workspace::Career | Workspace::Live)
    }

    /// Its view segment in an address (`ob://<mod>/@world`): always starts with `@`, which no kind name does.
    pub fn view(self) -> &'static str {
        match self {
            Workspace::Home => "@home",
            Workspace::World => "@world",
            Workspace::Races => "@races",
            Workspace::Browser => "@browser",
            Workspace::Runs => "@runs",
            Workspace::Looks => "@looks",
            Workspace::Hud => "@hud",
            Workspace::Bench => "@bench",
            Workspace::Cars => "@cars",
            Workspace::Career => "@career",
            Workspace::Mod => "@mod",
            Workspace::Settings => "@settings",
            Workspace::Changes => "@changes",
            Workspace::Data => "@data",
            Workspace::Agents => "@agents",
            Workspace::Conflicts => "@conflicts",
            Workspace::Extensions => "@extensions",
            Workspace::Automation => "@automation",
            Workspace::Saves => "@saves",
            Workspace::Live => "@live",
        }
    }

    pub fn from_view(v: &str) -> Option<Workspace> {
        Workspace::ALL.into_iter().chain(Workspace::PAGES).find(|w| w.view() == v)
    }

    /// The pages that are not on the rail (opened by key, address or a button).
    pub const PAGES: [Workspace; 6] = [
        Workspace::Changes,
        Workspace::Data,
        Workspace::Agents,
        Workspace::Automation,
        Workspace::Conflicts,
        Workspace::Extensions,
    ];

    /// The rail's entry that shows lit while this is open: none for the pages that open over World (Changes, Data)
    /// without a rail entry of their own, so the rail does not claim World while a table is open.
    pub fn rail_lit(self) -> Option<Workspace> {
        match self {
            Workspace::Changes | Workspace::Data => None,
            w => Some(w.on_rail()),
        }
    }

    /// The rail's entry that Ctrl+PgDn / RB step from while this is open (Changes: World).
    pub fn on_rail(self) -> Workspace {
        match self {
            Workspace::Changes | Workspace::Data => Workspace::World,
            Workspace::Agents | Workspace::Conflicts | Workspace::Extensions | Workspace::Automation => Workspace::Mod,
            w => w,
        }
    }

    /// The workspace `step` places further down the rail (wrapping round), as Ctrl+PgDn / RB go.
    pub fn step(self, step: i32) -> Workspace {
        let n = Workspace::ALL.len() as i32;
        let i = Workspace::ALL.iter().position(|w| *w == self.on_rail()).unwrap_or(0) as i32;
        Workspace::ALL[(i + step).rem_euclid(n) as usize]
    }

    /// The workspace Ctrl+`key` opens.
    pub fn for_ctrl_key(key: &str) -> Option<Workspace> {
        Workspace::ALL.into_iter().chain(Workspace::PAGES).find(|w| w.ctrl_key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_order_and_keys() {
        let sections: Vec<_> = Workspace::ALL.iter().map(|w| w.section()).collect();
        assert_eq!(
            sections,
            [
                Section::Top,
                Section::Make,
                Section::Make,
                Section::Make,
                Section::Make,
                Section::Make,
                Section::Make,
                Section::Make,
                Section::Make,
                Section::Make,
                Section::Make,
                Section::Share,
                Section::Run,
                Section::Bottom
            ]
        );
        let keys: Vec<_> = Workspace::ALL.iter().map(|w| w.ctrl_key()).collect();
        for (i, k) in keys.iter().enumerate() {
            assert!(!keys[..i].contains(k), "Ctrl+{k} twice");
        }
        // The shipped workspaces' keys are fixed: a later workspace takes a new one.
        assert_eq!(Workspace::for_ctrl_key("2"), Some(Workspace::World));
        assert_eq!(Workspace::for_ctrl_key("3"), Some(Workspace::Races));
        assert_eq!(Workspace::for_ctrl_key("0"), Some(Workspace::Mod));
        assert_eq!(Workspace::for_ctrl_key("4"), Some(Workspace::Browser));
        assert_eq!(Workspace::for_ctrl_key("5"), Some(Workspace::Runs));
        assert_eq!(Workspace::for_ctrl_key("6"), Some(Workspace::Looks));
        assert_eq!(Workspace::for_ctrl_key("7"), Some(Workspace::Hud));
        assert_eq!(Workspace::for_ctrl_key("8"), Some(Workspace::Bench));
        assert_eq!(Workspace::for_ctrl_key("9"), Some(Workspace::Cars));
        assert_eq!(Workspace::for_ctrl_key("."), Some(Workspace::Live));
    }

    #[test]
    fn stepping_wraps() {
        assert_eq!(Workspace::Home.step(1), Workspace::World);
        assert_eq!(Workspace::Races.step(1), Workspace::Looks);
        assert_eq!(Workspace::Looks.step(1), Workspace::Browser);
        assert_eq!(Workspace::Home.step(-1), Workspace::Settings);
        assert_eq!(Workspace::Mod.step(1), Workspace::Live);
        assert_eq!(Workspace::Live.step(1), Workspace::Settings);
        assert_eq!(Workspace::Settings.step(1), Workspace::Home);
    }

    #[test]
    fn views_start_with_at() {
        for w in Workspace::ALL {
            assert!(w.view().starts_with('@'));
            assert_eq!(Workspace::from_view(w.view()), Some(w));
        }
    }
}
