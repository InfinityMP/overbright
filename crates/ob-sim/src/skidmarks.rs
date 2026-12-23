//! Tyre skid marks (docs/formats/skid-marks.md): the strips the original
//! lays behind sliding wheels and draws on the road.
//!
//! **Traced** (REA decompile and disassembly of SPEED2.EXE) and
//! **observed** under Wine (strip pool read from memory, 2026-12-21):
//!
//! * Laying, per wheel, once per mover frame (0x59DBC0, called by the
//!   physics mover 0x5B72E0, the NIS mover 0x5A2B70 and the path mover
//!   0x59EC90): [`Skids::lay`].
//! * The strip (0x110 bytes, pool "SkidSetSlotPool", 128 strips, 64 with two
//!   human racers, 0x5D3260 from the world constructor 0x5FF637): up to
//!   eight points, each the position (three floats), the half width across
//!   the track as three signed bytes in 1/64 m, and an intensity byte
//!   (0x5D2F60, 0x5DC690): [`Strip`].
//! * The 64 m sections the strips are kept in (pool of 40, 0x5D3310;
//!   0x5E6760): [`Section`].
//! * When the strip pool is full, the strip at the tail of the strip list
//!   goes (0x5E6D90). New strips go to the head and every strip drawn is
//!   moved to the head (0x5D7D60), so the one drawn least recently goes;
//!   a full section pool drops the least recently used section with all
//!   its strips (0x5E6760 → 0x5E0A80). Nothing else removes marks: they
//!   stay until the world is torn down (0x5FF700); no fading with time.
//! * Drawing (0x5D7E80 → 0x5D7D60 → 0x5D30E0, view 1 only, world.efx,
//!   after the scenery and before the cars): [`Skids::visit`],
//!   [`Strip::quads`].
//!
//! Everything here runs on the world's fixed update, never on the render
//! frame, so the marks are the same at any display rate. The list touches
//! the original makes while drawing are made by [`Skids::touch`] once per
//! update with that update's camera (the original draws once per update).
use glam::Vec3;

/// Points per strip (0x5DC690: `count == 8` ends the strip).
pub const POINTS: usize = 8;
/// The strip pool (0x5FF62A: 0x80; 0x40 when 0x89E7C0, the human racer
/// count, is 2).
pub const STRIPS: usize = 128;
/// The section pool (0x5D3320: 0x28 sections of 0x50 bytes).
pub const SECTIONS: usize = 40;
/// The surface whose marks are laid at intensity 0 (0x59DE3E: 0xD).
pub const UNMARKED_SURFACE: u8 = 13;
/// Each drawn vertex is lifted by 0.05 m (0x7A463C, 0x5D3164).
pub const LIFT: f32 = 0.05;

/// One strip point (16 bytes at strip +0x70 + 16i).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    /// +0, +4, +8.
    pub pos: Vec3,
    /// +0xC..+0xE: the half width across the strip, ftol(v · 64) each
    /// (0x5D2F60), read back × 1/64 (0x5D3050).
    pub cross: [i8; 3],
    /// +0xF: ftol(intensity · 255) (0x5DC826).
    pub intensity: u8,
}

impl Point {
    fn pack(pos: Vec3, cross: Vec3, intensity: f32) -> Point {
        let b = |v: f32| ftol(v * 64.0) as i8;
        Point { pos, cross: [b(cross.x), b(cross.y), b(cross.z)], intensity: ftol(intensity * 255.0) as u8 }
    }

    /// The half width as 0x5D3050 / 0x5D2FD0 read it back.
    pub fn cross(&self) -> Vec3 {
        Vec3::new(self.cross[0] as f32, self.cross[1] as f32, self.cross[2] as f32) * 0.015625
    }
}

/// The CRT's float-to-int conversion (0x75BED4, `_ftol2`): truncation
/// toward zero, the low bits kept.
fn ftol(v: f32) -> i32 {
    v as i32
}

