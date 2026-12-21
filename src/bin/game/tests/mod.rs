use crate::*;

// The test kit for the harness's own test modules (src/bin/game/dev/).
#[path = "../../../../tests/common/mod.rs"]
pub(crate) mod testkit;
mod basics;
#[cfg(test)]
mod online_e2e;
pub(crate) mod trial_parity;
mod server_boards;
mod trials_e2e;

/// How long a test with a game and a verified-play server in one process lets either end be silent. The waits of the
/// connection are wall clock (QUIC's idle time, the client's read waits, the server's sign-in and idle times), and a
/// machine that does not run the test process for a while (a loaded gate, a debugger) stops both ends at once, which a
/// lost server cannot be told from. The tests give them minutes; a test of the lost server itself does not use this.
pub(crate) const PATIENCE: std::time::Duration = std::time::Duration::from_secs(600);

/// A verified-play server's limits for a test of the above kind.
pub(crate) fn patient_server() -> ob_server::verified::VpConfig {
    ob_server::verified::VpConfig {
        sign_in_timeout: PATIENCE,
        idle_timeout: PATIENCE,
        quic_idle: PATIENCE,
        ..ob_server::verified::VpConfig::default()
    }
}

/// `config` with the game's waits given [`PATIENCE`].
pub(crate) fn patient(mut config: crate::trials::config::Config) -> crate::trials::config::Config {
    config.patience = Some(PATIENCE);
    config
}

/// Whether the online tests run with patient waits (the default of every test process, see [`calm_net`]).
static CALM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Every online test runs with both ends of its connections in this process, and the connections' waits are wall clock
/// (QUIC's idle time of 6 s, the server's hello and join steps, its wait for a closing connection to take the last
/// bytes). A machine that does not run the test process for a few seconds (a loaded gate) stops both ends at once, which
/// a lost peer cannot be told from, and the test fails with a closed connection or a join that ran out. So the process's
/// connections get [`PATIENCE`] (`ob_net::set_test_idle`, [`patient_cfg`]); the tests of the lost peer itself take
/// [`real_timing`]. Called by `Game::new`, once.
pub(crate) fn calm_net() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        ob_net::set_test_idle(Some(PATIENCE));
        ob_net::verified::set_test_witness_stall(Some(PATIENCE));
        CALM.store(true, std::sync::atomic::Ordering::SeqCst);
    });
}

/// `config` with the server's waits for the joiners and for a closing connection given patience (as they are in a test
/// process with [`calm_net`], unless the test asked for [`real_timing`]).
pub(crate) fn patient_cfg(mut config: ob_server::ServerConfig) -> ob_server::ServerConfig {
    // Tests with bots and no `Game` start their server here first.
    calm_net();
    if CALM.load(std::sync::atomic::Ordering::SeqCst) {
        config.hello_timeout_us = PATIENCE.as_micros() as u64;
        config.join_cap_us = PATIENCE.as_micros() as u64;
        config.close_wait_us = 10_000_000;
        config.close_linger_us = 300_000;
    }
    config
}

/// While it lives the process's connections have the product's own waits again (QUIC's 6 s idle time, the server's
/// 5 s hello): a test of a lost or stalled peer takes it after the serial lock, as the closing of the connection is the
/// thing it looks at. Dropping it restores [`calm_net`]'s patience.
pub(crate) struct RealTiming;

pub(crate) fn real_timing() -> RealTiming {
    calm_net();
    ob_net::set_test_idle(None);
    ob_net::verified::set_test_witness_stall(None);
    CALM.store(false, std::sync::atomic::Ordering::SeqCst);
    RealTiming
}

