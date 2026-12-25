//! Deterministic privacy-boundary oracle for the synthetic companion simulator.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;
use std::time::Duration;

use id_bevy_presenter::CompanionProjection;

const PROGRAM: &str = env!("CARGO_BIN_EXE_id-bevy-presenter");

#[test]
fn companion_projection_approval_expires_at_local_deadline() {
    let mut projection = CompanionProjection::default();

    let start = Duration::from_secs(100);
    let deadline = start + CompanionProjection::APPROVAL_TTL;

    // Before consent, and before the approval instant, actions are denied.
    assert_eq!(projection.shared_projection_at(start), None);
    assert!(!projection.action_at(start));
    projection.approve_at(start);
    assert_eq!(projection.approval_deadline(), Some(deadline));
    assert_eq!(
        projection.shared_projection_at(start - Duration::from_secs(1)),
        None
    );
    assert!(!projection.action_at(start - Duration::from_secs(1)));
    assert_eq!(projection.accepted_actions(), 0);

    // The companion approves one fixed public projection. The same synthetic
    // action is accepted strictly inside the active window.
    let active = start + Duration::from_secs(1);
    assert_eq!(
        projection.shared_projection_at(active),
        Some("Community garden schedule")
    );
    assert!(projection.action_at(active));
    assert_eq!(projection.accepted_actions(), 1);
    let shared = projection
        .shared_projection_at(active)
        .unwrap()
        .to_ascii_lowercase();
    for private_term in ["account", "voter", "identity", "history"] {
        assert!(
            !shared.contains(private_term),
            "the shared projection leaked {private_term}"
        );
    }

    // At and after the deadline, the fixed projection remains visible but
    // becomes read-only. The oracle is the approval interval [start, deadline).
    for now in [deadline, deadline + Duration::from_nanos(1)] {
        assert_eq!(
            projection.shared_projection_at(now),
            Some("Community garden schedule")
        );
        assert!(!projection.action_at(now));
    }
    assert_eq!(projection.accepted_actions(), 1);

    // Disconnect revokes approval immediately.
    projection.disconnect();
    assert_eq!(projection.shared_projection_at(active), None);
    assert!(!projection.action_at(active));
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