/// 0x43CF10: v / |v|, or (1, 0, 0) for a zero vector.
fn normalize(v: Vec3) -> Vec3 {
    let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if len == 0.0 {
        return Vec3::X;
    }
    let k = 1.0 / len;
    Vec3::new(v.x * k, v.y * k, v.z * k)
}

/// 0x43CF90: v at length `len`, or (len, 0, 0) for a zero vector.
fn set_length(v: Vec3, len: f32) -> Vec3 {
    let n = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt() / len;
    if n == 0.0 {
        return Vec3::new(len, 0.0, 0.0);
    }
    let k = 1.0 / n;
    Vec3::new(v.x * k, v.y * k, v.z * k)
}

/// A wheel (car, wheel index) holding its current strip: the strip's
/// back pointer +0x34 to the wheel's +0x198.
pub type Holder = (usize, usize);

/// One strip (0x110 bytes, 0x5E6CD0).
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    /// +0x24: the car that laid it (its view mask +0x5B4 is read by the
    /// draw; every view bit is set for every car, 0x6042C6).
    pub car: usize,
    /// +0x38: the surface, which picks the texture.
    pub surface: u8,
    pub points: [Point; POINTS],
    /// +0xF0.
    pub count: usize,
    /// +0x10: the direction of the last appended segment.
    dir: Vec3,
    /// +0x20: the length merged into the last point.
    run: f32,
    /// +0x60 / +0x50: the box of the points, each grown by its segment's
    /// length (0x43D610).
    pub min: Vec3,
    pub max: Vec3,
    /// +0x100: the box's centre, the draw's fade distance is taken to it.
    pub centre: Vec3,
    /// +0x2C: the section (an index into [`Skids::sections`]).
    pub section: usize,
    /// +0x34.
    holder: Option<Holder>,
}

/// What adding a point did (0x5DC690's result and side effects).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Added {
    /// Appended or merged into the last point (returns 0).
    Kept,
    /// The direction turned by more than 0.2 (1 − cos): the strip lets go
    /// of its wheel and the point is dropped (returns 0).
    Bent,
    /// Eight points already (returns 1).
    Full,
}

impl Strip {
    fn new(car: usize, surface: u8, holder: Holder, p: Vec3, section: usize) -> Strip {
        Strip {
            car,
            surface,
            points: [Point::default(); POINTS],
            count: 0,
            dir: Vec3::ZERO,
            run: 0.0,
            min: p,
            max: p,
            centre: p,
            section,
            holder: Some(holder),
        }
    }

    /// 0x5DC690: the next point. A point within 3 m of travel of the last
    /// one that goes on in nearly the same direction (1 − cos < 0.002) or
    /// is less than 0.25 m on replaces it.
    fn add(&mut self, p: Vec3, cross: Vec3, intensity: f32) -> (Added, f32) {
        let mut len = 0.0;
        let mut dir = Vec3::ZERO;
        if self.count >= 1 {
            let d = p - self.points[self.count - 1].pos;
            len = ((d.y * d.y + d.x * d.x) + d.z * d.z).sqrt();
            dir = normalize(d);
        }
        let slot;
        if self.count > 1 {
            let bend = 1.0 - ((dir.x * self.dir.x + dir.z * self.dir.z) + dir.y * self.dir.y);
            let run = len + self.run;
            if bend > 0.2 {
                self.holder = None;
                return (Added::Bent, len);
            }
            if run <= 3.0 && (bend < 0.002 || run < 0.25) {
                self.run = run;
                slot = Some(self.count - 1);
            } else {
                slot = None;
            }
        } else {
            slot = None;
        }
        let slot = match slot {
            Some(s) => s,
            None => {
                if self.count == POINTS {
                    return (Added::Full, len);
                }
                self.count += 1;
                if self.count > 1 {
                    self.dir = dir;
                }
                self.run = len;
                self.count - 1
            }
        };
        self.points[slot] = Point::pack(p, cross, intensity);
        // 0x43D610: the box grows by the point ± the segment's length.
        let r = Vec3::splat(len);
        self.min = self.min.min(p - r);
        self.max = self.max.max(p + r);
        self.centre = (self.min + self.max) * 0.5;
        (Added::Kept, len)
    }

