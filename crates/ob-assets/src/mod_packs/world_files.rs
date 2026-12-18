//! The world files of a region in mod packs (docs/modding/world-effects.md): `world/<REGION>/horizon.toml` (horizon fog
//! sources), `emitters.toml` (placed emitters), `effects.toml` (particle effects) and `visibility.toml` (outlines and
//! visible lists). A file holds only what it changes; the packs apply in their order over the region as the base set or
//! the original files give it ([`apply`]). With no such file a world is left as it was loaded.

use std::path::Path;
use std::sync::Arc;

use ob_asset_format::layer_ops::{Entry, entries, used};
use ob_asset_format::visibility::merge::visibility;
use ob_asset_format::world_effects::merge::{effects, emitters, horizon};
use ob_formats::formats::effect_data::{Description, HorizonSource, Placed};
use ob_formats::formats::visibility_data::Visibility;

use crate::world::World;

/// The files, in the order they are applied.
pub const FILES: [&str; 4] = ["horizon.toml", "emitters.toml", "effects.toml", "visibility.toml"];
/// The ones that are looks only: a run's gameplay hash does not count them.
pub const LOOKS: [&str; 3] = ["horizon.toml", "emitters.toml", "effects.toml"];
/// More than any region's file takes (the largest, a visibility file, is under 200 KiB).
const MAX_BYTES: u64 = 4 << 20;

/// What the files change of a world, as it was loaded.
#[derive(Clone)]
pub struct Original {
    horizon: Vec<HorizonSource>,
    emitters: Vec<Placed>,
    effects: Vec<Description>,
    visibility: Visibility,
}

impl Original {
    fn of(w: &World) -> Original {
        Original {
            horizon: w.horizon_fog.clone(),
            emitters: w.placed_emitters.clone(),
            effects: w.emitters.descriptions.clone(),
            visibility: w.visibility.clone(),
        }
    }
}

/// The region's data of these files in the game folder `root`, read as the game reads it: from a mounted base set or the
/// original files. The effects are the region's list, the ones every region has first.
pub fn original(root: &Path, region: &str) -> Result<Original, String> {
    use ob_asset_format::{visibility::track_visibility, world_effects as we};
    let path = |p: &str| ob_core::game_fs::path(root, p);
    let read = |p: &Path| ob_core::cache::SourceBytes::open(p).map_err(|e| format!("{}: {e}", p.display()));
    let (track, stream) = (path(&format!("TRACKS/{region}.BUN")), path(&format!("TRACKS/STREAM{region}.BUN")));
    let (t, s, globalb) = (read(&track)?, read(&stream)?, read(&path("GLOBAL/GLOBALB.BUN"))?);
    let open = we::OpenEmitters::of(&stream, &s);
    let mut effects = we::file_descriptions(&globalb);
    effects.extend(we::descriptions(&track, &t));
    let packs = ob_formats::formats::bundle::chunks(&s, 0).filter(|c| we::is_emitter_pack(c.id));
    Ok(Original {
        horizon: we::horizon_sources(&track, &t),
        emitters: packs.flat_map(|c| open.placed(c)).collect(),
        effects,
        visibility: track_visibility(&track, &t)?,
    })
}

impl Original {
    /// The entries of the file `name`, each as the text that names it and a short description.
    pub fn list(&self, name: &str) -> Vec<(String, String)> {
        let effect = |h: u32| {
            let known = self.effects.iter().find(|d| d.hash == h);
            known.map_or_else(|| ob_asset_format::names::format_hash32(h), |d| d.name.clone())
        };
        match name {
            "horizon.toml" => {
                let one = |s: &HorizonSource| {
                    let (p, c) = (s.position, s.colour);
                    let text = format!("at {:.0}, {:.0}, {:.0} · colour {:.0}, {:.0}, {:.0}", p.x, p.y, p.z, c[0], c[1], c[2]);
                    (s.index.to_string(), format!("{text} · from {:.0} m, full at {:.0} m", s.start, s.full))
                };
                self.horizon.iter().map(one).collect()
            }
            "emitters.toml" => {
                let one = |e: &Placed| {
                    let p = e.transform.w_axis;
                    let text = format!("{} · {} · at {:.0}, {:.0}, {:.0}", e.name, effect(e.description), p.x, p.y, p.z);
                    (format!("{}/{}", e.section, e.index), text)
                };
                self.emitters.iter().map(one).collect()
            }
            "effects.toml" => {
                let one = |d: &Description| {
                    let placed = self.emitters.iter().filter(|e| e.description == d.hash).count();
                    (d.name.clone(), format!("{:.1} per unit · {:.1} s · {placed} placed", d.rate[0], d.life[0]))
                };
                self.effects.iter().map(one).collect()
            }
            _ => {
                let lists = self.visibility.lists.iter().map(|l| (l.section, format!("a list of {} sections", l.visible.len())));
                let outlines =
                    self.visibility.boundaries.iter().map(|b| (b.section, format!("an outline of {} points", b.points.len())));
                lists.chain(outlines).map(|(s, t)| (s.to_string(), t)).collect()
            }
        }
    }

