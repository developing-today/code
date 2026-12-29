#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    ApplyOutcome, MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition,
    TransitionId, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn happy_path_advances_phases_versions_and_routing_epochs() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-happy".to_owned()),
        "acct-1",
        Jurisdiction("eu".to_owned()),
        Jurisdiction("us".to_owned()),
        "op",
        100,
        10_000,
    )
    .unwrap();

    // Cannot BeginExport before AcknowledgeFreeze.
    assert_eq!(
        rec.apply(
            Transition::BeginExport,
            &TransitionId("bad".to_owned()),
            0,
            1,
            110
        ),
        Err(MigrationError::IllegalTransition {
            phase: MigrationPhase::Pending,
            transition: Transition::BeginExport,
        })
    );

    let steps = [
        (
            Transition::RequestFreeze,
            MigrationPhase::Freezing,
            1,
            1,
            false,
            None,
        ),
        (
            Transition::AcknowledgeFreeze,
            MigrationPhase::Frozen,
            2,
            1,
            true,
            None,
        ),
        (
            Transition::BeginExport,
            MigrationPhase::Exporting,
            3,
            1,
            true,
            None,
        ),
        (
            Transition::CompleteExport,
            MigrationPhase::Activating,
            4,
            1,
            true,
            None,
        ),
        (
            Transition::CompleteSwitch,
            MigrationPhase::Switched,
            5,
            2,
            true,
            Some(WriteSide::Target),
        ),
    ];

    for (i, (tr, expected_phase, expected_ver, expected_epoch, expected_ack, expected_side)) in
        steps.into_iter().enumerate()
    {
        let ver = rec.version();
        let tid = TransitionId(format!("t-{i}"));
        let outcome = rec.apply(tr, &tid, ver, 1, 200 + (i as u64) * 10).unwrap();
        assert_eq!(outcome, ApplyOutcome::Applied);
        assert_eq!(rec.phase(), expected_phase);
        assert_eq!(rec.version(), expected_ver);
        assert_eq!(rec.routing_epoch(), expected_epoch);
        assert_eq!(rec.freeze_acknowledged(), expected_ack);
        assert_eq!(rec.serving_side(), expected_side);
    }

    assert!(rec.phase().is_terminal());
}
