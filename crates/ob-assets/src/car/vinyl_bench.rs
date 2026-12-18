//! Load times of cars with vinyls (a timing run, not a check): what the game does when a car loads with its vinyls
//! worn, when the vinyl shop re-skins the car for each vinyl it shows, and when a race loads vinyled opponents.
//! Every vinyl is read through [`vinyl_layers`], the one reader the game has (`skin.rs`): the images asked for
//! (image and mask of up to four layers), never the whole `VINYLS.BIN`.
//!
//! ```text
//! NFSU2_ROOT=<game> NFSU2_BASE=<set folder | off> OB_BENCH_CARS=240SX,GOLF,PEUGOT OB_BENCH_RUNS=7 \
//!   cargo test --release -p ob-assets vinyl_load_times -- --ignored --nocapture --test-threads=1
//! ```
//! `NFSU2_BASE=off` reads the game folder (the original's parser), a base set's folder reads that set. Run it once
//! per set (the original's, the old uncompressed one, the compressed one) on a quiet machine.
use super::*;
use ob_formats::formats::part_data::PartDb;
use std::collections::BTreeMap;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

#[test]
#[ignore = "a timing run: needs NFSU2_ROOT and NFSU2_BASE (a base set's folder, or off)"]
fn vinyl_load_times() {
    let root = crate::testkit::game_root();
    let mounted = crate::asset_layer::mount_from_env(&root);
    println!("bench base={mounted:?} NFSU2_BASE={:?}", std::env::var("NFSU2_BASE").ok());
    let globalb = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").unwrap();
    let db = ob_asset_format::game_tables::part_db(&globalb).unwrap();
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
    let cars: Vec<String> = env("OB_BENCH_CARS", "240SX,GOLF,PEUGOT").split(',').map(str::to_string).collect();
    let runs: usize = env("OB_BENCH_RUNS", "5").parse().unwrap();
    let mut race_total = 0.0;
    for car in &cars {
        let vinyls = db.slot_parts(car, 0x40);
        assert!(!vinyls.is_empty(), "{car} has no vinyls");
        let dir = ob_core::game_fs::path(&root, &format!("CARS/{car}"));
        // Four layers worn: vinyl i, i+1, i+2, i+3 of the car's list.
        let worn = |i: usize| -> BTreeMap<u8, u32> {
            (0..4u8).map(|l| (0x40 + l, vinyls[(i + l as usize) % vinyls.len()].hash)).collect()
        };
        // The vinyl shop: one re-skin per vinyl it shows (the first call is the cold one).
        let mut shop = Vec::new();
        for i in 0..vinyls.len().min(40) {
            let t = Instant::now();
            let layers = vinyl_layers(&dir, car, &db, &worn(i));
            shop.push(ms(t));
            assert!(!layers.is_empty(), "{car}: vinyl {i} gave no layer");
        }
        let first = shop[0];
        let max = shop.iter().cloned().fold(0.0, f64::max);
        println!(
            "bench car={car} shop re-skin: first {first:.2} ms, median {:.2} ms, max {max:.2} ms ({} vinyls)",
            median(&mut shop),
            vinyls.len()
        );
        // A car load without and with its vinyls worn.
        let (mut plain, mut with) = (Vec::new(), Vec::new());
        for r in 0..runs {
            let t = Instant::now();
            let _ = Car::load_with(&root, car, &BTreeMap::new()).unwrap();
            plain.push(ms(t));
            let t = Instant::now();
            let _ = Car::load_with(&root, car, &worn(r)).unwrap();
            with.push(ms(t));
        }
        let (p, w) = (median(&mut plain), median(&mut with));
        println!("bench car={car} load: stock {p:.1} ms, vinyls worn {w:.1} ms (vinyls add {:.1} ms)", w - p);
        race_total += w;
    }
    println!("bench race: {} vinyled opponents one after the other: {race_total:.1} ms", cars.len());
}
