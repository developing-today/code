//! Multi-restart `FilePolicyEpochSource` persistence oracle (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::admission::{FilePolicyEpochSource, PolicyEpochSource};

#[test]
fn policy_epoch_survives_multiple_restarts_and_rejects_stale_epochs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("policy-epoch");

    for (step, expected) in [(1u64, 1u64), (2, 2), (5, 5), (42, 42)] {
        let src = FilePolicyEpochSource::new(&path);
        assert_eq!(src.advance_to(step).unwrap(), expected);
        // Reopen fresh handle to simulate process restart.
        let reopened = FilePolicyEpochSource::new(&path);
        assert_eq!(reopened.current_epoch().unwrap(), expected);
        assert!(reopened.advance_to(expected).is_err());
        if expected > 0 {
            assert!(reopened.advance_to(expected - 1).is_err());
        }
    }
}
