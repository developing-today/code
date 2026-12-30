#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_import_notion::fidelity::generate_report;
use id_import_notion::harness::{CheckStatus, HarnessInputs, evaluate_harness};
use id_import_notion::{Inventory, Manifest, NOTION_API_VERSION};

#[test]
fn evaluate_harness_emits_eight_checks_and_lookup_by_number() {
    let manifest = Manifest::new(
        "ws-harness".to_owned(),
        vec!["api".to_owned()],
        NOTION_API_VERSION.to_owned(),
        Inventory::default(),
    )
    .unwrap();
    let report = generate_report(&manifest).unwrap();
    let expected = BTreeMap::new();
    let inputs = HarnessInputs {
        manifest: &manifest,
        report: &report,
        reimport_plan: None,
        expected_degradation_classes: &expected,
        published_page_id: None,
    };

    let outcome = evaluate_harness(&inputs);
    assert_eq!(outcome.checks.len(), 8);
    assert!(outcome.check(1).is_some());
    assert_eq!(
        outcome.check(3).map(|c| c.status),
        Some(CheckStatus::NotEvaluated)
    );
    assert!(outcome.check(99).is_none());
}
