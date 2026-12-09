#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::consumer_preset::{WAS_GENERATED_BY, attested_only, full_history, heads_only};

#[test]
fn consumer_presets_handle_empty_inputs_and_constant() {
    assert_eq!(WAS_GENERATED_BY, "atlas.wasGeneratedBy");
    assert!(heads_only(&[]).unwrap().is_empty());
    assert!(full_history(&[]).unwrap().is_empty());
    assert!(attested_only(&[], &[]).unwrap().is_empty());
}
