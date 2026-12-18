//! `car_inspect CAR` — list a car's stock-candidate solids with recovered
//! full names, and the textures and light materials their materials use.
use std::collections::HashMap;

use ob_asset_format::meshes::files::FileLists;
use ob_formats::formats::hash::bin_hash;

fn main() -> anyhow::Result<()> {
    // A developer tool: the developer cache, never the player's (docs/developing/asset-cache.md).
    ob_core::platform::dirs::developer_program();
    let car = std::env::args().nth(1).unwrap_or_else(|| "240SX".into());
    let root = ob_core::game_root();
    let mut names: HashMap<u32, String> = HashMap::new();
    for file in [ob_core::game_fs::path(&root, &format!("CARS/{car}/TEXTURES.BIN")), ob_core::game_fs::path(&root, "CARS/TEXTURES.BIN")] {
        let data = std::fs::read(&file)?;
        for t in ob_asset_format::textures::packs_of(&data).into_iter().flatten().flatten() {
            names.insert(t.hash, t.name);
        }
    }
    // Light materials from GLOBALB (name at +0x14 of each 0xA0 record).
    let globalb = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN")?;
    for r in ob_asset_format::cars::light_material_records(&globalb) {
        let name = ob_formats::formats::reader::read_cstr(r, 0x14, 0x1C);
        names.insert(bin_hash(&name), format!("LM:{name}"));
    }
    if std::env::args().any(|a| a == "--textures") {
        let mut v: Vec<_> = names.values().filter(|n| !n.starts_with("LM:")).cloned().collect();
        v.sort();
        println!("{}", v.join(" "));
        return Ok(());
    }
    let file = ob_core::game_fs::path(&root, &format!("CARS/{car}/GEOMETRY.BIN"));
    let data = ob_core::game_fs::read_file(&file)?;
    let n = |h: &u32| names.get(h).cloned().unwrap_or(format!("{h:08X}?"));
    for list in FileLists::of(&file, &data) {
        for s in list.map_err(anyhow::Error::msg)? {
            if !(s.name.contains("KIT00") || s.name.contains("BASE")) || !s.name.ends_with("_A") {
                continue;
            }
            println!("{} flags {:#x}", s.name, s.mesh_flags);
            for m in &s.materials {
                let tex = s.textures.get(m.texture_slot as usize).map(n).unwrap_or("-".into());
                let lm = s.light_materials.get(m.light_material as usize).map(n).unwrap_or("default".into());
                println!("    {:30} {:20} idx {}", tex, lm, m.index_count);
            }
        }
    }
    Ok(())
}