    /// The file `name` with the entry `item` alone (None: all), as the text a mod starts from. None: no such entry.
    pub fn file(&self, name: &str, item: Option<&str>) -> Option<String> {
        use ob_asset_format::{visibility::merge::visibility_file, world_effects::merge as m};
        let is = |key: String| item.is_none_or(|i| i.eq_ignore_ascii_case(&key));
        fn some<T>(v: Vec<T>) -> Option<Vec<T>> {
            (!v.is_empty()).then_some(v)
        }
        let all = item.is_none();
        Some(match name {
            "horizon.toml" => {
                let v: Vec<_> = self.horizon.iter().filter(|s| is(s.index.to_string())).copied().collect();
                m::horizon_file(&if all { v } else { some(v)? })
            }
            "emitters.toml" => {
                let v: Vec<_> = self.emitters.iter().filter(|e| is(format!("{}/{}", e.section, e.index))).cloned().collect();
                m::emitters_file(&if all { v } else { some(v)? })
            }
            "effects.toml" => {
                let v: Vec<_> = self.effects.iter().filter(|d| is(d.name.clone())).cloned().collect();
                m::effects_file(&if all { v } else { some(v)? })
            }
            _ => {
                let mut v = self.visibility.clone();
                v.boundaries.retain(|b| is(b.section.to_string()));
                v.lists.retain(|l| is(l.section.to_string()));
                if !all && v.boundaries.is_empty() && v.lists.is_empty() {
                    return None;
                }
                visibility_file(&v)
            }
        })
    }
}

/// The layers as they are stacked.
struct Stack {
    horizon: Vec<Entry<HorizonSource>>,
    emitters: Vec<Entry<Placed>>,
    effects: Vec<Description>,
    visibility: Visibility,
}

impl Stack {
    fn of(o: &Original) -> Stack {
        Stack {
            horizon: entries(&o.horizon),
            emitters: entries(&o.emitters),
            effects: o.effects.clone(),
            visibility: o.visibility.clone(),
        }
    }

    /// The file `name` over the layers below; Ok: what was left out of it, entry by entry.
    fn take(&mut self, name: &str, src: &str) -> Result<Vec<String>, String> {
        let left_out = match name {
            "horizon.toml" => horizon(src, &mut self.horizon),
            "emitters.toml" => emitters(src, &mut self.emitters),
            "effects.toml" => effects(src, &mut self.effects),
            _ => visibility(src, &mut self.visibility),
        };
        left_out.map(|v| v.iter().map(|r| r.to_string()).collect()).map_err(|r| r.to_string())
    }
}

/// The region's world files in the folder `root`, with their logical paths and bytes.
pub fn region_files(root: &Path, region: &str) -> Vec<(String, Vec<u8>)> {
    let path = |f: &str| format!("world/{region}/{f}");
    let read = |f: &&str| {
        let p = root.join(path(f));
        let fits = std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES);
        fits.then(|| std::fs::read(&p).ok()).flatten().map(|b| (path(f), b))
    };
    FILES.iter().filter_map(read).collect()
}

/// Why the file `path` cannot be used as a whole (None: it reads; its entries are judged against the region).
pub fn refused(path: &str, bytes: &[u8]) -> Option<String> {
    let none = Original { horizon: vec![], emitters: vec![], effects: vec![], visibility: Visibility::default() };
    let name = path.rsplit('/').next().unwrap_or(path);
    let src = std::str::from_utf8(bytes).map_err(|_| "not UTF-8 text".to_string());
    src.and_then(|s| Stack::of(&none).take(name, s)).err().map(|e| format!("{path}: {e}"))
}

/// Applies the world files of the mounted packs and the test run's mod to `world`, over the region as it was loaded:
/// called again after a file changed, it starts from there. True: the world changed.
pub fn apply(world: &mut World, region: &str) -> bool {
    apply_from(world, region, &super::overlay_roots())
}

fn apply_from(world: &mut World, region: &str, roots: &[(String, std::path::PathBuf)]) -> bool {
    let files: Vec<_> = roots.iter().map(|(id, root)| (id, region_files(root, region))).collect();
    if files.iter().all(|f| f.1.is_empty()) && world.files_original.is_none() {
        return false;
    }
    let original = world.files_original.take().unwrap_or_else(|| Arc::new(Original::of(world)));
    let mut s = Stack::of(&original);
    world.files_original = Some(original);
    for (id, files) in files {
        for (path, bytes) in files {
            let name = path.rsplit('/').next().unwrap_or_default();
            let read = String::from_utf8(bytes).map_err(|_| "not UTF-8 text".to_string());
            match read.and_then(|src| s.take(name, &src)) {
                Ok(left_out) => left_out.iter().for_each(|w| log::warn!("mod pack {id}: {path}: left out: {w}")),
                Err(e) => log::warn!("mod pack {id}: {path} is not used: {e}"),
            }
        }
    }
    let (horizon, emitters) = (used(&s.horizon), used(&s.emitters));
    // The effects and outlines hold floats of every kind: compared as text, as the parity tests do.
    let same = horizon == world.horizon_fog
        && emitters == world.placed_emitters
        && format!("{:?}", s.effects) == format!("{:?}", world.emitters.descriptions)
        && format!("{:?}", s.visibility) == format!("{:?}", world.visibility);
    if same {
        return false;
    }
    let put = |w: &mut World| {
        w.horizon_fog = horizon.clone();
        w.placed_emitters = emitters.clone();
        w.emitters.descriptions = s.effects.clone();
        w.set_visibility(s.visibility.clone());
    };
    put(world);
    world.change_loaded(put);
    true
}

#[cfg(test)]
mod tests;
