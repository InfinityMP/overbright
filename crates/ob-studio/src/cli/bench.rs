//! `bench launch`, `bench compare`, `bench runs` and `bench find`: the Bench page's launch test, its two-car numbers
//! ([`crate::bench`]), its two-run comparison ([`crate::bench_runs`]) and its search for the broken mod ([`crate::bisect`]).

use serde_json::{Value, json};

use super::{Done, Env, FAILED, Mod, OK, USAGE, args, fail, open_read};
use crate::bench::{self, Better, Car, Tone, Version};

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// The car `name` as `version`, or the usage error that names the cars the game has.
fn find(
    (mine, originals, added): &Inputs,
    name: &str,
    version: Version,
    flag: &str,
) -> Result<Car, Done> {
    bench::car_of(originals, mine, added, name, version).ok_or_else(|| {
        let mut d = fail(USAGE, format!("--{flag}: no car `{name}` (see `data show --kind car`)"));
        d.doc["error"]["reason"] = json!("bad_row");
        d
    })
}

/// The mod's overlay, the car records (the mod's added cars after the game's) and the mod's added cars.
type Inputs = (ob_asset_format::records::File, Vec<Vec<u8>>, crate::cars::Added);

fn inputs(line: &args::Line, env: &Env, m: &Mod) -> Result<Inputs, Done> {
    let (h, _) = open_read(m)?;
    let (mine, originals) = super::data::record_inputs(line, env, &h, crate::records::CAR)?;
    Ok((mine, originals, crate::cars::read(h.doc(crate::cars::FILE)).unwrap_or_default()))
}

fn text_arg(line: &args::Line, key: &str) -> String {
    line.args.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn mph(v: f64) -> String {
    format!("{v:.0}")
}

pub(super) fn launch(line: &args::Line, env: &Env, m: &Mod) -> Done {
    match try_launch(line, env, m) {
        Ok(d) | Err(d) => d,
    }
}

fn try_launch(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let cars = inputs(line, env, m)?;
    let name = text_arg(line, "car");
    let version = if text_arg(line, "version") == "original" { Version::Original } else { Version::Mod };
    let c = find(&cars, &name, version, "car")?;
    let l = bench::launch(&c);
    let f = bench::figures(&c);
    let shifts: Vec<Value> =
        l.shifts().iter().map(|(g, t, v)| json!({ "gear": g, "seconds": round(*t), "mph": round(*v) })).collect();
    let mut text = vec![format!(
        "{} ({}): 0-60 mph {:.2} s, 0-100 mph {:.2} s, quarter mile {:.2} s at {} mph, top speed {} mph, {:.0} hp",
        c.name,
        if version == Version::Mod { "the mod's" } else { "the original's" },
        f.zero_60,
        f.zero_100,
        f.quarter,
        mph(f.quarter_mph),
        mph(f.top_mph),
        f.peak_hp
    )];
    for (g, t, v) in l.shifts() {
        text.push(format!("shift out of gear {g} at {t:.2} s, {} mph", mph(v)));
    }
    if !c.held.is_empty() {
        text.push(format!("held at the game's own range (Beyond the original's limits is off): {}", c.held.join(", ")));
    }
    Ok(Done {
        code: OK,
        text,
        doc: json!({
            "car": c.name, "version": if version == Version::Mod { "mod" } else { "original" },
            "zero_60": round(f.zero_60), "zero_100": round(f.zero_100),
            "quarter": round(f.quarter), "quarter_mph": round(f.quarter_mph),
            "top_mph": round(f.top_mph), "peak_hp": round(f.peak_hp), "class": f.class,
            "steps": l.samples.len(), "shifts": shifts, "held": c.held,
        }),
    })
}

pub(super) fn compare(line: &args::Line, env: &Env, m: &Mod) -> Done {
    match try_compare(line, env, m) {
        Ok(d) | Err(d) => d,
    }
}

fn try_compare(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let cars = inputs(line, env, m)?;
    let name = text_arg(line, "car");
    let with = text_arg(line, "with");
    // Without `--with` A is the car as the original has it and B the same car as the mod has it (what the mod
    // changed). With it A is the car as the mod has it and B the other one. A row's tone reads B against A.
    let (a, b) = if with.is_empty() || with == "original" {
        (
            find(&cars, &name, Version::Original, "car")?,
            find(&cars, &name, Version::Mod, "car")?,
        )
    } else {
        (find(&cars, &name, Version::Mod, "car")?, find(&cars, &with, Version::Mod, "with")?)
    };
    let (fa, fb) = (bench::figures(&a), bench::figures(&b));
    let rows = bench::rows(&fa, &fb);
    let changed = bench::what_changed(&rows);
    let other = bench::other_changes(&a, &b);
    let word = |r: &bench::Row| match r.tone() {
        Tone::Better => "better",
        Tone::Worse => "worse",
        Tone::Same => "same",
    };
    let side = |c: &Car| if c.version == Version::Mod { "the mod's" } else { "the original's" };
    let mut text = vec![format!("A: {} ({}), B: {} ({})", a.name, side(&a), b.name, side(&b))];
    for r in &rows {
        text.push(format!(
            "{}: {:.*} | {:.*} | {:+.*} ({})",
            r.id,
            r.decimals,
            r.a,
            r.decimals,
            r.b,
            r.decimals,
            r.delta(),
            word(r)
        ));
    }
    for (g, n) in &other {
        text.push(format!("{n} other {g} values differ"));
    }
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "row": r.id, "a": round(r.a), "b": round(r.b), "delta": round(r.delta()), "tone": word(r),
                "better": match r.better { Better::Higher => "higher", Better::Lower => "lower", Better::Neither => "neither" },
            })
        })
        .collect();
    Ok(Done {
        code: OK,
        text,
        doc: json!({
            "a": a.name, "b": b.name, "rows": list,
            "changed_in_play": changed.iter().map(|r| r.id).collect::<Vec<_>>(),
            "other_changes": other.iter().map(|(g, n)| json!({ "group": g, "count": n })).collect::<Vec<_>>(),
            "held": b.held,
        }),
    })
}

