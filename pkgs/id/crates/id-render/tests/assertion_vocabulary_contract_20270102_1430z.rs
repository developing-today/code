//! Contract tests for `id_render::assertion_vocabulary` v1 grammar and domains (Refs #5850).

use id_render::assertion_vocabulary::{
    ASSERTION_VOCABULARY_VERSION, DIMENSIONS, SPACING_TOKENS, SlotAssertion, format_assert_slot,
    is_valid_assertion, lookup_dimension, parse_assert_slot,
};

#[test]
fn closed_v1_dimensions_and_spacing_domain_invariants() {
    assert_eq!(ASSERTION_VOCABULARY_VERSION, "1");
    assert_eq!(DIMENSIONS.len(), 8);
    assert_eq!(SPACING_TOKENS.len(), 9);
    assert_eq!(SPACING_TOKENS[0], "space-0");
    assert_eq!(SPACING_TOKENS[8], "space-8");

    for spec in DIMENSIONS {
        assert_eq!(lookup_dimension(spec.name), Some(spec));
        assert!(!spec.tokens.is_empty());
        for token in spec.tokens {
            assert!(spec.contains_token(token));
            assert!(is_valid_assertion(spec.name, token));
        }
        assert!(!spec.contains_token("nonexistent-role"));
    }

    assert_eq!(
        lookup_dimension("gap").map(|d| d.tokens),
        Some(SPACING_TOKENS)
    );
    assert_eq!(
        lookup_dimension("pad").map(|d| d.tokens),
        Some(SPACING_TOKENS)
    );
    assert!(lookup_dimension("color").is_none());
    assert!(!is_valid_assertion("color", "accent"));
    assert!(!is_valid_assertion("tone", "primary"));
}

#[test]
fn parse_and_format_assert_slot_round_trips_cleanly() {
    let Ok(parsed) = parse_assert_slot("  tone   accent , emphasis primary , pad space-4 ") else {
        assert!(false, "valid assert slot must parse");
        return;
    };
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
                dimension: "pad".to_owned(),
                token: "space-4".to_owned(),
            },
        ]
    );
    let formatted = format_assert_slot(&parsed);
    assert_eq!(formatted, "tone accent, emphasis primary, pad space-4");
    assert_eq!(parse_assert_slot(&formatted), Ok(parsed));
    assert_eq!(format_assert_slot(&[]), "");
}

#[test]
fn parse_assert_slot_rejects_raw_values_duplicates_and_unknown_names() {
    assert!(parse_assert_slot("").is_err());
    assert!(parse_assert_slot("   ").is_err());
    assert!(parse_assert_slot("tone").is_err());
    assert!(parse_assert_slot("tone accent extra").is_err());

    let Err(raw_errs) = parse_assert_slot("tone #ff00aa, pad 16px, emphasis Primary") else {
        assert!(false, "raw values must be rejected");
        return;
    };
    assert_eq!(raw_errs.len(), 3);
    assert!(raw_errs.iter().all(|msg| msg.contains("not a role name")));

    let Err(dup_errs) = parse_assert_slot("tone accent, tone danger") else {
        assert!(false, "duplicate dimension must be rejected");
        return;
    };
    assert_eq!(dup_errs.len(), 1);
    assert!(dup_errs[0].contains("asserted twice"));

    let Err(unknown_dim) = parse_assert_slot("ton accent") else {
        assert!(false, "unknown dimension must be rejected");
        return;
    };
    assert!(unknown_dim[0].contains("nearest dimensions"));
    assert!(unknown_dim[0].contains("tone"));

    let Err(unknown_tok) = parse_assert_slot("tone surface-x") else {
        assert!(false, "unknown token must be rejected");
        return;
    };
    assert!(unknown_tok[0].contains("nearest roles"));
}
