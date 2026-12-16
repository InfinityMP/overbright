//! The Runs workspace on the command line (`runs list`, `show`, `telemetry`, `compare`, `rename`, `delete`): each
//! reads or changes the run files of the mod (`.editor/runs/`) with the functions the window's Runs workspace
//! uses ([`crate::runs`]).

use serde_json::{Value, json};

use super::{Done, FAILED, Mod, OK, USAGE, args, fail};
use ob_map::tools::map::sim::format::{CarKind, EventKind};
use crate::runs::difference;
use crate::runs::library::{self, Entry};
use crate::runs::record::Recording;
use crate::runs::telemetry::{self, Line};

pub(super) fn run(name: &str, line: &args::Line, m: &Mod) -> Done {
    let dir = m.edir.join("runs");
    match name {
        "runs.list" => list(&dir),
        "runs.show" => with_run(line, &dir, "run", |n, rec| show(&dir, n, rec)),
        "runs.telemetry" => with_run(line, &dir, "run", |n, rec| telemetry(line, m, n, rec)),
        "runs.ai" => with_run(line, &dir, "run", |n, rec| ai(line, n, rec)),
        "runs.perf" => perf(line, &dir),
        "runs.profile" => perf_export(line, &dir),
        "runs.findings" => findings(line, m, &dir),
        "runs.compare" => compare(line, &dir),
        "runs.diff" => diff(line, &dir),
        "runs.check" => check(line, &dir),
        "runs.rename" => rename(line, &dir),
        "runs.note" => note(line, &dir),
        _ => delete(line, &dir),
    }
}

/// `runs race`: the edit that makes the race of the run's line (one group, one step).
pub(super) fn race_request(line: &args::Line, env: &super::Env, m: &Mod, map: &ob_map::tools::map::format::MapMod) -> Result<Value, Done> {
    use crate::runs::line_race::{self, Choice};
    let name = arg(line, "run");
    let text = read_text(&m.edir.join("runs"), name, "run")?;
    let text_of = |k: &str| line.args.get(k).and_then(Value::as_str).map(String::from);
    let kind = match text_of("kind") {
        None => None,
        Some(k) => Some(
            ob_map::tools::map::format::RaceKind::ALL
                .into_iter()
                .find(|r| r.name() == k)
                .ok_or_else(|| fail(USAGE, format!("--kind: `{k}` is not a mode")))?,
        ),
    };
    let c = Choice {
        id: text_of("id"),
        name: text_of("name"),
        track: line.args.get("track").and_then(Value::as_u64).map(|t| t as u16),
        kind,
        every: line.args.get("every").and_then(Value::as_f64).map(|e| e as f32),
    };
    // The road comes from the game's files when they are known; without them only `--every` works.
    let assets = super::game_root(line, env).ok().map(|root| (env.assets)(&root));
    let net = |t: u16| assets.as_ref().and_then(|a| a.road_net(t));
    let made = line_race::make(&text, name, map, &net, &c).map_err(|e| {
        let mut d = fail(FAILED, format!("no race from {name}: {e}"));
        d.doc["error"]["reason"] = json!("no_race");
        d
    })?;
    serde_json::to_value(ob_map::tools::map::sim::to_race::op(&made)).map_err(|e| fail(FAILED, e.to_string()))
}

/// The mod as it is now, as the window's test runs read it: its run copy, written now.
pub(super) fn run_copy(m: &Mod) -> Result<std::path::PathBuf, Done> {
    let map = crate::history::History::open_read(&m.dir, &m.edir, &crate::mod_docs(&m.dir), std::sync::Arc::new(crate::history::disk::Real))
        .ok()
        .and_then(|h| ob_map::tools::map::format::MapMod::parse(h.doc(ob_map::tools::map::store::FILE)?).ok());
    let Some(maps) = m.dir.parent() else { return Err(fail(FAILED, "the mod's folder has no parent".to_string())) };
    match map.map(|map| ob_map::tools::map::store::write_run_copy(maps, &m.folder, &map)) {
        Some(Ok(f)) => Ok(f),
        Some(Err(e)) => Err(fail(FAILED, format!("the run copy was not written: {e:#}"))),
        None => Err(fail(FAILED, "the mod's map does not read".to_string())),
    }
}

