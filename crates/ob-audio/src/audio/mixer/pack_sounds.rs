//! A mod pack's sounds in place of the game's (docs/modding/pack-sounds.md), with the game's files: an effect (the front end's
//! bank), an ambience (a looping road/wind bank) and a speech line each replaced by a test tone, read by the loaders the game
//! uses (`shared_bank`, `FeSounds`' bank read, `Bank::decode` of speech), and played through the mixer in the blocks the game's ticks
//! pull at 30, 60, 120 and 200 frames a second. The sound is the same at every rate, keeps the original's looping, and no pack means
//! the original's samples untouched.
use super::*;
use crate::audio::abk::Bank;
use std::path::{Path, PathBuf};

fn wav(rate: u32, channels: u16, seconds: f32, hz: f32) -> Vec<u8> {
    let n = (rate as f32 * seconds) as u32;
    let mut v = b"RIFF".to_vec();
    v.extend((36 + n * 2 * u32::from(channels)).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(channels.to_le_bytes());
    v.extend(rate.to_le_bytes());
    v.extend((rate * 2 * u32::from(channels)).to_le_bytes());
    v.extend((2 * channels).to_le_bytes());
    v.extend(16u16.to_le_bytes());
    v.extend(b"data");
    v.extend((n * 2 * u32::from(channels)).to_le_bytes());
    for i in 0..n {
        let s = ((2.0 * std::f32::consts::PI * hz * i as f32 / rate as f32).sin() * 12000.0) as i16;
        for _ in 0..channels {
            v.extend(s.to_le_bytes());
        }
    }
    v
}

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

fn goertzel(x: &[f32], rate: f32, f: f32) -> f32 {
    let c = 2.0 * (2.0 * std::f32::consts::PI * f / rate).cos();
    let (mut a, mut b) = (0.0f32, 0.0f32);
    for &s in x {
        (a, b) = (s + c * a - b, a);
    }
    (a * a + b * b - c * a * b) / (x.len() as f32).powi(2)
}

/// The mixer's left channel for `seconds` of a run at `fps` game ticks a second: the game posts the sound at the first tick
/// at or after 0.2 s (the tick is the only thing the rate changes: 0.2 s is a tick of 30, 60, 120 and 200), and the device pulls
/// the mix in 16-frame blocks whatever the rate (the callback's size is the device's, not the game's).
fn play(sample: &crate::audio::fe::Sample, looped: bool, fps: u32, seconds: f32) -> Vec<f32> {
    let mut mix = Mix::new(48000);
    let per_tick = (48000 / fps) as usize;
    let total = (48000.0 * seconds) as usize;
    let mut out = Vec::new();
    let mut tick = 0usize;
    while out.len() < total {
        if tick as f64 / f64::from(fps) >= 0.2 && tick as f64 / f64::from(fps) < 0.2 + 1.0 / f64::from(fps) - 1e-9 {
            if looped {
                mix.play_loop(sample, 1.0, 0x1000);
            } else {
                mix.play_handle(sample, 1.0, 0x1000);
            }
        }
        for _ in 0..per_tick / 16 {
            let mut block = vec![0.0f32; 32];
            mix.render(&mut block, 2);
            out.extend(block.chunks_exact(2).map(|f| f[0]));
        }
        tick += 1;
    }
    out.truncate(total);
    out
}

fn tone_share(x: &[f32], hz: f32) -> f32 {
    let e = x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32;
    goertzel(x, 48000.0, hz) / e.max(1e-12)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn replaced_effect_ambience_and_speech_play_the_same_at_every_game_frame_rate() {
    let root = PathBuf::from(crate::testkit::game_root());
    let abk = |p: &str| Bank::parse(ob_core::game_fs::read(&root, p).unwrap()).unwrap();
    // The originals, read with no pack mounted.
    ob_assets::mod_packs::set_test_mod(None);
    let fe_path = "SOUND/FE/FE_MB.abk";
    let amb_path = "SOUND/IG_GLOBAL/WIND_00_MB.abk";
    let (fe, amb) = (abk(fe_path), abk(amb_path));
    let first = |b: &Bank, looped: bool| b.samples.iter().position(|s| s.as_ref().is_some_and(|s| s.loop_length.is_some() == looped)).unwrap();
    let (fe_slot, amb_slot) = (first(&fe, false), first(&amb, true));
    let orig_fe = fe.decode(fe_slot).unwrap();
    let orig_amb = amb.decode(amb_slot).unwrap();
    // The pack: a 1 kHz tone for the effect (22.05 kHz, 0.25 s), a 2 kHz stereo tone for the ambience (44.1 kHz, 0.5 s), a 3 kHz
    // tone for speech.
    let viv = ob_asset_format::sound_archive::SoundArchive::mount_game(&root).unwrap();
    let speech = crate::audio::speech::Bank::load(&viv, "UG2_Speech").unwrap();
    let entry = speech.entries.iter().find(|e| !e.records.is_empty()).unwrap();
    let dir = std::env::temp_dir().join(format!("ob-pack-sounds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    put(&dir, &format!("audio/sounds/FE/FE_MB/{fe_slot}.wav"), &wav(22050, 1, 0.25, 1000.0));
    put(&dir, &format!("audio/sounds/IG_GLOBAL/WIND_00_MB/{amb_slot}.wav"), &wav(44100, 2, 0.5, 2000.0));
    put(&dir, &format!("audio/speech/UG2_Speech/{:#x}_0.wav", entry.id), &wav(32000, 1, 0.4, 3000.0));
    put(&dir, &format!("audio/sounds/FE/FE_MB/{}.wav", fe.samples.len() + 5), &wav(22050, 1, 0.1, 500.0)); // a slot the bank lacks
    ob_assets::mod_packs::set_test_mod(Some(("pack-sounds-test".into(), dir.clone())));
    let (mut fe2, mut amb2) = (abk(fe_path), abk(amb_path));
    super::super::banks::cache::apply_pack_sounds(&mut fe2, fe_path);
    super::super::banks::cache::apply_pack_sounds(&mut amb2, amb_path);
    // Looping and the slot's other facts are the original's.
    assert_eq!(fe2.samples[fe_slot].as_ref().unwrap().loop_length.is_some(), false);
    assert_eq!(amb2.samples[amb_slot].as_ref().unwrap().loop_length.is_some(), true);
    let (info_fe, pcm_fe) = fe2.decode(fe_slot).unwrap();
    let (info_amb, pcm_amb) = amb2.decode(amb_slot).unwrap();
    assert_eq!((info_fe.rate, pcm_fe.len()), (22050, 5512));
    assert_eq!((info_amb.rate, pcm_amb.len()), (44100, 22050), "a stereo file is mixed down to the bank's one channel");
    assert_ne!(pcm_fe.len(), orig_fe.1.len());
    assert_ne!(pcm_amb.len(), orig_amb.1.len());
    // The other slots of the bank are the original's, sample for sample.
    let other = (0..fe.samples.len()).find(|&i| i != fe_slot && fe.samples[i].is_some()).unwrap();
    assert_eq!(fe.decode(other).unwrap().1, fe2.decode(other).unwrap().1);
    // Speech: the line decodes to the tone, at the file's rate.
    let line = speech.decode(&viv, u32::from(entry.id) | (u32::from(entry.selector) << 16), 0).unwrap();
    assert_eq!((line.rate, line.channels), (32000, 1));
    assert_eq!(line.samples.len(), 12800);
    assert!(goertzel(&line.samples, 32000.0, 3000.0) / (line.samples.iter().map(|s| s * s).sum::<f32>() / 12800.0) > 0.4, "speech tone");
    // Through the mixer at the game's tick lengths.
    let samples = [
        (std::sync::Arc::new((info_fe.rate, pcm_fe.clone())), false, 1000.0),
        (std::sync::Arc::new((info_amb.rate, pcm_amb.clone())), true, 2000.0),
    ];
    for (sample, looped, hz) in &samples {
        let reference = play(sample, *looped, 60, 0.65);
        assert!(tone_share(&reference[12000..21000], *hz) > 0.35, "{hz} Hz tone not heard: {}", tone_share(&reference[12000..21000], *hz));
        for fps in [30, 120, 200] {
            let x = play(sample, *looped, fps, 0.65);
            assert!(x == reference, "{hz} Hz at {fps} fps differs from 60 fps");
        }
        // A looping sound is still sounding after its file ended; a one-shot has ended.
        let long = play(sample, *looped, 60, 1.2);
        let tail = &long[long.len() - 4000..];
        let heard = tail.iter().any(|s| s.abs() > 0.01);
        assert_eq!(heard, *looped, "looping: the original slot's rule");
    }
    // No pack: the original's samples exactly.
    ob_assets::mod_packs::set_test_mod(None);
    let (mut fe3, mut amb3) = (abk(fe_path), abk(amb_path));
    super::super::banks::cache::apply_pack_sounds(&mut fe3, fe_path);
    super::super::banks::cache::apply_pack_sounds(&mut amb3, amb_path);
    assert_eq!(fe3.decode(fe_slot).unwrap().1, orig_fe.1);
    assert_eq!(amb3.decode(amb_slot).unwrap().1, orig_amb.1);
    let line0 = speech.decode(&viv, u32::from(entry.id) | (u32::from(entry.selector) << 16), 0).unwrap();
    assert_ne!(line0.rate, 32000);
}
