#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    ApplyOutcome, MigrationError, MigrationId, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn apply_supports_idempotent_cas_retry_and_rejects_reuse_or_expired_lease() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-cas".to_owned()),
        "acct",
        Jurisdiction("eu".to_owned()),
        Jurisdiction("us".to_owned()),
        "op-a",
        100,
        500, // expires at 600
    )
    .unwrap();

    // Expired lease at now = 600 is rejected without mutating state.
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId("t0".to_owned()),
            0,
            1,
            600
        ),
        Err(MigrationError::LeaseExpired {
            expires_at_ms: 600,
            now_ms: 600,
        })
    );
    assert_eq!(rec.version(), 0);

    // Wrong fencing token is rejected.
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId("t0".to_owned()),
            0,
            99,
            200
        ),
        Err(MigrationError::StaleFencingToken)
    );

    // Valid transition applies cleanly.
    let tid = TransitionId("t-freeze".to_owned());
    assert_eq!(
        rec.apply(Transition::RequestFreeze, &tid, 0, 1, 200),
        Ok(ApplyOutcome::Applied)
    );
    assert_eq!(rec.version(), 1);

    // Exact retry with same transition_id and from_version returns AlreadyApplied
    // even if lease is expired or token differs.
    assert_eq!(
        rec.apply(Transition::RequestFreeze, &tid, 0, 999, 9999),
        Ok(ApplyOutcome::AlreadyApplied)
    );
    assert_eq!(rec.version(), 1);

    // Reusing the same transition_id for a different transition fails with TransitionIdReuse.
    assert_eq!(
        rec.apply(Transition::AcknowledgeFreeze, &tid, 1, 1, 250),
        Err(MigrationError::TransitionIdReuse("t-freeze".to_owned()))
    );
}
