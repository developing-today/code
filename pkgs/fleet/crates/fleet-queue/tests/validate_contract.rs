#![cfg(any(feature = "client", feature = "queue-broker"))]

use fleet_queue::validate::{
    BAND_LABELS, EXPEDITE_PRIORITY, KINDS, NEXT_UP_PRIORITY, PRIORITY_MAX, PRIORITY_MIN,
    PRIORITY_SCALE, RESOLUTIONS, band_label_for_priority, category_for_priority,
    label_for_priority, resolution_category, resolution_substatuses, resolve_priority,
    validate_metadata_key,
};
use serde_json::json;

#[test]
fn priority_scale_and_band_helpers_agree() {
    assert_eq!(PRIORITY_MIN, 1);
    assert_eq!(PRIORITY_MAX, 999);
    assert!(PRIORITY_SCALE.contains(&EXPEDITE_PRIORITY));
    assert!(PRIORITY_SCALE.contains(&NEXT_UP_PRIORITY));
    assert_eq!(BAND_LABELS.len(), 6);

    assert!(category_for_priority(EXPEDITE_PRIORITY).is_some());
    assert!(label_for_priority(NEXT_UP_PRIORITY).is_some());
    assert!(band_label_for_priority(50).is_some());
    assert_eq!(category_for_priority(0), None);
    assert_eq!(category_for_priority(1000), None);
}

#[test]
fn resolve_priority_accepts_numbers_and_rejects_out_of_range() {
    assert_eq!(resolve_priority(&json!(25), "priority"), Ok(25));
    assert!(resolve_priority(&json!(0), "priority").is_err());
    assert!(resolve_priority(&json!(1000), "priority").is_err());
}

#[test]
fn kinds_resolutions_and_metadata_keys_are_validated() {
    assert_eq!(KINDS.len(), 7);
    assert_eq!(RESOLUTIONS.len(), 9);
    for res in RESOLUTIONS {
        assert!(resolution_category(res).is_some());
        assert!(resolution_substatuses(res).is_some());
    }
    assert_eq!(resolution_category("not_a_resolution"), None);

    assert!(validate_metadata_key("owner_lane").is_ok());
    assert!(validate_metadata_key("").is_err());
}
