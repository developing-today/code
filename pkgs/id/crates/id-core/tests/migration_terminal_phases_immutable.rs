#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

const ALL_TRANSITIONS: [Transition; 8] = [
    Transition::RequestFreeze,
    Transition::AcknowledgeFreeze,
    Transition::BeginExport,
    Transition::CompleteExport,
    Transition::CompleteSwitch,
    Transition::Abort,
    Transition::EnterMaintenance,
    Transition::ExitMaintenance,
];

#[test]
fn switched_and_aborted_reject_all_further_transitions() {
    let mut aborted = MigrationRecord::begin(
        MigrationId("mig-term-a".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op",
        100,
        10_000,
    )
    .unwrap();
    let tok = aborted.lease().unwrap().fencing_token;
    aborted
        .apply(Transition::Abort, &TransitionId("ab".into()), 0, tok, 200)
        .unwrap();
    let snap = aborted.clone();

    for (i, tr) in ALL_TRANSITIONS.iter().enumerate() {
        let tid = TransitionId(format!("try-a-{i}"));
        assert_eq!(
            aborted.apply(*tr, &tid, aborted.version(), tok, 300),
            Err(MigrationError::IllegalTransition {
                phase: MigrationPhase::Aborted,
                transition: *tr,
            })
        );
    }
    assert_eq!(aborted, snap);
}
