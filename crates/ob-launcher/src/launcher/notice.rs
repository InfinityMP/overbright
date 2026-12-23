//! A message for a player who sees no terminal: the launcher started from a
//! desktop icon ends before its window opens (another one runs, or it
//! stopped). Windows shows a message box (`ob_core::console`); on Linux one of
//! the desktop's own programs does, when one is there.

/// The message printed, and shown when nobody sees the terminal. `error`:
/// the launcher stopped; else a plain note.
pub fn show(msg: &str, error: bool) {
    if error {
        ob_core::console::fatal(msg);
    } else {
        eprintln!("{msg}");
        ob_core::console::info_if_unseen(msg);
    }
    #[cfg(target_os = "linux")]
    if !linux::stderr_seen() && linux::has_display() {
        linux::dialog(msg, error);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::process::{Command, Stdio};

    /// Whether someone reads stderr: a terminal, a pipe or a file. A desktop
    /// gives a program /dev/null, the system journal's socket or its session
    /// log.
    pub fn stderr_seen() -> bool {
        use std::io::IsTerminal;
        use std::os::unix::fs::FileTypeExt;
        if std::io::stderr().is_terminal() {
            return true;
        }
        let fd = "/proc/self/fd/2";
        let Ok(t) = std::fs::metadata(fd).map(|m| m.file_type()) else { return false };
        let session_log = std::fs::read_link(fd)
            .is_ok_and(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".xsession-errors")));
        t.is_fifo() || (t.is_file() && !session_log)
    }

    pub fn has_display() -> bool {
        ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|x| !x.is_empty()))
    }

    /// The desktop's message programs in the order tried, with their arguments.
    pub fn programs(msg: &str, error: bool) -> [(&'static str, Vec<String>); 4] {
        let s = String::from;
        let zenity = if error { "--error" } else { "--info" };
        let kdialog = if error { "--error" } else { "--msgbox" };
        [
            ("zenity", vec![s(zenity), s("--no-markup"), s("--title=Overbright"), format!("--text={msg}")]),
            ("kdialog", vec![s("--title"), s("Overbright"), s(kdialog), s(msg)]),
            ("xmessage", vec![s("-center"), s(msg)]),
            ("notify-send", vec![s("Overbright"), s(msg)]),
        ]
    }

    /// Shows the message with the first program that works, and waits until it
    /// is closed.
    pub fn dialog(msg: &str, error: bool) {
        for (program, args) in programs(msg, error) {
            let run = Command::new(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            // (zenity and xmessage end with 1 when their window is closed instead of answered.)
            if run.is_ok_and(|s| matches!(s.code(), Some(0 | 1))) {
                return;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn the_message_is_given_as_it_is() {
            for error in [false, true] {
                for (program, args) in super::programs("It runs. <b>", error) {
                    assert!(args.iter().any(|a| a.contains("It runs. <b>")), "{program}: {args:?}");
                }
            }
        }
    }
}
