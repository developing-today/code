#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn expired_or_released_lease_cannot_apply_transitions() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-rel")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-a",
        1_000,
        2_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId(String::from("t1")),
            0,
            tok,
            3_000
        ),
        Err(MigrationError::LeaseExpired {
            expires_at_ms: 3_000,
            now_ms: 3_000,
        })
    );

    assert_eq!(
        rec.release_lease(0, tok + 1),
        Err(MigrationError::StaleFencingToken)
    );
    rec.release_lease(0, tok).unwrap();
    assert!(rec.lease().is_none());
    assert_eq!(rec.version(), 1);

    assert_eq!(rec.release_lease(1, tok), Err(MigrationError::NoLiveLease));
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId(String::from("t2")),
            1,
            tok,
            1_500
        ),
        Err(MigrationError::NoLiveLease)
    );
}
