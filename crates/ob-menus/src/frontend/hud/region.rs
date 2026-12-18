//! Pieces of [`Hud::quads`], called in its order (see there).

use super::*;

/// The region-name element's object (0x4F4E70, HUD +0x74).
const MESSAGE: &str = "Region_Message";

impl Hud {
    /// A city start builds the player and its HUD anew (the element's +0x24 is 0 again, its object hidden until the next
    /// name): the neighbourhood the player starts in is shown again, also when it is the one shown last (**verified** in
    /// the original under Wine: after a shop, after a race and on Resume Career).
    pub fn new_city(&mut self) {
        self.region_last = 0;
        self.region_text = None;
        self.state.scripts.remove(&fe_hash(MESSAGE));
    }

    /// 0x4A9E70, the region-name element's update: with its feature on (low 0x1), a neighbourhood hash (player
    /// +0x9B8, [`Input::region`]) that is not 0 and not the last one shown (element +0x24) prints its string "%s"
    /// (0x4FFA80, 0x537BF0), shows the object (0x50CA50), runs ZoomIn (0x51CF80) and is remembered. With the
    /// feature off the object is hidden (the masks). The element exists in career free roam only (0x4F90EA).
    pub(super) fn region_name(&mut self, f: &QuadsFrame<'_>) {
        let QuadsFrame { assets, input, lo, now, .. } = *f;
        if lo & 0x1 == 0 || !input.career || input.racing {
            return;
        }
        if input.region != 0 && input.region != self.region_last {
            self.region_text = Some(assets.strings.get(input.region).unwrap_or("").to_string());
            self.state.run(fe_hash(MESSAGE), "ZoomIn", now);
            self.region_last = input.region;
        }
        if let Some(t) = &self.region_text {
            self.state.text.insert(fe_hash(MESSAGE), t.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_formats::formats::hash::bin_hash;

    /// 0x4A9E70 on the game's own package and strings: the title comes once per neighbourhood, at the update that
    /// sees the new hash, and no other HUD shows it.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_districts_name_shows_once_when_it_changes() {
        let assets = Assets::load(&crate::testkit::game_root()).unwrap();
        let (a, b) = (bin_hash("NEIGHBOURHOOD_AIRPORT"), bin_hash("NEIGHBOURHOOD_HOTELS"));
        let words = |h: u32| assets.strings.get(h).unwrap().to_string();
        let start = |h: &Hud| h.state.scripts.get(&fe_hash(MESSAGE)).map(|s| s.1);
        let input = |region| Input { career: true, region, ..Default::default() };
        let mut hud = Hud::default();
        hud.step(&assets, &input(0), 0.0);
        assert_eq!((hud.text_of(MESSAGE), start(&hud)), (None, None), "no neighbourhood yet");
        hud.step(&assets, &input(a), 100.0);
        assert_eq!(hud.text_of(MESSAGE), Some(words(a).as_str()));
        assert_eq!(start(&hud), Some(100.0));
        // The same one, or none, does not start it again.
        hud.step(&assets, &input(a), 200.0);
        hud.step(&assets, &input(0), 300.0);
        hud.step(&assets, &input(a), 400.0);
        assert_eq!(start(&hud), Some(100.0));
        hud.step(&assets, &input(b), 500.0);
        assert_eq!((hud.text_of(MESSAGE), start(&hud)), (Some(words(b).as_str()), Some(500.0)));
        // The explore map off (feature 0x1 clear): the change waits until it is on again.
        let mut off = input(a);
        off.options.map = false;
        hud.step(&assets, &off, 600.0);
        assert_eq!(start(&hud), Some(500.0));
        hud.step(&assets, &input(a), 700.0);
        assert_eq!(start(&hud), Some(700.0));
        // Another city start: the same neighbourhood is shown again.
        hud.new_city();
        hud.step(&assets, &input(0), 800.0);
        assert_eq!((hud.text_of(MESSAGE), start(&hud)), (None, None), "nothing shows before the zone is found");
        hud.step(&assets, &input(a), 900.0);
        assert_eq!((hud.text_of(MESSAGE), start(&hud)), (Some(words(a).as_str()), Some(900.0)));
        // A race and Quick Race's free run have no such element.
        for other in [Input { racing: true, clock: 5.0, ..input(a) }, Input { career: false, ..input(a) }] {
            let mut hud = Hud::default();
            hud.step(&assets, &other, 0.0);
            assert_eq!(hud.text_of(MESSAGE), None);
        }
    }
}
