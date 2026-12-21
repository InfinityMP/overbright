use crate::*;

impl Game {
    pub(super) fn icons_key(&mut self, key: Key, now: f32) -> Result<()> {
        let Mode::Menu(Menu::Icons(m, kind)) = &mut self.mode else { unreachable!() };
        let kind = *kind;
        let at = m.selected;
        // FORWARD is playing: input is off until its end (0x52FC00).
        if m.forward.is_some() {
            return Ok(());
        }
        // Back on the Online Main Menu asks the Logoff question (inferred, see menus/online_main.rs).
        if key == Key::Back && kind == MenuKind::OnlineMain {
            self.online_logoff_question();
            return Ok(());
        }
        if key == Key::Back {
            if self.back_plays_forward(kind) && !crate::dev_hooks::instant_forward() {
                if let Mode::Menu(Menu::Icons(m, _)) = &mut self.mode {
                    m.forward = Some((now, None));
                }
                return Ok(());
            }
            return self.icons_back(kind, at);
        }
        if kind == MenuKind::Graphics && key == Key::Button1 {
            return self.graphics_cancel_key();
        }
        if kind == MenuKind::VinylLayer && matches!(key, Key::LTrigger | Key::RTrigger | Key::Button1) {
            return self.vinyl_layer_key(key);
        }
        let action = m.key(key, now);
        if kind == MenuKind::Main {
            self.fe.main_selection = m.selected + 1;
        }
        if kind == MenuKind::PostRace {
            self.race_flow.post_race_selection = m.selected + 1;
        }
        if let Some(action) = action {
            // Accept plays the Event Handler's FORWARD where the package
            // answers 0x0C407210 with it, and 0x543D50 acts on its end
            // (`IconMenu::forward`, `icon_forward_tick`), except for a
            // direct option (+0x45, `DIRECT_OPTIONS`), whose screen gets
            // accept at once; the Car Shop's own handler waits for the end
            // with its direct options too (observed under Wine, 60 fps:
            // Body Shop 7 frames after the key). A locked option only
            // sounds WRONG.
            let icon = match &self.mode {
                Mode::Menu(Menu::Icons(m, _)) => m.options.get(m.selected).map(|o| o.icon),
                _ => None,
            };
            let forward = (self.game_data.assets.package(kind.package()).is_some_and(screens::accept_plays_forward)
                && (kind == MenuKind::CustomizeCategory
                    || !icon.is_some_and(|i| screens::DIRECT_OPTIONS.contains(&i))))
                || self.perf_category_accept_forward();
            if forward && action != Action::Unavailable && !crate::dev_hooks::instant_forward() {
                if let Mode::Menu(Menu::Icons(m, _)) = &mut self.mode {
                    m.forward = Some((now, Some(action)));
                }
                return Ok(());
            }
            self.act(action, kind)?;
        }
        Ok(())
    }

    /// Whether Back on this shop menu plays its Event Handler's FORWARD
    /// and leaves on the script's 0xE1FDE1D1 (140 package ms) instead of at
    /// once. Traced per handler: each answers 0x911AB364 with
    /// 0x537C70(package, 0x47FF4E7C, FORWARD, 1) (unless 0x537D50 finds it
    /// playing) and runs 0x55BE00 (back to the screen before) when
    /// 0xE1FDE1D1 arrives with +0x13C = 0x911AB364:
    /// UI_ChooseCustomizeCategory 0x55E530, UI_ChooseVinylLayer 0x56AB10,
    /// UI_ChooseRimBrand 0x55F090 (0x55F1D0 / 0x55F243); outside a career
    /// shop (0x83898C ≠ 0, where they ask 0xD76E0B5A instead)
    /// UI_ChoosePerformanceCategory 0x55C530 (+0x152) and
    /// UI_ChoosePaintCategory 0x562C60 when no setup is pending (0x8389C8
    /// empty; else it asks 0x511CCA10). The package's FORWARD fades the
    /// strip, title and frame (0xAADD0187 → their 0xBCBFCC87, 100 ms).
    /// Observed under Wine at 60 fps: Back on the Car Shop fades it over six
    /// frames and Customize Car Select fades in after it. The performance
    /// package screen's Event Handler answers 0x911AB364 with FORWARD too;
    /// its screen's handler is not traced, the leave on FORWARD's end is
    /// **observed** (Wine: the same six-frame fade, then the categories).
    /// Parts browsers (UI_GenericParts_Browser and the others) are not icon
    /// menus: their Back is `PartsBrowser`'s.
    pub(crate) fn back_plays_forward(&self, kind: MenuKind) -> bool {
        match kind {
            MenuKind::CustomizeCategory | MenuKind::VinylLayer | MenuKind::RimBrand | MenuKind::PerfPackage => true,
            MenuKind::PerfCategory => !self.career_shop(),
            MenuKind::Graphics => !self.career_shop() && self.shop.setup.is_empty(),
            _ => false,
        }
    }

