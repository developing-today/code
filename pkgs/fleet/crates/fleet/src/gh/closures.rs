//! `fleet gh closures` output and session binding.

use super::*;

pub(super) fn closure_binding(
    initialize: impl FnOnce() -> Result<Option<String>, String>,
) -> gh_closure::Binding {
    let resolved_session_id = match initialize() {
        Ok(id) => id,
        Err(error) => {
            eprintln!("fleet gh: {error}; closure record will omit the session id");
            return gh_closure::Binding::from_failed_session_resolution();
        }
    };
    gh_closure::Binding::from_resolved_session_id(resolved_session_id)
}


/// `fleet gh closures [<item>]`: print closure records, one JSON
/// object per line, optionally only those for one item number.
pub(super) fn run_closures(tail: &[String]) -> i32 {
    if tail.len() == 1 && matches!(tail[0].as_str(), "--help" | "-h") {
        println!("{CLOSURES_USAGE}");
        return EXIT_OK;
    }
    if tail.len() > 1 {
        return usage_error(&format!(
            "unexpected argument '{}' for 'fleet gh closures'",
            tail[1]
        ));
    }
    let log = match std::fs::read_to_string(gh_closure::log_path()) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            eprintln!("fleet gh closures: cannot read the closure log: {e}");
            return EXIT_UNRESOLVED;
        }
    };
    let item = tail.first().map(|s| s.trim_start_matches('#'));
    for r in gh_closure::query(&log, item) {
        println!("{r}");
    }
    EXIT_OK
}