/// `runs replay`: the run replayed by the game at every rate of [`replay::RATES`] and compared tick for tick
/// ([`crate::runs::replay::check`]); the verdict kept with the run, as the window's Replay check keeps it.
pub(super) fn replay_check(line: &args::Line, env: &super::Env, m: &Mod) -> Done {
    use crate::runs::replay::{self, Notes, Verdict};
    let dir = m.edir.join("runs");
    let name = arg(line, "run");
    if let Err(d) = read_text(&dir, name, "run") {
        return d;
    }
    let root = match super::game_root(line, env) {
        Ok(r) => r,
        Err(d) => return d,
    };
    let file = match run_copy(m) {
        Ok(f) => f,
        Err(d) => return d,
    };
    let run = library::path(&dir, name);
    let work = m.edir.join("replay-check");
    let exe = ob_core::platform::dirs::game_exe();
    let v = replay::check(&exe, &root, &file, &run, &work, |_| {});
    let _ = std::fs::remove_dir(&work);
    let bytes = std::fs::metadata(&run).map_or(0, |m| m.len());
    let mut notes = Notes::read(&dir, name);
    notes.check = Some((v.clone(), bytes));
    let kept = notes.write(&dir, name);
    let mut doc = json!({ "run": name, "passes": v.passes(), "check": v.to_json(), "rates": replay::RATES });
    if let Err(e) = kept {
        doc["kept"] = json!(e);
    }
    let text = vec![format!("{name}: {}", v.text())];
    match v {
        Verdict::Cannot(_) => {
            let mut d = fail(FAILED, text[0].clone());
            d.doc["error"]["reason"] = json!("cannot_replay");
            d.doc["check"] = doc["check"].clone();
            d
        }
        _ => Done { code: OK, text, doc },
    }
}

/// `runs note`: what should be at a problem mark.
fn note(line: &args::Line, dir: &std::path::Path) -> Done {
    let name = arg(line, "run");
    let rec = match read(dir, name, "run") {
        Ok(r) => r,
        Err(d) => return d,
    };
    let tick = line.args.get("tick").and_then(Value::as_u64).unwrap_or(0);
    if !rec.marks().iter().any(|k| k.tick == tick) {
        let mut d = fail(FAILED, format!("run {name} has no problem mark at tick {tick} (see `runs show`)"));
        d.doc["error"]["reason"] = json!("no_mark");
        return d;
    }
    let text = arg(line, "text").trim().to_string();
    let mut notes = crate::runs::replay::Notes::read(dir, name);
    if text.is_empty() {
        notes.marks.remove(&tick);
    } else {
        notes.marks.insert(tick, text.clone());
    }
    match notes.write(dir, name) {
        Ok(()) => Done { code: OK, text: vec![format!("{name}: mark at tick {tick}: {}", if text.is_empty() { "note removed" } else { &text })], doc: json!({ "run": name, "tick": tick, "note": text }) },
        Err(e) => fail(FAILED, e),
    }
}

fn read_text(dir: &std::path::Path, name: &str, key: &str) -> Result<String, Done> {
    library::check_name(name).map_err(|e| fail(USAGE, format!("--{key}: {e}")))?;
    std::fs::read_to_string(library::path(dir, name)).map_err(|_| {
        let mut d = fail(FAILED, format!("no run called {name} (see `runs list`)"));
        d.doc["error"]["reason"] = json!("no_run");
        d
    })
}

fn arg<'a>(line: &'a args::Line, key: &str) -> &'a str {
    line.args.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn car_of(line: &args::Line) -> u32 {
    line.args.get("car").and_then(Value::as_u64).unwrap_or(0) as u32
}

fn secs(t: f32) -> String {
    format!("{t:.1} s")
}

fn time_of(t: std::time::SystemTime) -> Option<u64> {
    t.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
}

fn entry_json(e: &Entry) -> Value {
    json!({
        "run": e.name, "what": e.what, "seed": e.seed, "end": e.end, "bytes": e.bytes,
        "time_ms": e.modified.and_then(time_of),
    })
}

fn list(dir: &std::path::Path) -> Done {
    let runs = library::list(dir);
    let mut text: Vec<String> = runs
        .iter()
        .map(|e| {
            format!(
                "{:<28} {:<12} seed {:<6} {}",
                e.name,
                e.what,
                e.seed.map_or("?".to_string(), |s| s.to_string()),
                e.end.as_deref().unwrap_or("not ended")
            )
        })
        .collect();
    if runs.is_empty() {
        text.push("No runs yet".into());
    }
    Done { code: OK, text, doc: json!({ "count": runs.len(), "runs": runs.iter().map(entry_json).collect::<Vec<_>>() }) }
}

