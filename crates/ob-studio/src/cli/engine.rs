//! `engine list|sweep|add|assign`: the engine recordings, the sound bench and the assignment of a recording to a car
//! ([`crate::engine_sounds`]), as the Browser's Engine sounds chip has them.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::{Done, Env, FAILED, OK, USAGE, args, fail, game_root};
use crate::engine_sounds::{self as es, From, Recording};

fn text(line: &args::Line, key: &str) -> String {
    line.args.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string()
}

fn num(line: &args::Line, key: &str) -> Option<f32> {
    line.args.get(key).and_then(Value::as_f64).map(|v| v as f32)
}

fn json_of(r: &Recording) -> Value {
    let h = &r.header;
    json!({
        "name": r.name,
        "from": match &r.from { From::Game(_) => "game", From::Mod(..) => "mod" },
        "min_rpm": h.min_rpm, "max_rpm": h.max_rpm, "rate_hz": h.rate_hz, "frames": h.frames,
        "cycles": h.cycle_starts.len().saturating_sub(1), "seconds": r.seconds(),
        "used_by": r.used_by.iter().map(|(c, l)| json!({ "car": c, "level": l })).collect::<Vec<_>>(),
        "assigned": r.assigned.iter().map(|(c, l)| json!({ "car": c, "level": l })).collect::<Vec<_>>(),
    })
}

fn refused(e: es::Refused) -> Done {
    fail(if e.usage { USAGE } else { FAILED }, e.why)
}

fn line_of(r: &Recording) -> String {
    let mut s =
        format!("{} ({}) · {}", r.name, if matches!(r.from, From::Game(_)) { "game" } else { "mod" }, r.describe());
    if !r.used_by.is_empty() {
        s += &format!(" · played by {}", es::cars_words(&r.used_by));
    }
    if !r.assigned.is_empty() {
        s += &format!(" · the mod gives it to {}", es::cars_words(&r.assigned));
    }
    s
}

pub(super) fn run(name: &str, line: &args::Line, env: &Env, mod_dir: Option<PathBuf>) -> Done {
    let root = match game_root(line, env) {
        Ok(r) => Some(r),
        Err(d) if name != "engine.add" => return d,
        Err(_) => None,
    };
    let all = es::list(root.as_deref(), mod_dir.as_deref());
    match name {
        "engine.list" => {
            let words: Vec<String> = text(line, "text").to_lowercase().split_whitespace().map(str::to_string).collect();
            let hits: Vec<&Recording> =
                all.iter().filter(|r| words.iter().all(|w| line_of(r).to_lowercase().contains(w.as_str()))).collect();
            let mut out: Vec<String> = hits.iter().map(|r| line_of(r)).collect();
            out.push(format!("{} of {} recordings", hits.len(), all.len()));
            Done {
                code: OK,
                text: out,
                doc: json!({ "recordings": hits.iter().map(|r| json_of(r)).collect::<Vec<_>>() }),
            }
        }
        "engine.sweep" => {
            let Some(r) = es::named(&all, &text(line, "text")) else {
                return fail(USAGE, format!("no engine recording `{}` (see `engine list`)", text(line, "text")));
            };
            let to = text(line, "to");
            let dir = match (Some(to).filter(|t| !t.is_empty()), mod_dir.as_deref()) {
                (Some(t), _) => PathBuf::from(t),
                (None, Some(m)) => crate::browser::gltf::reference_dir(m),
                (None, None) => return fail(USAGE, "--to (a folder) or --mod is needed: where the WAV is written"),
            };
            let from = num(line, "from").unwrap_or(r.header.min_rpm);
            let upto = num(line, "upto").unwrap_or(r.header.max_rpm);
            let secs = num(line, "seconds").unwrap_or(6.0);
            match es::write_sweep(&dir, root.as_deref(), r, from, upto, secs) {
                Ok((file, (rms, peak, clipped), seconds)) => {
                    let parts: Vec<String> = rms.iter().map(|x| format!("{x:.1}")).collect();
                    Done {
                        code: OK,
                        text: vec![
                            format!(
                                "{} written ({seconds:.1} s, {from:.0} → {upto:.0} → {from:.0} rpm)",
                                file.display()
                            ),
                            format!(
                                "loudness over the sweep (dBFS): {} · peak {peak} · {clipped} clipped samples",
                                parts.join(" ")
                            ),
                        ],
                        doc: json!({
                            "recording": r.name, "wav": file, "seconds": seconds, "from_rpm": from, "upto_rpm": upto,
                            "rms_dbfs": rms, "peak": peak, "clipped": clipped,
                            "origin": if matches!(r.from, From::Game(_)) { "from-game-files" } else { "the mod's" },
                        }),
                    }
                }
                Err(e) => fail(FAILED, e),
            }
        }
        "engine.add" => {
            let Some(m) = mod_dir else { return fail(USAGE, "--mod is needed") };
            let file = PathBuf::from(text(line, "file"));
            let name = Some(text(line, "name")).filter(|n| !n.is_empty());
            match es::add_file(&m, &all, &file, name.as_deref()) {
                Ok(a) => Done {
                    code: OK,
                    text: vec![format!(
                        "{} {} the mod: {}",
                        a.name,
                        if a.replaces { "replaces the game's recording in" } else { "added to" },
                        a.files.join(", ")
                    )],
                    doc: json!({ "recording": a.name, "op": if a.replaces { "replace" } else { "add" }, "files": a.files }),
                },
                Err(e) => refused(e),
            }
        }
        "engine.assign" => {
            let Some(m) = mod_dir else { return fail(USAGE, "--mod is needed") };
            let (rec, decel) = (text(line, "recording"), text(line, "decel"));
            let done = es::assign_named(
                &m,
                root.as_deref(),
                &all,
                &text(line, "car"),
                &text(line, "levels"),
                Some(rec.as_str()),
                Some(decel.as_str()),
            );
            match done {
                Ok(a) => Done {
                    code: OK,
                    text: vec![match &a.recording {
                        Some(r) => format!("{} plays {r} at engine level {:?} in the mod", a.car, a.levels),
                        None => format!("{} plays the game's engine sound again at engine level {:?}", a.car, a.levels),
                    }],
                    doc: json!({
                        "car": a.car, "levels": a.levels, "recording": a.recording, "decel": a.decel,
                        "lines": a.lines,
                    }),
                },
                Err(e) => refused(e),
            }
        }
        other => fail(USAGE, format!("`{other}` is not an engine command")),
    }
}
