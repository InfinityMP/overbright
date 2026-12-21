use crate::*;

/// `game --bench soak [cycles]`: a long session's memory, cycle by cycle.
/// Each cycle is what a player does between two shop visits: a stock car
/// from the car lot into the current slot (the car loaded for free roam),
/// a few seconds of free roam, the body shop's part lists stepped through
/// (each list opened, eight steps down, closed; the FE car built ahead and
/// swapped as in the window), a rim brand's styles, the paint shop's base
/// paints and the vinyls, the dyno's scene, a race's start, the in-game
/// map and the SMS mailbox, then back to free roam. After each cycle the
/// process's resident and private memory and the GPU memory the device
/// allocated (the allocator report: textures and buffers by label) are
/// printed. The first `NFSU2_SOAK_WARMUP` cycles (default 2) fill what is
/// made once a run (programs, caches); the growth over the cycles after
/// them is fitted (least squares, MB per cycle). With `NFSU2_SOAK_MAX_MB`
/// (MB per cycle of the memory the game holds, `NFSU2_ALLOC_COUNT=1`; the
/// resident memory without the count) and `NFSU2_SOAK_MAX_GPU_MB` (GPU MB
/// per cycle) the run fails when the growth is over either. Default 6
/// cycles.
/// `NFSU2_SOAK_PHASES` (comma-separated: lot, trade, shop, rims, paint, perf,
/// dyno, race, map, roam; default all but roam, free roam entered 20
/// times) runs only those, to find which one grows.
pub(crate) fn bench_soak(game: &mut Game, step: impl Fn(&mut Game) -> Result<()>, cycles: usize) -> Result<()> {
    let cycles = if cycles == 600 { 6 } else { cycles.max(2) };
    let warmup: usize = std::env::var("NFSU2_SOAK_WARMUP").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    // With NFSU2_BENCH_AUDIO=1 the sounds play on the offline mixer, a
    // frame's worth pumped after each frame (as the device's callback
    // takes them; nothing is heard).
    let mut pumped = Vec::new();
    let mut frames = |game: &mut Game, n: usize| -> Result<()> {
        for _ in 0..n {
            step(game)?;
            game.draw()?;
            if let Some(a) = game.audio.as_ref() {
                pumped.clear();
                a.mixer.pump(audio_capture_rate() as usize / 60, &mut pumped);
            }
        }
        Ok(())
    };
    // A key, then the frames a player looks at its result for.
    macro_rules! key {
        ($game:expr, $k:expr, $n:expr) => {{
            $game.menu_key($k)?;
            frames($game, $n)?;
        }};
    }
    ob_menus::frontend::career::UNLOCK_ALL.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Some(p) = game.profile.as_mut() {
        p.cash = 9_000_000;
    }
    let shop_of = |g: &Game, name: &str| g.game_data.career.shops.iter().find(|s| s.name == name).map(|s| s.hash);
    let lot = {
        let p = game.profile.as_ref().context("a profile")?;
        p.lot_cars(&game.game_data.career, &game.game_data.car_types)
    };
    anyhow::ensure!(lot.len() >= 2, "the car lot offers {} cars", lot.len());
    let race = game
        .game_data
        .career
        .stage_events(&game.game_data.root, 1)
        .iter()
        .find(|e| e.kind == career::EventKind::Circuit)
        .map(|e| e.index)
        .context("a stage 1 circuit")?;
    game.explore(None)?;
    frames(game, 60)?;
    // A shop's question: Yes (Left when No is focused) and Accept; a note:
    // Accept.
    let answer = |game: &mut Game| -> Result<()> {
        for _ in 0..3 {
            match &game.mode {
                Mode::Menu(Menu::Dialog(d, _)) if d.buttons.len() > 1 => {
                    if d.selected != 0 {
                        game.menu_key(Key::Left)?;
                    }
                    game.menu_key(Key::Accept)?;
                }
                Mode::Menu(Menu::Dialog(..) | Menu::McMessage(..)) => game.menu_key(Key::Accept)?,
                _ => break,
            }
        }
        Ok(())
    };
    let phases = std::env::var("NFSU2_SOAK_PHASES").ok().filter(|v| !v.trim().is_empty());
    let on = |p: &str| match phases.as_deref() {
        Some(l) => l.split(',').any(|x| x.trim() == p),
        None => p != "roam",
    };
    let mut samples: Vec<Sample> = Vec::new();
    let before = Sample::now(game);
    println!("soak start: {}", before.line());
    for cycle in 0..cycles {
        // The car lot: a new stock car into the slot, loaded for free roam.
        let car = game.game_data.car_types[lot[cycle % lot.len()]].name.clone();
        if on("lot") {
            if let Some(p) = game.profile.as_mut() {
                let slot = p.slot;
                p.take_stock_car(slot, &car);
                p.cash = 9_000_000;
            }
            game.explore(None)?;
            frames(game, 180)?;
        }
        // Two trades at the car lot back to back (the car driven for a
        // stock one, through the lot's own keys, its question and save
        // point), then the drive on in the new car.
        if on("trade") {
            for k in 0..2 {
                game.shop.visit = shop_of(game, "CC_CAR_LOT_1");
                game.mode = game.career_lot();
                frames(game, 30)?;
                let n = match &game.mode {
                    Mode::Menu(Menu::CarLot(l)) => l.cars.len(),
                    _ => 0,
                };
                anyhow::ensure!(n >= 2, "the car lot offers {n} cars");
                for _ in 0..(1 + (2 * cycle + k) % (n - 1)) {
                    key!(game, Key::Right, 8);
                }
                key!(game, Key::Accept, 8);
                answer(game)?;
                for _ in 0..4 {
                    if matches!(game.mode, Mode::Explore) {
                        break;
                    }
                    // The save point: No (focused) goes on to the city.
                    key!(game, Key::Accept, 4);
                }
                game.shop.visit = None;
                frames(game, 120)?;
            }
        }
        // The body shop's lists.
        if on("shop") {
            game.shop.visit = shop_of(game, "IND_BODYSHOP_2");
            let Mode::Menu(Menu::Parts(b)) = game.parts_browser(0, None) else { anyhow::bail!("the body shop") };
            game.mode = game.parts_browser(0, None);
            frames(game, 30)?;
            for (c, cat) in b.categories.iter().enumerate() {
                if cat.locked || cat.action != screens::CategoryAction::Parts || cat.parts.len() < 2 {
                    continue;
                }
                game.mode = game.parts_browser(c, None);
                key!(game, Key::Accept, 6);
                for _ in 0..8.min(cat.parts.len() - 1) {
                    key!(game, Key::Down, 6);
                }
                // Bought and fitted (Yes on the question, OK on any note).
                key!(game, Key::Accept, 6);
                answer(game)?;
                frames(game, 6)?;
                key!(game, Key::Back, 6);
            }
        }
        // A rim brand's styles.
        if on("rims") {
            let brand = (0..game.rim_brands().len())
                .find(|&i| matches!(game.rims_browser(i, None, None), Mode::Menu(Menu::Parts(ref b)) if b.categories.len() > 1));
            if let Some(brand) = brand {
                game.mode = game.rims_browser(brand, None, None);
                frames(game, 6)?;
                for _ in 0..6 {
                    key!(game, Key::Right, 6);
                }
            }
        }
        // The paint shop: base paints, then the vinyls.
        if on("paint") {
            game.shop.visit = shop_of(game, "IND_GRAPHICS");
            game.mode = game.paint_shop(0, None, None);
            key!(game, Key::Accept, 6);
            for _ in 0..8 {
                key!(game, Key::Right, 6);
            }
            game.mode = game.vinyl_browser(0x40, None, None);
            key!(game, Key::Accept, 6);
            for _ in 0..8 {
                key!(game, Key::Down, 6);
            }
        }
        // The performance shop: a part of each category bought.
        if on("perf") {
            game.shop.visit = shop_of(game, "IND_PERFORMANCE_2");
            for c in 0..3 {
                game.mode = game.perf_category_menu(c);
                frames(game, 6)?;
                key!(game, Key::Accept, 6);
                if !matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::PerfPackage))) {
                    continue;
                }
                key!(game, Key::Accept, 6);
                for _ in 0..2 {
                    key!(game, Key::Down, 6);
                }
                key!(game, Key::Accept, 6);
                answer(game)?;
                if matches!(game.mode, Mode::Menu(Menu::BrandSelect(..))) {
                    key!(game, Key::Accept, 6);
                }
                answer(game)?;
                frames(game, 6)?;
            }
        }
        game.shop.visit = None;
        // The dyno's scene.
        if on("dyno") {
            game.explore(None)?;
            game.dyno.tuning_mode = 0;
            game.mode = game.enter_dyno_scene();
            frames(game, 120)?;
        }
        // A race's start, then back to the city.
        if on("race") {
            game.explore(None)?;
            game.start_race(race, false, false)?;
            frames(game, 240)?;
            game.explore(None)?;
            frames(game, 60)?;
        }
        // The map and the SMS mailbox.
        if on("map") {
            if let Some(m) = game.in_game_map() {
                game.mode = m;
                frames(game, 30)?;
            }
            game.mode = Mode::Explore;
            if let Some(m) = game.sms_open() {
                game.mode = m;
                frames(game, 30)?;
            }
            game.explore(None)?;
            frames(game, 60)?;
        }
        // Free roam entered again and again (a drive-out's way back).
        if on("roam") {
            for _ in 0..20 {
                game.explore(None)?;
                frames(game, 30)?;
            }
        }
        let s = Sample::now(game);
        // NFSU2_VRAM_REPORT=file: the device's allocations by label after
        // each cycle (file.<cycle>), to name what grows.
        if let (Ok(f), Some(w)) = (std::env::var("NFSU2_VRAM_REPORT"), game.platform.window.as_ref())
            && let Some(r) = ob_render::prof::gpu::allocator_report(&w.gpu.device)
        {
            let _ = std::fs::write(format!("{f}.{cycle}"), r);
        }
        let driven = game.profile.as_ref().map_or(String::new(), |p| p.car.clone());
        println!("soak cycle {cycle}: {driven}: {}", s.line());
        // Where the pipelines made after the warm-up were made (each cycle
        // should make none: the programs are made once a run).
        if let Some(w) = game.platform.window.as_ref() {
            let made = ob_render::render::core::gpu::record_builds((cycle + 1 >= warmup).then(|| w.gpu.build_tag()));
            if cycle >= warmup && !made.is_empty() {
                let mut by: Vec<(String, usize)> = Vec::new();
                for m in made {
                    match by.iter_mut().find(|e| e.0 == m) {
                        Some(e) => e.1 += 1,
                        None => by.push((m, 1)),
                    }
                }
                by.sort_by(|a, b| b.1.cmp(&a.1));
                println!(
                    "  made in the cycle: {}",
                    by.iter().take(8).map(|(m, n)| format!("{m} x{n}")).collect::<Vec<_>>().join(", ")
                );
            }
        }
        samples.push(s);
    }
    let fitted = samples.get(warmup.min(samples.len().saturating_sub(2))..).unwrap_or(&[]);
    let held = slope(fitted.iter().map(|s| s.live_mb).collect());
    let c_heap = slope(fitted.iter().map(|s| s.c_heap_mb).collect());
    let rss = slope(fitted.iter().map(|s| s.resident_mb).collect());
    let private = slope(fitted.iter().map(|s| s.private_mb).collect());
    let gpu = slope(fitted.iter().map(|s| s.gpu_mb).collect());
    let gpu_n = slope(fitted.iter().map(|s| s.gpu_allocations as f64).collect());
    let last = samples.last().map(|s| s.line()).unwrap_or_default();
    println!(
        "SOAK: {cycles} cycles ({} fitted): held {held:+.2} MB/cycle, C heap {c_heap:+.2} MB/cycle, resident {rss:+.1} MB/cycle, private {private:+.1} MB/cycle, GPU {gpu:+.1} MB/cycle ({gpu_n:+.1} allocations/cycle); at the end {last}",
        fitted.len()
    );
    let limit = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok());
    // The held bytes where they are counted (the allocator's own reuse
    // left out), else the resident memory.
    if let Some(max) = limit("NFSU2_SOAK_MAX_MB") {
        let (what, grows) =
            if crate::allocator::counting::live().is_some() { ("held", held) } else { ("resident", rss) };
        anyhow::ensure!(grows <= max, "SOAK: {what} memory grows {grows:.1} MB per cycle (at most {max})");
    }
    if let Some(max) = limit("NFSU2_SOAK_MAX_GPU_MB") {
        anyhow::ensure!(gpu <= max, "SOAK: GPU memory grows {gpu:.1} MB per cycle (at most {max})");
    }
    Ok(())
}

