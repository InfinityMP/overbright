//! Where a player enters a server's shared world: beside the place free roam starts at, when somebody else is there.
//!
//! Every free roam starts at one spot (the track's own, or the career's saved place), so players entering a shared world
//! stood inside each other. The places around the start are looked for in this game's own world ([`places`]), the same
//! list in every game for the same start; a player takes the one of its number ([`Game::online_world_spread`]). A career's
//! own saved place is left only when a car stands in it, which shows once the others' first poses are in
//! ([`Game::online_world_unstack`]). Alone in the world, and offline, the start is the original's to
//! the metre: nothing here runs.
//!
//! **Inferred** (the original has no shared free roam): the whole of it.

use crate::*;
use ob_formats::formats::route_data::RouteFile;

/// The most places looked for around a start.
const PLACES: usize = 24;
/// The step to the side (a car is about 1.9 m wide) and along the car (about 4.6 m long).
const STEP: Vec2 = Vec2::new(3.2, 7.0);
/// Half the room a car needs around its middle: along it, and to its side.
const ROOM: Vec2 = Vec2::new(2.8, 1.3);
/// How far a place's ground may lie above or below the start's, and a corner's from the place's own.
const LEVEL: f32 = 1.5;
const FLAT: f32 = 0.35;
/// How far another car has to be from a place for it to be free.
const FREE: f32 = 5.5;
/// How long after the entry the others' cars may take to show up, and how far the player's may have rolled till then:
/// one that has driven off is left alone.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(8);
const ROLLED: f32 = 0.5;

/// Whether `at` is on a road of the route network (its height counts: a road over or under the place does not).
fn on_road(roads: &RouteFile, at: Vec3) -> bool {
    roads.records.iter().enumerate().any(|(r, rec)| {
        let b = rec.bounds;
        at.x > b[0] - 30.0
            && at.y > b[1] - 30.0
            && at.x < b[2] + 30.0
            && at.y < b[3] + 30.0
            && (0..rec.points.len()).any(|c| {
                (rec.points[c].position.z - at.z).abs() < 6.0 && ob_sim::ai::route::node_holds(roads, r, c, at)
            })
    })
}

/// The places around the start `at`, facing `heading` as it does, nearest first: on ground as high as the start's and
/// flat enough for a car, no wall between it and the start or in the room of the car, and off the roads when the start
/// is off them. The start itself is not among them. Only what stands still counts, so every game finds the same ones.
pub fn places(world: &World, roads: Option<&RouteFile>, at: Vec3, heading: f32) -> Vec<Vec3> {
    let ahead = Vec2::new(heading.cos(), heading.sin());
    let side = Vec2::new(-ahead.y, ahead.x);
    let ground = |p: Vec2, z: f32| world.road_height_below(p.extend(z + LEVEL)).filter(|g| (g - z).abs() <= LEVEL);
    let Some(floor) = ground(at.truncate(), at.z) else { return Vec::new() };
    let start = at.truncate().extend(floor);
    let start_on_road = roads.is_some_and(|r| on_road(r, start));
    // To the sides first (a row, as cars stand in one), then rows behind, then ahead, where the player drives off to.
    let mut steps: Vec<(i32, i32)> =
        (-3..=2).flat_map(|row| (-8..=8).map(move |n| (row, n))).filter(|s| *s != (0, 0)).collect();
    let far = |&(row, n): &(i32, i32)| n.abs() * 2 + if row > 0 { 5 * row + 4 } else { -5 * row } * 2;
    steps.sort_by_key(|s| (far(s), s.0, s.1));
    let clear = |from: Vec3, to: Vec3| {
        [0.4, 1.0].iter().all(|&h| world.wall_hit(from + Vec3::Z * h, to + Vec3::Z * h).is_none())
    };
    let mut out = Vec::new();
    for (row, n) in steps {
        let p = at.truncate() + ahead * (STEP.y * row as f32) + side * (STEP.x * n as f32);
        let Some(z) = ground(p, floor) else { continue };
        let mid = p.extend(z);
        let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)]
            .map(|(a, s)| p + ahead * (ROOM.x * a) + side * (ROOM.y * s));
        let Some(corners) = corners
            .iter()
            .map(|&c| ground(c, z).filter(|g| (g - z).abs() <= FLAT).map(|g| c.extend(g)))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let room = (0..4).all(|i| clear(corners[i], corners[(i + 1) % 4]) && clear(mid, corners[i]));
        if !room || !clear(start, mid) || (!start_on_road && roads.is_some_and(|r| on_road(r, mid))) {
            continue;
        }
        out.push(mid);
        if out.len() == PLACES {
            break;
        }
    }
    out
}