impl Drop for RealTiming {
    fn drop(&mut self) {
        ob_net::set_test_idle(Some(PATIENCE));
        ob_net::verified::set_test_witness_stall(Some(PATIENCE));
        CALM.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

thread_local! {
    /// When this test thread last stepped a game, the stalls it lived through, and when the last one ended.
    static LAST_STEP: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    static STALLED_FOR: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
    static STALLED_AT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// A game is about to step. A gap of over a second since the thread's last step means the test process was not run (a
/// loaded machine, a debugger) or a step took that long: the game's own wall-clock waits for the server (the Server
/// Lobby's, the look-up's, the world entry's, the host's silence) would count it against a server that was stopped too.
/// The gap is noted ([`stall_credit`], [`just_stalled`]).
pub(crate) fn note_step() {
    if !CALM.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let now = std::time::Instant::now();
    if let Some(last) = LAST_STEP.with(|l| l.replace(Some(now))) {
        let gap = now.saturating_duration_since(last);
        if gap > std::time::Duration::from_secs(1) {
            STALLED_FOR.with(|s| s.set(s.get() + gap));
            STALLED_AT.with(|s| s.set(Some(now)));
        }
    }
}

/// The time this thread's test has lived through in stalls: added to a wall-clock wait of the game's.
pub(crate) fn stall_credit() -> std::time::Duration {
    STALLED_FOR.with(|s| s.get())
}

/// A stall ended a moment ago: what a server was silent about for the length of it is not yet a lost server.
pub(crate) fn just_stalled() -> bool {
    STALLED_AT.with(|s| s.get()).is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(4))
}

/// A test's wait for something to happen while it steps the game: a budget of wall time that does not run during a stall
/// of the test process. A gap between two looks at it longer than [`Wait::GAP`] (the process was not run, or a step took
/// long on a loaded machine) counts as that much, so a wait of 10 s still lets the game and the server take 10 s of
/// steps, whatever the machine does between them. A wait that never ends still ends, after the budget of steps.
pub(crate) struct Wait {
    left: std::time::Duration,
    last: std::time::Instant,
}

impl Wait {
    /// The longest gap between two looks that counts as it is.
    pub(crate) const GAP: std::time::Duration = std::time::Duration::from_millis(250);

    pub(crate) fn secs(secs: u64) -> Wait {
        Wait::of(std::time::Duration::from_secs(secs))
    }

    pub(crate) fn secs_f(secs: f64) -> Wait {
        Wait::of(std::time::Duration::from_secs_f64(secs))
    }

    pub(crate) fn of(budget: std::time::Duration) -> Wait {
        Wait { left: budget, last: std::time::Instant::now() }
    }

    /// Whether the budget is used up (each look takes the time since the last one, at most [`Wait::GAP`]).
    pub(crate) fn out(&mut self) -> bool {
        let now = std::time::Instant::now();
        let gap = now.saturating_duration_since(self.last).min(Wait::GAP);
        self.last = now;
        self.left = self.left.saturating_sub(gap);
        self.left.is_zero()
    }
}

#[cfg(test)]
mod online_drift;
// #791: a tuned car's look reaches the others, and what they do not know is the stock part.
#[cfg(test)]
mod online_look;
// #767: a busy player stays in its career race while the room races.
#[cfg(test)]
mod online_busy;
mod lobby_results;
#[cfg(test)]
mod online_career;
mod online_career_picker;
// #788: a counted online race pays out as the offline career event.
mod online_career_apply;
mod online_save_safety;
// Spike #741: the room's race loaded from the front end.
#[cfg(test)]
mod online_front_end;
mod lan_create;
// #764: internet lobbies in the LAN tab, on a lobby server.
#[cfg(test)]
mod lan_internet;
mod lan_lobby;
mod servers;
mod online_main;
mod server_lobby;
mod hub_chat;
mod report;
#[cfg(test)]
mod online_world;
#[cfg(test)]
mod lan_room;
// #754: the lobby's failure cases (wrong code, full room, host gone) and its screens with online off.
mod lan_lobby_checks;
// #754 (from #752): the lobby session's failure cases through the screens, each with a dialog of its own.
mod lan_lobby_failures;
mod room_chat;
mod lan_quick;
mod world_chat;
mod lan_room_host;
// #751: the race from the lobby: start, leave, end.
#[cfg(test)]
mod online_lobby_race;
mod online_server;
mod online_session;
mod dyno_audio;
mod engine_assign;
mod own_engine;
mod encounters;
// Free roam's encounter racers loaded ahead in the menus.
#[cfg(test)]
mod encounters_ahead;
// The Enhanced effects on ticks.
#[cfg(test)]
mod enh_ticks;
mod fe_real_time_clock;
mod fe_ticks;
mod frontend;
mod text_entry;
#[cfg(test)]
mod game_side_fixes;
mod hud_texture_list;
#[cfg(test)]
mod impact_shake;
#[cfg(test)]
mod native_dialogs;
#[cfg(test)]
mod native_fe_part2;
#[cfg(test)]
mod paint_shop_layers;
#[cfg(test)]
mod intro_skip_grid;
#[cfg(test)]
mod menu_repeat;
mod pad_navigation;
#[cfg(test)]
mod countdown_brake;
mod countdown_timing;
#[cfg(test)]
mod human_road_path;
#[cfg(test)]
mod outrun_leader_goal;
#[cfg(test)]
mod race_status_clock;
#[cfg(test)]
mod career_playtest;
#[cfg(test)]
mod career_stages_1_2;
mod part_group_owned_bits;
// Photo mode's picture in every window format.
mod photo_formats;
mod outrun_road_gap;
mod free_purge;
mod hood_shift_volume;
mod keep_view_after_drift;
mod physics_ai;
mod race_route;
// A map mod's roads: opponents, traffic and the GPS on an added road.
#[cfg(test)]
mod road_edits;
// The crash camera in free roam.
#[cfg(test)]
mod roam_crash_camera;
mod wall_top_speed;
#[cfg(test)]
mod rival_pace;
mod rivals_ahead;
// Restart and Next Race: the same field raced again.
#[cfg(test)]
mod race_again;
#[cfg(test)]
mod rumble_feed;
#[cfg(test)]
mod kb_steer;
#[cfg(test)]
mod rate;
mod replay;
mod replay_steps;
mod rng;
mod saves_shops;
mod scene_audio;
mod moved_places;
mod districts;
mod scenes;
// A tick's settings and a frame's (docs/developing/frame-settings.md).
#[cfg(test)]
mod sample_mask_driver;
mod settings_moments;
// The tick snapshots.
mod snapshots;
// The draw's clocks.
mod draw_clocks;
mod post_race_pacing;
// The garage's own scene between ticks.
mod garage_between;
mod garage_memory;
mod garage_drag;
mod garage_lot_turn;
mod garage_trunk_steps;
// The garage scenes draw no weather.
mod garage_drive_ticks;
mod garage_weather;
// The track-map widgets on the tick.
mod map_widget;
// The environment cube on ticks.
mod env_ticks;
// The enhancement effects on ticks.
mod tick_effects;
// The cars' ground effects (tyre smoke, spray, bottom-out).
#[cfg(test)]
mod ground_effects;
// The fog's and the rain's faster passes against their plain forms.
#[cfg(test)]
mod fog_rain_paths;
// The streak buffer on ticks.
mod streak_ticks;
// No program made in a drawn frame after a load or a settings change.
#[cfg(test)]
mod first_use;
// A world kept for the next drive draws what a fresh load draws.
#[cfg(test)]
mod kept_world;
// Light Probes' arrival burst: one wait for the GPU, the same field.
#[cfg(test)]
mod probe_burst;
#[cfg(test)]
mod race_dialog_movies;
// The waits log's hooks (docs/developing/waits-log.md).
#[cfg(test)]
mod waits_log;
// The start's and the menus' waits (docs/original/start-and-menus.md).
#[cfg(test)]
mod start_and_menus;
// The floating-point control state is checked at the start of every tick (#702).
#[cfg(test)]
mod float_env_tick;
#[cfg(test)]
pub(crate) mod test_isolation;
mod traffic;
mod traffic_paused_coast;
// The traffic parity harness (docs/traffic-harness.md).
mod traffic_harness;
#[cfg(test)]
mod visuals;
#[cfg(test)]
mod reported_issues;
#[cfg(test)]
mod dyno_entry;
// The manual gearbox through the player's keys and controller.
#[cfg(test)]
mod manual_gears;
mod stability_control;
// Controls in a race's pause (Controller extra).
#[cfg(test)]
mod pause_controls;
// The map editor and custom races (docs/modding/map-editor.md).
#[cfg(test)]
mod map_editor;
// Saved races in Quick Race (docs/modding/saved-races.md).
#[cfg(test)]
mod saved_races;