    /// The last point as 0x5D2FD0 reads it back: position, half width,
    /// intensity (byte × 1/255, 0x784548).
    fn last(&self) -> (Vec3, Vec3, f32) {
        let p = self.points[self.count - 1];
        (p.pos, p.cross(), p.intensity as f32 * (1.0 / 255.0))
    }

    /// The strip's quads as 0x5D30E0 draws them, `fade` the distance
    /// fade byte: per segment the corners p + c, p' + c', p' − c', p − c,
    /// lifted by [`LIFT`], UVs (0,0) (1,0) (1,1) (0,1) (0x5BB1D0), colour
    /// 0x80 grey and alpha (intensity − fade, at least 0) / 2 per end.
    pub fn quads(&self, fade: u8) -> impl Iterator<Item = SkidQuad> + '_ {
        (0..self.count.saturating_sub(1)).map(move |i| {
            let (a, b) = (self.points[i], self.points[i + 1]);
            let lift = Vec3::new(0.0, 0.0, LIFT);
            let (ca, cb) = (a.cross(), b.cross());
            let alpha = |p: Point| p.intensity.saturating_sub(fade) >> 1;
            SkidQuad {
                corners: [a.pos + ca + lift, b.pos + cb + lift, b.pos - cb + lift, a.pos - ca + lift],
                alpha: [alpha(a), alpha(b), alpha(b), alpha(a)],
                surface: self.surface,
            }
        })
    }
}

/// One drawn segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkidQuad {
    pub corners: [Vec3; 4],
    /// Per corner (colour 0x808080 with this alpha).
    pub alpha: [u8; 4],
    pub surface: u8,
}

/// A 64 m square of the world holding strips (0x50 bytes, 0x5E5830).
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// +0x10: (ftol(y·65536) >> 22) << 16 + (ftol(x·65536) >> 22 & 0xFFFF).
    pub key: u32,
    /// +0x14: the world update it was last moved to the front.
    pub stamp: u32,
    /// +0x30 / +0x40: the box of its strips.
    pub min: Vec3,
    pub max: Vec3,
    /// +0x08: its strips, oldest first (0x479130 appends).
    pub strips: Vec<usize>,
}

/// 0x5E6760's key.
pub fn section_key(p: Vec3) -> u32 {
    let kx = ftol(p.x * 65536.0) >> 22;
    let ky = ftol(p.y * 65536.0) >> 22;
    (ky << 16).wrapping_add(kx & 0xFFFF) as u32
}

/// What one wheel gives the lay (0x59DBC0's reads).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelIn {
    /// +0x160: the tyre slides.
    pub sliding: bool,
    /// +0x170: |force| over the friction circle's limit.
    pub circle: f32,
    /// +0x164: the load, kN.
    pub load: f32,
    /// +0x11C: on the ground.
    pub on_ground: bool,
    /// The car's +0x95C bit for this wheel (nothing sets it in play).
    pub masked: bool,
    /// +0xF0: the world velocity at the wheel.
    pub velocity: Vec3,
    /// The wheel matrix's y row (+0x80): its axle, with the steer.
    pub axle: Vec3,
    /// +0xA0: the wheel's world position (its matrix's translation).
    pub hub: Vec3,
    /// The wheel entry's +0x14, the tyre's width (m).
    pub width: f32,
    /// +0x114.
    pub surface: u8,
}

/// The surface table's skid width (0x800EF4 + 0x98·surface): 1.4 on
/// dirt (8, 9) and grass (15), else 1.
pub fn surface_width(surface: u8) -> f32 {
    match surface {
        8 | 9 | 15 => 1.4,
        _ => 1.0,
    }
}

/// The surface table's skid texture (0x800EF0 + 0x98·surface, loaded by
/// 0x5D3290 into 0x876C80[surface]); `None` draws nothing.
pub fn surface_texture(surface: u8) -> Option<&'static str> {
    match surface {
        1..=7 | 10..=13 | 16..=19 => Some("SKID_ROAD"),
        8 | 9 => Some("SKID_DIRT"),
        15 => Some("SKID_GRASS"),
        _ => None,
    }
}

