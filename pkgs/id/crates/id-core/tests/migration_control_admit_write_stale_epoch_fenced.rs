#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationId, MigrationRecord, Transition, TransitionId, WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn admit_write_fences_any_non_current_routing_epoch() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-epoch")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-1",
        1_000,
        10_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    assert!(rec.admit_write(WriteSide::Source, 0).is_allowed());
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::StaleEpoch {
            presented: 1,
            current: 0,
        })
    );

    rec.apply(
        Transition::RequestFreeze,
        &TransitionId(String::from("f1")),
        0,
        tok,
        1_100,
    )
    .unwrap();
    for side in [WriteSide::Source, WriteSide::Target] {
        assert_eq!(
            rec.admit_write(side, 0),
            WriteDecision::Denied(WriteDeny::StaleEpoch {
                presented: 0,
                current: 1,
            })
        );
    }
}
