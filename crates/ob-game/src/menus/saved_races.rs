//! Saved races in Quick Race (clone extra, docs/modding/saved-races.md): the race presets (`ob.race`,
//! `races/<id>.toml`) of the enabled mods and packs. The mode strip lists them only while at least one is
//! raceable; with none, Quick Race is the original's, entry for entry.
//!
//! A saved race runs as a Quick Race on its base track's set-up (the same borrowed career event a map test
//! run uses), with its own route. It is a Quick Race: it never files a win, adds a visit entry, pays or
//! writes a record into a career profile.
use crate::*;
use ob_assets::tools::map::SavedRace;
use ob_map::tools::map::format::RaceKind;

impl Game {
    /// The presets Quick Race offers: those whose base track exists and has a career event to borrow the
    /// set-up from. Empty with no mod or pack supplying one.
    pub(crate) fn saved_races(&self) -> Vec<SavedRace> {
        let career = &self.game_data.career;
        ob_assets::tools::map::saved_races()
            .into_iter()
            .filter(|s| career.tracks.contains_key(&s.race.track) && crate::flow::race_setup::map_race_event(career, &s.race).is_some())
            .collect()
    }

    /// The strip of saved races, in the Quick Race mode screen's package.
    pub(crate) fn saved_races_menu(&self) -> Mode {
        let races = self.saved_races();
        let names: Vec<String> = races.iter().map(|s| s.title().to_string()).collect();
        let modes: Vec<screens::QrMode> = races
            .iter()
            .map(|s| match s.race.kind {
                RaceKind::Circuit => screens::QrMode::Circuit,
                RaceKind::Sprint => screens::QrMode::Sprint,
                RaceKind::StreetX => screens::QrMode::StreetX,
                RaceKind::Drift => screens::QrMode::Drift,
            })
            .collect();
        if races.is_empty() {
            return self.icon_menu(MenuKind::QrMode);
        }
        let (options, extra) = screens::saved_races_menu(&names, &modes);
        let mut m = IconMenu::new(MenuKind::SavedRaces.package(), None, options, self.now());
        m.extra = extra;
        if let Some(at) = self.quick.saved.filter(|&i| i < m.options.len()) {
            m.selected = at;
        }
        Mode::Menu(Menu::Icons(m, MenuKind::SavedRaces))
    }

    /// Choose preset `i`: its route is put in the run and the career event its set-up is borrowed from is
    /// returned, for the car select. None: the preset is gone (the list changed) or cannot be raced.
    pub(crate) fn pick_saved_race(&mut self, i: usize) -> Option<usize> {
        let saved = self.saved_races().into_iter().nth(i)?;
        let career = &self.game_data.career;
        let checked = ob_map::tools::map::race::road_net(&self.game_data.root, career.tracks.get(&saved.race.track)?)
            .and_then(|net| ob_map::tools::map::race::check(&net, &saved.race).map_err(|(leg, why)| anyhow::anyhow!("leg {leg}: {why}")));
        if let Err(e) = checked {
            log::warn!("saved race {} of {} cannot be raced: {e:#}", saved.race.id, saved.folder);
            return None;
        }
        let event = crate::flow::race_setup::map_race_event(career, &saved.race)?;
        log::info!("saved race {} of {}: track {} (event {event})", saved.race.id, saved.folder, saved.race.track);
        self.sim.map_race = Some(saved.race);
        self.quick.saved = Some(i);
        self.quick.options = None;
        Some(event)
    }

    /// No preset chosen and no route of one in the run.
    pub(crate) fn clear_saved_race(&mut self) {
        if self.quick.saved.take().is_some() {
            self.sim.map_race = None;
        }
    }

    /// Leave the saved races for the Quick Race modes.
    pub(crate) fn leave_saved_races(&mut self) -> Mode {
        self.clear_saved_race();
        self.icon_menu(MenuKind::QrMode)
    }
}
