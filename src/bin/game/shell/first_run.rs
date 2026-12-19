//! The first-run setup (the game folder) and `--verify-cache`.
use crate::*;

/// The first-run setup (QoL, clone deviation): `--set-root <dir>` keeps a
/// game folder for later runs and `--check-game [dir]` reports on one (both
/// then exit: `Ok(false)`); otherwise the game folder is found
/// (`qol::setup::find`: NFSU2_ROOT, the kept folder, the current folder,
/// the usual Steam / Wine / Lutris / Bottles / Heroic places), asked for on
/// a terminal when there is none, checked for the files Overbright needs,
/// and put in NFSU2_ROOT for the rest of the run. Only reads the game
/// folder. Runs before any thread is started.
pub(crate) fn game_folder(command: &super::command::Command) -> Result<bool> {
    use super::command::Command;
    use ob_assets::qol::setup;
    use std::io::IsTerminal;
    let report = |root: &std::path::Path, c: &setup::Check| {
        println!("game folder: {}", root.display());
        for file in c.key_files() {
            let file = file.as_str();
            let path = setup::key_file_path(root, file);
            let state = if c.missing.iter().any(|m| m == file) {
                "MISSING".to_string()
            } else {
                let len = std::fs::metadata(&path).map_or(0, |m| m.len());
                let hash = if len < 16 << 20 {
                    std::fs::read(&path)
                        .map_or(String::new(), |b| format!(" xxh3 {:016x}", xxhash_rust::xxh3::xxh3_64(&b)))
                } else {
                    String::new()
                };
                format!(
                    "{len} bytes{hash}{}",
                    if c.different.iter().any(|d| d == file) {
                        " (differs from the known release)"
                    } else if c.unverified.iter().any(|d| d == file) {
                        " (not verified)"
                    } else {
                        ""
                    }
                )
            };
            println!("  {file}: {state}");
        }
        if c.ok() && !c.different.is_empty() {
            println!(
                "Some files differ from the known release (another version or a modded install); Overbright may still run."
            );
        }
    };
    match command {
        Command::SetRoot(dir) => {
            let dir = std::path::PathBuf::from(dir.as_ref().context("--set-root <game folder>")?);
            let dir = ob_core::platform::paths::absolute(&dir);
            let c = setup::check(&dir, true);
            report(&dir, &c);
            // Started as a launcher's setup step: its protocol's lines too.
            let launcher = std::env::var_os("RECOMPLAUNCHER").is_some();
            if launcher && !c.ok() {
                println!("{}", wrong_input(&c.missing));
            }
            anyhow::ensure!(c.ok(), "{}", setup::help(Some(&dir), Some(&c)));
            ob_assets::qol::setup::save_root(&dir)?;
            println!("kept in {}", setup::saved_root_file().display());
            if launcher {
                println!("progress 1 Game folder checked");
            }
            return Ok(false);
        }
        Command::CheckGame(dir) => {
            let dir = dir
                .as_ref()
                .map(std::path::PathBuf::from)
                .or_else(ob_assets::qol::setup::find)
                .context(setup::help(None, None))?;
            let c = setup::check(&dir, true);
            report(&dir, &c);
            // SHA-256 of the key files and the edition verdict.
            let fp = ob_core::fingerprint::compute(&dir);
            print!("{}", fp.report());
            // L1: the same plain-words summary as the launcher's check screen.
            println!("summary:");
            for (mark, line) in setup::check_lines(&c, Some(&fp)) {
                let tag = match mark {
                    setup::Mark::Ok => "ok",
                    setup::Mark::Warn => "warning",
                    setup::Mark::Info => "note",
                    setup::Mark::Error => "ERROR",
                };
                println!("  {tag}: {}", ob_core::log_file::scrub(&line));
            }
            // Every movie and menu file the game will look for.
            println!("game files the game looks for:");
            for line in setup::check_details(&c) {
                println!("  {line}");
            }
            return Ok(false);
        }
        _ => {}
    }
    let mut root = ob_assets::qol::setup::find();
    // No terminal prompt on Windows (the attached console belongs to the shell).
    if root.is_none() && !cfg!(windows) && std::io::stdin().is_terminal() {
        print!("{}\nGame folder: ", setup::help(None, None));
        std::io::Write::flush(&mut std::io::stdout())?;
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        let dir = std::path::PathBuf::from(line.trim());
        if !line.trim().is_empty() && setup::check(&dir, false).ok() {
            ob_assets::qol::setup::save_root(&dir)?;
            println!("kept in {}", setup::saved_root_file().display());
        }
        root = Some(dir);
    }
    let Some(root) = root else {
        let gone = setup::saved_root().map(|kept| gone_line(&kept)).unwrap_or_default();
        anyhow::bail!("{gone}{}", setup::help(None, None))
    };
    // The text language: `--language`, else the kept choice (language.txt),
    // else English; one the game folder lacks or the engine cannot show is
    // English. Fixed before any thread reads it.
    let language = setup::choose_language(&root, super::cli::LANGUAGE_ARG.get().map(String::as_str));
    ob_assets::game_assets::set_text_language(&language);
    ob_menus::frontend::format::set_separators(&language);
    log::info!("text language {language}");
    // Sizes on every start; the hashes too when the folder was found
    // rather than given (a first run).
    let given = std::env::var_os("NFSU2_ROOT").is_some();
    let c = setup::check(&root, !given);
    anyhow::ensure!(c.ok(), "{}", setup::help(Some(&root), Some(&c)));
    if !c.different.is_empty() {
        log::warn!(
            "game files differing from the known release (another version or modded): {}",
            c.different.join(", ")
        );
    }
    if !given {
        log::info!("game folder {}", root.display());
        // SAFETY: set before any thread is started.
        unsafe { std::env::set_var("NFSU2_ROOT", &root) };
    }
    Ok(true)
}

/// What is said first when the kept game folder is not there any more (a share not connected, a disk unplugged).
fn gone_line(kept: &std::path::Path) -> String {
    format!(
        "The game folder Overbright was set up with cannot be read:\n  {}\nIf it is on a network share or another disk, connect it and start the game again.\n\n",
        kept.display()
    )
}

/// The line a launcher's setup step says a wrong game folder with
/// (`wrong-input <input> <reason>`, docs/playing/recomplauncher.md).
fn wrong_input(missing: &[String]) -> String {
    const NAMED: usize = 3;
    let mut files = missing.iter().take(NAMED).map(String::as_str).collect::<Vec<_>>().join(", ");
    if missing.len() > NAMED {
        files += &format!(" and {} more", missing.len() - NAMED);
    }
    format!(
        "wrong-input game This folder is missing {files}. Choose the Need for Speed Underground 2 folder that holds GLOBAL, FRONTEND and TRACKS."
    )
}

/// `game --verify-cache [track …]`: the asset cache against a fresh parse
/// of the game's files (every cached track, or those named).
pub(crate) fn verify_cache(names: &[String]) -> Result<()> {
    for line in ob_render::cache::verify(nfsu2::BUILD_ID, &ob_core::game_root(), names)? {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::wrong_input;

    #[test]
    fn a_wrong_folder_is_one_line_naming_a_few_files() {
        let files: Vec<String> = ["a", "b", "c", "d", "e"].map(String::from).into();
        let few = wrong_input(&files[..2]);
        assert!(few.starts_with("wrong-input game This folder is missing a, b. "), "{few}");
        let many = wrong_input(&files);
        assert!(many.contains("a, b, c and 2 more.") && !many.contains('\n'), "{many}");
    }
}
