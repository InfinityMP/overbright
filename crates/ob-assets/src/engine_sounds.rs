//! The mod packs' engine sounds in the game (docs/modding/asset-format/audio.md §3.3): at each mount the packs'
//! engine recordings (`audio/engine/recordings/*.toml` with their GINs, checked against each other) and their
//! engine-sound assignments (`audio/engine/assign.toml`) are read in load order and put in use. The game's engine
//! sound asks [`assigned`] which recordings a car type plays at its engine level and [`gin`] for a recording's bytes
//! before it reads the game folder's. No pack with such a file: both answer None, and the game plays exactly the
//! recordings the executable picks.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use ob_asset_format::engine_sounds as es;

/// A pack's recording as the game's engine voice takes it.
#[derive(Clone, Debug)]
pub enum Payload {
    /// A GIN file's bytes (the original format).
    Gin(Arc<[u8]>),
    /// A FLAC recording's 16-bit samples, decoded at the mount (not while the game runs), with its tables.
    Pcm(Arc<[i16]>, es::GinHeader),
}

/// What is in use: the recordings by lower-case name (pack, payload) and the assignment.
#[derive(Default)]
struct InUse {
    gins: HashMap<String, (String, Payload)>,
    loaded: es::Loaded,
}

/// A FLAC recording's samples, checked against its fields and the profile (`AUD.3`): symphonia's FLAC decoder
/// (pure Rust, MPL-2.0), the whole file at once (an engine recording is a few seconds).
pub fn decode_flac(rec: &es::Recording, path: &std::path::Path) -> Result<Vec<i16>, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::probe::Hint;
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", rec.file))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("flac");
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &Default::default(), &Default::default())
        .map_err(|e| format!("`{}` is not a FLAC file ({e})", rec.file))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or_else(|| format!("`{}` has no audio", rec.file))?.clone();
    let p = &track.codec_params;
    let channels = p.channels.map_or(0, |c| c.count());
    let bits = p.bits_per_sample.unwrap_or(0);
    let rate = p.sample_rate.unwrap_or(0);
    let frames = p.n_frames.unwrap_or(0);
    es::check_flac(rec, channels, bits, rate, frames).map_err(|e| e.to_string())?;
    let mut dec = symphonia::default::get_codecs()
        .make(p, &DecoderOptions { verify: true })
        .map_err(|e| format!("`{}`: {e}", rec.file))?;
    let mut out: Vec<i16> = Vec::with_capacity(frames as usize);
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("`{}`: {e}", rec.file)),
        };
        let d = dec.decode(&packet).map_err(|e| format!("`{}`: {e}", rec.file))?;
        let mut b = SampleBuffer::<i16>::new(d.capacity() as u64, *d.spec());
        b.copy_interleaved_ref(d);
        out.extend_from_slice(b.samples());
    }
    if out.len() as u64 != frames {
        return Err(format!("`{}` decoded to {} samples, `frames` says {}", rec.file, out.len(), frames));
    }
    Ok(out)
}

static IN_USE: RwLock<Option<InUse>> = RwLock::new(None);

/// Reads the packs' files (weakest first) and puts them in use; a refused file is left out with a log line.
pub fn mount(roots: &[(String, PathBuf)]) {
    let (loaded, refused) = es::load(roots);
    for r in refused {
        log::warn!("engine sound left out: {r}");
    }
    let mut w = IN_USE.write().unwrap_or_else(|e| e.into_inner());
    if loaded.is_empty() {
        *w = None;
        return;
    }
    let mut gins = HashMap::new();
    for (pack, r, path) in &loaded.recordings {
        let payload = match r.format {
            es::Format::Gin => std::fs::read(path).map(|b| Payload::Gin(Arc::from(b))).map_err(|e| e.to_string()),
            es::Format::Flac => decode_flac(r, path).map(|s| Payload::Pcm(Arc::from(s), r.header.clone())),
        };
        match payload {
            Ok(p) => {
                gins.insert(r.name.to_ascii_lowercase(), (pack.clone(), p));
            }
            Err(e) => log::warn!("engine sound left out: {pack}: {}: {e}", r.name),
        }
    }
    let names: Vec<String> = loaded.recordings.iter().map(|(p, r, _)| format!("{p}:{}", r.name)).collect();
    let cars: Vec<String> = loaded.assignments.iter().map(|(p, a)| format!("{p}:{}", a.car)).collect();
    log::info!(
        "engine sounds from mod packs (weakest first): recordings [{}], assignments [{}]",
        names.join(", "),
        cars.join(", ")
    );
    *w = Some(InUse { gins, loaded });
}

/// A pack's recording `name` (case does not matter), when a pack in use has one.
pub fn recording(name: &str) -> Option<Payload> {
    let lower = name.to_ascii_lowercase();
    let key = lower.strip_suffix(".gin").unwrap_or(&lower);
    let r = IN_USE.read().unwrap_or_else(|e| e.into_inner());
    r.as_ref()?.gins.get(key).map(|g| g.1.clone())
}

/// The recordings a pack in use assigns to car type `car` at engine `level`: the accel layer's and, when given,
/// the decel layer's GIN file names (`<name>.gin`).
pub fn assigned(car: &str, level: usize) -> Option<(String, Option<String>)> {
    let r = IN_USE.read().unwrap_or_else(|e| e.into_inner());
    let (_, a) = r.as_ref()?.loaded.assigned(car, u8::try_from(level).ok()?)?;
    Some((format!("{}.gin", a.accel), a.decel.as_ref().map(|d| format!("{d}.gin"))))
}

/// Whether a pack in use gives engine sounds (the log and the checks).
pub fn active() -> bool {
    IN_USE.read().unwrap_or_else(|e| e.into_inner()).is_some()
}

#[cfg(test)]
mod tests {
    use ob_asset_format::engine_sounds as es;

    /// Every engine recording of the game reads as an `ob.engine-recording` file and back, byte for byte the same
    /// fields, and checks against its GIN.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn every_game_recording_round_trips_through_the_format() {
        let root = crate::testkit::game_root();
        let dir = ob_core::game_fs::path(&root, "SOUND/ENGINE");
        let mut n = 0;
        for e in ob_core::dir_order::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gin")) {
                continue;
            }
            let stem = p.file_stem().unwrap().to_str().unwrap().to_string();
            let g = std::fs::read(&p).unwrap();
            let r = es::recording_from_gin(&stem, es::Op::Replace, &format!("{stem}.gin"), &g).unwrap();
            let back = es::parse_recording(&stem, es::render_recording(&r).as_bytes()).unwrap();
            assert_eq!(back, r, "{stem}");
            es::check_payload(&back, &g).unwrap();
            assert_eq!(r.header.rpm_positions.len(), 51, "{stem}");
            n += 1;
        }
        assert!(n >= 40, "{n} recordings");
    }
}
