//! The test set's placeholder HUD (issue #92, slice 5): one FEng package (`HUD_SingleRace`) of our own with the objects
//! the engine's HUD code fills in by name (speed, gear, rpm needle, lap, times, place, countdown), a font made from the
//! 5 by 7 pixel letters below (drawn here, three times enlarged) and the three small images it draws. It is a stand-in:
//! the original's HUD is a large package of its own art, which the set does not carry. Placement, sizes and the look are
//! this crate's.

use crate::chunks::{Out, put_f32, put_u32};
use ob_formats::formats::hash::{bin_hash, fe_hash};
use ob_formats::formats::texture::{Blend, PixelFormat, Scroll, Texture};
use ob_formats::formats::texwizard::tpk_bytes;

pub const PACKAGE: &str = "HUD_SingleRace";
pub const FONT: &str = "TC_FONT";
pub const FONT_TEXTURE: &str = "TC_FONT_TEX";
pub const DIAL: &str = "TC_HUD_DIAL";
pub const NEEDLE: &str = "TC_HUD_NEEDLE";
pub const PANEL: &str = "TC_HUD_PANEL";

/// The glyph cell in the atlas, texels, and the atlas' size.
const CELL: (u32, u32) = (16, 24);
const ATLAS: (u32, u32) = (128, 256);
const COLUMNS: u32 = 8;
/// The characters the font has, from this one: space up to underscore (the ASCII block), 64 characters.
const FIRST: u8 = 0x20;

