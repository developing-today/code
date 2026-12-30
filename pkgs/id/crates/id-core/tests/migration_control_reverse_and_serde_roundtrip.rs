#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn reverse_of_requires_switched_and_serde_preserves_fencing_counter() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-fwd".to_owned()),
        "acct-9",
        Jurisdiction("eu-west".to_owned()),
        Jurisdiction("us-east".to_owned()),
        "op-1",
        0,
        10_000,
    )
    .unwrap();

    // reverse_of before Switched fails with NotSwitched.
    assert_eq!(
        rec.reverse_of(MigrationId("mig-rev".to_owned()), "op-2", 50, 5_000),
        Err(MigrationError::NotSwitched)
    );

    // Renew lease once to bump next_fencing_token to 3, then serialize/deserialize.
    let l2 = rec.acquire_lease(0, "op-1", 10, 10_000).unwrap();
    assert_eq!(l2.fencing_token, 2);

    let json = serde_json::to_string(&rec).unwrap();
    let mut restored: MigrationRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, rec);

    // Acquiring another lease on restored record must issue token 3 (never 1 or 2).
    let l3 = restored.acquire_lease(1, "op-1", 20, 10_000).unwrap();
    assert_eq!(l3.fencing_token, 3);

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
        let ver = restored.version();
        restored
            .apply(
                tr,
                &TransitionId(format!("s-{idx}")),
                ver,
                3,
                30 + idx as u64,
            )
            .unwrap();
    }
    assert_eq!(restored.phase(), MigrationPhase::Switched);

    let rev = restored
        .reverse_of(MigrationId("mig-rev".to_owned()), "op-2", 100, 5_000)
        .unwrap();
    assert_eq!(rev.id(), &MigrationId("mig-rev".to_owned()));
    assert_eq!(rev.account(), "acct-9");
    assert_eq!(rev.source(), &Jurisdiction("us-east".to_owned()));
    assert_eq!(rev.target(), &Jurisdiction("eu-west".to_owned()));
    assert_eq!(rev.phase(), MigrationPhase::Pending);
    assert_eq!(rev.lease().unwrap().fencing_token, 1);
}
