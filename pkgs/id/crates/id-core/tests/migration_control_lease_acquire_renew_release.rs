#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{MigrationError, MigrationId, MigrationRecord};
use id_core::residency::Jurisdiction;

#[test]
fn lease_lifecycle_enforces_exclusivity_expiry_takeover_and_monotonic_tokens() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-lease".to_owned()),
        "acct",
        Jurisdiction("eu".to_owned()),
        Jurisdiction("us".to_owned()),
        "op-a",
        100,
        500, // expires at 600
    )
    .unwrap();

    let first = rec.lease().unwrap().clone();
    assert!(first.is_live(599));
    assert!(!first.is_live(600));

    // Another holder cannot steal a live lease.
    assert_eq!(
        rec.acquire_lease(0, "op-b", 200, 500),
        Err(MigrationError::LeaseHeld {
            holder: "op-a".to_owned(),
            expires_at_ms: 600,
        })
    );

    // Same holder renewing gets a fresh strictly higher fencing token.
    let renewed = rec.acquire_lease(0, "op-a", 300, 500).unwrap();
    assert_eq!(renewed.fencing_token, 2);
    assert_eq!(renewed.expires_at_ms, 800);
    assert_eq!(rec.version(), 1);

    // Stale version rejected.
    assert_eq!(
        rec.acquire_lease(0, "op-a", 350, 500),
        Err(MigrationError::StaleVersion {
            expected: 0,
            actual: 1
        })
    );

    // After expiry (now = 800), op-b can take over with token 3.
    let taken = rec.acquire_lease(1, "op-b", 800, 400).unwrap();
    assert_eq!(taken.holder, "op-b");
    assert_eq!(taken.fencing_token, 3);
    assert_eq!(rec.version(), 2);

    // Release with stale token fails; release with current token succeeds.
    assert_eq!(
        rec.release_lease(2, 2),
        Err(MigrationError::StaleFencingToken)
    );
    rec.release_lease(2, 3).unwrap();
    assert!(rec.lease().is_none());
    assert_eq!(rec.version(), 3);

    // Releasing when no lease exists fails with NoLiveLease.
    assert_eq!(rec.release_lease(3, 3), Err(MigrationError::NoLiveLease));
}
