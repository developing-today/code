#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{MigrationId, MigrationRecord};
use id_core::residency::Jurisdiction;

#[test]
fn serde_round_trip_preserves_monotonic_fencing_token_counter() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-serde")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-a",
        1_000,
        5_000,
    )
    .unwrap();
    let l2 = rec.acquire_lease(0, "op-a", 2_000, 5_000).unwrap();
    assert_eq!(l2.fencing_token, 2);

    let json = serde_json::to_string(&rec).unwrap();
    let mut restored: MigrationRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, rec);

    let l3 = restored.acquire_lease(1, "op-b", 7_000, 5_000).unwrap();
    assert_eq!(l3.fencing_token, 3);
    assert_eq!(restored.version(), 2);
}
