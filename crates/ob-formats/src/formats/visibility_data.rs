//! Which sections the game shows, as the game uses it: the drivable sections' outlines and the lists of what to load
//! and draw from each. The parser of the original's chunks, with their layout, is [`super::visibility`]; the open-file
//! reader is in `ob-asset-format` (`visibility`).

use glam::Vec2;

#[derive(Clone, Debug)]
pub struct DrivableBoundary {
    pub section: u32,
    pub bbox_min: Vec2,
    pub bbox_max: Vec2,
    pub points: Vec<Vec2>,
}

impl DrivableBoundary {
    /// Distance from `p` to the outline: 0 inside, otherwise to the nearest
    /// edge, never more than `limit` (0x5D70E0).
    pub fn distance_outside(&self, p: Vec2, limit: f32) -> f32 {
        let in_box = |m: f32| {
            self.bbox_min.x - m <= p.x && p.x <= self.bbox_max.x + m && self.bbox_min.y - m <= p.y && p.y <= self.bbox_max.y + m
        };
        if !in_box(limit) {
            return limit;
        }
        if self.contains(p) {
            return 0.0;
        }
        self.edge_distance(p, limit)
    }

    /// Inside, how far `p` is from the outline (0x5D7280); 0 outside.
    pub fn depth(&self, p: Vec2) -> f32 {
        if !self.contains(p) {
            return 0.0;
        }
        self.edge_distance(p, p.distance(self.points[0]))
    }

    fn edge_distance(&self, p: Vec2, start: f32) -> f32 {
        let n = self.points.len();
        let mut best = start;
        for i in 0..n {
            let (a, b) = (self.points[i], self.points[(i + 1) % n]);
            let rel = p - a;
            let length = (b - a).length();
            let dir = (b - a).normalize_or_zero();
            let along = rel.dot(dir);
            let across = rel.x * dir.y - dir.x * rel.y;
            let d = if along < 0.0 {
                (along * along + across * across).sqrt()
            } else if along <= length {
                across.abs()
            } else {
                let past = along - length;
                (across * across + past * past).sqrt()
            };
            best = best.min(d);
        }
        best
    }

    /// Even-odd point-in-polygon test on the ground plane.
    pub fn contains(&self, p: Vec2) -> bool {
        if p.x < self.bbox_min.x || p.y < self.bbox_min.y || p.x > self.bbox_max.x || p.y > self.bbox_max.y {
            return false;
        }
        let mut inside = false;
        let n = self.points.len();
        for i in 0..n {
            let (a, b) = (self.points[i], self.points[(i + n - 1) % n]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }
        }
        inside
    }
}

#[derive(Clone, Debug)]
pub struct VisibleSections {
    pub section: u32,
    pub visible: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Visibility {
    pub boundaries: Vec<DrivableBoundary>,
    pub lists: Vec<VisibleSections>,
    /// Detail sections per letter (chunk `0x34151`).
    pub detail_limit: u32,
}

impl Visibility {
    /// Whether `section` is one the game lists as drivable (0x5E9C62):
    /// letters A..T, numbers 1 up to the detail limit. Region outlines
    /// (x73, x96, x99 …) are not.
    pub fn is_drivable(&self, section: u32) -> bool {
        let (letter, n) = (section / 100, section % 100);
        (1..=20).contains(&letter) && n >= 1 && n < self.detail_limit
    }

    /// The drivable sections' outlines in the game's list order (file
    /// order; the list at 0x883E70).
    pub fn drivable(&self) -> impl Iterator<Item = (usize, &DrivableBoundary)> {
        self.boundaries.iter().enumerate().filter(|(_, b)| self.is_drivable(b.section))
    }

    /// The drivable section under `p`, or the one whose box centre is
    /// nearest when `p` is off the drivable map (e.g. a flying camera).
    pub fn section_at(&self, p: Vec2) -> Option<u32> {
        let has_list = |s: u32| self.lists.iter().any(|l| l.section == s);
        // The outline test first: few outlines hold `p`, so the list
        // search runs for those alone.
        if let Some(b) = self.drivable().map(|(_, b)| b).find(|b| b.contains(p) && has_list(b.section)) {
            return Some(b.section);
        }
        self.drivable()
            .map(|(_, b)| b)
            .filter(|b| has_list(b.section))
            .min_by(|a, b| {
                let da = ((a.bbox_min + a.bbox_max) * 0.5).distance_squared(p);
                let db = ((b.bbox_min + b.bbox_max) * 0.5).distance_squared(p);
                da.total_cmp(&db)
            })
            .map(|b| b.section)
    }

    pub fn visible_from(&self, section: u32) -> Option<&[u32]> {
        self.lists.iter().find(|l| l.section == section).map(|l| l.visible.as_slice())
    }
}

ob_core::persist!(Visibility { boundaries, lists, detail_limit });
ob_core::persist!(DrivableBoundary { section, bbox_min, bbox_max, points });
ob_core::persist!(VisibleSections { section, visible });
