#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::migration_control::{
    ApplyOutcome, MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition,
    TransitionId, WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn full_migration_lifecycle_idempotency_and_reverse() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-79".to_owned()),
        "acct-1",
        Jurisdiction("us".to_owned()),
        Jurisdiction("eu".to_owned()),
        "worker-1",
        1_000,
        10_000,
    )
    .unwrap();
    assert_eq!(rec.phase(), MigrationPhase::Pending);
    assert_eq!(rec.serving_side(), Some(WriteSide::Source));
    assert!(
        rec.admit_write(WriteSide::Source, rec.routing_epoch())
            .is_allowed()
    );

    let steps = [
        ("t1", Transition::RequestFreeze, MigrationPhase::Freezing),
        ("t2", Transition::AcknowledgeFreeze, MigrationPhase::Frozen),
        ("t3", Transition::BeginExport, MigrationPhase::Exporting),
        ("t4", Transition::CompleteExport, MigrationPhase::Activating),
        ("t5", Transition::CompleteSwitch, MigrationPhase::Switched),
    ];

    let token = 1;
    for (tid, tr, expected_phase) in steps {
        let ver = rec.version();
        let outcome = rec
            .apply(tr, &TransitionId(tid.to_owned()), ver, token, 2_000)
            .unwrap();
        assert_eq!(outcome, ApplyOutcome::Applied);
        assert_eq!(rec.phase(), expected_phase);

        // Replaying the same transition id is idempotent: the replay
        // presents the original request (same id, transition and
        // from-version), per the current `apply` contract.
        let replay = rec
            .apply(tr, &TransitionId(tid.to_owned()), ver, token, 2_000)
            .unwrap();
        assert_eq!(replay, ApplyOutcome::AlreadyApplied);
    }

    assert!(rec.phase().is_terminal());
    assert!(rec.freeze_acknowledged());
    assert_eq!(rec.serving_side(), Some(WriteSide::Target));
    assert_eq!(
        rec.admit_write(WriteSide::Source, rec.routing_epoch()),
        WriteDecision::Denied(WriteDeny::NoLongerServing)
    );

    let rev = rec
        .reverse_of(
            MigrationId("mig-79-rev".to_owned()),
            "worker-2",
            5_000,
            10_000,
        )
        .unwrap();
    assert_eq!(rev.phase(), MigrationPhase::Pending);
}

#[test]
fn begin_rejects_same_jurisdiction_and_zero_lease_ttl() {
    assert!(matches!(
        MigrationRecord::begin(
            MigrationId("m1".to_owned()),
            "acct-1",
            Jurisdiction("us".to_owned()),
            Jurisdiction("us".to_owned()),
            "w1",
            100,
            1000,
        ),
        Err(MigrationError::SameJurisdiction(_))
    ));
    assert!(matches!(
        MigrationRecord::begin(
            MigrationId("m2".to_owned()),
            "acct-1",
            Jurisdiction("us".to_owned()),
            Jurisdiction("eu".to_owned()),
            "w1",
            100,
            0,
        ),
        Err(MigrationError::ZeroLeaseTtl)
    ));
}
