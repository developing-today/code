#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationPhase, MigrationRecord, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn begin_rejects_invalid_inputs() {
    let eu = Jurisdiction("eu-west".to_owned());
    let us = Jurisdiction("us-east".to_owned());

    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::new()),
            "acct",
            eu.clone(),
            us.clone(),
            "op",
            100,
            500
        ),
        Err(MigrationError::EmptyMigrationId)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("m1".to_owned()),
            "",
            eu.clone(),
            us.clone(),
            "op",
            100,
            500
        ),
        Err(MigrationError::EmptyAccount)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("m1".to_owned()),
            "acct",
            Jurisdiction(String::new()),
            us.clone(),
            "op",
            100,
            500,
        ),
        Err(MigrationError::EmptyJurisdiction)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("m1".to_owned()),
            "acct",
            eu.clone(),
            eu.clone(),
            "op",
            100,
            500
        ),
        Err(MigrationError::SameJurisdiction("eu-west".to_owned()))
    );
    assert_eq!(
        MigrationRecord::begin(MigrationId("m1".to_owned()), "acct", eu, us, "op", 100, 0),
        Err(MigrationError::ZeroLeaseTtl)
    );
}

#[test]
fn begin_initializes_pending_state_and_first_lease() {
    let rec = MigrationRecord::begin(
        MigrationId("mig-1".to_owned()),
        "acct-42",
        Jurisdiction("eu-west".to_owned()),
        Jurisdiction("us-east".to_owned()),
        "op-1",
        1_000,
        5_000,
    )
    .unwrap();

    assert_eq!(rec.id(), &MigrationId("mig-1".to_owned()));
    assert_eq!(rec.account(), "acct-42");
    assert_eq!(rec.source(), &Jurisdiction("eu-west".to_owned()));
    assert_eq!(rec.target(), &Jurisdiction("us-east".to_owned()));
    assert_eq!(rec.phase(), MigrationPhase::Pending);
    assert!(!rec.phase().is_terminal());
    assert_eq!(rec.version(), 0);
    assert_eq!(rec.routing_epoch(), 0);
    assert!(!rec.freeze_acknowledged());
    assert_eq!(rec.serving_side(), Some(WriteSide::Source));

    let lease = rec.lease().unwrap();
    assert_eq!(lease.holder, "op-1");
    assert_eq!(lease.fencing_token, 1);
    assert_eq!(lease.expires_at_ms, 6_000);
}
