//! #784: a career with a room attached equals the career offline. One playthrough segment (the career bot's fixed
//! path, `dev::playthrough::career_segment`: an event of each local kind with drag, drift, URL and an outrun, a shop
//! purchase, the garage, a car lot, a sponsor pick, a story scene, an SMS, a magazine shoot, a World Map jump and an
//! autosave) runs twice with the same inputs: offline, and inside a room on a loopback server whose two other players
//! (bots) drive circles round the guest's car the whole time. Per tick its state hashes and at its end every file in
//! its data folder (the save, the options) must be the same, at 30, 60, 120 and 200 fps. The offline run opens no
//! socket (`ob_net::network_attempts_here`). The offline runs of the four rates equal each other too (tick hashes, files). The third run, online off against master's build, is the sim gate's
//! `--flow career` (scripts/perf/perf.sh, base against new).

use super::online_busy::Room;
use super::online_e2e::SERIAL;
use crate::dev::playthrough::{SEGMENT_COVERS, SegmentHooks, career_segment};
use crate::online_net::{Link, OnlineConfig, Role};
use crate::online_race::Stage;
use crate::*;
use crate::online_net::LocalCar;
use ob_net_proto::Activity;
use std::cell::RefCell;
use std::net::{IpAddr, Ipv4Addr};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// One tick's state: the root hash (`ob_world::state_hash`), the legacy columns (globals, player, race, rivals,
/// traffic) and every v2 column (`dev::state_hash`).
type Tick = (u64, [u64; 5], [u64; 9]);

struct Run {
    ticks: Vec<Tick>,
    /// Every file of the run's data folder (its path in the folder, its bytes): the career's save, the options.
    files: Vec<(String, Vec<u8>)>,
    covered: Vec<(&'static str, u64)>,
    /// Network attempts the run's own thread made.
    attempts: u64,
    /// Drawn frames in which the guest's game showed both other players' cars.
    seen_both: u64,
    frames: u64,
    /// Free roam frames (with the room's two cars drawn in `seen_both` of them), and the guest's own career race
    /// frames, in which nobody of the room may be shown (#785).
    roam_frames: u64,
    race_frames: u64,
}

/// A player of the room driving a circle of radius `r` round `centre` at 25 m/s.
fn circling(centre: Vec3, r: f32, t: f64, phase: f64) -> LocalCar {
    let a = t * f64::from(25.0 / r) + phase;
    let (s, c) = (a.sin() as f32, a.cos() as f32);
    let heading = a as f32 + std::f32::consts::FRAC_PI_2;
    let (hs, hc) = (heading * 0.5).sin_cos();
    LocalCar {
        position: [centre.x + r * c, centre.y + r * s, centre.z],
        orientation: [0.0, 0.0, hs, hc],
        velocity: [-25.0 * s, 25.0 * c, 0.0],
        rpm: 4500.0,
        speed: 25.0,
        gear: 3,
        throttle: 0.7,
        lights: 1,
        activity: Activity::FreeRoam,
        ..Default::default()
    }
}

fn files_under(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            files_under(&p, base, out);
        } else if let Ok(bytes) = std::fs::read(&p) {
            out.push((p.strip_prefix(base).unwrap_or(&p).display().to_string(), bytes));
        }
    }
}

/// The segment at `hz` on a thread of its own (its own data folder: the test sandbox is per thread); with `room`,
/// the guest joins that room first and its two other players drive round the guest's car the whole run.
fn segment(hz: u32, room: Option<Room>) -> (Run, Option<Room>) {
    std::thread::scope(|s| s.spawn(move || segment_here(hz, room)).join().expect("the segment's thread"))
}

