//! Contract tests for style assertion vocabulary v1 (`#5850`, `#5855`, `#5854`).
//!
//! Exercises `id_render::assertion_vocabulary`: closed dimension set,
//! `lookup_dimension`, `is_valid_assertion`, `parse_assert_slot`,
//! `format_assert_slot` roundtrip, raw-value refusal, and duplicate-dimension refusal.

use id_render::assertion_vocabulary::{
    ASSERTION_VOCABULARY_VERSION, DIMENSIONS, SPACING_TOKENS, SlotAssertion, format_assert_slot,
    is_valid_assertion, lookup_dimension, parse_assert_slot,
};

#[test]
fn closed_v1_dimensions_and_spacing_tokens_are_consistent() {
    assert_eq!(ASSERTION_VOCABULARY_VERSION, "1");
    assert_eq!(DIMENSIONS.len(), 8);
    assert_eq!(SPACING_TOKENS.len(), 9);

    for expected in [
        "tone",
        "emphasis",
        "density",
        "text",
        "gap",
        "pad",
        "corner",
        "elevation",
    ] {
        let Some(spec) = lookup_dimension(expected) else {
            assert!(
                lookup_dimension(expected).is_some(),
                "missing dimension {expected}"
            );
            return;
        };
        assert_eq!(spec.name, expected);
        assert!(!spec.tokens.is_empty());
        for &tok in spec.tokens {
            assert!(spec.contains_token(tok));
            assert!(is_valid_assertion(expected, tok));
        }
    }

    assert_eq!(lookup_dimension("color"), None);
    assert!(!is_valid_assertion("tone", "#ff0000"));
    assert!(!is_valid_assertion("emphasis", "loud"));
}

#[test]
fn parse_and_format_assert_slot_roundtrip_canonically() -> Result<(), String> {
    let raw = "  tone accent ,  emphasis primary, gap space-4 , corner corner-rounded  ";
    let parsed = parse_assert_slot(raw)
        .map_err(|errs| format!("expected valid assert slot, got: {errs:?}"))?;
    assert_eq!(
        parsed,
        vec![
            SlotAssertion {
                dimension: "tone".to_owned(),
                token: "accent".to_owned(),
            },
            SlotAssertion {
                dimension: "emphasis".to_owned(),
                token: "primary".to_owned(),
            },
            SlotAssertion {
                dimension: "gap".to_owned(),
                token: "space-4".to_owned(),
            },
            SlotAssertion {
                dimension: "corner".to_owned(),
                token: "corner-rounded".to_owned(),
            },
        ]
    );

    let formatted = format_assert_slot(&parsed);
    assert_eq!(
        formatted,
        "tone accent, emphasis primary, gap space-4, corner corner-rounded"
    );
    let reparsed =
        parse_assert_slot(&formatted).map_err(|errs| format!("reparse failed: {errs:?}"))?;
    assert_eq!(reparsed, parsed);
    Ok(())
}

#[test]
fn parse_assert_slot_rejects_empty_raw_values_unknowns_and_duplicate_dimensions() {
    assert!(parse_assert_slot("   ").is_err());
    assert!(parse_assert_slot("tone").is_err());
    assert!(parse_assert_slot("tone accent extra").is_err());

    // Raw CSS/hex values forbidden by #5850 invariant 1.
    assert!(parse_assert_slot("tone #ff00aa").is_err());
    assert!(parse_assert_slot("gap 16px").is_err());

    // Unknown dimension and unknown token.
    assert!(parse_assert_slot("shadow soft").is_err());
    assert!(parse_assert_slot("density ultra-tight").is_err());

    // Duplicate dimension forbidden by #5854 §2.2 (never resolved by order).
    assert!(parse_assert_slot("tone accent, tone danger").is_err());
}
