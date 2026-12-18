//! The dyno's slider ranges (0x5B2990) and the tuned fields at both ends of
//! every slider (0x5B4790), every part fitted: a check that the writers
//! stay finite and inside the ranges.
use ob_formats::formats::reader::{read_cstr, read_f32};
use ob_assets::tuning::{Settings, apply, field, slider_range};

fn main() -> anyhow::Result<()> {
    let root = ob_core::game_root();
    let globalb = std::fs::read(root.join("GLOBAL/GLOBALB.BUN"))?;
    let file = ob_asset_format::game_tables::CareerFile::packed(&root)?;
    let career = file.tables(&|_, body, _| body.into())?;
    let packages = ob_assets::performance::parse(career.package_records().unwrap());
    let table = ob_assets::tuning::parse(career.tuning_records().unwrap());
    let only = std::env::args().nth(1);
    let fitted = |p: u8| p != 9 && p != 8 && p != 12 && p != 13 && p != 29 && p != 30 && p != 31 && p != 32 && p != 40 && p != 41;
    for stock in ob_asset_format::cars::type_records(&globalb).unwrap().take(31) {
        let name = read_cstr(stock, 0, 0x20);
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let mut up = stock.to_vec();
        ob_assets::performance::upgrade(&mut up, &packages, &fitted);
        println!("{name}");
        for p in 0..25u8 {
            let Some((lo, hi)) = slider_range(&up, stock, &table, &fitted, p, 0) else { continue };
            let f = field(p, 0).unwrap();
            let mut ends = Vec::new();
            for t in [-1.0, 0.0, 1.0] {
                let mut s = Settings::default();
                for k in 0..9 {
                    s.set_t(p, k, t);
                }
                let mut r = up.clone();
                apply(&mut r, stock, &table, &fitted, &s);
                ends.push(read_f32(&r, f));
            }
            println!("  {p:2} range {lo:9.4} .. {hi:9.4}  field {:9.4} -> {:9.4} / {:9.4} / {:9.4}", read_f32(&up, f), ends[0], ends[1], ends[2]);
        }
    }
    Ok(())
}