fn segment_here(hz: u32, room: Option<Room>) -> (Run, Option<Room>) {
    let attempts0 = ob_net::network_attempts_here();
    let mut game = Game::new().unwrap();
    let online = room.is_some();
    let room = room.map(|r| Rc::new(RefCell::new(r)));
    if let Some(room) = room.as_ref() {
        let mut room = room.borrow_mut();
        let code = room.server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
        game.online_net_begin(OnlineConfig {
            name: "Guest".into(),
            role: Role::Join(ob_net::JoinTarget::Direct(code)),
            rendezvous: None,
            relay: true,
            connection_file: None,
        });
        // The guest's game is not stepped while it joins (the offline run has no ticks there either); its
        // connection is polled on its own.
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end && !game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online && n.player_count() == 3) {
            let _ = game.online_play.net.as_mut().unwrap().poll();
            room.pump();
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(game.online_play.net.as_ref().is_some_and(|n| n.player_count() == 3), "{hz} fps: all three are in the room");
    }
    let ticks: Rc<RefCell<Vec<Tick>>> = Rc::default();
    let seen = Rc::new(RefCell::new((0u64, 0u64, 0u64, 0u64)));
    let t0 = Instant::now();
    let hooks = SegmentHooks {
        tick: Box::new({
            let ticks = ticks.clone();
            move |g: &mut Game| {
                ticks.borrow_mut().push((g.root_hash(), crate::dev::state_hash::components(g), crate::dev::state_hash::components_v2(g)));
                Ok(())
            }
        }),
        frame: Box::new({
            let room = room.clone();
            let seen = seen.clone();
            move |g: &mut Game| {
                // The draw path's part for the remote players (`online_frame`, nothing without a feed).
                g.online_frame();
                let mut seen = seen.borrow_mut();
                seen.1 += 1;
                if let Some(room) = room.as_ref() {
                    anyhow::ensure!(g.online_play.stage == Stage::None, "{hz} fps: the guest was pulled into the room's race");
                    let centre = g.sim.drive.as_ref().map_or(Vec3::ZERO, |d| d.state.position);
                    let t = t0.elapsed().as_secs_f64();
                    let mut room = room.borrow_mut();
                    let (a, c) = (circling(centre, 12.0, t, 0.0), circling(centre, 18.0, t, 2.0));
                    room.ann.pump(Some(&a));
                    room.cid.pump(Some(&c));
                    // #785: in the guest's own career race nobody of the room is shown (no car, label, engine or minimap
                    // dot: all of them come from `cars`); in free roam both cars are.
                    match g.online_doing() {
                        crate::online_race::Doing::CareerRace => {
                            seen.3 += 1;
                            anyhow::ensure!(
                                g.online.cars.is_empty() && g.online.drawn().count() == 0 && g.remote_voices().is_empty(),
                                "{hz} fps: a remote player shown in the guest's own career race"
                            );
                            anyhow::ensure!(g.online.map_dots(centre).is_empty(), "{hz} fps: a remote dot in the own career race");
                        }
                        crate::online_race::Doing::FreeRoam => {
                            seen.2 += 1;
                            if g.online.drawn().count() == 2 {
                                seen.0 += 1;
                            }
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
        }),
    };
    let end = career_segment(&mut game, hz, Some(hooks), std::env::var_os("NFSU2_SEGMENT_LOG").is_some()).unwrap_or_else(|e| panic!("{e:#}"));
    if online {
        let net = game.online_play.net.as_ref().expect("still in the room");
        assert!(net.link == Link::Online && net.player_count() == 3, "{hz} fps: the guest stayed in the room to the end");
    }
    let dir = ob_menus::frontend::profiles::sandbox::enter(std::path::Path::new("unused: the thread's sandbox exists"));
    let mut files = Vec::new();
    files_under(&dir, &dir, &mut files);
    let (seen_both, frames, roam_frames, race_frames) = *seen.borrow();
    let run = Run {
        ticks: std::mem::take(&mut *ticks.borrow_mut()),
        files,
        covered: end.coverage.done.iter().map(|(k, v)| (*k, *v)).collect(),
        attempts: ob_net::network_attempts_here() - attempts0,
        seen_both,
        frames,
        roam_frames,
        race_frames,
    };
    drop(game);
    let room = room.map(|r| Rc::try_unwrap(r).ok().expect("the hooks are gone").into_inner());
    (run, room)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_career_segment_with_a_room_attached_equals_it_offline_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut room = Some(Room::open());
    let mut first: Option<(u32, Run)> = None;
    for hz in [30u32, 60, 120, 200] {
        let t = Instant::now();
        let (offline, _) = segment(hz, None);
        let t_off = t.elapsed().as_secs_f32();
        let (online, back) = segment(hz, room.take());
        room = back;
        eprintln!(
            "{hz} fps: {} ticks, {} frames, {} files ({} bytes), covered {:?}; remote cars both drawn in {} of {} free \
             roam frames, none in {} career race frames ({t_off:.1} s offline, {:.1} s in the room)",
            offline.ticks.len(),
            offline.frames,
            offline.files.len(),
            offline.files.iter().map(|f| f.1.len()).sum::<usize>(),
            offline.covered,
            online.seen_both,
            online.roam_frames,
            online.race_frames,
            t.elapsed().as_secs_f32() - t_off
        );
        assert_eq!(offline.attempts, 0, "{hz} fps: online off opened no socket");
        assert_eq!(offline.covered.len(), SEGMENT_COVERS.len());
        assert!(online.seen_both > online.roam_frames / 4, "{hz} fps: the room's two cars were in the guest's free roam");
        assert!(online.race_frames > 0 && online.roam_frames > 0, "{hz} fps: both a career race and free roam were seen");
        assert!(online.frames >= online.roam_frames + online.race_frames);
        // The first differing tick (its columns name the part), then the length.
        if let Some(i) = (0..offline.ticks.len().min(online.ticks.len())).find(|&i| online.ticks[i] != offline.ticks[i]) {
            panic!("{hz} fps: the state differs at tick {i}: offline {:x?}, online {:x?}", offline.ticks[i], online.ticks[i]);
        }
        assert_eq!(online.ticks.len(), offline.ticks.len(), "{hz} fps: the same number of ticks");
        assert_eq!(online.covered, offline.covered, "{hz} fps: the same steps covered at the same bot steps");
        let names = |r: &Run| r.files.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
        assert_eq!(names(&online), names(&offline), "{hz} fps: the same files");
        assert!(offline.files.iter().any(|f| f.1.len() > 10_000), "{hz} fps: the career's save is among them: {:?}", names(&offline));
        for (a, b) in offline.files.iter().zip(&online.files) {
            assert!(a.1 == b.1, "{hz} fps: {} differs", a.0);
        }
        // Across the rates: the bot's steps are whole ticks at every rate (`playthrough::LONG_STEP`), so the world's
        // ticks and the files are the same at 30, 60, 120 and 200 fps (docs/playing/native-deviations.md "World
        // update rate"): the first differing tick and its columns name a frame-rate bug of the game.
        match first.as_ref() {
            None => first = Some((hz, offline)),
            Some((hz0, base)) => {
                if let Some(i) = (0..base.ticks.len().min(offline.ticks.len())).find(|&i| base.ticks[i] != offline.ticks[i]) {
                    panic!("{hz0} vs {hz} fps: the state differs at tick {i}: {hz0} fps {:x?}, {hz} fps {:x?}", base.ticks[i], offline.ticks[i]);
                }
                assert_eq!(base.ticks.len(), offline.ticks.len(), "{hz0} vs {hz} fps: the same number of ticks");
                assert_eq!(base.covered, offline.covered, "{hz0} vs {hz} fps: the same steps covered at the same bot steps");
                assert_eq!(base.files.len(), offline.files.len(), "{hz0} vs {hz} fps: the same number of files");
                for (a, b) in base.files.iter().zip(&offline.files) {
                    assert!(a.0 == b.0 && a.1 == b.1, "{hz0} vs {hz} fps: {} differs", a.0);
                }
            }
        }
        // The guest leaves the room before the next rate's run joins it again.
        room.as_mut().unwrap().server_forget_guest();
    }
    let Room { server, ann, cid, .. } = room.unwrap();
    drop((ann, cid));
    server.stop();
}
