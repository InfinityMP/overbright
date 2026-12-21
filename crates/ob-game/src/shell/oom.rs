//! An allocation that failed (the game ran out of memory): before the
//! standard library ends the process with "memory allocation of … bytes
//! failed", one line on the error output (which the launcher keeps as the
//! game's last lines) with the process's and the machine's memory and the
//! screen the game was on, the same with the last events in the log file,
//! and a crash report while Crash Reports is on. Runs once, on the failing
//! thread, with the allocator's reserve freed for its own text
//! (`crate::allocator::on_allocation_failure`); every lock it takes is a
//! try-lock or the log's channel, so a thread that failed while holding one
//! does not wait on itself.
use ob_core::diag::events;

/// The hook `startup` installs.
pub(crate) fn allocation_failed(size: usize) {
    let line = summary(
        size,
        crate::allocator::process_memory(),
        crate::allocator::machine_memory_mb(),
        events::last(events::Kind::Screen),
        events::last(events::Kind::Load),
    );
    eprintln!("{line}");
    events::record(events::Kind::Error, line.clone());
    let events = ob_core::log_file::scrub(&events::text());
    ob_core::log_file::send(format!("[ERROR memory] {line}"));
    ob_core::log_file::send(format!("[WARN events] the last events (out of memory):\n{events}"));
    ob_core::log_file::flush(std::time::Duration::from_millis(500));
    if ob_settings::qol::crash_reports() {
        match ob_settings::qol::crash::write_text_report("what happened", &format!("{line}\n\nlast events:\n{events}"))
        {
            Ok(p) => eprintln!("crash report written to {}", p.display()),
            Err(e) => eprintln!("crash report not written: {e}"),
        }
    }
}

/// The one line: what failed, the process's and the machine's memory, the
/// screen and the load last recorded.
fn summary(
    size: usize,
    process: Option<crate::allocator::ProcessMemory>,
    machine_mb: (u64, u64),
    screen: Option<String>,
    load: Option<String>,
) -> String {
    let process = process.map_or_else(|| "unknown".to_string(), |m| m.describe());
    let machine = match machine_mb {
        (0, _) => "unknown".to_string(),
        (total, available) => format!("{total} MB, {available} MB available"),
    };
    format!(
        "out of memory: an allocation of {size} bytes failed; the game: {process}; the machine: {machine}; screen: {}; last load: {}",
        screen.as_deref().unwrap_or("none yet"),
        load.as_deref().unwrap_or("none yet")
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_line_names_the_memory_and_the_screen() {
        let m =
            crate::allocator::ProcessMemory { resident: 3000 << 20, peak_resident: 3500 << 20, private: 2900 << 20 };
        let line = super::summary(4194304, Some(m), (16_000, 120), Some("menu Parts".into()), None);
        assert_eq!(
            line,
            "out of memory: an allocation of 4194304 bytes failed; the game: resident 3000 MB (peak 3500 MB), \
             private 2900 MB; the machine: 16000 MB, 120 MB available; screen: menu Parts; last load: none yet"
        );
        assert!(super::summary(1, None, (0, 0), None, None).contains("the game: unknown; the machine: unknown"));
    }
}
