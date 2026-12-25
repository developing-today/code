#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
    WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn maintenance_resumes_prior_phase_and_abort_is_terminal_before_switch() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-maint".to_owned()),
        "acct",
        Jurisdiction("eu".to_owned()),
        Jurisdiction("us".to_owned()),
        "op",
        0,
        10_000,
    )
    .unwrap();

    rec.apply(
        Transition::RequestFreeze,
        &TransitionId("t0".to_owned()),
        0,
        1,
        10,
    )
    .unwrap();
    rec.apply(
        Transition::EnterMaintenance,
        &TransitionId("t1".to_owned()),
        1,
        1,
        20,
    )
    .unwrap();
    assert_eq!(rec.phase(), MigrationPhase::Maintenance);
    assert_eq!(rec.serving_side(), None);

    // Exiting maintenance restores Freezing.
    rec.apply(
        Transition::ExitMaintenance,
        &TransitionId("t2".to_owned()),
        2,
        1,
        30,
    )
    .unwrap();
    assert_eq!(rec.phase(), MigrationPhase::Freezing);

    // Aborting before switch transitions to Aborted and restores Source serving.
    rec.apply(Transition::Abort, &TransitionId("t3".to_owned()), 3, 1, 40)
        .unwrap();
    assert_eq!(rec.phase(), MigrationPhase::Aborted);
    assert!(rec.phase().is_terminal());
    assert_eq!(rec.serving_side(), Some(WriteSide::Source));
    assert!(
        rec.admit_write(WriteSide::Source, rec.routing_epoch())
            .is_allowed()
    );

    // Further transitions after Aborted are refused.
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId("t4".to_owned()),
            4,
            1,
            50
        ),
        Err(MigrationError::IllegalTransition {
            phase: MigrationPhase::Aborted,
            transition: Transition::RequestFreeze,
        })
    );
}