fn run_text(line: &args::Line, m: &Mod, key: &str) -> Result<(std::path::PathBuf, String), Done> {
    let name = text_arg(line, key);
    crate::runs::library::check_name(&name).map_err(|e| fail(USAGE, format!("--{key}: {e}")))?;
    let path = crate::runs::library::path(&m.edir.join("runs"), &name);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        let mut d = fail(USAGE, format!("--{key}: no run `{name}` (see `runs list`)"));
        d.doc["error"]["reason"] = json!("no_run");
        d
    })?;
    Ok((path, text))
}

pub(super) fn runs(line: &args::Line, env: &Env, m: &Mod) -> Done {
    match try_runs(line, env, m) {
        Ok(d) | Err(d) => d,
    }
}

fn try_runs(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    use crate::bench_runs;
    use crate::runs::record::Recording;
    let ((pa, ta), (pb, tb)) = (run_text(line, m, "run-a")?, run_text(line, m, "run-b")?);
    let (ra, rb) = (Recording::read(&ta), Recording::read(&tb));
    let Some(c) = bench_runs::compare(&ra, &rb) else {
        let mut d = fail(FAILED, "a run has no car to look at".to_string());
        d.doc["error"]["reason"] = json!("no_car");
        return Err(d);
    };
    let word = |r: &bench::Row| match r.tone() {
        Tone::Better => "better",
        Tone::Worse => "worse",
        Tone::Same => "same",
    };
    let mut text = vec![format!(
        "A: {} ({} ticks), B: {} ({} ticks)",
        text_arg(line, "run-a"),
        c.a.ticks,
        text_arg(line, "run-b"),
        c.b.ticks
    )];
    for r in &c.rows {
        text.push(format!("{}: {:.*} | {:.*} | {:+.*} ({})", r.id, r.decimals, r.a, r.decimals, r.b, r.decimals, r.delta(), word(r)));
    }
    for s in &c.sectors {
        text.push(format!("sector {}: {:.2} | {:.2} | {:+.2} ({})", s.n, s.a, s.b, s.b - s.a, word(&s.row())));
    }
    if let Some(t) = c.parting.hash_tick {
        text.push(format!("the runs part at tick {t}"));
    }
    let mut doc = json!({
        "a": text_arg(line, "run-a"), "b": text_arg(line, "run-b"),
        "rows": c.rows.iter().map(|r| json!({ "row": r.id, "a": round(r.a), "b": round(r.b), "delta": round(r.delta()), "tone": word(r) })).collect::<Vec<_>>(),
        "sectors": c.sectors.iter().map(|s| json!({ "sector": s.n, "a": round(s.a.into()), "b": round(s.b.into()) })).collect::<Vec<_>>(),
        "laps": c.laps.iter().map(|s| json!({ "lap": s.n, "a": round(s.a.into()), "b": round(s.b.into()) })).collect::<Vec<_>>(),
        "changed_in_play": c.changed().iter().map(|r| r.id).collect::<Vec<_>>(),
        "parts_at_tick": c.parting.hash_tick,
    });
    if line.args.get("prove").and_then(Value::as_bool).unwrap_or(false) {
        let root = super::game_root(line, env)?;
        let file = super::runs::run_copy(m)?;
        let work = m.edir.join("bench-rates");
        let exe = ob_core::platform::dirs::game_exe();
        let p = bench_runs::proof(&exe, &root, &file, &pa, &pb, &work, &std::sync::atomic::AtomicBool::new(false), |_| {});
        let _ = std::fs::remove_dir_all(&work);
        let (line_text, v) = match &p {
            bench_runs::Proof::Identical { rates } => (
                format!("identical at {} fps", rates.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")),
                json!({ "identical": true, "rates": rates }),
            ),
            bench_runs::Proof::Differs { fps, what } => {
                (format!("differs at {fps} fps: {what}"), json!({ "identical": false, "fps": fps, "what": what }))
            }
            bench_runs::Proof::Cannot(why) => (format!("not checked: {why}"), json!({ "identical": false, "cannot": why })),
        };
        text.push(format!("frame rates: {line_text}"));
        doc["rates"] = v;
        if matches!(p, bench_runs::Proof::Cannot(_)) {
            let mut d = fail(FAILED, text.join("\n"));
            d.doc["rates"] = doc["rates"].clone();
            return Err(d);
        }
    }
    Ok(Done { code: OK, text, doc })
}

pub(super) fn find_mod(line: &args::Line, env: &Env, m: &Mod) -> Done {
    match try_find(line, env, m) {
        Ok(d) | Err(d) => d,
    }
}

fn try_find(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    use crate::bisect::{self, Ask, Check, Found, Game};
    let mods = match text_arg(line, "mods") {
        d if !d.is_empty() => std::path::PathBuf::from(d),
        _ => ob_assets::mod_packs::mods_dir(),
    };
    let all = bisect::stack_of(&mods);
    let work = m.edir.join("bench-find");
    let problem = match text_arg(line, "problem").as_str() {
        "" => "check".to_string(),
        p => p.to_string(),
    };
    let mut probe: Box<dyn bisect::Probe> = match problem.as_str() {
        "check" => Box::new(Check { real_mods: mods.clone(), work: work.join("stack") }),
        "crash" | "differs" => {
            let (path, _) = run_text(line, m, "run")?;
            let root = super::game_root(line, env)?;
            let map_file = super::runs::run_copy(m)?;
            Box::new(Game {
                exe: ob_core::platform::dirs::game_exe(),
                root,
                map_file,
                run: path,
                real_mods: mods.clone(),
                work: work.clone(),
                fps: 60,
                ask: if problem == "crash" { Ask::Crash } else { Ask::Differs },
            })
        }
        other => return Err(fail(USAGE, format!("--problem: `{other}` is not check, crash or differs"))),
    };
    let mut text = vec![format!("{} mods on, weakest first: {}", all.len(), all.join(" "))];
    let found = bisect::find(&all, &mut *probe, &std::sync::atomic::AtomicBool::new(false), &mut |s| {
        text.push(words_step(s));
    });
    let _ = std::fs::remove_dir_all(&work);
    let (code, result) = match &found {
        Found::Culprit { mods, what, trials } => {
            text.push(format!("the broken mod: {} ({what}; {trials} trials)", mods.join(", ")));
            (OK, json!({ "found": true, "mods": mods, "what": what, "trials": trials }))
        }
        Found::NotFromMods(why) => {
            text.push(format!("not from your mods: {why}"));
            (OK, json!({ "found": false, "why": why }))
        }
        Found::Cancelled => (FAILED, json!({ "found": false, "why": "cancelled" })),
        Found::Failed(e) => {
            text.push(format!("the search stopped: {e}"));
            (FAILED, json!({ "found": false, "why": e }))
        }
    };
    Ok(Done { code, text, doc: json!({ "problem": problem, "stack": all, "result": result }) })
}

fn words_step(s: &crate::bisect::Step) -> String {
    format!(
        "trial {}: {} on: {}",
        s.n,
        if s.on.is_empty() { "no mod".to_string() } else { s.on.join(" ") },
        if s.bad { "shows the problem" } else { "fine" }
    )
}