/// The place of player `id`: its own of the list, or the next one no car (`cars`) is near. `None`: none is free.
pub fn pick(places: &[Vec3], id: u32, cars: &[Vec3]) -> Option<Vec3> {
    let own = id as usize % places.len().max(1);
    let free = |p: &Vec3| cars.iter().all(|c| c.distance(*p) > FREE);
    places.iter().cycle().skip(own).take(places.len()).find(|p| free(p)).copied()
}

/// Whether a car at `other` stands in the one at `at` facing `heading` (cars side by side in a row do not touch).
pub fn stands_in(at: Vec3, heading: f32, other: Vec3) -> bool {
    let d = Vec2::from_angle(-heading).rotate((other - at).truncate());
    d.x.abs() < 4.8 && d.y.abs() < 2.1 && (other.z - at.z).abs() < LEVEL
}

impl Game {
    /// Free roam has just started in the shared world: with other players in it the car goes from the start, where they
    /// came in too, to a place of its own beside it.
    pub(crate) fn online_world_spread(&mut self) {
        let Some(me) =
            self.online_play.net.as_ref().filter(|n| n.world.is_some() && n.player_count() > 1).and_then(|n| n.me)
        else {
            return;
        };
        // A scene places the car itself.
        if !matches!(self.mode, Mode::Explore) || self.sim.scene.is_some() {
            return;
        }
        // A career goes on where it was left, and moves only for a car there (`online_world_unstack`).
        if self.race_flow.quick_free_run {
            self.online_world_aside(me);
        }
    }

    /// The first moments in the shared world: the others' cars are known only now. When one stands in this one, which has
    /// not driven off yet, this car goes to a free place beside it.
    pub(crate) fn online_world_unstack(&mut self) {
        if !matches!(self.mode, Mode::Explore) || self.sim.scene.is_some() {
            return;
        }
        let Some(d) = self.sim.drive.as_ref() else { return };
        let (here, heading) = (d.state.position, d.state.heading());
        let me = self.online_play.net.as_ref().and_then(|n| n.me);
        let Some(v) = self.online_play.world.as_mut() else { return };
        let Some((from, since)) = v.placed else { return };
        if since.elapsed() > SETTLE || here.truncate().distance(from.truncate()) > ROLLED {
            v.placed = None;
            return;
        }
        let Some(me) = me.filter(|_| self.online.cars.values().any(|c| stands_in(here, heading, c.state.position))) else {
            return;
        };
        v.placed = None;
        self.online_world_aside(me);
    }

    /// Puts the car on player `me`'s place beside where it stands, or the next free one.
    fn online_world_aside(&mut self, me: u32) {
        let Some(d) = self.sim.drive.as_ref() else { return };
        let (at, heading) = (d.state.position, d.state.heading());
        let list = places(&d.world, self.sim.traffic.as_ref().map(|t| &t.routes), at, heading);
        let mut cars: Vec<Vec3> = self.online.cars.values().map(|c| c.state.position).collect();
        cars.extend(self.sim.traffic.iter().flat_map(|t| t.cars.iter()).filter(|c| c.active).map(|c| c.state.position));
        let Some(to) = pick(&list, me, &cars) else {
            log::info!("online: no free place beside the start ({} looked at)", list.len());
            return;
        };
        if let Some(d) = self.sim.drive.as_mut() {
            d.place(to, heading);
        }
        log::info!("online: entered {:.1} m beside the start", at.distance(to));
    }
}
