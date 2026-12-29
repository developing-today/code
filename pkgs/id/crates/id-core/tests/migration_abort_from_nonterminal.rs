#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId, WriteDecision,
    WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn abort_from_maintenance_reaches_aborted_and_restores_source_writes() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-ab".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op",
        100,
        10_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    rec.apply(
        Transition::RequestFreeze,
        &TransitionId("t1".into()),
        0,
        tok,
        200,
    )
    .unwrap();
    rec.apply(
        Transition::EnterMaintenance,
        &TransitionId("t2".into()),
        1,
        tok,
        300,
    )
    .unwrap();
    rec.apply(Transition::Abort, &TransitionId("t3".into()), 2, tok, 400)
        .unwrap();

    assert_eq!(rec.phase(), MigrationPhase::Aborted);
    assert!(rec.phase().is_terminal());
    assert_eq!(rec.serving_side(), Some(WriteSide::Source));
    assert!(
        rec.admit_write(WriteSide::Source, rec.routing_epoch())
            .is_allowed()
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, rec.routing_epoch()),
        WriteDecision::Denied(WriteDeny::NotServing)
    );
}
