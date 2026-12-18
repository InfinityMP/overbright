//! The districts of the free-roam map as Studio's World overlay shows them (#183): the thirteen neighbourhoods the game
//! announces when the player drives into one, each with the name the game gives it, the outline it tests the player's
//! position against, and what the game does when the player enters it. Read only: nothing here writes.
//!
//! A district is a **route trigger of kind 0x11** (docs/modding/asset-format/roads-ai.md §3.2, docs/formats/career-1.md
//! "Triggers"): its name (+0x30) is the bin hash of one of the thirteen names in the game's table (0x800C38), its ground
//! box (+0x20) and its polygon (+0x44, at most 16 points) are what 0x5D9C00 tests (the box, then the polygon by the
//! even-odd rule; no polygon: the box alone). The first record holding the point is the player's zone (0x5EB050); a
//! change of zone may start a neighbourhood line of Rachel's (docs/formats/audio.md, "Neighbourhood lines"). Nothing
//! else reads a district, so a district draws no change of the game's look and has no value to edit here: a pack
//! changes one only by carrying the region's route data (`world/<REGION>/routes/paths.toml`), which Studio does not
//! edit yet.

use std::path::Path;

use glam::Vec2;
use ob_assets::frontend::career::triggers::{NEIGHBOURHOODS, RouteTriggers, Trigger};
use ob_formats::formats::hash::bin_hash;

/// The name of a district whose record names nothing (+0x30 is 0): the game's table has no entry for it, so it
/// announces nothing.
pub const UNNAMED: &str = "UNNAMED";

/// One district.
#[derive(Clone, Debug, PartialEq)]
pub struct District {
    /// The game's name for it (`JACKSON_HEIGHTS`), or the record's hash as `0x…` when the table has no such name.
    pub name: String,
    /// The record's +0x30.
    pub hash: u32,
    /// Whether the name is one of the game's thirteen (only those announce anything).
    pub known: bool,
    /// The outline the game tests, closed (the first point is not repeated). With no polygon, the box's four corners.
    pub outline: Vec<Vec2>,
    /// Whether the outline is the record's polygon (false: its ground box).
    pub polygon: bool,
    /// The record's height (+0x14), where the layer draws the outline.
    pub z: f32,
    /// The ground box (+0x20, +0x28).
    pub min: Vec2,
    pub max: Vec2,
    /// The middle of the outline's area, where the layer writes the name.
    pub centre: Vec2,
    /// The area inside the outline, in square metres.
    pub area: f32,
    /// The bit the neighbourhood line is kept by (0x52573C), 0 for a name outside the table.
    pub bit: u32,
}

impl District {
    /// Whether the game's zone test (box, then polygon) holds the ground point `at`.
    pub fn contains(&self, at: Vec2) -> bool {
        in_outline(&self.outline, self.min, self.max, at)
    }

    /// What the game does with the district, in words (shown in the panel).
    pub fn effect(&self) -> &'static str {
        if self.known {
            "Driving in can start Rachel's line for this neighbourhood (career stage 2 on, free roam)."
        } else {
            "Its record carries no name from the game's table, so the game announces nothing for it."
        }
    }
}

