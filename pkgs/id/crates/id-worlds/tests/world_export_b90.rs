#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_export::{
    CustodySet, EXPORT_FORMAT, ExportManifest, ExportSetKind, prune_export_sets,
};

#[test]
fn export_manifest_roundtrips_json_with_expected_format() {
    assert_eq!(EXPORT_FORMAT, "id-world-export/1");

    let manifest = ExportManifest {
        format: EXPORT_FORMAT.to_owned(),
        world: "arena".to_owned(),
        source: "node-1".to_owned(),
        header_version: 2,
        entries: 42,
        journal_digest: "a".repeat(64),
        nonce: "b".repeat(24),
        set_kind: ExportSetKind::Snapshot,
        base_ordinal: 0,
    };

    let json = serde_json::to_string(&manifest).unwrap();
    let back: ExportManifest = serde_json::from_str(&json).unwrap();
    assert_eq!(back.format, EXPORT_FORMAT);
    assert_eq!(back.world, "arena");
    assert_eq!(back.entries, 42);
    assert_eq!(back.set_kind, ExportSetKind::Snapshot);
}

#[test]
fn prune_export_sets_removes_sets_covered_by_newer_snapshot() {
    let sets = vec![
        CustodySet {
            name: "snap-1".to_owned(),
            set_kind: ExportSetKind::Snapshot,
            base_ordinal: 0,
            entries: 10,
        },
        CustodySet {
            name: "inc-1".to_owned(),
            set_kind: ExportSetKind::Incremental,
            base_ordinal: 10,
            entries: 15,
        },
        CustodySet {
            name: "snap-2".to_owned(),
            set_kind: ExportSetKind::Snapshot,
            base_ordinal: 0,
            entries: 20,
        },
        CustodySet {
            name: "inc-2".to_owned(),
            set_kind: ExportSetKind::Incremental,
            base_ordinal: 20,
            entries: 23,
        },
    ];

    let pruned = prune_export_sets(&sets, 1);
    assert!(pruned.contains(&"snap-1".to_owned()));
    assert!(pruned.contains(&"inc-1".to_owned()));
    assert!(!pruned.contains(&"snap-2".to_owned()));
    assert!(!pruned.contains(&"inc-2".to_owned()));
}

#[test]
fn prune_export_sets_keeps_all_when_retention_covers_snapshots() {
    let sets = vec![
        CustodySet {
            name: "snap-1".to_owned(),
            set_kind: ExportSetKind::Snapshot,
            base_ordinal: 0,
            entries: 10,
        },
        CustodySet {
            name: "snap-2".to_owned(),
            set_kind: ExportSetKind::Snapshot,
            base_ordinal: 0,
            entries: 20,
        },
    ];

    let pruned = prune_export_sets(&sets, 2);
    assert!(pruned.is_empty());
}
