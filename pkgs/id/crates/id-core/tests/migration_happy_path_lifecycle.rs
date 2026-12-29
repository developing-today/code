#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    ApplyOutcome, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn happy_path_advances_phases_versions_and_routing_epochs() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-happy".into()),
        "acct-1",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op-1",
        1000,
        10_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    let steps = [
        (
            Transition::RequestFreeze,
            "t1",
            MigrationPhase::Freezing,
            1,
            1,
            false,
        ),
        (
            Transition::AcknowledgeFreeze,
            "t2",
            MigrationPhase::Frozen,
            2,
            1,
            true,
        ),
        (
            Transition::BeginExport,
            "t3",
            MigrationPhase::Exporting,
            3,
            1,
            true,
        ),
        (
            Transition::CompleteExport,
            "t4",
            MigrationPhase::Activating,
            4,
            1,
            true,
        ),
        (
            Transition::CompleteSwitch,
            "t5",
            MigrationPhase::Switched,
            5,
            2,
            true,
        ),
    ];

    for (tr, tid, exp_phase, exp_ver, exp_epoch, exp_ack) in steps {
        let ver = rec.version();
        let out = rec
            .apply(tr, &TransitionId(tid.into()), ver, tok, 1500)
            .unwrap();
        assert_eq!(out, ApplyOutcome::Applied);
        assert_eq!(rec.phase(), exp_phase);
        assert_eq!(rec.version(), exp_ver);
        assert_eq!(rec.routing_epoch(), exp_epoch);
        assert_eq!(rec.freeze_acknowledged(), exp_ack);
    }
    assert!(rec.phase().is_terminal());
}
