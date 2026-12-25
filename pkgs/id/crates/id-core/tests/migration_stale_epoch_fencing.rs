#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationId, MigrationRecord, Transition, TransitionId, WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn stale_or_mismatched_epoch_is_denied_before_phase_checks() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-ep".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op",
        100,
        10_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    // Future epoch denied in Pending.
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::StaleEpoch {
            presented: 1,
            current: 0,
        })
    );

    // After RequestFreeze, epoch bumps to 1; pre-freeze epoch 0 gets StaleEpoch.
    rec.apply(
        Transition::RequestFreeze,
        &TransitionId("t1".into()),
        0,
        tok,
        200,
    )
    .unwrap();
    assert_eq!(
        rec.admit_write(WriteSide::Source, 0),
        WriteDecision::Denied(WriteDeny::StaleEpoch {
            presented: 0,
            current: 1,
        })
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 0),
        WriteDecision::Denied(WriteDeny::StaleEpoch {
            presented: 0,
            current: 1,
        })
    );
}