/// Read the run `--<key>` and hand it to `f`; the same checks as the window (a name that is not one, a run that
/// is not there).
fn with_run(line: &args::Line, dir: &std::path::Path, key: &str, f: impl FnOnce(&str, &Recording) -> Done) -> Done {
    let name = arg(line, key);
    match read(dir, name, key) {
        Ok(rec) => f(name, &rec),
        Err(d) => d,
    }
}

fn read(dir: &std::path::Path, name: &str, key: &str) -> Result<Recording, Done> {
    library::check_name(name).map_err(|e| fail(USAGE, format!("--{key}: {e}")))?;
    let path = library::path(dir, name);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        let mut d = fail(FAILED, format!("no run called {name} (see `runs list`)"));
        d.doc["error"]["reason"] = json!("no_run");
        d
    })?;
    Ok(Recording::read(&text))
}

/// A mark's line: "Mark at 12.3 s (tick 740), before checkpoint 2: is here 10.0, 20.0 · should be here: …".
pub fn mark_text(k: &crate::runs::record::Mark, note: Option<&str>) -> String {
    let at = k.at.map_or("not in a tick".to_string(), |(p, _)| format!("{:.1}, {:.1}", p.x, p.y));
    let cp = if k.checkpoint > 0 { format!(", before checkpoint {}", k.checkpoint) } else { String::new() };
    let should = note.map_or("no note yet".to_string(), |n| format!("should be here: {n}"));
    format!("Mark at {} (tick {}){cp}: is here {at} · {should}", secs(k.time), k.tick)
}

fn show(dir: &std::path::Path, name: &str, rec: &Recording) -> Done {
    let bytes = std::fs::metadata(library::path(dir, name)).map_or(0, |m| m.len());
    let (what, seed) = rec.header.as_ref().map_or(("?".to_string(), None), |h| (h.race.clone(), Some(h.seed)));
    let span = rec.span();
    let end_time = span.map_or(0.0, |s| s.1);
    let standings = rec.standings(end_time);
    let problems = rec.problems();
    let mut text = vec![format!(
        "{name}: {what}, seed {}, {}, {}",
        seed.map_or("?".into(), |s| s.to_string()),
        span.map_or("no frames".to_string(), |s| format!("{} to {}", secs(s.0), secs(s.1))),
        rec.end.as_deref().unwrap_or("not ended")
    )];
    for s in &standings {
        text.push(format!(
            "  {:>3}  {:<16} {}",
            if s.dnf { "dnf".to_string() } else { s.place.to_string() },
            rec.name(s.car),
            s.time.map_or(String::new(), secs)
        ));
    }
    for p in &problems {
        text.push(format!("  {}", p.text()));
    }
    // The problem marks: "is here" (where the car was) paired with "should be here" (the note typed after).
    let notes = crate::runs::replay::Notes::read(dir, name);
    let marks = rec.marks();
    for k in &marks {
        text.push(format!("  {}", mark_text(k, notes.marks.get(&k.tick).map(String::as_str))));
    }
    let doc = json!({
        "run": name, "what": what, "seed": seed, "end": rec.end,
        "span": span.map(|s| json!({ "from": s.0, "to": s.1 })),
        "frames": rec.frames.len(),
        "cars": { "count": rec.cars.len(), "racers": rec.racers() },
        "standings": standings.iter().map(|s| json!({
            "car": s.car, "name": rec.name(s.car), "place": s.place, "time": s.time, "best": s.best,
            "laps": s.laps, "dnf": s.dnf,
        })).collect::<Vec<_>>(),
        "problems": problems.iter().map(|p| json!({
            "kind": kind_word(p.kind), "checkpoint": p.checkpoint, "cars": p.cars, "time": p.time, "text": p.text(),
        })).collect::<Vec<_>>(),
        "marks": marks.iter().map(|k| json!({
            "tick": k.tick, "time": k.time, "checkpoint": k.checkpoint,
            "is_here": k.at.map(|(p, h)| json!({ "x": p.x, "y": p.y, "z": p.z, "heading": h.to_degrees() })),
            "should_be_here": notes.marks.get(&k.tick),
        })).collect::<Vec<_>>(),
        "replay_check": notes.verdict(bytes).map(|v| v.to_json()),
    });
    Done { code: OK, text, doc }
}

