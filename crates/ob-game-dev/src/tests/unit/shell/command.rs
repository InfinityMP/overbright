//! `shell::command`'s unit tests (were `crates/ob-game/src/shell/command.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::shell::command::Command;

fn parse(args: &[&str]) -> Command {
    Command::parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

#[test]
fn the_command_line_parses_in_the_starts_order() {
    assert_eq!(parse(&["--version", "--bogus"]), Command::Version);
    assert_eq!(parse(&["--help"]), Command::Help);
    assert_eq!(parse(&["-h", "--no-boot"]), Command::Help);
    assert_eq!(parse(&["--probe"]), Command::Probe);
    assert_eq!(parse(&["--support-file", "/x"]), Command::SupportFile);
    assert_eq!(parse(&["--list-adapters"]), Command::ListAdapters);
    assert_eq!(parse(&[]), Command::Window { no_boot: false });
    assert_eq!(parse(&["--no-boot"]), Command::Window { no_boot: true });
    assert_eq!(parse(&["--set-root", "x"]), Command::SetRoot(Some("x".into())));
    assert_eq!(parse(&["--check-game"]), Command::CheckGame(None));
    assert_eq!(parse(&["--verify-cache", "a", "b"]), Command::VerifyCache(vec!["a".into(), "b".into()]));
    assert_eq!(parse(&["--crash-test"]), Command::CrashTest);
    // Without the harness's table its flags are unknown (the game's own stub; this test binary has the table, and
    // `tests::command` parses the harness's flags with it).
    let args = ["--shot".to_string(), "main".to_string()];
    assert_eq!(ob_game::dev_hooks::stubs::unknown_flag(&args), Some("--shot"));
}
