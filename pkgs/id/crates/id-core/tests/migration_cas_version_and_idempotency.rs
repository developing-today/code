#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    ApplyOutcome, MigrationError, MigrationId, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn ambiguous_cas_retry_reports_already_applied_while_stale_new_id_fails() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-cas".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op-a",
        100,
        1_000,
    )
    .unwrap();
    let tok_a = rec.lease().unwrap().fencing_token;
    let tid = TransitionId("tx-freeze".into());

    assert_eq!(
        rec.apply(Transition::RequestFreeze, &tid, 0, tok_a, 200)
            .unwrap(),
        ApplyOutcome::Applied
    );
    let snapshot = rec.clone();

    // Retry same transition id + original version -> AlreadyApplied, no mutation.
    assert_eq!(
        rec.apply(Transition::RequestFreeze, &tid, 0, tok_a, 250)
            .unwrap(),
        ApplyOutcome::AlreadyApplied
    );
    assert_eq!(rec, snapshot);

    // Different transition id at stale version 0 -> StaleVersion.
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId("tx-other".into()),
            0,
            tok_a,
            260
        ),
        Err(MigrationError::StaleVersion {
            expected: 0,
            actual: 1,
        })
    );
    assert_eq!(rec, snapshot);
}