/// The skid marks of one world (0x88F270 the strip list, 0x88F1BC the
/// section list).
#[derive(Clone, Debug, PartialEq)]
pub struct Skids {
    pool: usize,
    /// The strips by slot; `None` is a free slot.
    pub strips: Vec<Option<Strip>>,
    /// The strip list, front first.
    order: Vec<usize>,
    pub sections: Vec<Option<Section>>,
    /// The section list, front first.
    section_order: Vec<usize>,
    /// Each wheel's current strip (wheel +0x198).
    held: Vec<((usize, usize), usize)>,
}

impl Default for Skids {
    fn default() -> Self {
        Skids::new(STRIPS)
    }
}

/// The ground height a skid edge is put on (0x5E7E80(p, 0, 0, 0)).
pub trait Ground {
    fn height(&mut self, p: Vec3) -> f32;
}

impl<F: FnMut(Vec3) -> f32> Ground for F {
    fn height(&mut self, p: Vec3) -> f32 {
        self(p)
    }
}

/// The view the draw tests against (the main view, view 1).
#[derive(Clone, Debug)]
pub struct View {
    pub eye: Vec3,
    pub forward: Vec3,
    /// The view's +0x0C, 256 / tan(fov / 2) (`render::cull_scale`).
    pub scale: f32,
    /// The clip volume's planes (xyz·p + w ≥ 0 inside) for 0x5BC310's
    /// box test (**inferred**: a box wholly outside one plane is not
    /// drawn; the corners' exact test is not traced).
    pub planes: Vec<glam::Vec4>,
}

impl View {
    /// A camera's view: `view_proj` its view-projection (the four side
    /// planes and the near one are taken from it, D3D depth 0..w).
    pub fn new(eye: Vec3, forward: Vec3, fov_y: f32, view_proj: glam::Mat4) -> View {
        let (r0, r1, r2, r3) = (view_proj.row(0), view_proj.row(1), view_proj.row(2), view_proj.row(3));
        let planes =
            [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2].map(|p| p / p.truncate().length().max(f32::MIN_POSITIVE)).to_vec();
        let (sin, cos) = ob_core::detmath::sin_cos(fov_y * 0.5);
        View { eye, forward, scale: 256.0 * cos / sin, planes }
    }

    /// 0x5BC310: the box (min, max) is not wholly outside a plane.
    pub fn visible(&self, min: Vec3, max: Vec3) -> bool {
        self.planes.iter().all(|p| {
            let n = p.truncate();
            let far = Vec3::new(
                if n.x >= 0.0 { max.x } else { min.x },
                if n.y >= 0.0 { max.y } else { min.y },
                if n.z >= 0.0 { max.z } else { min.z },
            );
            n.dot(far) + p.w >= 0.0
        })
    }
}

impl View {
    /// 0x48AD50: a section's screen size, 0 behind the eye.
    fn section_size(&self, min: Vec3, max: Vec3) -> i32 {
        let c = (min + max) * 0.5;
        let d = max - min;
        let r = d.length() * 0.5;
        if (c - self.eye).dot(self.forward) < -r {
            return 0;
        }
        let dist = (c - self.eye).length() - r;
        if dist <= r { ftol(self.scale) } else { ftol(self.scale / dist * r) }
    }

    /// 0x48AC70(1.0, distance): a metre's screen size at the distance.
    fn metre_size(&self, dist: f32) -> i32 {
        if 0.5 < dist { ftol(self.scale / dist) } else { ftol(self.scale + self.scale) }
    }

    /// 0x5D7D60: the strip's fade byte, `None` when it is too small to
    /// draw (4 pixels for a metre or less); 0 above 10.
    pub fn fade(&self, strip: &Strip) -> Option<u8> {
        let v = self.metre_size((strip.centre - self.eye).length()) as f32;
        if v <= 4.0 {
            None
        } else if v > 10.0 {
            Some(0)
        } else {
            Some(ftol(256.0 - (v - 4.0) * 256.0 / (10.0 - 4.0)) as u8)
        }
    }
}