/// `game --bench shops [secs]`: the memory while a player stays in the
/// shops (report #678: the game's memory grew by about 100 MB a second in
/// the body and paint shops on one machine). `secs` seconds (default 20)
/// each in the body shop's part list, the same list stepped through (a part
/// change twice a second, four down and four up, each previewed car built on
/// a thread as in the window), the paint shop and the doors' decals,
/// the process's memory and the GPU allocator's report printed every second
/// (`shops <s> <screen>: ...`); after the first seconds of each screen
/// (its car built, its pipelines made) the growth is fitted.
/// `NFSU2_SOAK_MAX_MB` (resident, MB a second) and `NFSU2_SOAK_MAX_GPU_MB`
/// (GPU MB a second) fail the run when the growth is over either.
pub(crate) fn bench_shops(game: &mut Game, step: impl Fn(&mut Game) -> Result<()>, secs: usize) -> Result<()> {
    let secs = if secs == 600 { 20 } else { secs.max(6) };
    ob_menus::frontend::career::UNLOCK_ALL.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Some(p) = game.profile.as_mut() {
        p.cash = 9_000_000;
    }
    let shop_of = |g: &Game, kind: u8| g.game_data.career.shops.iter().find(|s| s.kind == kind).map(|s| s.hash);
    let mut worst: (f64, f64, &str) = (f64::MIN, f64::MIN, "");
    let mut presses = 0usize;
    for screen in ["parts", "steps", "paint", "decals"] {
        match screen {
            "steps" => {}
            "parts" => {
                game.shop.visit = shop_of(game, 2);
                game.mode = game.parts_browser(0, None);
                if let Mode::Menu(Menu::Parts(b)) = &mut game.mode {
                    b.category = b.categories.iter().position(|c| c.slot != 0xFF && c.parts.len() > 1).unwrap_or(0);
                }
                game.menu_key(Key::Accept)?;
            }
            "paint" => {
                game.shop.visit = shop_of(game, 1);
                game.mode = game.paint_shop(0, None, None);
                game.menu_key(Key::Accept)?;
            }
            _ => {
                game.shop.visit = shop_of(game, 1);
                game.shop.decal_node = 0x10001;
                game.mode = game.decal_shop(0x10001, 1, Some(1));
            }
        }
        let mut samples = Vec::new();
        let mut audio = Vec::new();
        for s in 0..secs {
            for f in 0..60 {
                if screen == "steps" && f % 30 == 0 {
                    game.menu_key(if (presses / 4) % 2 == 0 { Key::Down } else { Key::Up })?;
                    presses += 1;
                }
                step(game)?;
                game.draw()?;
                // NFSU2_BENCH_AUDIO=1: the shop's sounds mixed too, a
                // tick's 800 frames each, as the device would take them.
                if let Some(a) = game.audio.as_ref() {
                    audio.clear();
                    a.mixer.pump(800, &mut audio);
                }
            }
            let x = Sample::now(game);
            println!("shops {s} {screen}: {}", x.line());
            // The first seconds: the car built, the pipelines made.
            if s >= 3 {
                samples.push(x);
            }
        }
        let rss = slope(samples.iter().map(|s| s.resident_mb).collect());
        let private = slope(samples.iter().map(|s| s.private_mb).collect());
        let gpu = slope(samples.iter().map(|s| s.gpu_mb).collect());
        println!("SHOPS {screen}: resident {rss:+.2} MB/s, private {private:+.2} MB/s, GPU {gpu:+.2} MB/s");
        if rss > worst.0 || gpu > worst.1 {
            worst = (worst.0.max(rss), worst.1.max(gpu), screen);
        }
    }
    let limit = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok());
    if let Some(max) = limit("NFSU2_SOAK_MAX_MB") {
        anyhow::ensure!(worst.0 <= max, "SHOPS: resident memory grows {:.2} MB a second (at most {max})", worst.0);
    }
    if let Some(max) = limit("NFSU2_SOAK_MAX_GPU_MB") {
        anyhow::ensure!(worst.1 <= max, "SHOPS: GPU memory grows {:.2} MB a second (at most {max})", worst.1);
    }
    Ok(())
}

