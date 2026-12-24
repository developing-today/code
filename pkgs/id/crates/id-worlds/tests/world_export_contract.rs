#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_export::{
    CustodySet, EXPORT_FORMAT, ExportSetKind, check_set_chain, prune_export_sets,
};

#[test]
fn export_format_and_custody_pruning_retain_latest_snapshot_chain() {
    assert_eq!(EXPORT_FORMAT, "id-world-export/1");
    assert_eq!(ExportSetKind::default(), ExportSetKind::Snapshot);
    assert!(check_set_chain(&[]).is_err());

    let sets = vec![
        CustodySet {
            name: "snap-1.export".to_owned(),
            set_kind: ExportSetKind::Snapshot,
            base_ordinal: 0,
            entries: 10,
        },
        CustodySet {
            name: "inc-1.export".to_owned(),
            set_kind: ExportSetKind::Incremental,
            base_ordinal: 10,
            entries: 15,
        },
        CustodySet {
            name: "snap-2.export".to_owned(),
            set_kind: ExportSetKind::Snapshot,
            base_ordinal: 0,
            entries: 20,
        },
        CustodySet {
            name: "inc-2.export".to_owned(),
            set_kind: ExportSetKind::Incremental,
            base_ordinal: 20,
            entries: 25,
        },
    ];

    let to_delete = prune_export_sets(&sets, 1);
    assert!(to_delete.contains(&"snap-1.export".to_owned()));
    assert!(to_delete.contains(&"inc-1.export".to_owned()));
    assert!(!to_delete.contains(&"snap-2.export".to_owned()));
    assert!(!to_delete.contains(&"inc-2.export".to_owned()));
}
