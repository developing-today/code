#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    ApplyOutcome, MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition,
    TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn export_cannot_begin_before_freeze_is_acknowledged() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-gate")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-1",
        1_000,
        10_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    assert_eq!(
        rec.apply(
            Transition::BeginExport,
            &TransitionId(String::from("e0")),
            0,
            tok,
            1_100
        ),
        Err(MigrationError::IllegalTransition {
            phase: MigrationPhase::Pending,
            transition: Transition::BeginExport,
        })
    );
    assert_eq!(rec.version(), 0);

    rec.apply(
        Transition::RequestFreeze,
        &TransitionId(String::from("f1")),
        0,
        tok,
        1_200,
    )
    .unwrap();
    assert_eq!(
        rec.apply(
            Transition::BeginExport,
            &TransitionId(String::from("e1")),
            1,
            tok,
            1_300
        ),
        Err(MigrationError::IllegalTransition {
            phase: MigrationPhase::Freezing,
            transition: Transition::BeginExport,
        })
    );
    assert!(!rec.freeze_acknowledged());

    rec.apply(
        Transition::AcknowledgeFreeze,
        &TransitionId(String::from("f2")),
        1,
        tok,
        1_400,
    )
    .unwrap();
    assert!(rec.freeze_acknowledged());
    assert_eq!(
        rec.apply(
            Transition::BeginExport,
            &TransitionId(String::from("e2")),
            2,
            tok,
            1_500
        ),
        Ok(ApplyOutcome::Applied)
    );
    assert_eq!(rec.phase(), MigrationPhase::Exporting);
}