/// The memory after a cycle, in MB.
struct Sample {
    /// What the C allocator (glibc's malloc: the drivers', the C
    /// libraries') holds, in use and mapped, MB (Linux; 0 elsewhere).
    c_heap_mb: f64,
    /// Pipelines and shader modules made so far.
    pipelines: u64,
    /// What the game holds (`NFSU2_ALLOC_COUNT=1`), else 0.
    live_mb: f64,
    resident_mb: f64,
    private_mb: f64,
    gpu_mb: f64,
    gpu_allocations: usize,
}

impl Sample {
    /// Taken once the GPU is idle
    /// (the cars freed off the frame have had a moment to go); the allocator's
    /// free memory is not collected: the figures are what the system sees.
    fn now(game: &mut Game) -> Sample {
        let w = game.platform.window.as_mut().unwrap();
        let _ = w.gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
        std::thread::sleep(std::time::Duration::from_millis(300));
        // NFSU2_SOAK_COLLECT=1: the allocator's free memory given back
        // first (an A/B aid: what of the resident growth is the
        // allocator's reuse rather than memory the game holds).
        if std::env::var_os("NFSU2_SOAK_COLLECT").is_some() {
            crate::allocator::collect();
        }
        let m = crate::allocator::process_memory().unwrap_or_default();
        let r = game.platform.window.as_ref().unwrap().gpu.device.generate_allocator_report();
        let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        // SAFETY: glibc's statistics, no state changed. Looked up at run time: mallinfo2 is glibc 2.33+, and the
        // release builds link against glibc 2.28 (no such symbol there: the C heap reads 0).
        let c_heap = unsafe {
            let f = libc::dlsym(libc::RTLD_DEFAULT, c"mallinfo2".as_ptr());
            if f.is_null() {
                0
            } else {
                let f: unsafe extern "C" fn() -> libc::mallinfo2 = std::mem::transmute(f);
                let i = f();
                (i.uordblks + i.hblkhd) as u64
            }
        };
        #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
        let c_heap = 0u64;
        Sample {
            c_heap_mb: mb(c_heap),
            pipelines: ob_render::render::pipelines_built(),
            live_mb: crate::allocator::counting::live().map_or(0.0, |b| mb(b.max(0) as u64)),
            resident_mb: mb(m.resident),
            private_mb: mb(m.private),
            gpu_mb: r.as_ref().map_or(0.0, |r| mb(r.total_allocated_bytes)),
            gpu_allocations: r.as_ref().map_or(0, |r| r.allocations.len()),
        }
    }

    fn line(&self) -> String {
        format!(
            "held {:.1} MB, C heap {:.1} MB, resident {:.0} MB, private {:.0} MB, GPU {:.1} MB in {} allocations, {} pipelines made",
            self.live_mb,
            self.c_heap_mb,
            self.resident_mb,
            self.private_mb,
            self.gpu_mb,
            self.gpu_allocations,
            self.pipelines
        )
    }
}

/// The least-squares slope of `v` over its index (0 with fewer than two).
fn slope(v: Vec<f64>) -> f64 {
    let n = v.len() as f64;
    if v.len() < 2 {
        return 0.0;
    }
    let mx = (n - 1.0) / 2.0;
    let my = v.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, y) in v.iter().enumerate() {
        let dx = i as f64 - mx;
        sxy += dx * (y - my);
        sxx += dx * dx;
    }
    sxy / sxx
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_slope_is_fitted() {
        assert_eq!(super::slope(vec![]), 0.0);
        assert_eq!(super::slope(vec![5.0]), 0.0);
        assert!((super::slope(vec![1.0, 3.0, 5.0, 7.0]) - 2.0).abs() < 1e-9);
        assert!(super::slope(vec![4.0, 4.0, 4.0]).abs() < 1e-9);
    }
}
