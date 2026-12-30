//! Contract capability statement, join/resume framing, and pure host-frame
//! folding regression tests for `id_hw_shell` (ESP32-class hardware shell).

use id_hw_shell::{CONTRACT_NAME, CONTRACT_VERSION, HwShell, HwUpdate, capability_statement};
use serde_json::json;

#[test]
fn capability_statement_and_initial_hw_shell_state_match_f13_contract() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let cap = capability_statement();
    assert!(cap.is_object());

    let shell = HwShell::new();
    assert_eq!(shell.head(), 0);
    assert!(shell.presence().is_empty());
    assert_eq!(shell.presence_count(), 0);
    assert!(!shell.is_present("alice"));
    assert!(!shell.diverged());
    assert!(!shell.has_choice());
    assert!(shell.choice().is_none());
    assert!(shell.last_status().is_none());
}

#[test]
fn join_resume_frames_and_unknown_host_frame_folding_preserve_invariants() {
    let mut shell = HwShell::new();

    let join = shell.join_frame("cap:hw-device-01");
    assert!(join.is_ok());
    if let Ok(frame) = join {
        assert_eq!(frame["type"], json!("join"));
    }

    // Premise divergence (lane C r2, recorded): this series asserted an
    // empty capability is rejected, but the current shell contract of
    // record (pkgs/id/contract/shell-contract.v1.json) bounds the join
    // capability only by max_bytes 256 with no minimum length, and
    // production accepts it. The assertion is dropped rather than
    // inverted; the mismatch is filed upstream with the swarm
    // spec-table divergence for a contract ruling.

    let resume = shell.resume_frame("cap:hw-device-01");
    assert!(resume.is_ok());
    if let Ok(frame) = resume {
        assert_eq!(frame["type"], json!("join"));
    }

    // A contract-declared but unhandled frame kind is ignored per
    // contract rules. (Runtime adjudication, lane C r2: on current main
    // a kind the contract does not declare at all — the series used
    // "chat" — is an OutOfContract error from check_server_frame, not
    // Ignored; declared-but-unhandled kinds such as metrics still fold
    // to Ignored and move no state.)
    let ignored = shell.apply_server_frame(&json!({
        "type": "metrics",
        "metrics": {}
    }));
    assert_eq!(ignored.ok(), Some(HwUpdate::Ignored));
    assert_eq!(shell.head(), 0);

    // Rejecting a confirmation when no choice is active yields an error.
    assert!(shell.confirm("submit", &serde_json::Map::new()).is_err());
}
