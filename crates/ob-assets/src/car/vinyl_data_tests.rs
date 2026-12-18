//! The shipped vinyl data as SPEED2.EXE finds it (docs/modding/asset-format/textures.md §13):
//! every car walks the same vinyl parts (slot 0x40's group `VINYL`, the colour slots 0x4D–0x5C
//! group `PAINT`, 0x6101F0), and a vinyl's pixels on a car are `<skin_name>_<TEXTURE>` and its
//! `_MASK` (0x61D630 / 0x61D6E0: car type +0x20, '_', the part's TEXTURE string) in that car's
//! own `CARS/<NAME>/VINYLS.BIN` (loaded by 0x63AE80 for every type but traffic).
use super::*;
use ob_formats::formats::bundle;
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::part_data::PartDb;

/// Part kind (+5 & 0x1F) no Graphics Shop group lists (0x546040's 28 groups skip it): the contest
/// and debug vinyls, reached only by cheat (0x579DB0, 0x579D70).
const UNLISTED_KIND: u8 = 0x1C;

fn cstr(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).into_owned()
}

/// Every texture hash in a VINYLS.BIN (headers only; no block is decompressed).
fn pack_hashes(data: &[u8]) -> Vec<u32> {
    let hashes = std::sync::Mutex::new(Vec::new());
    bundle::walk(bundle::chunks(data, 0), &mut |c| {
        if c.id == bundle::id::TEXTURE_PACK {
            let _ = ob_formats::formats::texture::parse_texture_pack_where(c, &|h| {
                hashes.lock().unwrap().push(h);
                false
            });
        }
    });
    hashes.into_inner().unwrap()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_car_finds_its_vinyl_images_by_skin_name() {
    let root = crate::testkit::game_root();
    let globalb = std::fs::read(root.join("GLOBAL/GLOBALB.BUN")).unwrap();
    let db = PartDb::load(&globalb).unwrap();
    let chunk = bundle::chunks(&globalb, 0).find(|c| c.id == record::CAR_TYPES).unwrap();
    let (vinyl, paint) = (bin_hash("VINYL"), bin_hash("PAINT"));
    let mut cars = 0;
    for r in chunk.payload().chunks_exact(record::CAR_TYPE_SIZE) {
        let (name, skin) = (cstr(&r[..0x20]), cstr(&r[0x20..0x40]));
        let traffic = u32::from_le_bytes(r[0x844..0x848].try_into().unwrap()) == 2;
        // 0x6101F0: one shared group for every car type, no per-car vinyls.
        assert_eq!(db.slot_groups(&name, 0x40), [vinyl, 0], "{name}");
        for slot in 0x4D..=0x5C {
            assert_eq!(db.slot_groups(&name, slot), [paint, 0], "{name} slot {slot:#x}");
        }
        // 0x63AFBD: traffic types never load a VINYLS.BIN (their files are empty anyway).
        let Ok(data) = std::fs::read(root.join(format!("CARS/{name}/VINYLS.BIN"))) else { continue };
        if traffic {
            continue;
        }
        let in_pack = pack_hashes(&data);
        let mut wanted = std::collections::HashSet::new();
        for p in db.slot_parts(&name, 0x40) {
            let texture =
                db.attribute(p, bin_hash("TEXTURE")).and_then(|i| db.string(i)).expect("every vinyl names a TEXTURE");
            let pair = [bin_hash(&format!("{skin}_{texture}")), bin_hash(&format!("{skin}_{texture}_MASK"))];
            wanted.extend(pair);
            // Every vinyl a shop group can list has both images on every car.
            if p.kind & 0x1F != UNLISTED_KIND {
                assert!(pair.iter().all(|h| in_pack.contains(h)), "{name}: {skin}_{texture} or its mask missing");
            }
            // The paint screen's strip has at most three colours (0x53BD60); the compositor
            // weighs only the first three colour slots (0x611B10).
            assert!(db.attribute(p, bin_hash("NUMREMAPCOLOURS")).unwrap_or(0) <= 3);
            // 0x61DA4B: a layer without NUMCOLOURS ends the whole composite (0x61DD60); every
            // shipped vinyl has it, 0x10 or 0x40 (unique: the other layers are cleared, 0x50EF10).
            assert!(matches!(db.attribute(p, bin_hash("NUMCOLOURS")), Some(0x10 | 0x40)), "{name}: {texture}");
        }
        // No image in the file that no vinyl names.
        assert!(in_pack.iter().all(|h| wanted.contains(h)), "{name}: VINYLS.BIN holds an image no vinyl names");
        cars += 1;
    }
    assert_eq!(cars, 29, "racer folders with a VINYLS.BIN (CIVIC and RSX have no folder)");
}

/// Every image in a car's VINYLS.BIN, image or mask, is 512 x 512 with 7 mip levels, stored
/// palettised (P8; docs/formats/career-1.md "Vinyls on the car").
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn vinyl_images_are_512_square_p8() {
    let root = crate::testkit::game_root();
    let data = std::fs::read(root.join("CARS/350Z/VINYLS.BIN")).unwrap();
    let mut n = 0;
    bundle::walk(bundle::chunks(&data, 0), &mut |c| {
        if c.id == bundle::id::TEXTURE_PACK {
            for t in ob_formats::formats::texture::parse_texture_pack(c).unwrap() {
                assert_eq!((t.width, t.height, t.mip_count), (512, 512, 7), "{}", t.name);
                assert!(matches!(t.format, ob_formats::formats::texture_data::PixelFormat::P8), "{}", t.name);
                n += 1;
            }
        }
    });
    assert_eq!(n, 1788);
}