/// 5 by 7 letter shapes, seven rows of five characters (`#` set) per character.
fn shape(c: char) -> [&'static str; 7] {
    match c {
        '0' => [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
        '1' => ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
        '2' => [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
        '3' => ["####.", "....#", "....#", ".###.", "....#", "....#", "####."],
        '4' => ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
        '5' => ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
        '6' => [".###.", "#....", "#....", "####.", "#...#", "#...#", ".###."],
        '7' => ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
        '8' => [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
        '9' => [".###.", "#...#", "#...#", ".####", "....#", "....#", ".###."],
        'A' => [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'B' => ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
        'C' => [".###.", "#...#", "#....", "#....", "#....", "#...#", ".###."],
        'D' => ["####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####."],
        'E' => ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
        'F' => ["#####", "#....", "#....", "####.", "#....", "#....", "#...."],
        'G' => [".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".###."],
        'H' => ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'I' => [".###.", "..#..", "..#..", "..#..", "..#..", "..#..", ".###."],
        'J' => ["..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##.."],
        'K' => ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"],
        'L' => ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
        'M' => ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
        'N' => ["#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#"],
        'O' => [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'P' => ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
        'Q' => [".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#"],
        'R' => ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
        'S' => [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
        'T' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
        'U' => ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'V' => ["#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#.."],
        'W' => ["#...#", "#...#", "#...#", "#.#.#", "#.#.#", "##.##", "#...#"],
        'X' => ["#...#", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "#...#"],
        'Y' => ["#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#.."],
        'Z' => ["#####", "....#", "...#.", "..#..", ".#...", "#....", "#####"],
        ':' => [".....", "..#..", "..#..", ".....", "..#..", "..#..", "....."],
        '.' => [".....", ".....", ".....", ".....", ".....", ".##..", ".##.."],
        '/' => ["....#", "....#", "...#.", "..#..", ".#...", "#....", "#...."],
        '-' => [".....", ".....", ".....", "#####", ".....", ".....", "....."],
        '%' => ["##..#", "##..#", "...#.", "..#..", ".#...", "#..##", "#..##"],
        '!' => ["..#..", "..#..", "..#..", "..#..", "..#..", ".....", "..#.."],
        _ => ["....."; 7],
    }
}

/// The atlas: white letters, alpha from the shape, each pixel three texels wide and tall, cells of [`CELL`].
fn atlas() -> Texture {
    let (w, h) = ATLAS;
    let mut data = vec![0u8; (w * h * 4) as usize];
    for code in FIRST..FIRST + 64 {
        let i = (code - FIRST) as u32;
        let (cx, cy) = ((i % COLUMNS) * CELL.0, (i / COLUMNS) * CELL.1);
        for (row, line) in shape(code as char).iter().enumerate() {
            for (col, px) in line.bytes().enumerate() {
                if px != b'#' {
                    continue;
                }
                for (dy, dx) in (0..3).flat_map(|y| (0..3).map(move |x| (y, x))) {
                    let (x, y) = (cx + 1 + col as u32 * 3 + dx, cy + 1 + row as u32 * 3 + dy);
                    let at = ((y * w + x) * 4) as usize;
                    data[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
    }
    texture(FONT_TEXTURE, w, h, data)
}

fn texture(name: &str, w: u32, h: u32, data: Vec<u8>) -> Texture {
    Texture {
        name: name.into(),
        hash: bin_hash(name),
        width: w,
        height: h,
        format: PixelFormat::Rgba8,
        mip_count: 1,
        data: data.into(),
        palette: Vec::new(),
        alpha_test: false,
        blend: Blend::Alpha,
        rendering_order: 0,
        late_buckets: false,
        scroll: Scroll::default(),
    }
}

/// A 64 by 64 image from a function of the pixel (BGRA out is made here: `f` gives RGBA).
fn image(name: &str, f: impl Fn(i32, i32) -> [u8; 4]) -> Texture {
    let mut data = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let [r, g, b, a] = f(x, y);
            data.extend_from_slice(&[b, g, r, a]);
        }
    }
    texture(name, 64, 64, data)
}

/// The HUD's textures: the font's atlas, a ring (the rpm dial), a needle and a translucent panel.
pub fn textures() -> Vec<Texture> {
    vec![
        atlas(),
        image(DIAL, |x, y| {
            let (dx, dy) = (x as f32 - 31.5, y as f32 - 31.5);
            let r = (dx * dx + dy * dy).sqrt();
            if (28.0..31.5).contains(&r) {
                [235, 235, 235, 230]
            } else if r < 28.0 {
                [10, 12, 20, 120]
            } else {
                [0, 0, 0, 0]
            }
        }),
        // The needle is the upper half of its image: it turns about the image's centre, the dial's.
        image(NEEDLE, |x, y| if (28..36).contains(&x) && y < 32 { [255, 90, 40, 255] } else { [0, 0, 0, 0] }),
        image(PANEL, |_, _| [8, 10, 18, 150]),
    ]
}

/// The font chunk (0x30201): the header at 0x200 and the glyph table (no kerning), laid out as the engine's reader takes it.
pub fn font() -> Vec<u8> {
    let mut b = vec![0u8; 0x200 + 0x50 + 64 * 16 + 8];
    b[..FONT.len()].copy_from_slice(FONT.as_bytes());
    b[0x100..0x100 + FONT_TEXTURE.len()].copy_from_slice(FONT_TEXTURE.as_bytes());
    let h = 0x200;
    b[h..h + 4].copy_from_slice(b"FNTF");
    b[h + 0x0A..h + 0x0C].copy_from_slice(&64u16.to_le_bytes());
    put_u32(&mut b, h + 0x0C, 0x40000);
    put_u32(&mut b, h + 0x14, 0x50); // the glyph table, from FNTF
    put_u32(&mut b, h + 0x18, 0x50 + 64 * 16); // the kerning table (empty)
    put_u32(&mut b, h + 0x24, CELL.1);
    put_f32(&mut b, h + 0x40, 1.0 / ATLAS.0 as f32);
    put_f32(&mut b, h + 0x44, 1.0 / ATLAS.1 as f32);
    for code in FIRST..FIRST + 64 {
        let i = (code - FIRST) as u32;
        let g = h + 0x50 + i as usize * 16;
        b[g..g + 2].copy_from_slice(&(code as u16).to_le_bytes());
        b[g + 2] = 15; // width
        b[g + 3] = 23; // height
        let (x, y) = ((i % COLUMNS) * CELL.0, (i / COLUMNS) * CELL.1);
        b[g + 4..g + 6].copy_from_slice(&(x as u16 + 1).to_le_bytes());
        b[g + 6..g + 8].copy_from_slice(&(y as u16 + 1).to_le_bytes());
        b[g + 14..g + 16].copy_from_slice(&17i16.to_le_bytes());
    }
    b
}

// ---- the FEng package ---------------------------------------------------------------------------------------------

fn tag4(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = tag.to_vec();
    v.extend((body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

fn tag2(tag: &[u8; 2], body: &[u8]) -> Vec<u8> {
    let mut v = tag.to_vec();
    v.extend((body.len() as u16).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// What one object draws.
enum Draw {
    /// A string in the font, `justify` as the engine's `Sj` (1 centred, 2 right-aligned, 0 left).
    Text(&'static str, u32),
    /// An image of the named texture, `w` by `h`, `pivot_y` the rotation centre's offset in the image's own units.
    Image(&'static str, f32, f32, f32),
}

struct Obj {
    name: &'static str,
    /// The name's hash when it is not the name's own (the countdown is known by hash only).
    hash: Option<u32>,
    draw: Draw,
    /// Position from the canvas centre (640 by 480), colour (R, G, B, A).
    at: (f32, f32),
    colour: [u8; 4],
}

const WHITE: [u8; 4] = [255, 255, 255, 255];
const GOLD: [u8; 4] = [255, 210, 80, 255];

fn objects() -> Vec<Obj> {
    let t = |name, text, j, x, y, colour| Obj { name, hash: None, draw: Draw::Text(text, j), at: (x, y), colour };
    vec![
        Obj {
            name: "TimeAsLeaderBacking",
            hash: None,
            draw: Draw::Image(PANEL, 232.0, 78.0, 0.0),
            at: (-200.0, -190.0),
            colour: WHITE,
        },
        Obj {
            name: "PositionBacking",
            hash: None,
            draw: Draw::Image(PANEL, 232.0, 78.0, 0.0),
            at: (200.0, -190.0),
            colour: WHITE,
        },
        Obj {
            name: "tach_fill",
            hash: None,
            draw: Draw::Image(PANEL, 230.0, 110.0, 0.0),
            at: (205.0, 175.0),
            colour: WHITE,
        },
        t("LapText", "LAP", 0, -304.0, -222.0, GOLD),
        t("LapNumber", " 1", 0, -226.0, -222.0, WHITE),
        t("NumberLaps", "/ 2", 0, -192.0, -222.0, WHITE),
        t("CurrentLapTimeText", "TIME", 0, -304.0, -192.0, GOLD),
        t("CurrentLapTime", "--:--.--", 0, -226.0, -192.0, WHITE),
        t("BestLapTimeText", "BEST", 0, -304.0, -162.0, GOLD),
        t("BestLapTime", "--:--.--", 0, -226.0, -162.0, WHITE),
        t("RacePositionNumber", "1", 0, 100.0, -222.0, WHITE),
        t("NumberRacers", "/2", 0, 118.0, -222.0, WHITE),
        t("TimeText", "RACE", 0, 100.0, -192.0, GOLD),
        t("RaceTime", "00:00.00", 0, 176.0, -192.0, WHITE),
        Obj {
            name: "GearBkg",
            hash: None,
            draw: Draw::Image(DIAL, 100.0, 100.0, 0.0),
            at: (255.0, 175.0),
            colour: WHITE,
        },
        Obj {
            name: "3rdPersonNeedle",
            hash: None,
            draw: Draw::Image(NEEDLE, 5.0, 84.0, 0.0),
            at: (255.0, 175.0),
            colour: WHITE,
        },
        t("3rdPersonGear", "N", 1, 255.0, 200.0, GOLD),
        t("3rdPersonSpeed", "  0", 2, 185.0, 168.0, WHITE),
        t("3rdPersonSpeedUnits", "KM/H", 0, 110.0, 200.0, GOLD),
        Obj { name: "Countdown", hash: Some(0x2DA2_20AA), draw: Draw::Text("3", 5), at: (0.0, -40.0), colour: GOLD },
    ]
}

fn object(o: &Obj, resource: u32, guid: u32) -> Vec<u8> {
    let hash = o.hash.unwrap_or_else(|| fe_hash(o.name));
    let mut d = Vec::new();
    d.extend(tag2(b"Ot", &(if matches!(o.draw, Draw::Text(..)) { 2u32 } else { 1u32 }).to_le_bytes()));
    d.extend(tag2(b"Oh", &hash.to_le_bytes()));
    let mut op = [0u8; 16];
    put_u32(&mut op, 0, guid);
    put_u32(&mut op, 4, hash);
    put_u32(&mut op, 8, 0); // flags: always shown, the HUD's own code hides what it must
    put_u32(&mut op, 12, resource);
    d.extend(tag2(b"OP", &op));
    let mut sa = vec![0u8; 21 * 4];
    let [r, g, b, a] = o.colour;
    for (i, c) in [b, g, r, a].into_iter().enumerate() {
        put_u32(&mut sa, i * 4, c as u32);
    }
    let (w, h, pivot) = match o.draw {
        Draw::Image(_, w, h, p) => (w, h, p),
        Draw::Text(..) => (1.0, 1.0, 0.0),
    };
    put_f32(&mut sa, 5 * 4, pivot * h); // pivot y
    put_f32(&mut sa, 7 * 4, o.at.0);
    put_f32(&mut sa, 8 * 4, o.at.1);
    // Drawing order: the engine draws the larger depth first, so the panels (far), then the dial, the needle, the texts.
    let z = match (&o.draw, o.name) {
        (Draw::Text(..), _) => 1.0,
        (_, "3rdPersonNeedle") => 2.0,
        (_, "GearBkg") => 3.0,
        _ => 4.0,
    };
    put_f32(&mut sa, 9 * 4, z);
    put_f32(&mut sa, 13 * 4, 1.0); // the rotation quaternion's w
    put_f32(&mut sa, 14 * 4, w);
    put_f32(&mut sa, 15 * 4, h);
    put_f32(&mut sa, 16 * 4, 1.0);
    for (i, v) in [0.0f32, 0.0, 1.0, 1.0].into_iter().enumerate() {
        put_f32(&mut sa, (17 + i) * 4, v);
    }
    d.extend(tag2(b"SA", &sa));
    if let Draw::Text(text, justify) = o.draw {
        let mut units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        units.extend([0, 0]);
        d.extend(tag2(b"St", &units));
        d.extend(tag2(b"Sj", &justify.to_le_bytes()));
    }
    tag4(b"FObj", &tag4(b"ObjD", &d))
}

/// The package's bytes (an FEng file; the bundle holds it in a 0x30203 chunk).
pub fn package() -> Vec<u8> {
    let objs = objects();
    // Resources: the font, then each image's texture once.
    let mut names = Vec::new();
    let mut entries = Vec::new();
    let mut index = std::collections::HashMap::new();
    let mut add = |name: &str, kind: u32| -> u32 {
        *index.entry(name.to_string()).or_insert_with(|| {
            let at = names.len() as u32;
            names.extend_from_slice(name.as_bytes());
            names.push(0);
            let mut e = [0u8; 24];
            put_u32(&mut e, 0, bin_hash(name));
            put_u32(&mut e, 4, at);
            put_u32(&mut e, 8, kind);
            entries.push(e);
            entries.len() as u32 - 1
        })
    };
    let font = add(FONT, 2);
    let resources: Vec<u32> = objs
        .iter()
        .map(|o| match o.draw {
            Draw::Text(..) => font,
            Draw::Image(t, ..) => add(t, 1),
        })
        .collect();
    let mut rq = (entries.len() as u32).to_le_bytes().to_vec();
    for e in &entries {
        rq.extend_from_slice(e);
    }
    let mut head = vec![0u8; 0x18];
    head.extend_from_slice(PACKAGE.as_bytes());
    head.push(0);
    head.extend_from_slice(b"FeBin\\HUD\\\0");
    let mut body = tag4(b"PkHd", &head);
    body.extend(tag4(b"Res0", &[tag4(b"RsNm", &names), tag4(b"RsRq", &rq)].concat()));
    let mut obj_part = tag4(b"Butn", &[]);
    for (i, o) in objs.iter().enumerate() {
        obj_part.extend(object(o, resources[i], 0x7C00 + i as u32));
    }
    body.extend(tag4(b"Obj0", &obj_part));
    tag4(b"FEng", &body)
}

/// The bundle the in-game files carry: the package, the font and the textures.
pub fn bundle() -> Vec<u8> {
    let mut o = Out { buf: tpk_bytes(&textures()) };
    o.leaf(0x0003_0203, &package());
    o.leaf(0x0003_0201, &font());
    o.buf
}
