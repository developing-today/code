//! `atlas-sweep nudge`, `nudges` and `report --hooked` (#18767).
//!
//! Oracle: the spool on disk and the library's own readers. A nudge
//! written twice is one spool file; `report --hooked` adds the
//! hook-silent list without changing the plain report's shape.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value as Json;

/// Resolves the `atlas-sweep` binary under test: a runtime `CARGO_BIN_EXE_atlas-sweep`
/// (set when the test package has been relocated) wins over the
/// compile-time path Cargo baked in at build time.
fn atlas_sweep_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_atlas-sweep")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_atlas-sweep")))
}


fn sweep(state: &PathBuf, args: &[&str]) -> Output {
    Command::new(atlas_sweep_bin())
        .arg("--state-dir")
        .arg(state)
        .args(args)
        .output()
        .expect("run atlas-sweep")
}

fn json(out: &Output) -> Json {
    assert!(
        out.status.success(),
        "exit {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout JSON")
}

#[test]
fn nudge_spools_once_and_report_lists_hook_silent_legs() {
    let state = std::env::temp_dir().join(format!("atlas-sweep-nudge-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&state);
    std::fs::create_dir_all(&state).expect("state dir");

    let nudge = [
        "nudge",
        "--class",
        "session-logs",
        "--host",
        "amd",
        "--stream",
        "opencode",
        "--hint",
        "ses_1",
        "--at",
        "1000",
    ];
    for _ in 0..2 {
        let out = sweep(&state, &nudge);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "nudged session-logs@amd"
        );
    }
    let pending = json(&sweep(&state, &["nudges"]));
    assert_eq!(pending["nudges"].as_array().expect("nudges").len(), 1);
    assert_eq!(pending["nudges"][0]["hint"], "ses_1");
    assert_eq!(pending["malformed"], 0);

    // The plain report keeps its array shape; --hooked wraps it.
    assert!(json(&sweep(&state, &["report"])).is_array());
    let hooked = json(&sweep(
        &state,
        &["report", "--hooked", "session-logs@amd:900"],
    ));
    assert!(hooked["rows"].is_array());
    assert_eq!(hooked["hook_silent"], serde_json::json!([]));

    // Usage errors exit 2; a nudge that would carry content exits 1.
    assert_eq!(
        sweep(&state, &["report", "--hooked", "session-logs@amd"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        sweep(
            &state,
            &["nudge", "--class", "session-logs", "--host", "amd"]
        )
        .status
        .code(),
        Some(2)
    );
    let mut multiline = nudge;
    multiline[8] = "line one\nline two";
    assert_eq!(sweep(&state, &multiline).status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&state);
}