    /// UI_ChoosePerformanceCategory's accept (0x55C530 on 0x0C407210): its
    /// Event Handler does not answer accept, the screen's code plays FORWARD
    /// itself (0x51FD20, 0x537C70(…, FORWARD, 1), +0x150 = 1) and runs the
    /// option (0x55BD70) on its 0xE1FDE1D1, for any option not locked
    /// (+0x22) — except the last option in a career shop (0x527710 with
    /// 0x850078 = 1 and 0x83898C = 0), which only masks the input
    /// (0x53B640).
    fn perf_category_accept_forward(&self) -> bool {
        let Mode::Menu(Menu::Icons(m, MenuKind::PerfCategory)) = &self.mode else { return false };
        let last = m.selected + 1 >= m.options.len();
        !(last && self.career_shop())
    }

    /// Back on an icon strip: the screen it goes back to, by kind.
    pub(crate) fn icons_back(&mut self, kind: MenuKind, at: usize) -> Result<()> {
        self.mode = match kind {
            MenuKind::Main => return Ok(()),
            // UI_OptionsMain's Back (0x4B6010): with save
            // prompts on, the save point (0x4A3100 mode 0x2042)
            // when the profile changed since the Options opened
            // or the prompts option did; the snapshot dropped.
            // **Verified** under Wine (a volume changed: "Are you
            // sure you want to save the profile named NAME?").
            // With no profile the same save point's operation 0x40
            // asks "Would you like to create a new profile?"
            // (0x4F33A0 → 0x4E8D30(2)); mode 0x2042's low nibble 2
            // switches to UI_Main whatever the answer (0x4A31D0 →
            // 0x537990). **Observed** under Wine (L2, No Profile,
            // a volume changed): the question; No → the main menu;
            // Yes → the name → "Are you sure you want to save the
            // profile named NAME?" → No → the main menu, NAME.
            MenuKind::Options => {
                let home = self.options_home();
                let prompts = self.settings.save_prompts;
                let entry = self.fe.options_settings.take();
                let changed = prompts
                    && (self.changed_since_snapshot()
                        || (self.profile.is_none() && entry.is_some_and(|e| e != self.settings)));
                self.drop_snapshot();
                if prompts && (changed || self.fe.options_prompts != prompts) {
                    if self.profile.is_none() {
                        self.save_point_create(AfterSave::Menu(home));
                    } else {
                        self.save_point(false, AfterSave::Menu(home))?;
                    }
                    return Ok(());
                }
                self.icon_menu(home)
            }
            MenuKind::SavedRaces => self.leave_saved_races(),
            // Back to the Online Race modes (the pick goes on: `picking` stays set).
            MenuKind::OnlineCareer => self.icon_menu(MenuKind::QrMode),
            MenuKind::RemovedPlayers | MenuKind::ChallengePlayers | MenuKind::ReportPlayers => self.icon_menu(MenuKind::ExplorePause),
            MenuKind::Trials => self.icon_menu(self.trials_home()),
            MenuKind::RankTrials => self.icon_menu(MenuKind::OnlineMain),
            MenuKind::Infinity => self.infinity_back(),
            MenuKind::TrialActions => self.icon_menu(MenuKind::Trials),
            MenuKind::TrialCars if self.trials.as_ref().is_some_and(|t| t.ghost.is_some()) => self.trial_board_mode(),
            MenuKind::TrialCars => self.icon_menu(MenuKind::TrialActions),
            // The host's Online Race pick goes back to the pause menu it came from.
            // Create Game's Race Mode Select (#748) goes back to its name box.
            MenuKind::QrMode if self.lan_creating() => self.lan_create_back_to_name(self.now()),
            // A challenge's race pick goes back to the players to challenge (#779).
            MenuKind::QrMode if self.online_play.picking && self.online_play.challenges.picking_for.take().is_some() => {
                self.online_play.picking = false;
                self.icon_menu(MenuKind::ChallengePlayers)
            }
            MenuKind::QrMode if std::mem::take(&mut self.online_play.picking) => self.icon_menu(MenuKind::ExplorePause),
            // (OnlineMain asks the Logoff question in `icons_key`.)
            MenuKind::Career | MenuKind::QrMode | MenuKind::Profile | MenuKind::OnlineMain => self.icon_menu(MenuKind::Main),
            MenuKind::Rewards => self.icon_menu(MenuKind::Crib),
            MenuKind::Covers(_) | MenuKind::SignedSponsors => self.icon_menu(MenuKind::Rewards),
            MenuKind::Dyno => {
                let yes = Mode::Menu(Menu::LotDeal(LotDeal::QuitTuning));
                let q = self.quit_tuning_question();
                dialog_over(self.ask(q, yes, self.icon_menu(MenuKind::Dyno)), true, None)
            }
            MenuKind::Tuning => self.icon_menu(MenuKind::Dyno),
            // 0x911AB364 in 0x55A750: with no mode chosen
            // "Quit to Garage?", else back to the dyno menu.
            MenuKind::TuneMode if self.dyno.tuning_mode == 0xFF => {
                let yes = Mode::Menu(Menu::LotDeal(LotDeal::QuitTuning));
                let q = self.quit_tuning_question();
                // StartDim at 0x55A90F (no event: unchanged).
                dialog_over(self.ask(q, yes, self.icon_menu(MenuKind::TuneMode)), true, None)
            }
            MenuKind::TuneMode => self.icon_menu(MenuKind::Dyno),
            // Leaving Customize: the set-aside profile back,
            // and the car customized becomes the main menu's
            // (0x55BE00 → 0x521110: 0x83AAB8[player] = its
            // name; the block is saved with the profile).
            MenuKind::CustomizeCategory if self.shop.garage_parts && self.save_flow.customize.is_none() => {
                self.shop.garage_parts = false;
                self.crib_menu_on(Action::ChangeParts)
            }
            MenuKind::CustomizeCategory => match self.customize_category_back()? {
                Some(mode) => mode,
                None => return Ok(()),
            },
            // UI_CareerCrib's Back (0x911AB364 in 0x4AF3A0, 0x4AF59F):
            // the pad masks off (0x537960), then GenericDialog_SMALL with
            // No focused and StartDim: opened by the career start
            // (0x836324) "Are you sure you want to quit to the main
            // menu?" (0xCB5E3178, Yes 0x30ED2368, as Back to Main Menu
            // 0x4AF7D0), else "Return to Explore Mode?" (0x60B42AFB, Yes
            // 0x451E768E, as Return to Explore Mode 0x4AF630).
            MenuKind::Crib => {
                let action = if self.fe.crib_from_start { Action::MainMenu } else { Action::Explore };
                return self.act(action, kind);
            }
            // The pause sits over the running city: Back resumes it (no
            // track load).
            MenuKind::ExplorePause => {
                self.back_to_city()?;
                return Ok(());
            }
            // 0x4A7D60 on Back (0x911AB364 → 0xE1FDE1D1):
            // UI_Pause.fng (UI_PerformanceDyno_MAIN in a test
            // run, 0x89E7E6).
            MenuKind::PauseOptions(true) if self.sim.paused_race.as_ref().is_some_and(|r| r.test.is_some()) => {
                self.icon_menu(MenuKind::Dyno)
            }
            MenuKind::PauseOptions(race) => {
                self.icon_menu(if race { MenuKind::RacePause } else { MenuKind::ExplorePause })
            }
            MenuKind::RacePause => match self.sim.paused_race.take() {
                Some(r) => Mode::Race(r),
                None => self.icon_menu(MenuKind::Main),
            },
            MenuKind::PostRace => return Ok(()),
            // UI_Sponsorship_new's Back (0x4C138C: its 0x47FF4E7C
            // script, then 0x4C1445 → 0x4C0020): UI_SponsorPopup again.
            MenuKind::Sponsor => {
                self.chain_back(self.now());
                return Ok(());
            }
            // Back to the body shop on rims (0x839BC0).
            // UI_ChoosePerformanceCategory's Back (0x911AB364
            // in 0x55C530): in a career shop (0x83898C = 0)
            // "Are you sure you wish to exit back to Explore
            // Mode?" first (`shop_exit_question`, 0x55C715).
            MenuKind::PerfCategory if self.shop.garage_parts => self.storage_menu(1),
            MenuKind::PerfCategory => {
                if self.career_shop() {
                    // The strip stays on its entry under the
                    // question (Wine: Turbo).
                    let again = self.perf_category_menu(at);
                    self.shop_exit_question(again)
                } else {
                    self.leave_shop()?;
                    return Ok(());
                }
            }
            MenuKind::Graphics => {
                self.leave_graphics()?;
                return Ok(());
            }
            MenuKind::VinylLayer => self.graphics_menu(1),
            MenuKind::PerfPackage => {
                let at = ob_assets::performance::CATEGORIES.iter().position(|c| c.0 == self.shop.perf_category).unwrap_or(0);
                self.perf_category_menu(at)
            }
            MenuKind::RimBrand => {
                let at = screens::BODY_SHOP_CATEGORIES.iter().position(|c| c.0 == 0x1D).unwrap_or(0);
                self.new_parts_browser(at)
            }
        };
        Ok(())
    }

