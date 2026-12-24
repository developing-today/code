#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{MigrationError, MigrationId, MigrationPhase, MigrationRecord};
use id_core::residency::Jurisdiction;

fn j(s: &str) -> Jurisdiction {
    Jurisdiction(s.to_owned())
}

#[test]
fn begin_rejects_invalid_inputs_and_initializes_valid_record() {
    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::new()),
            "a",
            j("eu"),
            j("us"),
            "op",
            10,
            100
        ),
        Err(MigrationError::EmptyMigrationId)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("m1".into()),
            "",
            j("eu"),
            j("us"),
            "op",
            10,
            100
        ),
        Err(MigrationError::EmptyAccount)
    );
    assert_eq!(
        MigrationRecord::begin(MigrationId("m1".into()), "a", j(""), j("us"), "op", 10, 100),
        Err(MigrationError::EmptyJurisdiction)
    );
    assert_eq!(
        MigrationRecord::begin(MigrationId("m1".into()), "a", j("eu"), j(""), "op", 10, 100),
        Err(MigrationError::EmptyJurisdiction)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("m1".into()),
            "a",
            j("eu"),
            j("eu"),
            "op",
            10,
            100
        ),
        Err(MigrationError::SameJurisdiction("eu".into()))
    );
    assert_eq!(
        MigrationRecord::begin(MigrationId("m1".into()), "a", j("eu"), j("us"), "op", 10, 0),
        Err(MigrationError::ZeroLeaseTtl)
    );

    let rec = MigrationRecord::begin(
        MigrationId("m1".into()),
        "a",
        j("eu"),
        j("us"),
        "op",
        10,
        100,
    )
    .unwrap();
    assert_eq!(rec.id(), &MigrationId("m1".into()));
    assert_eq!(rec.account(), "a");
    assert_eq!(rec.source(), &j("eu"));
    assert_eq!(rec.target(), &j("us"));
    assert_eq!(rec.phase(), MigrationPhase::Pending);
    assert_eq!(rec.version(), 0);
    assert_eq!(rec.routing_epoch(), 0);
    assert!(!rec.freeze_acknowledged());
    assert_eq!(rec.lease().unwrap().fencing_token, 1);
}
