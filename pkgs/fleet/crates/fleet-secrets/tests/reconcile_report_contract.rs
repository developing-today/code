use fleet_secrets::reconcile::report::{
    LEDGER_SCHEME, OWNING_STEP, SUMMARY_PREFIX, fold_runs, is_summary_item, summary_name,
};

#[test]
fn summary_name_validation_and_exemption_prefix_contract() {
    assert_eq!(OWNING_STEP, 11);
    assert_eq!(SUMMARY_PREFIX, "fleet.sync.run.");
    assert_eq!(LEDGER_SCHEME, "ledger://");

    let name = summary_name("2026-12-09", "run-abc123").expect("valid summary name");
    assert_eq!(name, "fleet.sync.run.2026-12-09.run-abc123");
    assert!(is_summary_item(&name));
    assert!(!is_summary_item("db.primary.password"));

    assert!(summary_name("2026/12/09", "run-1").is_none());
    assert!(summary_name("2026-12-09", "").is_none());
    assert!(summary_name("2026-12-09", "bad run id").is_none());
    assert!(fold_runs(&[]).is_empty());
}
