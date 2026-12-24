#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn lease_excludes_rivals_while_live_and_fences_stale_tokens_on_takeover() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-lease")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-a",
        1_000,
        5_000,
    )
    .unwrap();
    let tok1 = rec.lease().unwrap().fencing_token;
    assert_eq!(tok1, 1);

    // Rival blocked before expiry (6_000)
    assert_eq!(
        rec.acquire_lease(0, "op-b", 5_999, 5_000),
        Err(MigrationError::LeaseHeld {
            holder: String::from("op-a"),
            expires_at_ms: 6_000,
        })
    );

    // Same holder renews -> token 2, version 1
    let renewed = rec.acquire_lease(0, "op-a", 4_000, 5_000).unwrap();
    assert_eq!(renewed.fencing_token, 2);
    assert_eq!(renewed.expires_at_ms, 9_000);
    assert_eq!(rec.version(), 1);

    // Old token 1 is now fenced
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId(String::from("f1")),
            1,
            tok1,
            4_100
        ),
        Err(MigrationError::StaleFencingToken)
    );

    // Rival takes over at expiry (9_000) -> token 3, version 2
    let taken = rec.acquire_lease(1, "op-b", 9_000, 5_000).unwrap();
    assert_eq!(taken.holder, "op-b");
    assert_eq!(taken.fencing_token, 3);
    assert_eq!(rec.version(), 2);

    // Token 2 is now fenced
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId(String::from("f2")),
            2,
            2,
            9_100
        ),
        Err(MigrationError::StaleFencingToken)
    );
}
