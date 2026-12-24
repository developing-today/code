#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_directory::recovery_view` (Refs #10192).

use id_directory::recovery_flow::Progress;
use id_directory::recovery_relay::RecoveryRelay;
use id_directory::recovery_view::{RelayView, Status};

#[test]
fn status_variants_distinguish_completed_moot_and_open() {
    let open = Status::Open(Progress::Waiting {
        approvals: 0,
        threshold: 2,
        ready_at: 999,
    });
    assert_ne!(Status::Completed, Status::Moot);
    assert_ne!(Status::Completed, open);
    assert_eq!(Status::Moot.clone(), Status::Moot);
}

#[test]
fn relay_view_fails_cleanly_for_unknown_identity() {
    // RecoveryRelay is file-backed now; an empty store opens on a fresh path.
    let dir = tempfile::tempdir().expect("tempdir");
    let relay = RecoveryRelay::open(dir.path().join("relay.jsonl")).unwrap();
    let res = RelayView::new(&relay, "unknown-identity-hex");
    assert!(res.is_err());
}

#[test]
fn status_open_wraps_cancelled_progress() {
    let s = Status::Open(Progress::Cancelled {
        by: "surviving-key".to_owned(),
    });
    assert!(matches!(s, Status::Open(Progress::Cancelled { .. })));
}
