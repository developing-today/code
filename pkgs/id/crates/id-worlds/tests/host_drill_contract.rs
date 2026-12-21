#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DrillRecord, WorldTombstone, append_world_tombstone,
    drill_freshness, read_drill_records, read_world_tombstones, tombstone_for, tombstone_refusal,
};

#[test]
fn tombstone_persistence_refusal_and_drill_freshness() {
    let dir = tempfile::tempdir().unwrap();
    let tomb = WorldTombstone {
        world: "deleted-world".to_owned(),
        at_secs: 10_000,
        journal_head: 15,
        journal_digest: "e".repeat(64),
    };
    assert!(tomb.covers_export_head(15));
    assert!(tomb.covers_export_head(10));
    assert!(!tomb.covers_export_head(16));

    append_world_tombstone(dir.path(), &tomb).unwrap();

    let records = read_drill_records(dir.path()).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(tombstone_for(&records, "deleted-world"), Some(tomb.clone()));
    assert_eq!(
        read_world_tombstones(dir.path()).unwrap(),
        vec![tomb.clone()]
    );

    assert_eq!(
        tombstone_refusal(dir.path(), "deleted-world", 12).unwrap(),
        Some(tomb)
    );
    assert_eq!(
        tombstone_refusal(dir.path(), "deleted-world", 20).unwrap(),
        None
    );

    let fresh = drill_freshness(
        &records,
        "deleted-world",
        12_000,
        DEFAULT_DRILL_MAX_AGE_SECS,
    );
    assert!(fresh.deleted);
    assert_eq!(fresh.tombstone_at_secs, Some(10_000));
    let _ = DrillRecord::deletion_tombstone;
}
