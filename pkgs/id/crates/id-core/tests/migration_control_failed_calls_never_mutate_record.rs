#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{MigrationId, MigrationRecord, Transition, TransitionId};
use id_core::residency::Jurisdiction;

#[test]
fn failed_mutations_leave_record_identical_to_snapshot() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-immut")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-a",
        1_000,
        5_000,
    )
    .unwrap();
    let snapshot = rec.clone();

    assert!(rec.acquire_lease(99, "op-a", 1_500, 5_000).is_err());
    assert_eq!(rec, snapshot);

    assert!(rec.acquire_lease(0, "op-a", 1_500, 0).is_err());
    assert_eq!(rec, snapshot);

    assert!(rec.acquire_lease(0, "op-b", 1_500, 5_000).is_err());
    assert_eq!(rec, snapshot);

    assert!(rec.release_lease(0, 99).is_err());
    assert_eq!(rec, snapshot);

    assert!(
        rec.apply(
            Transition::CompleteSwitch,
            &TransitionId(String::from("bad")),
            0,
            1,
            1_500
        )
        .is_err()
    );
    assert_eq!(rec, snapshot);
}
