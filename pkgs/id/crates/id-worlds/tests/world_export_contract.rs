#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ABI drift-audit scope (Run 221, 2026-12-31T10:08:48Z):
//! Pure Rust contract test suite exercising `id_worlds::world_export` custody set
//! chains and pruning; defines no `extern "C"` FFI exports, host shims, or Roc
//! platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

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
