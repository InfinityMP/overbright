//! The harness's commands, run once the game is made (were inline in
//! `shell::cli::run`; the game reaches them through `dev_hooks::run_command`).
use crate::shell::command::Command;
use crate::*;

/// `--selftest`, `--selftest-showcase`, `--flow`, `--playthrough`, `--photo`,
/// `--bench` and `--shot` on `game` (first the scripted modes' settings);
/// `None` for any other command.
pub(crate) fn run_command(game: &mut Game, command: &Command) -> Option<Result<()>> {
    let mut done = true;
    let r = (|| -> Result<()> {
        // The deterministic headless modes build the garage's part changes in
        // the frame (`GarageCarJob`); the window and the bench on a thread.
        if command.headless(true) || debug_env().garage_sync {
            GARAGE_ASYNC.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        // The scripted modes' menu keys act at once on an icon menu's accept
        // (no FORWARD wait, `dev_hooks::instant_forward`): their key scripts
        // tap faster than a player and their state hashes stay comparable.
        // The shots keep the wait (frame sequences of the fade).
        super::hooks::INSTANT_FORWARD.store(
            command.headless(true) && !matches!(command, Command::Shot(_)) || matches!(command, Command::Bench(..) | Command::Photo(..)),
            std::sync::atomic::Ordering::Relaxed,
        );
        // Surface Detail's normal maps: every headless mode has the whole
        // set before its first frame (deterministic images); the window makes
        // them in the background.
        if command.headless(false) {
            ob_assets::surface_maps::set_blocking(true);
        }
        if *command == Command::SelftestShowcase {
            return selftest_showcase_picture(game);
        }
        if *command == Command::Selftest {
            // NFSU2_AUDIO_WAV here too: the career run with sounds playing
            // (Rachel's lines then hold the intro script as in a real run).
            let wav = debug_env().audio_wav.clone();
            if wav.is_some() {
                game.audio = Some(game.new_audio(Mixer::offline(audio_capture_rate())));
                *AUDIO_CAPTURE.lock().unwrap() = Some((Vec::new(), 0.0));
            }
            let r = selftest(game);
            if let Some(path) = wav {
                write_audio_capture(&path)?;
            }
            return r;
        }
        if let Command::Flow(name) = command {
            // NFSU2_FLOW_DEVICE=1 (with NFSU2_DEVICE_CHECK_OK=1): the flow on
            // the default output device, a check aid for the device path
            // (docs/formats.md "No in-game sound"). Run it only in a sandbox
            // whose only sound server is a private null sink.
            if debug_env().flow_device {
                anyhow::ensure!(
                    debug_env().device_check_ok,
                    "NFSU2_FLOW_DEVICE needs NFSU2_DEVICE_CHECK_OK=1 and a private sink"
                );
                let mixer = Mixer::new().context("no output device")?;
                game.audio = Some(game.new_audio(mixer));
                *AUDIO_CAPTURE.lock().unwrap() = Some((Vec::new(), 0.0));
            }
            let wav = debug_env().audio_wav.clone();
            if wav.is_some() {
                game.audio = Some(game.new_audio(Mixer::offline(audio_capture_rate())));
                *AUDIO_CAPTURE.lock().unwrap() = Some((Vec::new(), 0.0));
            }
            if wav.is_some()
                && debug_env().audio_realtime
                && let Some(a) = game.audio.as_ref()
            {
                a.mixer.spawn_realtime(1024, |b| {
                    if let Some(c) = AUDIO_CAPTURE.lock().unwrap().as_mut() {
                        c.0.extend_from_slice(b);
                    }
                });
            }
            let r = flow(game, name.as_deref().unwrap_or("newcareer"));
            if let Some(path) = wav {
                write_audio_capture(&path)?;
            }
            return r;
        }
        if *command == Command::Playthrough {
            return playthrough::playthrough(game);
        }
        if let Command::Photo(dir, screen) = command {
            return super::photo_check::photo_check(
                game,
                dir.as_deref().unwrap_or("photo-check"),
                screen.as_deref().unwrap_or("explore"),
                None,
            );
        }
        if let Command::Bench(scene, frames) = command {
            let frames = frames.as_ref().and_then(|n| n.parse().ok()).unwrap_or(600);
            return bench(game, scene.as_deref().unwrap_or("explore"), frames);
        }
        if let Command::Shot(args) = command {
            let _t = ob_core::prof::span("shot total");
            // NFSU2_AUDIO_WAV=file: the game's sounds on an offline mixer,
            // rendered along the updates' clock and written as a WAV (a check
            // aid for headless runs; shots are otherwise silent).
            let wav = debug_env().audio_wav.clone();
            if wav.is_some() {
                game.audio = Some(game.new_audio(Mixer::offline(audio_capture_rate())));
                *AUDIO_CAPTURE.lock().unwrap() = Some((Vec::new(), 0.0));
            }
            let r = shot(game, &args[1], &args[2]);
            drop(_t);
            if let Some(path) = wav {
                // The voices' stops (frame, the step a cut would leave), for a
                // check that they do not click.
                if let Some(a) = game.audio.as_ref() {
                    let stops: String = a.mixer.take_stops().iter().map(|(f, s)| format!("{f} {s:.5}\n")).collect();
                    std::fs::write(format!("{path}.stops"), stops)?;
                }
                write_audio_capture(&path)?;
            }
            return r;
        }
        done = false;
        Ok(())
    })();
    done.then_some(r)
}
