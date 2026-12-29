#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DRILL_RECORD_FILE_NAME, DrillOutcome, DrillRecord, DrillRecordKind,
    ReplayFingerprint, WorldTombstone, append_world_tombstone, drill_freshness, drill_record_path,
    read_drill_records, read_world_tombstones, tombstone_for, tombstone_refusal,
};

#[test]
fn fingerprint_diff_and_tombstone_persistence() {
    let a = ReplayFingerprint {
        sequence: 10,
        journal_entries: 12,
        replayed_inputs: 5,
        module_hash: Some("aaa".to_owned()),
        program_error: None,
    };
    let mut b = a.clone();
    assert!(a.diff(&b).is_empty());
    b.sequence = 11;
    b.module_hash = Some("bbb".to_owned());
    assert_eq!(a.diff(&b).len(), 2);

    let dir = tempfile::tempdir().unwrap();
    assert!(drill_record_path(dir.path()).ends_with(DRILL_RECORD_FILE_NAME));

    let tomb = WorldTombstone {
        world: "w-del".to_owned(),
        at_secs: 1_000,
        journal_head: 42,
        journal_digest: "ee".repeat(32),
    };
    assert!(tomb.covers_export_head(42));
    assert!(!tomb.covers_export_head(43));

    append_world_tombstone(dir.path(), &tomb).unwrap();
    let records = read_drill_records(dir.path()).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, DrillRecordKind::Tombstone);
    assert_eq!(tombstone_for(&records, "w-del").unwrap().journal_head, 42);
    assert_eq!(read_world_tombstones(dir.path()).unwrap().len(), 1);
    assert!(
        tombstone_refusal(dir.path(), "w-del", 40)
            .unwrap()
            .is_some()
    );
    assert!(
        tombstone_refusal(dir.path(), "w-del", 50)
            .unwrap()
            .is_none()
    );

    let fresh = drill_freshness(&records, "w-del", 1_500, DEFAULT_DRILL_MAX_AGE_SECS);
    assert!(fresh.deleted);
    assert_eq!(fresh.tombstone_at_secs, Some(1_000));
}

#[test]
fn drill_freshness_tracks_recent_pass_vs_stale() {
    let pass_rec = DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs: 10_000,
        world: "w-live".to_owned(),
        outcome: DrillOutcome::Pass,
        stage: "complete".to_owned(),
        source: None,
        restored: None,
        journal_identical: true,
        mismatches: Vec::new(),
        export_entries: Some(5),
        error: None,
    };
    let fresh = drill_freshness(&[pass_rec.clone()], "w-live", 10_500, 1_000);
    assert!(fresh.fresh);
    assert_eq!(fresh.last_pass_at_secs, Some(10_000));

    let stale = drill_freshness(&[pass_rec], "w-live", 12_000, 1_000);
    assert!(!stale.fresh);
}