    /// The graphics shop's Cancel Changes (Button1).
    fn graphics_cancel_key(&mut self) -> Result<()> {
        let Mode::Menu(Menu::Icons(m, _)) = &mut self.mode else { unreachable!() };
        // Cancel Changes (0xC519BFC0, not on the setup option):
        // "Would you like to cancel changes to your vinyl /
        // decal / paint setup?" (0x6EE64972, 0x449A9DD9,
        // 0x1A311489), Yes → 0x561A50 by the option's kind.
        let at = m.selected;
        let cancel = match at {
            0 => Some((2, 0x1A31_1489)),
            1 => Some((0, 0x6EE6_4972)),
            2 => Some((1, 0x449A_9DD9)),
            _ => None,
        };
        if let Some((kind_of, question)) = cancel {
            let (yes, no) = self.yes_no();
            let (a, b) = (self.graphics_menu(at), self.graphics_menu(at));
            self.mode = self.setup_dialog(question, vec![(yes, Some(SetupStep::Cancel(kind_of)), a), (no, None, b)]);
        }
        Ok(())
    }

    /// The vinyl layers' Change Color (Button1) and Reorder Layers (triggers).
    fn vinyl_layer_key(&mut self, key: Key) -> Result<()> {
        let Mode::Menu(Menu::Icons(m, _)) = &mut self.mode else { unreachable!() };
        let at = m.selected;
        let layer = 0x40 + at as u8;
        let unique = self.fitted_unique() || self.setup_unique();
        if key == Key::Button1 {
            // Change Color (0xC519BFC0): a vinyl that takes
            // colours, no unique one on.
            let vinyl =
                self.effective(layer).filter(|&v| self.part_attr(0x40, v, graphics::REMAP).is_some_and(|r| r != 0));
            if let (Some(v), false) = (vinyl, unique) {
                self.shop.vinyl_layer = layer;
                self.shop.vinyl = Some(v);
                self.shop.vinyl_pending.clear();
                self.mode = self.vinyl_colours(0);
            }
            return Ok(());
        }
        // Reorder Layers (0x9803F6E2 → 0x5632A0): the layer's
        // vinyl swaps with the one below (left trigger) or
        // above, never with a unique one on; the selection
        // follows it.
        let other =
            if key == Key::RTrigger { (layer < 0x43).then(|| layer + 1) } else { (layer > 0x40).then(|| layer - 1) };
        let movable = self.fitted(layer).is_some() || self.shop.setup.get(layer).is_some_and(|h| h != 0);
        if let (Some(o), true, false) = (other, movable, unique) {
            let installed = self.profile.as_ref().map(|p| p.installed.clone()).unwrap_or_default();
            self.shop.setup.swap_layers(layer, o, &|s| installed.get(&s).copied());
            self.mode = self.vinyl_layer_menu((o - 0x40) as usize);
        }
        Ok(())
    }

