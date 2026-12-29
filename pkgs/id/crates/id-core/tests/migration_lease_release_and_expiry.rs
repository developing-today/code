#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn expired_and_released_leases_cannot_drive_transitions() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-rel".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op",
        100,
        200,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    // Lease expires at 300; at now_ms == 300 it is expired.
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId("t1".into()),
            0,
            tok,
            300
        ),
        Err(MigrationError::LeaseExpired {
            expires_at_ms: 300,
            now_ms: 300,
        })
    );

    // Wrong token cannot release.
    assert_eq!(
        rec.release_lease(0, tok + 99),
        Err(MigrationError::StaleFencingToken)
    );

    // Releasing an expired lease succeeds with matching version and token.
    rec.release_lease(0, tok).unwrap();
    assert!(rec.lease().is_none());
    assert_eq!(rec.version(), 1);

    // Without a lease, apply and release both return NoLiveLease.
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId("t2".into()),
            1,
            tok,
            350
        ),
        Err(MigrationError::NoLiveLease)
    );
    assert_eq!(rec.release_lease(1, tok), Err(MigrationError::NoLiveLease));
}
