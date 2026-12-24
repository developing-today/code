#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    ApplyOutcome, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn happy_path_advances_phases_versions_and_epochs_monotonically() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-happy")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-1",
        1_000,
        60_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    let steps = [
        (
            Transition::RequestFreeze,
            "t1",
            MigrationPhase::Freezing,
            1u64,
            false,
        ),
        (
            Transition::AcknowledgeFreeze,
            "t2",
            MigrationPhase::Frozen,
            1u64,
            true,
        ),
        (
            Transition::BeginExport,
            "t3",
            MigrationPhase::Exporting,
            1u64,
            true,
        ),
        (
            Transition::CompleteExport,
            "t4",
            MigrationPhase::Activating,
            1u64,
            true,
        ),
        (
            Transition::CompleteSwitch,
            "t5",
            MigrationPhase::Switched,
            2u64,
            true,
        ),
    ];

    for (idx, (tr, tid, expected_phase, expected_epoch, expected_ack)) in
        steps.into_iter().enumerate()
    {
        let ver = rec.version();
        let out = rec
            .apply(tr, &TransitionId(tid.to_owned()), ver, tok, 2_000)
            .unwrap();
        assert_eq!(out, ApplyOutcome::Applied);
        assert_eq!(rec.phase(), expected_phase);
        assert_eq!(rec.version(), (idx as u64) + 1);
        assert_eq!(rec.routing_epoch(), expected_epoch);
        assert_eq!(rec.freeze_acknowledged(), expected_ack);
    }
    assert!(rec.phase().is_terminal());
}
