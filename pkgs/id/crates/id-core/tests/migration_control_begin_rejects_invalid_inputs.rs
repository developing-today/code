#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{MigrationError, MigrationId, MigrationPhase, MigrationRecord};
use id_core::residency::Jurisdiction;

fn j(s: &str) -> Jurisdiction {
    Jurisdiction(s.to_owned())
}

#[test]
fn begin_validates_inputs_and_initializes_pending_record() {
    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::new()),
            "a",
            j("eu"),
            j("us"),
            "op",
            10,
            50
        ),
        Err(MigrationError::EmptyMigrationId)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::from("m1")),
            "",
            j("eu"),
            j("us"),
            "op",
            10,
            50
        ),
        Err(MigrationError::EmptyAccount)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::from("m1")),
            "a",
            j(""),
            j("us"),
            "op",
            10,
            50
        ),
        Err(MigrationError::EmptyJurisdiction)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::from("m1")),
            "a",
            j("eu"),
            j(""),
            "op",
            10,
            50
        ),
        Err(MigrationError::EmptyJurisdiction)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::from("m1")),
            "a",
            j("eu"),
            j("eu"),
            "op",
            10,
            50
        ),
        Err(MigrationError::SameJurisdiction(String::from("eu")))
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::from("m1")),
            "a",
            j("eu"),
            j("us"),
            "op",
            10,
            0
        ),
        Err(MigrationError::ZeroLeaseTtl)
    );

    let rec = MigrationRecord::begin(
        MigrationId(String::from("m1")),
        "acct-1",
        j("eu"),
        j("us"),
        "op-1",
        100,
        500,
    )
    .unwrap();
    assert_eq!(rec.id(), &MigrationId(String::from("m1")));
    assert_eq!(rec.account(), "acct-1");
    assert_eq!(rec.source(), &j("eu"));
    assert_eq!(rec.target(), &j("us"));
    assert_eq!(rec.phase(), MigrationPhase::Pending);
    assert_eq!(rec.version(), 0);
    assert_eq!(rec.routing_epoch(), 0);
    assert!(!rec.freeze_acknowledged());
    assert_eq!(rec.lease().unwrap().fencing_token, 1);
    assert_eq!(rec.lease().unwrap().expires_at_ms, 600);
}