fn in_outline(outline: &[Vec2], min: Vec2, max: Vec2, at: Vec2) -> bool {
    if at.x < min.x || at.x > max.x || at.y < min.y || at.y > max.y {
        return false;
    }
    let mut inside = false;
    let Some(mut j) = outline.len().checked_sub(1) else { return true };
    for (i, a) in outline.iter().enumerate() {
        let b = outline[j];
        if (a.y > at.y) != (b.y > at.y) && at.x < (b.x - a.x) * (at.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The districts of `root`'s free-roam region, in the file's order (the game takes the first that holds a point).
pub fn load(root: &Path) -> Vec<District> {
    from(RouteTriggers::load(root).zones())
}

/// The districts of kind-0x11 triggers.
pub fn from(zones: &[Trigger]) -> Vec<District> {
    zones.iter().map(district).collect()
}

fn district(t: &Trigger) -> District {
    let known = NEIGHBOURHOODS.iter().find(|n| bin_hash(n.0) == t.name);
    let polygon = t.points > 0;
    let outline: Vec<Vec2> = if polygon {
        t.polygon[..t.points as usize].to_vec()
    } else {
        vec![t.min, Vec2::new(t.max.x, t.min.y), t.max, Vec2::new(t.min.x, t.max.y)]
    };
    // The shoelace centroid; a degenerate outline falls back to the box's middle.
    let (mut a2, mut cx, mut cy) = (0.0f32, 0.0f32, 0.0f32);
    for (i, p) in outline.iter().enumerate() {
        let q = outline[(i + 1) % outline.len()];
        let w = p.x * q.y - q.x * p.y;
        a2 += w;
        cx += (p.x + q.x) * w;
        cy += (p.y + q.y) * w;
    }
    let centre = if a2.abs() > 1e-3 { Vec2::new(cx, cy) / (3.0 * a2) } else { (t.min + t.max) * 0.5 };
    District {
        name: match (known, t.name) {
            (Some(n), _) => n.0.to_string(),
            (None, 0) => UNNAMED.to_string(),
            (None, h) => format!("0x{h:08X}"),
        },
        hash: t.name,
        known: known.is_some(),
        outline,
        polygon,
        z: t.position.z,
        min: t.min,
        max: t.max,
        centre,
        area: a2.abs() * 0.5,
        bit: known.map_or(0, |n| n.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str, points: &[(f32, f32)], min: (f32, f32), max: (f32, f32)) -> Trigger {
        let mut polygon = [Vec2::ZERO; ob_assets::frontend::career::triggers::TRIGGER_POINTS];
        for (i, p) in points.iter().enumerate() {
            polygon[i] = Vec2::new(p.0, p.1);
        }
        Trigger {
            name: bin_hash(name),
            position: glam::Vec3::ZERO,
            gps: glam::Vec3::ZERO,
            min: Vec2::new(min.0, min.1),
            max: Vec2::new(max.0, max.1),
            polygon,
            points: points.len() as u8,
        }
    }

    #[test]
    fn a_district_takes_the_games_name_outline_and_test() {
        // An L-shaped district: the box covers its notch, the polygon does not.
        let l = zone("EL_NORTE", &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (0.0, 20.0)], (0.0, 0.0), (20.0, 20.0));
        let box_only = zone("AIRPORT", &[], (100.0, 100.0), (140.0, 120.0));
        let odd = zone("NOT_A_DISTRICT", &[], (0.0, 0.0), (1.0, 1.0));
        let d = from(&[l, box_only, odd]);
        assert_eq!((d[0].name.as_str(), d[0].known, d[0].polygon, d[0].bit), ("EL_NORTE", true, true, 0x10));
        assert_eq!((d[1].name.as_str(), d[1].polygon, d[1].outline.len()), ("AIRPORT", false, 4));
        assert!(!d[2].known && d[2].name.starts_with("0x") && d[2].bit == 0);
        assert!((d[0].area - 300.0).abs() < 1e-3, "{}", d[0].area);
        assert!((d[1].area - 800.0).abs() < 1e-3 && d[1].centre == Vec2::new(120.0, 110.0));
        // The test is the game's: inside the box, then the polygon (even-odd).
        assert!(d[0].contains(Vec2::new(5.0, 15.0)) && !d[0].contains(Vec2::new(15.0, 15.0)));
        assert!(d[1].contains(Vec2::new(100.0, 100.0)) && !d[1].contains(Vec2::new(141.0, 110.0)));
        // It agrees with the game's own test on a grid of points.
        let t = zone("EL_NORTE", &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (0.0, 20.0)], (0.0, 0.0), (20.0, 20.0));
        for x in -2..24 {
            for y in -2..24 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                assert_eq!(d[0].contains(p), t.contains(p), "{p}");
            }
        }
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_free_roam_districts_are_the_games_thirteen() {
        let root = crate::testkit::game_root();
        let d = load(&root);
        assert!(!d.is_empty());
        let brief: Vec<_> =
            d.iter().map(|d| (d.name.clone(), d.known, d.polygon, d.outline.len(), d.area as i32)).collect();
        assert!(d.iter().all(|d| d.area > 0.0 && d.outline.len() >= 3), "{brief:?}");
        // Thirteen records: twelve carry a name of the game's table of thirteen (both Beacon Hill and Coal Harbour
        // halves among them), one carries none (+0x30 = 0), so the game's table entry El Norte has no record.
        assert_eq!(d.len(), 13, "{brief:?}");
        let named: Vec<&str> = d.iter().filter(|d| d.known).map(|d| d.name.as_str()).collect();
        assert_eq!(named.len(), 12, "{named:?}");
        assert!(NEIGHBOURHOODS.iter().filter(|n| n.0 != "EL_NORTE").all(|(name, _)| named.contains(name)), "{named:?}");
        assert_eq!(d.iter().filter(|d| !d.known).map(|d| (d.name.as_str(), d.hash)).collect::<Vec<_>>(), [(UNNAMED, 0)]);
        // The game's own zone lookup and the layer's agree at every district's middle.
        let routes = RouteTriggers::load(&root);
        for dist in &d {
            let at = dist.centre;
            if dist.contains(at) {
                let first = routes.zone_at(at).map(|i| routes.zone_name(i));
                let mine = d.iter().find(|o| o.contains(at)).map(|o| o.hash);
                assert_eq!(first, mine, "{}", dist.name);
            }
        }
    }
}
