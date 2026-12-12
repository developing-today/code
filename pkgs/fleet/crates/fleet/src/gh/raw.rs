//! Raw mode for delegating commands directly to the real `gh` binary.

use super::*;

/// Raw-mode split: returns the arguments to hand the real `gh`
/// when raw mode is requested — a leading `--raw` (stripped) or
/// FLEET_GH_RAW=1 (args unchanged) — and None when the call goes
/// through the rotation. Only a LEADING `--raw` is ours: later
/// positions belong to `gh` (its own `--raw-field` family lives
/// further along the command line, never first).
pub(super) fn raw_args(args: &[String], raw_env: bool) -> Option<Vec<String>> {
    if args.first().is_some_and(|a| a == "--raw") {
        return Some(args[1..].to_vec());
    }
    if raw_env {
        return Some(args.to_vec());
    }
    None
}

/// Raw mode: exec the real `gh` with the caller's ambient
/// environment untouched — no token resolved, none injected, no
/// failover. Stdio is inherited (not captured) so interactive
/// `gh` behaves exactly as it does unwrapped; the exit code is
/// the child's own. The one deliberate exception to "untouched"
/// is the shim recursion guard (SHIM_GUARD_ENV): without it a
/// PATH `gh` that is the gh-fleet shim re-enters fleet instead
/// of reaching the pristine gh raw mode promises (#14650).
pub(super) fn run_raw(gh_bin: &str, args: &[String]) -> i32 {
    match Command::new(gh_bin)
        .args(args)
        .env(SHIM_GUARD_ENV, "1")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("fleet gh --raw: {}", spawn_failure_message(gh_bin, &e));
            EXIT_UNRESOLVED
        }
    }
}