    /// Back from Customize's categories: the set-aside profile back and the car kept;
    /// the screen to show, or None when a save point or the car select took over.
    fn customize_category_back(&mut self) -> Result<Option<Mode>> {
        let mut no_profile_car = None;
        if let Some(p) = self.save_flow.customize.take() {
            let custom = std::mem::replace(&mut self.profile, p);
            if self.profile.is_none() {
                no_profile_car = custom.as_ref().map(|c| career::MyCar {
                    id: career::tuned_car_id(0),
                    car: c.car.clone(),
                    installed: c.installed.clone(),
                    perf: c.perf.clone(),
                });
            }
            if let (Some(c), Some(p)) = (custom, self.profile.as_mut()) {
                // The record takes the session's car; 0x521110:
                // a record the session made that is still the
                // stock car is freed and player 0's car is the
                // stock one again. 0x50E900 compares the handling
                // blocks first (0x5B5360 → 0x4FDD90, so the
                // performance parts count) and then the 0xAA part
                // slots: a car with only performance parts stays
                // (observed under Wine, the Engine Street Package
                // on a stock 206 / Lancer).
                match self.save_flow.customize_car.take() {
                    Some((k, true)) if c.installed.is_empty() && c.perf.is_empty() => {
                        p.my_cars[k] = None;
                        p.menu_car_id = Some(career::stock_id(&c.car));
                    }
                    Some((k, _)) => {
                        if let Some(m) = p.my_cars.get_mut(k).and_then(Option::as_mut) {
                            m.installed = c.installed.clone();
                            m.perf = c.perf.clone();
                        }
                    }
                    None => {}
                }
                p.menu_car = Some((c.car, c.installed));
                p.commit()?;
            }
        }
        // 0x55BE00 back to UI_QRCarSelect: 0x52A4D0 sets
        // the session latch 0x838540; from Quick Race
        // (0x83898C = 2) a change asks first (0x4A3100
        // mode 0x2042); main-menu Customize goes back to
        // its car select (0x5377B0).
        // No profile: the memory state against the
        // session's start (the record 0x521110 frees
        // when every part is stock compares equal).
        let entry = self.save_flow.customize_entry.take();
        let changed = self.changed_since_snapshot()
            || no_profile_car
                .as_ref()
                .is_some_and(|c| entry.is_some_and(|e| e != (c.installed.clone(), c.perf.clone())));
        self.save_flow.customize_changed |= changed;
        if self.quick.customize.is_some() {
            // With no profile the save point (0x2042)
            // asks to create one; the answer goes on to
            // the car select either way (mode 2), and a
            // profile made keeps the car (**observed**
            // under Wine, L2: Quick Race → 206 →
            // Customize → a front bumper → Back → Yes →
            // NAME → No: the car select on the tuned 206
            // at the list's end, NAME current).
            if changed && self.profile.is_none() {
                self.save_flow.pending_car = no_profile_car;
                self.save_point_create(AfterSave::CarSelect);
            } else if changed {
                self.save_point(false, AfterSave::CarSelect)?;
            } else {
                self.go_on(AfterSave::CarSelect)?;
            }
            return Ok(None);
        }
        Ok(Some(self.customize_select()))
    }
}
