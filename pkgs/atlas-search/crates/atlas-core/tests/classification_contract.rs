#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::classification::{ClassificationRecord, EffectiveClassification};
use atlas_core::filters::Sensitivity;
use serde_json::json;

#[test]
fn effective_classification_parts_and_parse_errors() {
    let eff = EffectiveClassification::from_parts(Sensitivity::Private, true);
    assert_eq!(eff.sensitivity, Sensitivity::Private);
    assert!(eff.is_excluded());

    let eff_inc = EffectiveClassification::from_parts(Sensitivity::Public, false);
    assert_eq!(eff_inc.sensitivity, Sensitivity::Public);
    assert!(!eff_inc.is_excluded());

    let empty_composed = EffectiveClassification::compose(std::iter::empty());
    assert!(!empty_composed.is_excluded());

    assert!(ClassificationRecord::parse(json!({})).is_err());
    assert!(ClassificationRecord::parse(json!("not-an-object")).is_err());
}
