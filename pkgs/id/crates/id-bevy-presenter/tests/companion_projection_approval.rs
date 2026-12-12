//! Deterministic privacy-boundary oracle for the synthetic companion simulator.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

use id_bevy_presenter::CompanionProjection;

const PROGRAM: &str = env!("CARGO_BIN_EXE_id-bevy-presenter");

#[test]
fn companion_projection_approval() {
    let mut projection = CompanionProjection::default();

    // Before consent, the shared screen is read-only and accepts no action.
    assert_eq!(projection.shared_projection(), None);
    assert!(!projection.action());
    assert_eq!(projection.accepted_actions(), 0);

    // The companion approves one fixed public projection, with no private
    // account, voter, or search-history fields in the shared view.
    projection.approve();
    assert_eq!(
        projection.shared_projection(),
        Some("Community garden schedule")
    );
    assert!(projection.action());
    assert_eq!(projection.accepted_actions(), 1);
    let shared = projection.shared_projection().unwrap().to_ascii_lowercase();
    for private_term in ["account", "voter", "identity", "history"] {
        assert!(
            !shared.contains(private_term),
            "the shared projection leaked {private_term}"
        );
    }

    // Disconnect revokes approval immediately and restores read-only state.
    projection.disconnect();
    assert_eq!(projection.shared_projection(), None);
    assert!(!projection.action());
    assert_eq!(projection.accepted_actions(), 1);

    // The documented normal entry point uses the same deterministic oracle.
    let output = Command::new(PROGRAM)
        .args(["companion-script", "XAXD"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let transitions: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(transitions[0]["action_accepted"], false);
    assert_eq!(transitions[0]["shared_projection"], serde_json::Value::Null);
    assert_eq!(
        transitions[1]["shared_projection"],
        "Community garden schedule"
    );
    assert_eq!(transitions[2]["action_accepted"], true);
    assert_eq!(transitions[3]["shared_projection"], serde_json::Value::Null);
}
