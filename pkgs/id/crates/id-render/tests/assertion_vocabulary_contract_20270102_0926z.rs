//! Contract tests for `id_render::assertion_vocabulary` (Refs #5850).
//!
//! Verifies the closed v1 dimension set, spacing token sharing, `parse_assert_slot`
//! and `format_assert_slot` round-tripping, raw-value rejection (#5850 invariant 1),
//! duplicate-dimension rejection (#5854 §2.2), and multi-error accumulation.

use std::collections::BTreeSet;

use id_render::assertion_vocabulary::{
    ASSERTION_VOCABULARY_VERSION, DIMENSIONS, SPACING_TOKENS, SlotAssertion, format_assert_slot,
    is_valid_assertion, lookup_dimension, parse_assert_slot,
};

#[test]
fn v1_dimensions_and_spacing_tokens_are_closed_and_unique() {
    assert_eq!(ASSERTION_VOCABULARY_VERSION, "1");
    assert_eq!(
        SPACING_TOKENS,
        &[
            "space-0", "space-1", "space-2", "space-3", "space-4", "space-5", "space-6",
            "space-7", "space-8",
        ]
    );

    let names: Vec<&str> = DIMENSIONS.iter().map(|d| d.name).collect();
    assert_eq!(
        names,
        vec![
            "tone",
            "emphasis",
            "density",
            "text",
            "gap",
            "pad",
            "corner",
            "elevation",
        ]
    );

    let mut seen_dims = BTreeSet::new();
    for spec in DIMENSIONS {
        assert!(seen_dims.insert(spec.name));
        assert!(!spec.purpose.is_empty());
        assert!(!spec.section.is_empty());
        assert_eq!(lookup_dimension(spec.name), Some(spec));

        let mut seen_tokens = BTreeSet::new();
        for token in spec.tokens {
            assert!(seen_tokens.insert(*token));
            assert!(spec.contains_token(token));
            assert!(is_valid_assertion(spec.name, token));
        }
    }

    assert_eq!(lookup_dimension("color"), None);
    assert!(!is_valid_assertion("tone", "not-a-role"));
    assert!(!is_valid_assertion("unknown-dim", "accent"));
}

#[test]
fn parse_and_format_assert_slot_round_trip_cleanly() {
    let raw = "  tone   accent , emphasis primary , pad space-4 , corner corner-rounded ";
    let parsed = parse_assert_slot(raw);
    assert_eq!(
        parsed,
        Ok(vec![
            SlotAssertion {
                dimension: "tone".to_string(),
                token: "accent".to_string(),
            },
            SlotAssertion {
                dimension: "emphasis".to_string(),
                token: "primary".to_string(),
            },
            SlotAssertion {
                dimension: "pad".to_string(),
                token: "space-4".to_string(),
            },
            SlotAssertion {
                dimension: "corner".to_string(),
                token: "corner-rounded".to_string(),
            },
        ])
    );

    if let Ok(items) = parsed {
        let formatted = format_assert_slot(&items);
        assert_eq!(
            formatted,
            "tone accent, emphasis primary, pad space-4, corner corner-rounded"
        );
        assert_eq!(parse_assert_slot(&formatted), Ok(items));
    }
}

#[test]
fn parse_assert_slot_rejects_empty_malformed_raw_values_and_duplicate_dimensions() {
    assert!(matches!(parse_assert_slot("   "), Err(errs) if errs.len() == 1));
    assert!(matches!(parse_assert_slot("tone"), Err(errs) if errs.len() == 1));
    assert!(matches!(
        parse_assert_slot("tone accent extra"),
        Err(errs) if errs.len() == 1
    ));

    // Raw values violate #5850 invariant 1.
    for raw_slot in [
        "tone #ff0000",
        "pad 16px",
        "text Inter",
        "elevation 4",
    ] {
        assert!(matches!(
            parse_assert_slot(raw_slot),
            Err(errs) if errs.len() == 1 && errs[0].contains("not a role name")
        ));
    }

    // Duplicate dimension in one slot violates #5854 §2.2.
    assert!(matches!(
        parse_assert_slot("tone accent, tone danger"),
        Err(errs) if errs.len() == 1 && errs[0].contains("asserted twice")
    ));

    // Unknown dimension and unknown role token accumulate all errors in one pass.
    let multi = parse_assert_slot("ton accent, tone unknown-role, density compact, density comfortable");
    assert!(matches!(
        multi,
        Err(errs)
            if errs.len() == 3
                && errs[0].contains("unknown assertion dimension")
                && errs[1].contains("unknown assertion token")
                && errs[2].contains("asserted twice")
    ));
}
