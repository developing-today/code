#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_notion::fidelity::{FidelityReport, generate_report};
use id_import_notion::{Inventory, Manifest, NOTION_API_VERSION};

#[test]
fn fidelity_report_reconciles_checks_exact_sum() {
    let mut report = FidelityReport {
        total_objects: 5,
        clean: 2,
        degraded: 1,
        failed: 1,
        skipped: 1,
        ..FidelityReport::default()
    };
    assert!(report.reconciles());

    report.total_objects = 6;
    assert!(!report.reconciles());
}

#[test]
fn generate_report_on_empty_manifest_reconciles_with_zero_objects() {
    let manifest = Manifest::new(
        "ws-fid".to_owned(),
        vec!["api".to_owned()],
        NOTION_API_VERSION.to_owned(),
        Inventory::default(),
    )
    .unwrap();
    let report = generate_report(&manifest).unwrap();
    assert!(report.reconciles());
    assert_eq!(report.total_objects, 0);
    assert_eq!(report.workspace_id, "ws-fid");
    assert_eq!(report.notion_version, NOTION_API_VERSION);
}
