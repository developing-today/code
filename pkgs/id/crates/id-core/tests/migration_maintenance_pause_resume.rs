#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId, WriteDecision,
    WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn maintenance_pauses_writes_on_both_sides_and_resumes_prior_phase() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-maint".into()),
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
        Transition::AcknowledgeFreeze,
        &TransitionId("t2".into()),
        1,
        tok,
        300,
    )
    .unwrap();
    assert_eq!(rec.phase(), MigrationPhase::Frozen);

    rec.apply(
        Transition::EnterMaintenance,
        &TransitionId("t3".into()),
        2,
        tok,
        400,
    )
    .unwrap();
    assert_eq!(rec.phase(), MigrationPhase::Maintenance);
    assert_eq!(rec.serving_side(), None);
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::Maintenance)
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 1),
        WriteDecision::Denied(WriteDeny::Maintenance)
    );

    rec.apply(
        Transition::ExitMaintenance,
        &TransitionId("t4".into()),
        3,
        tok,
        500,
    )
    .unwrap();
    assert_eq!(rec.phase(), MigrationPhase::Frozen);
}
