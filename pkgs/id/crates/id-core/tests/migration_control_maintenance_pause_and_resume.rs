#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
    WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn maintenance_blocks_writes_and_restores_exact_prior_phase() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-maint")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-a",
        1_000,
        60_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    // ExitMaintenance outside Maintenance is illegal
    assert_eq!(
        rec.apply(
            Transition::ExitMaintenance,
            &TransitionId(String::from("x0")),
            0,
            tok,
            1_100
        ),
        Err(MigrationError::IllegalTransition {
            phase: MigrationPhase::Pending,
            transition: Transition::ExitMaintenance,
        })
    );

    rec.apply(
        Transition::RequestFreeze,
        &TransitionId(String::from("f1")),
        0,
        tok,
        1_200,
    )
    .unwrap();
    rec.apply(
        Transition::AcknowledgeFreeze,
        &TransitionId(String::from("f2")),
        1,
        tok,
        1_300,
    )
    .unwrap();
    rec.apply(
        Transition::EnterMaintenance,
        &TransitionId(String::from("m1")),
        2,
        tok,
        1_400,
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
        &TransitionId(String::from("m2")),
        3,
        tok,
        1_500,
    )
    .unwrap();
    assert_eq!(rec.phase(), MigrationPhase::Frozen);
}
