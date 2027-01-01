//! Integration tests for `id_render::assertion_vocabulary`: v1 dimension/token
//! registry invariants, `parse_assert_slot` / `format_assert_slot` roundtrip,
//! raw-value rejection (#5850 invariant 1), duplicate-dimension rejection
//! (#5854 §2.2), and nearest-name suggestions (`Refs #5850`, `Refs #5854`).

use std::collections::BTreeSet;

use id_render::assertion_vocabulary::{
    ASSERTION_VOCABULARY_VERSION, DIMENSIONS, SPACING_TOKENS, SlotAssertion, format_assert_slot,
    is_valid_assertion, lookup_dimension, parse_assert_slot,
};

#[test]
fn vocabulary_registry_is_well_formed_and_consistent_with_lookup_helpers() {
    assert_eq!(ASSERTION_VOCABULARY_VERSION, "1");
    assert!(DIMENSIONS.len() >= 2);
    assert!(!SPACING_TOKENS.is_empty());

    let mut seen_dims = BTreeSet::new();
    for spec in DIMENSIONS {
        assert!(
            seen_dims.insert(spec.name),
            "duplicate dimension {}",
            spec.name
        );
        assert!(
            !spec.tokens.is_empty(),
            "empty token domain for {}",
            spec.name
        );
        assert_eq!(lookup_dimension(spec.name).map(|d| d.name), Some(spec.name));

        let mut seen_tokens = BTreeSet::new();
        for token in spec.tokens {
            assert!(
                seen_tokens.insert(*token),
                "duplicate token {token} in dimension {}",
                spec.name
            );
            assert!(spec.contains_token(token));
            assert!(is_valid_assertion(spec.name, token));
        }
        assert!(!spec.contains_token("not-a-valid-token-xyz"));
        assert!(!is_valid_assertion(spec.name, "not-a-valid-token-xyz"));
    }

    assert!(lookup_dimension("nonexistent-dimension").is_none());
    assert!(!is_valid_assertion("nonexistent-dimension", "primary"));
}

#[test]
fn parse_and_format_assert_slot_roundtrip_canonical_pairs() {
    let d0 = &DIMENSIONS[0];
    let d1 = &DIMENSIONS[1];
    let t0 = d0.tokens[0];
    let t1 = d1.tokens[0];

    let raw = format!("  {}   {} ,  {} {}  ", d0.name, t0, d1.name, t1);
    let parsed = parse_assert_slot(&raw);
    let expected = vec![
        SlotAssertion {
            dimension: d0.name.to_owned(),
            token: t0.to_owned(),
        },
        SlotAssertion {
            dimension: d1.name.to_owned(),
            token: t1.to_owned(),
        },
    ];
    assert_eq!(parsed, Ok(expected.clone()));

    let formatted = format_assert_slot(&expected);
    assert_eq!(formatted, format!("{} {}, {} {}", d0.name, t0, d1.name, t1));
    assert_eq!(parse_assert_slot(&formatted), Ok(expected));
}

#[test]
fn parse_assert_slot_rejects_empty_malformed_raw_values_and_duplicate_dimensions() {
    // Empty or whitespace-only slot is rejected.
    assert!(parse_assert_slot("").is_err());
    assert!(parse_assert_slot("   \t  ").is_err());

    let d0 = &DIMENSIONS[0];
    let t0 = d0.tokens[0];

    // Malformed pair (single word or three words) is rejected.
    assert!(parse_assert_slot(d0.name).is_err());
    assert!(parse_assert_slot(&format!("{} {} extra", d0.name, t0)).is_err());

    // Raw values (#5850 invariant 1: hex color, pixel size, uppercase token) are rejected.
    for raw_val in ["#ff00aa", "16px", "Primary", "100%"] {
        let input = format!("{} {raw_val}", d0.name);
        let res = parse_assert_slot(&input);
        assert!(res.is_err(), "raw value {raw_val} must be rejected");
        if let Err(errs) = res {
            assert!(errs.iter().any(|m| m.contains("not a role name")));
        }
    }

    // Duplicate dimension in one assert slot (#5854 §2.2) is rejected.
    let dup_input = format!("{} {}, {} {}", d0.name, t0, d0.name, t0);
    let dup_res = parse_assert_slot(&dup_input);
    assert!(dup_res.is_err());
    if let Err(errs) = dup_res {
        assert!(errs.iter().any(|m| m.contains("asserted twice")));
    }

    // Unknown dimension reports nearest suggestions when sharing a prefix/letter.
    let prefix: String = d0.name.chars().take(2).collect();
    let unknown_dim = format!("{prefix}zzz {t0}");
    let dim_res = parse_assert_slot(&unknown_dim);
    assert!(dim_res.is_err());
    if let Err(errs) = dim_res {
        assert!(
            errs.iter()
                .any(|m| m.contains("unknown assertion dimension"))
        );
    }
}
