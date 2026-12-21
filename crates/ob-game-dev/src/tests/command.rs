//! The command line with the harness's table installed (`ob_game::shell::command`'s own test parses the rest).
use ob_game::shell::command::Command;

fn parse(args: &[&str]) -> Command {
    Command::parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

#[test]
fn the_harness_flags_parse_with_the_table() {
    assert_eq!(parse(&["--bench", "race"]), Command::Bench(Some("race".into()), None));
    assert!(parse(&["--shot", "main", "o.png"]).headless(true));
    assert!(!parse(&["--bench"]).headless(true) && parse(&["--bench"]).headless(false));
    assert!(!parse(&["--no-boot"]).headless(false));
    assert_eq!(parse(&["--version", "--bench"]), Command::Version);
}
