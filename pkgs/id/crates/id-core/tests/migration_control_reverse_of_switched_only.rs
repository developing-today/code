#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn reverse_of_requires_switched_and_swaps_source_and_target() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-fwd")),
        "acct-7",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("jp")),
        "op-a",
        1_000,
        60_000,
    )
    .unwrap();

    assert_eq!(
        rec.reverse_of(MigrationId(String::from("mig-rev")), "op-b", 2_000, 10_000),
        Err(MigrationError::NotSwitched)
    );

    let tok = rec.lease().unwrap().fencing_token;
    for (idx, tr) in [
        Transition::RequestFreeze,
        Transition::AcknowledgeFreeze,
        Transition::BeginExport,
        Transition::CompleteExport,
        Transition::CompleteSwitch,
    ]
    .into_iter()
    .enumerate()
    {
        rec.apply(tr, &TransitionId(format!("s{idx}")), idx as u64, tok, 2_000)
            .unwrap();
    }

    let rev = rec
        .reverse_of(MigrationId(String::from("mig-rev")), "op-b", 5_000, 10_000)
        .unwrap();
    assert_eq!(rev.id(), &MigrationId(String::from("mig-rev")));
    assert_eq!(rev.account(), "acct-7");
    assert_eq!(rev.source(), &Jurisdiction(String::from("jp")));
    assert_eq!(rev.target(), &Jurisdiction(String::from("eu")));
    assert_eq!(rev.phase(), MigrationPhase::Pending);
    assert_eq!(rev.version(), 0);
    assert_eq!(rev.routing_epoch(), 0);
    assert_eq!(rev.lease().unwrap().fencing_token, 1);
}
