#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn reusing_transition_id_for_different_transition_or_version_is_rejected() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-reuse".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op",
        100,
        10_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;
    let tid = TransitionId("same-id".into());

    rec.apply(Transition::RequestFreeze, &tid, 0, tok, 200)
        .unwrap();
    let snapshot = rec.clone();

    assert_eq!(
        rec.apply(Transition::AcknowledgeFreeze, &tid, 1, tok, 300),
        Err(MigrationError::TransitionIdReuse("same-id".into()))
    );
    assert_eq!(
        rec.apply(Transition::RequestFreeze, &tid, 1, tok, 300),
        Err(MigrationError::TransitionIdReuse("same-id".into()))
    );
    assert_eq!(rec, snapshot);
}