/// `runs findings`: what went wrong over the runs named, with the window's code ([`crate::runs::findings`]).
fn findings(line: &args::Line, m: &Mod, dir: &std::path::Path) -> Done {
    use crate::runs::findings::{self as f, Context};
    use ob_map::tools::map::format::PropEdit;
    let names: Vec<&str> = arg(line, "runs").split(',').map(str::trim).filter(|n| !n.is_empty()).collect();
    if names.is_empty() {
        return fail(USAGE, "--runs: name a run".to_string());
    }
    let mut recs = Vec::new();
    for n in &names {
        match read(dir, n, "runs") {
            Ok(r) => recs.push(r),
            Err(d) => return d,
        }
    }
    let map = crate::history::History::open_read(
        &m.dir,
        &m.edir,
        &crate::mod_docs(&m.dir),
        std::sync::Arc::new(crate::history::disk::Real),
    )
    .ok()
    .and_then(|h| ob_map::tools::map::format::MapMod::parse(h.doc(ob_map::tools::map::store::FILE)?).ok());
    let props: Vec<(String, glam::Vec3)> = map
        .iter()
        .flat_map(|d| d.props.iter())
        .filter_map(|p| match p {
            PropEdit::Add { id, solid, position, .. } => Some((format!("{solid} ({id})"), *position)),
            PropEdit::Move { target, position, .. } => Some((format!("{} (moved)", target.solid), *position)),
            PropEdit::Delete { .. } => None,
        })
        .collect();
    let race_of = |rec: &Recording| {
        let id = &rec.header.as_ref()?.race;
        map.as_ref()?.races.iter().find(|r| &r.id == id)
    };
    let runs: Vec<f::RunFindings> = recs
        .iter()
        .map(|rec| f::run_findings(rec, &Context { props: &props, road: None, backward: race_of(rec).map(|r| r.backward) }))
        .collect();
    let groups = f::summarize(&runs);
    let fix = |g: &f::Group| {
        let race = race_of(recs.last()?)?;
        (g.kind == f::Kind::AgainstRoute).then(|| crate::validate::Fix::Direction(!race.backward).label())
    };
    let mut text = Vec::new();
    for g in &groups {
        text.push(g.text.clone());
        if let Some(l) = fix(g) {
            text.push(format!("  fix: {l}"));
        }
        for i in g.items.iter().take(f::SHOWN) {
            text.push(format!("  {}", f::item_text(i, runs.len())));
        }
        if g.items.len() > f::SHOWN {
            text.push(format!("  and {} more", g.items.len() - f::SHOWN));
        }
    }
    if groups.is_empty() {
        text.push("Nothing went wrong".into());
    }
    let doc = json!({
        "runs": names, "count": runs.len(),
        "groups": groups.iter().map(|g| json!({
            "kind": format!("{:?}", g.kind).split('(').next().unwrap_or_default().to_ascii_lowercase(),
            "checkpoint": g.checkpoint, "text": g.text, "runs": g.runs, "of": g.of, "fix": fix(g),
            "items": g.items.iter().map(|i| json!({
                "seed": i.seed, "car": i.car, "time": i.time, "text": i.text,
                "at": i.at.map(|p| [p.x, p.y, p.z]),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    });
    Done { code: OK, text, doc }
}

fn kind_word(k: EventKind) -> String {
    format!("{k:?}").to_ascii_lowercase()
}

fn telemetry(line: &args::Line, m: &Mod, name: &str, rec: &Recording) -> Done {
    let car = car_of(line);
    if !rec.cars.contains_key(&car) {
        let mut d = fail(FAILED, format!("run {name} has no car {car}"));
        d.doc["error"]["reason"] = json!("no_car");
        return d;
    }
    // The racing line comes from the race the run was made on, when the mod has it (as in the window).
    let race = rec.header.as_ref().map(|h| h.race.clone()).filter(|r| !r.is_empty());
    let map = crate::history::History::open_read(
        &m.dir,
        &m.edir,
        &crate::mod_docs(&m.dir),
        std::sync::Arc::new(crate::history::disk::Real),
    )
    .ok()
    .and_then(|h| ob_map::tools::map::format::MapMod::parse(h.doc(ob_map::tools::map::store::FILE)?).ok());
    let line_of = race
        .as_ref()
        .and_then(|r| map.as_ref()?.races.iter().find(|c| &c.id == r))
        .and_then(Line::of);
    let t = telemetry::of(rec, car, line_of.as_ref());
    let series = |s: &[(f32, f32)]| {
        let (lo, hi) = telemetry::range(s).unzip();
        let mean = (!s.is_empty()).then(|| s.iter().map(|p| p.1).sum::<f32>() / s.len() as f32);
        json!({ "samples": s.len(), "min": lo, "max": hi, "mean": mean })
    };
    let mut text = vec![format!("{name}, car {car} ({})", rec.name(car))];
    if let Some((lo, hi)) = telemetry::range(&t.speed) {
        text.push(format!("  speed {lo:.1} to {hi:.1} m/s over {} frames", t.speed.len()));
    }
    if let Some((lo, hi)) = t.lateral.as_deref().and_then(telemetry::range) {
        text.push(format!("  off the racing line {lo:.1} to {hi:.1} m"));
    }
    if let Some((lo, hi)) = t.gear.as_deref().and_then(telemetry::range) {
        text.push(format!("  gear {} to {}", gear_word(lo), gear_word(hi)));
    }
    if let Some((_, hi)) = t.throttle.as_deref().and_then(telemetry::range) {
        let full = t.throttle.as_deref().map_or(0, |s| s.iter().filter(|p| p.1 > 0.95).count());
        text.push(format!("  throttle up to {:.0} % ({full} of {} frames flat out)", hi * 100.0, t.speed.len()));
    }
    if let Some((_, hi)) = t.brake.as_deref().and_then(telemetry::range) {
        text.push(format!("  brake up to {:.0} %", hi * 100.0));
    }
    for (time, kind, cp) in &t.events {
        text.push(format!("  {:>7} {} (checkpoint {cp})", secs(*time), kind_word(*kind)));
    }
    let doc = json!({
        "run": name, "car": car, "name": rec.name(car), "player": rec.cars[&car].kind == CarKind::Player,
        "speed": series(&t.speed),
        "lateral": t.lateral.as_deref().map(series),
        "gear": t.gear.as_deref().map(series),
        "rpm": t.rpm.as_deref().map(series),
        "throttle": t.throttle.as_deref().map(series),
        "brake": t.brake.as_deref().map(series),
        "steer": t.steer.as_deref().map(series),
        "events": t.events.iter().map(|(time, kind, cp)| json!({
            "time": time, "kind": kind_word(*kind), "checkpoint": cp,
        })).collect::<Vec<_>>(),
        "series": {
            "speed": t.speed, "lateral": t.lateral, "gear": t.gear, "rpm": t.rpm, "throttle": t.throttle,
            "brake": t.brake, "steer": t.steer,
        },
    });
    Done { code: OK, text, doc }
}

/// A run's trace text, or the reason it has none.
fn trace_of(line: &args::Line, dir: &std::path::Path) -> Result<(String, String), Done> {
    let name = arg(line, "run");
    library::check_name(name).map_err(|e| fail(USAGE, format!("--run: {e}")))?;
    if !library::path(dir, name).is_file() {
        let mut d = fail(FAILED, format!("no run called {name} (see `runs list`)"));
        d.doc["error"]["reason"] = json!("no_run");
        return Err(d);
    }
    match std::fs::read_to_string(library::trace_path(dir, name)) {
        Ok(t) => Ok((name.to_string(), t)),
        Err(_) => {
            let mut d = fail(FAILED, format!("run {name} has no performance trace (record it with Profile test runs on, or with NFSU2_TRACE set)"));
            d.doc["error"]["reason"] = json!("no_trace");
            Err(d)
        }
    }
}

/// `runs perf`: the frame times of the run's test run and its profiler spans.
fn perf(line: &args::Line, dir: &std::path::Path) -> Done {
    use crate::runs::perf;
    let (name, text) = match trace_of(line, dir) {
        Ok(t) => t,
        Err(d) => return d,
    };
    let trace = match perf::read(&text) {
        Ok(t) => t,
        Err(e) => return fail(FAILED, format!("the trace of {name} does not read: {e}")),
    };
    let n = line.args.get("worst").and_then(Value::as_u64).unwrap_or(5) as usize;
    let st = trace.stats();
    let worst = trace.worst(n);
    let totals = trace.totals();
    let mut out = vec![format!("{name}: {} frames over {:.1} s", st.frames, trace.length_ms() / 1000.0)];
    if st.frames > 0 {
        out.push(format!(
            "  frame time: mean {:.1} ms, median {:.1}, 95 % {:.1}, 99 % {:.1}, worst {:.1} ({} frames over 1.5 times the median)",
            st.mean_ms, st.median_ms, st.p95_ms, st.p99_ms, st.worst_ms, st.slow
        ));
        for w in &worst {
            let ran = w.spans.iter().map(|s| format!("{} {:.1} ms", s.name, s.ms)).collect::<Vec<_>>().join(", ");
            out.push(format!("  frame {} at {:.2} s: {:.1} ms{}", w.index, w.frame.at_ms / 1000.0, w.frame.ms, if ran.is_empty() { String::new() } else { format!(" ({ran})") }));
        }
    } else {
        out.push("  no frame times in this trace".into());
    }
    for t in totals.iter().take(10) {
        out.push(format!("  span {}: {:.1} ms over {} (worst {:.1})", t.name, t.total_ms, t.count, t.worst_ms));
    }
    let doc = json!({
        "run": name, "frames": st.frames, "length_ms": trace.length_ms(),
        "frame_ms": { "mean": st.mean_ms, "median": st.median_ms, "p95": st.p95_ms, "p99": st.p99_ms, "worst": st.worst_ms, "slow": st.slow },
        "worst": worst.iter().map(|w| json!({
            "frame": w.index, "at_ms": w.frame.at_ms, "ms": w.frame.ms, "work_ms": w.frame.work_ms,
            "spans": w.spans.iter().map(|s| json!({ "name": s.name, "ms": s.ms, "thread": trace.threads.get(&s.tid) })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "spans": totals.iter().map(|t| json!({ "name": t.name, "count": t.count, "total_ms": t.total_ms, "worst_ms": t.worst_ms })).collect::<Vec<_>>(),
        "threads": trace.threads,
    });
    Done { code: OK, text: out, doc }
}

/// `runs profile`: the trace as a complete Chrome trace file.
fn perf_export(line: &args::Line, dir: &std::path::Path) -> Done {
    let (name, text) = match trace_of(line, dir) {
        Ok(t) => t,
        Err(d) => return d,
    };
    let to = std::path::PathBuf::from(arg(line, "to"));
    if to.exists() && !line.args.get("overwrite").and_then(Value::as_bool).unwrap_or(false) {
        return fail(FAILED, format!("{} is there already (--overwrite replaces it)", to.display()));
    }
    let out = match crate::runs::perf::export_text(&text) {
        Ok(o) => o,
        Err(e) => return fail(FAILED, format!("the trace of {name} does not read: {e}")),
    };
    if let Err(e) = std::fs::write(&to, &out) {
        return fail(FAILED, format!("{}: {e}", to.display()));
    }
    Done {
        code: OK,
        text: vec![format!("{} written: open it in Perfetto (ui.perfetto.dev), chrome://tracing or Speedscope", to.display())],
        doc: json!({ "run": name, "file": to, "bytes": out.len() }),
    }
}

/// `runs ai`: one AI car's action, goal and target speed over the run.
fn ai(line: &args::Line, name: &str, rec: &Recording) -> Done {
    use crate::runs::ai;
    let have = ai::cars(rec);
    let asked = line.args.get("car").is_some();
    let car = if asked { car_of(line) } else { have.first().copied().unwrap_or(0) };
    let Some(t) = ai::of(rec, car) else {
        let mut d = fail(
            FAILED,
            if have.is_empty() {
                format!("run {name} has no AI records (record it with --run-channels ai, or with Drive to record)")
            } else {
                format!("run {name} has no AI records for car {car} (it has them for {})", have.iter().map(u32::to_string).collect::<Vec<_>>().join(", "))
            },
        );
        d.doc["error"]["reason"] = json!(if have.is_empty() { "no_ai" } else { "no_car" });
        return d;
    };
    let mut text = vec![format!("{name}, car {car} ({})", rec.name(car))];
    for (w, secs_) in t.action_time() {
        text.push(format!("  {w:<12} {}", secs(secs_)));
    }
    if let Some((lo, hi)) = telemetry::range(&t.target) {
        text.push(format!("  target speed {lo:.1} to {hi:.1} m/s over {} records", t.target.len()));
    }
    let span = |s: &ai::Span| json!({ "from": s.from, "to": s.to, "word": s.word });
    for s in &t.actions {
        text.push(format!("  {:>7} {}", secs(s.from), s.word));
    }
    let doc = json!({
        "run": name, "car": car, "name": rec.name(car), "cars": have,
        "actions": t.actions.iter().map(span).collect::<Vec<_>>(),
        "goals": t.goals.iter().map(span).collect::<Vec<_>>(),
        "time": t.action_time().iter().map(|(w, s)| json!({ "action": w, "seconds": s })).collect::<Vec<_>>(),
        "target_speed": t.target,
        "aim": t.aim.iter().map(|(time, p)| json!([time, p.x, p.y, p.z])).collect::<Vec<_>>(),
    });
    Done { code: OK, text, doc }
}

fn gear_word(v: f32) -> String {
    match v.round() as i32 {
        -1 => "R".into(),
        0 => "N".into(),
        g => g.to_string(),
    }
}

fn compare(line: &args::Line, dir: &std::path::Path) -> Done {
    let car = car_of(line);
    let (a, b) = (arg(line, "run"), arg(line, "with"));
    let (ra, rb) = match (read(dir, a, "run"), read(dir, b, "with")) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(d), _) | (_, Err(d)) => return d,
    };
    let p = telemetry::parting(&ra, &rb, car);
    let same = p.hash_tick.is_none() && p.apart.is_none();
    let text = vec![
        format!("{a} and {b}, car {car}"),
        match p.hash_tick {
            Some(t) => format!("  parts at tick {t}{}", p.time.map_or(String::new(), |t| format!(" (about {})", secs(t)))),
            None => "  the state hashes never differ".to_string(),
        },
        match p.apart {
            Some(t) => format!("  over a metre apart from {}", secs(t)),
            None => "  never over a metre apart".to_string(),
        },
    ];
    let doc = json!({
        "run": a, "with": b, "car": car, "same": same,
        "hash_tick": p.hash_tick, "time": p.time, "apart": p.apart,
    });
    Done { code: OK, text, doc }
}

/// `runs diff`: the first tick where two runs part ways and what differs there ([`crate::runs::difference`]).
fn diff(line: &args::Line, dir: &std::path::Path) -> Done {
    let (a, b) = (arg(line, "run"), arg(line, "with"));
    let (ra, rb) = match (read(dir, a, "run"), read(dir, b, "with")) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(d), _) | (_, Err(d)) => return d,
    };
    let d = difference::runs(&ra, &rb);
    let doc = json!({
        "run": a, "with": b, "same": d.same(), "tick": d.tick, "time": d.time, "parts_at": d.parts_at(),
        "hash_tick": d.hash_tick, "hash_every": d.hash_every, "whole_world": d.whole_world,
        "only_in_the_hash": d.hidden(), "changes": d.changes.iter().map(change_json).collect::<Vec<_>>(), "more": d.more,
        "last_tick": [d.last.0, d.last.1],
    });
    Done { code: OK, text: difference::lines(a, b, &d), doc }
}

fn change_json(c: &difference::Change) -> Value {
    json!({ "part": c.part, "field": c.field, "a": c.a, "b": c.b })
}

/// `runs diffstates`: every field that differs between two world state files.
pub(super) fn diff_states(line: &args::Line) -> Done {
    let (a, b) = (arg(line, "state"), arg(line, "with"));
    for (key, v) in [("state", a), ("with", b)] {
        if v.is_empty() {
            return fail(USAGE, format!("--{key}: the state file's path is needed"));
        }
    }
    match difference::states(std::path::Path::new(a), std::path::Path::new(b)) {
        Err(e) => {
            let mut d = fail(FAILED, e);
            d.doc["error"]["reason"] = json!("no_state");
            d
        }
        Ok(d) => {
            let mut text = vec![format!("{a} and {b}")];
            if d.total == 0 {
                text.push("  no difference: every field matches".into());
            } else {
                text.push(format!("  {} fields differ", d.total));
                text.extend(d.changes.iter().map(|c| format!("  {}: {}: {} instead of {}", c.part, c.field, c.b, c.a)));
                if d.total > d.changes.len() {
                    text.push(format!("  and {} more", d.total - d.changes.len()));
                }
            }
            let doc = json!({
                "state": a, "with": b, "same": d.total == 0, "count": d.total,
                "changes": d.changes.iter().map(change_json).collect::<Vec<_>>(),
            });
            Done { code: OK, text, doc }
        }
    }
}

/// `runs check`: the run read whole ([`ob_map::tools::map::sim::complete`]) and whether it fits as a ghost.
fn check(line: &args::Line, dir: &std::path::Path) -> Done {
    use ob_map::tools::map::sim::ghost::GhostRun;
    let name = arg(line, "run");
    if let Err(e) = library::check_name(name) {
        return fail(USAGE, format!("--run: {e}"));
    }
    let Ok(text) = std::fs::read_to_string(library::path(dir, name)) else {
        let mut d = fail(FAILED, format!("no run called {name} (see `runs list`)"));
        d.doc["error"]["reason"] = json!("no_run");
        return d;
    };
    let info = match ob_map::tools::map::sim::complete::check_complete(&text) {
        Ok(i) => i,
        Err(r) => {
            let mut d = fail(FAILED, format!("{name} is not complete: {r}"));
            d.text.extend(r.0.iter().map(|w| format!("  {w}")));
            d.doc["error"]["reason"] = json!("incomplete");
            d.doc["error"]["refusals"] = json!(r.0);
            return d;
        }
    };
    let race = match line.args.get("race").and_then(Value::as_str) {
        None => (!info.header.race.is_empty()).then(|| info.header.race.clone()),
        Some("-") => None,
        Some(r) => Some(r.to_string()),
    };
    let ghost = GhostRun::read(&text).and_then(|g| g.fits(race.as_deref(), None).map(|_| g)).and_then(|g| {
        if crate::runs::replay::passes(dir, name) {
            Ok(g)
        } else {
            Err("it has not passed the replay check (`runs replay`)".to_string())
        }
    });
    let channels = [("drive", info.drive), ("hash every tick", info.hash_every_tick), ("inputs", info.inputs)];
    let have: Vec<&str> = channels.iter().filter(|c| c.1).map(|c| c.0).collect();
    let mut out = vec![format!(
        "{name}: complete, {} ticks ({} to {}), {} cars, channels: {}, ended {}",
        info.frames,
        info.first_tick,
        info.last_tick,
        info.cars.len(),
        if have.is_empty() { "poses only".to_string() } else { have.join(", ") },
        info.end
    )];
    out.push(match &ghost {
        Ok(g) => format!("  ghost: ready ({})", g.name),
        Err(e) => format!("  ghost: not offered: {e}"),
    });
    let doc = json!({
        "run": name, "complete": true, "frames": info.frames, "first_tick": info.first_tick, "last_tick": info.last_tick,
        "cars": info.cars, "drive": info.drive, "hash_every_tick": info.hash_every_tick, "inputs": info.inputs, "end": info.end,
        "schema": info.header.schema,
        "ghost": { "ready": ghost.is_ok(), "reason": ghost.as_ref().err() },
    });
    Done { code: OK, text: out, doc }
}

fn rename(line: &args::Line, dir: &std::path::Path) -> Done {
    let (from, to) = (arg(line, "run"), arg(line, "to"));
    if let Err(e) = library::check_name(from).and_then(|_| library::check_name(to)) {
        return fail(USAGE, e);
    }
    match library::rename(dir, from, to) {
        Ok(()) => Done { code: OK, text: vec![format!("Renamed {from} to {to}")], doc: json!({ "run": from, "to": to }) },
        Err(e) => fail(FAILED, e),
    }
}

fn delete(line: &args::Line, dir: &std::path::Path) -> Done {
    let name = arg(line, "run");
    if let Err(e) = library::check_name(name) {
        return fail(USAGE, e);
    }
    if !library::path(dir, name).is_file() {
        return fail(FAILED, format!("no run called {name} (see `runs list`)"));
    }
    match library::delete(dir, name) {
        Ok(()) => Done { code: OK, text: vec![format!("Deleted {name}")], doc: json!({ "run": name }) },
        Err(e) => fail(FAILED, e),
    }
}
