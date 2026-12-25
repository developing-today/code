#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn lease_renewal_and_expired_takeover_increment_fencing_tokens_and_fence_old_holders() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-lease".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op-a",
        1000,
        500,
    )
    .unwrap();
    let tok1 = rec.lease().unwrap().fencing_token;
    assert_eq!(tok1, 1);

    // Rival cannot steal a live lease.
    assert_eq!(
        rec.acquire_lease(0, "op-b", 1200, 500),
        Err(MigrationError::LeaseHeld {
            holder: "op-a".into(),
            expires_at_ms: 1500,
        })
    );

    // Same holder can renew -> gets fencing token 2, version bumps to 1.
    let l2 = rec.acquire_lease(0, "op-a", 1200, 500).unwrap();
    assert_eq!(l2.fencing_token, 2);
    assert_eq!(l2.expires_at_ms, 1700);
    assert_eq!(rec.version(), 1);

    // Old token 1 is now stale.
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId("t1".into()),
            1,
            tok1,
            1300
        ),
        Err(MigrationError::StaleFencingToken)
    );

    // At exact expiry (now_ms == expires_at_ms), rival can take over -> token 3.
    let l3 = rec.acquire_lease(1, "op-b", 1700, 500).unwrap();
    assert_eq!(l3.holder, "op-b");
    assert_eq!(l3.fencing_token, 3);
    assert_eq!(rec.version(), 2);
}