impl Skids {
    /// An empty world's marks with a pool of `pool` strips.
    pub fn new(pool: usize) -> Skids {
        Skids {
            pool,
            strips: Vec::new(),
            order: Vec::new(),
            sections: Vec::new(),
            section_order: Vec::new(),
            held: Vec::new(),
        }
    }

    /// The strips in list order, front first.
    pub fn strips_in_order(&self) -> impl Iterator<Item = &Strip> {
        self.order.iter().filter_map(|&i| self.strips[i].as_ref())
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    fn holding(&self, h: Holder) -> Option<usize> {
        self.held.iter().find(|(k, _)| *k == h).map(|&(_, s)| s)
    }

    fn set_holding(&mut self, h: Holder, strip: Option<usize>) {
        self.held.retain(|(k, _)| *k != h);
        if let Some(s) = strip {
            self.held.push((h, s));
        }
    }

    /// 0x5D3240 and the strip's own release: the wheel lets go.
    fn release(&mut self, strip: usize) {
        if let Some(h) = self.strips[strip].as_mut().and_then(|s| s.holder.take()) {
            self.set_holding(h, None);
        }
    }

    /// 0x5D3240: the wheel stops laying; its strip stays.
    pub fn end(&mut self, h: Holder) {
        if let Some(s) = self.holding(h) {
            self.release(s);
        }
    }

    /// Every wheel of `car` stops laying (the car left the world).
    pub fn end_car(&mut self, car: usize) {
        let held: Vec<usize> = self.held.iter().filter(|((c, _), _)| *c == car).map(|&(_, s)| s).collect();
        for s in held {
            self.release(s);
        }
    }

    fn free_strip(&mut self, strip: usize) {
        self.release(strip);
        if let Some(s) = self.strips[strip].take() {
            if let Some(sec) = self.sections.get_mut(s.section).and_then(|x| x.as_mut()) {
                sec.strips.retain(|&i| i != strip);
            }
        }
        self.order.retain(|&i| i != strip);
    }

    fn to_front(list: &mut Vec<usize>, i: usize) {
        if let Some(at) = list.iter().position(|&x| x == i) {
            list.remove(at);
        }
        list.insert(0, i);
    }

    /// 0x5E6760: the section for `p`, made (the least recently used one
    /// going when all 40 are taken, with its strips) or found and moved to
    /// the front with the clock.
    fn section_for(&mut self, p: Vec3, clock: u32) -> usize {
        let key = section_key(p);
        if let Some(&i) = self.section_order.iter().find(|&&i| self.sections[i].as_ref().is_some_and(|s| s.key == key))
        {
            self.sections[i].as_mut().unwrap().stamp = clock;
            Self::to_front(&mut self.section_order, i);
            return i;
        }
        if self.section_order.len() >= SECTIONS {
            let old = *self.section_order.last().unwrap();
            // 0x5E0A80: its strips go first, each letting go of its wheel.
            let strips = self.sections[old].as_ref().map(|s| s.strips.clone()).unwrap_or_default();
            for s in strips {
                self.free_strip(s);
            }
            self.sections[old] = None;
            self.section_order.pop();
        }
        // A new section's +0x14 is the pool's (**inferred** 0: the first
        // draw that sees it moves it to the front).
        let sec = Section { key, stamp: 0, min: p, max: p, strips: Vec::new() };
        let i = match self.sections.iter().position(|s| s.is_none()) {
            Some(i) => {
                self.sections[i] = Some(sec);
                i
            }
            None => {
                self.sections.push(Some(sec));
                self.sections.len() - 1
            }
        };
        self.section_order.insert(0, i);
        i
    }

    /// 0x5E6D90 + 0x5E6CD0: a new strip at the front, the tail one going
    /// when the pool is full; its first point is `p`.
    #[allow(clippy::too_many_arguments)]
    fn start(&mut self, h: Holder, car: usize, p: Vec3, cross: Vec3, surface: u8, intensity: f32, clock: u32) -> usize {
        if self.order.len() >= self.pool {
            let tail = *self.order.last().unwrap();
            self.free_strip(tail);
        }
        let section = self.section_for(p, clock);
        let strip = Strip::new(car, surface, h, p, section);
        let i = match self.strips.iter().position(|s| s.is_none()) {
            Some(i) => {
                self.strips[i] = Some(strip);
                i
            }
            None => {
                self.strips.push(Some(strip));
                self.strips.len() - 1
            }
        };
        self.order.insert(0, i);
        if let Some(sec) = self.sections[section].as_mut() {
            sec.strips.push(i);
        }
        self.set_holding(h, Some(i));
        self.add(i, p, cross, intensity);
        i
    }

    /// 0x5DC690 on strip `i`, with the section's box grown (0x43D6E0).
    fn add(&mut self, i: usize, p: Vec3, cross: Vec3, intensity: f32) -> Added {
        let s = self.strips[i].as_mut().unwrap();
        let (r, _) = s.add(p, cross, intensity);
        if r == Added::Bent {
            // The back pointer is cleared by the strip itself.
            self.held.retain(|&(_, x)| x != i);
        }
        if r == Added::Kept {
            let (min, max, section) = (s.min, s.max, s.section);
            if let Some(sec) = self.sections.get_mut(section).and_then(|x| x.as_mut()) {
                sec.min = sec.min.min(min);
                sec.max = sec.max.max(max);
            }
        }
        r
    }

    /// One wheel's lay for this world update (0x59DBC0 → 0x5E6E80).
    ///
    /// `car_origin` is the car's +0x50; `clock` the world's update count
    /// (0x7FB71C).
    pub fn lay(&mut self, h: Holder, car_origin: Vec3, w: &WheelIn, clock: u32, ground: &mut dyn Ground) {
        let car = h.0;
        let v = (w.velocity.x * w.velocity.x + w.velocity.y * w.velocity.y).sqrt();
        if !((w.sliding || w.circle * w.load > 8.0) && w.on_ground && !w.masked && v > 1.0) {
            self.end(h);
            return;
        }
        // Across the travel, flat.
        let dir = normalize(Vec3::new(-w.velocity.y, w.velocity.x, 0.0));
        // How much the wheel rolls along its travel: |axle · across|.
        let along = (w.axle.x * dir.x + w.axle.y * dir.y + w.axle.z * dir.z).abs();
        let half = w.width * surface_width(w.surface) * along.max(0.5) * 0.5;
        let c = set_length(dir, half);
        let h1 = ground.height(w.hub + c);
        let h2 = ground.height(w.hub - c);
        let p = Vec3::new(w.hub.x, w.hub.y, (h1 + h2) * 0.5);
        let cross = set_length(Vec3::new(c.x, c.y, h1 * 0.5 - h2 * 0.5), half);
        let mut intensity = if w.sliding { along } else { along * (1.0 / 3.0) };
        if w.surface == UNMARKED_SURFACE {
            intensity = 0.0;
        } else if intensity < 0.3 {
            intensity = 0.3;
        }
        self.lay_point(h, car, car_origin, p, cross, w.surface, intensity, clock);
    }

    /// 0x5E6E80: the point onto the wheel's strip, or a new strip.
    #[allow(clippy::too_many_arguments)]
    fn lay_point(
        &mut self,
        h: Holder,
        car: usize,
        car_origin: Vec3,
        p: Vec3,
        cross: Vec3,
        surface: u8,
        intensity: f32,
        clock: u32,
    ) {
        // A point more than 4 m from the car's origin is not laid.
        if (car_origin - p).length() > 4.0 {
            return;
        }
        let Some(cur) = self.holding(h) else {
            self.start(h, car, p, cross, surface, intensity, clock);
            return;
        };
        let s = self.strips[cur].as_ref().unwrap();
        if s.surface == surface && self.add(cur, p, cross, intensity) != Added::Full {
            return;
        }
        // A new surface or a full strip: the next strip starts at this
        // one's last point (0x5E6F1C..0x5E6FA3).
        let (lp, lc, li) = self.strips[cur].as_ref().unwrap().last();
        self.release(cur);
        let new = self.start(h, car, lp, lc, surface, li, clock);
        self.add(new, p, cross, intensity);
    }

    /// The draw's list updates (0x5D7E80 / 0x5D7D60) for one world update
    /// with that update's main view: each visible section not moved for
    /// 300 updates goes to the front, each strip drawn goes to the front
    /// of the strip list.
    pub fn touch(&mut self, view: &View, clock: u32) {
        let sections = self.section_order.clone();
        for si in sections {
            let Some(sec) = self.sections[si].as_ref() else { continue };
            if view.section_size(sec.min, sec.max) <= 10 || !view.visible(sec.min, sec.max) {
                continue;
            }
            if clock.wrapping_sub(sec.stamp) as i32 > 300 {
                self.sections[si].as_mut().unwrap().stamp = clock;
                Self::to_front(&mut self.section_order, si);
            }
            let strips = self.sections[si].as_ref().unwrap().strips.clone();
            for i in strips {
                let s = self.strips[i].as_ref().unwrap();
                if view.visible(s.min, s.max) && view.fade(s).is_some() {
                    Self::to_front(&mut self.order, i);
                }
            }
        }
    }

    /// The strips the main view draws, in the original's order (sections
    /// front first, each section's strips oldest first), with their fade.
    pub fn visit(&self, view: &View, mut f: impl FnMut(&Strip, u8)) {
        for &si in &self.section_order {
            let Some(sec) = self.sections[si].as_ref() else { continue };
            if view.section_size(sec.min, sec.max) <= 10 || !view.visible(sec.min, sec.max) {
                continue;
            }
            for &i in &sec.strips {
                let s = self.strips[i].as_ref().unwrap();
                if !view.visible(s.min, s.max) {
                    continue;
                }
                if let Some(fade) = view.fade(s) {
                    f(s, fade);
                }
            }
        }
    }

    /// A strip put in whole, at the front of the list, held by no wheel
    /// (the developer harness's copy of the original's strips, to draw
    /// them in the clone at the same place). The box grows as
    /// [`Strip`]'s points would grow it.
    pub fn restore(&mut self, car: usize, surface: u8, points: &[Point], clock: u32) {
        let Some(first) = points.first() else { return };
        let h = (usize::MAX, 0);
        let i = self.start(h, car, first.pos, first.cross(), surface, first.intensity as f32 / 255.0, clock);
        self.release(i);
        let s = self.strips[i].as_mut().unwrap();
        let n = points.len().min(POINTS);
        s.points[..n].copy_from_slice(&points[..n]);
        s.count = n;
        for w in points[..n].windows(2) {
            let r = Vec3::splat((w[1].pos - w[0].pos).length());
            s.min = s.min.min(w[1].pos - r);
            s.max = s.max.max(w[1].pos + r);
        }
        s.centre = (s.min + s.max) * 0.5;
        let (min, max, section) = (s.min, s.max, s.section);
        if let Some(sec) = self.sections.get_mut(section).and_then(|x| x.as_mut()) {
            sec.min = sec.min.min(min);
            sec.max = sec.max.max(max);
        }
    }

    /// A digest of the whole state (strip list order, points, sections),
    /// for the rate and determinism tests.
    pub fn digest(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |b: &[u8]| {
            for &x in b {
                h ^= x as u64;
                h = h.wrapping_mul(0x100_0000_01b3);
            }
        };
        for s in self.strips_in_order() {
            eat(&(s.car as u32).to_le_bytes());
            eat(&[s.surface, s.count as u8]);
            for p in &s.points[..s.count] {
                for v in p.pos.to_array() {
                    eat(&v.to_bits().to_le_bytes());
                }
                eat(&[p.cross[0] as u8, p.cross[1] as u8, p.cross[2] as u8, p.intensity]);
            }
        }
        for &si in &self.section_order {
            if let Some(sec) = &self.sections[si] {
                eat(&sec.key.to_le_bytes());
                eat(&(sec.strips.len() as u32).to_le_bytes());
            }
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(_: Vec3) -> f32 {
        0.0
    }

    fn sliding_wheel(hub: Vec3, velocity: Vec3) -> WheelIn {
        WheelIn {
            sliding: true,
            circle: 1.0,
            load: 3.0,
            on_ground: true,
            masked: false,
            velocity,
            axle: Vec3::Y,
            hub,
            width: 0.205,
            surface: 1,
        }
    }

    /// A locked wheel braking straight along +x: the half width is the
    /// tyre's (0.205 · 0.5 = 0.1025 m → 6/64 after truncation) and the
    /// intensity |axle · across| = 1 → 255 (the original's memory: 6 and
    /// 254 for a 206 braking at 1.0 − ε).
    #[test]
    fn straight_stop_packs_like_the_original() {
        let mut s = Skids::default();
        let mut g = flat;
        for t in 0..10 {
            let hub = Vec3::new(t as f32 * 0.3, 0.0, 0.3);
            s.lay((0, 0), hub, &sliding_wheel(hub, Vec3::new(18.0, 0.0, 0.0)), t, &mut g);
        }
        assert_eq!(s.len(), 1);
        let strip = s.strips_in_order().next().unwrap();
        // Straight on: every point after the second merges into the last
        // (1 − cos = 0 < 0.002) while the merged run stays within 3 m.
        assert_eq!(strip.count, 2, "{strip:?}");
        assert_eq!(strip.points[1].pos.x, 2.7);
        assert_eq!(strip.points[0].cross, [0, 6, 0]);
        assert_eq!(strip.points[0].intensity, 255);
    }

    /// Not sliding, the intensity is a third, at least 0.3; the unmarked
    /// surface lays at 0.
    #[test]
    fn intensity_rules() {
        let mut s = Skids::default();
        let mut g = flat;
        let mut w = sliding_wheel(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
        w.sliding = false;
        w.circle = 1.0;
        w.load = 9.0;
        s.lay((0, 0), Vec3::ZERO, &w, 0, &mut g);
        assert_eq!(s.strips_in_order().next().unwrap().points[0].intensity, 85);
        w.surface = UNMARKED_SURFACE;
        s.lay((1, 0), Vec3::ZERO, &w, 0, &mut g);
        assert_eq!(s.strips_in_order().next().unwrap().points[0].intensity, 0);
        // Under the load test and not sliding: nothing.
        w.load = 7.0;
        s.lay((2, 0), Vec3::ZERO, &w, 0, &mut g);
        assert_eq!(s.len(), 2);
    }

    /// 128 strips, then the least recently used goes.
    #[test]
    fn full_pool_drops_the_tail() {
        let mut s = Skids::default();
        let mut g = flat;
        for c in 0..(STRIPS + 5) {
            let hub = Vec3::new(c as f32 * 10.0, 0.0, 0.0);
            s.lay((c, 0), hub, &sliding_wheel(hub, Vec3::new(10.0, 0.0, 0.0)), 0, &mut g);
        }
        assert_eq!(s.len(), STRIPS);
        assert!(s.strips_in_order().all(|x| x.car >= 5));
    }

    /// A turn of more than 0.2 (1 − cos) lets go: the next update starts
    /// a new strip.
    #[test]
    fn sharp_turn_breaks() {
        let mut s = Skids::default();
        let mut g = flat;
        let v = Vec3::new(10.0, 0.0, 0.0);
        for (t, hub) in [
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 1.5, 0.0),
            Vec3::new(2.0, 3.0, 0.0),
        ]
        .into_iter()
        .enumerate()
        {
            s.lay((0, 0), hub, &sliding_wheel(hub, v), t as u32, &mut g);
        }
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn section_keys_are_64_m() {
        assert_eq!(section_key(Vec3::new(1.0, 1.0, 0.0)), 0);
        assert_eq!(section_key(Vec3::new(64.5, 0.0, 0.0)), 1);
        assert_eq!(section_key(Vec3::new(-0.5, 0.0, 0.0)), 0xFFFF);
        assert_eq!(section_key(Vec3::new(0.0, 130.0, 0.0)), 2 << 16);
    }
}
