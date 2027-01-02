//! Property-based tests for `id_sync::registry_view`.
//!
//! Covers `normalized_name` idempotence/whitespace-collapsing/case-folding/NFKC
//! invariants, `RegistryFilter` and `StandingView` JSON round-trips,
//! `StandingView::from(&Standing)`, `DetailError` formatting, and empty-registry
//! `query` invariants.

use id_sync::registry_query::Standing;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, normalized_name, query,
};
use proptest::prelude::*;

#[test]
fn constants_nfkc_lookalikes_and_detail_error_display() {
    assert_eq!(SHORT_ID_CHARS, 12);

    // NFKC compatibility normalization folds ligatures and fullwidth ASCII.
    assert_eq!(normalized_name("  \u{FB01}re  "), normalized_name("FIRE"));
    assert_eq!(normalized_name("\u{FF21}\u{FF22}\u{FF23}"), "abc");

    let e1 = DetailError::NotHex("xyz".to_owned()).to_string();
    let e2 = DetailError::NotFound("deadbeef".to_owned()).to_string();
    let e3 = DetailError::Ambiguous {
        prefix: "abcd".to_owned(),
        matches: vec!["abcd01".to_owned(), "abcd02".to_owned()],
    }
    .to_string();
    assert!(e1.contains("xyz"));
    assert!(e2.contains("deadbeef"));
    assert!(e3.contains("abcd"));
    assert!(e3.contains("2"));
}

proptest! {
    #[test]
    fn normalized_name_is_idempotent_case_insensitive_and_collapses_whitespace(
        words in prop::collection::vec("[A-Za-z0-9]{1,10}", 0..6),
        leading_spaces in 0usize..4,
        gap_spaces in 1usize..4,
        trailing_spaces in 0usize..4,
    ) {
        let gap = " ".repeat(gap_spaces);
        let raw = format!(
            "{}{}{}",
            " ".repeat(leading_spaces),
            words.join(&gap),
            " ".repeat(trailing_spaces)
        );
        let norm = normalized_name(&raw);
        let norm_upper = normalized_name(&raw.to_ascii_uppercase());
        let norm_lower = normalized_name(&raw.to_ascii_lowercase());

        prop_assert_eq!(normalized_name(&norm), norm.clone());
        prop_assert_eq!(norm.clone(), norm_upper);
        prop_assert_eq!(norm.clone(), norm_lower);
        prop_assert_eq!(norm.trim(), norm.as_str());
        prop_assert!(!norm.contains("  "));
        let expected = words
            .iter()
            .map(|w| w.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        prop_assert_eq!(norm, expected);
    }

    #[test]
    fn registry_filter_and_standing_view_json_round_trip(
        q in "[A-Za-z0-9 ]{0,24}",
        tag in prop::option::of("[A-Za-z0-9_-]{0,16}"),
        seq in any::<u64>(),
        ts in any::<u64>(),
        reg_seq in any::<u64>(),
        reason in "[A-Za-z0-9 _-]{0,32}",
    ) {
        let filter = RegistryFilter {
            q,
            tag,
            occupancy: None,
        };
        let encoded_filter = serde_json::to_vec(&filter)
            .map_err(|err| TestCaseError::fail(format!("filter serialize failed: {err}")))?;
        let decoded_filter: RegistryFilter = serde_json::from_slice(&encoded_filter)
            .map_err(|err| TestCaseError::fail(format!("filter deserialize failed: {err}")))?;
        prop_assert_eq!(decoded_filter, filter);

        let standings = [
            Standing::Listed {
                seq,
                included_at: ts,
                registry_seq: reg_seq,
            },
            Standing::Delisted {
                removed_at: ts,
                reason,
                registry_seq: reg_seq,
            },
            Standing::Silent,
        ];
        for standing in &standings {
            let view = StandingView::from(standing);
            let encoded = serde_json::to_vec(&view)
                .map_err(|err| TestCaseError::fail(format!("standing serialize failed: {err}")))?;
            let decoded: StandingView = serde_json::from_slice(&encoded)
                .map_err(|err| TestCaseError::fail(format!("standing deserialize failed: {err}")))?;
            prop_assert_eq!(decoded, view);
        }
    }

    #[test]
    fn empty_registry_query_preserves_now_and_filter_with_no_rows(
        q in "[A-Za-z0-9 ]{0,16}",
        tag in prop::option::of("[a-z0-9-]{1,12}"),
        now in any::<u64>(),
        probe_key in "[0-9a-f]{64}",
    ) {
        let filter = RegistryFilter {
            q,
            tag,
            occupancy: None,
        };
        let view = query(&[], &filter, now);
        prop_assert_eq!(view.now, now);
        prop_assert_eq!(&view.filter, &filter);
        prop_assert!(view.lists.is_empty());
        prop_assert!(view.refused.is_empty());
        prop_assert!(view.rows.is_empty());
        prop_assert_eq!(view.list(&probe_key), None);
    }
}
