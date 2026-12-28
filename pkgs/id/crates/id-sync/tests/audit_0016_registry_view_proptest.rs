//! Property-based tests for `id_sync::registry_view` (Crate Audit 1A, Run 0016).
//!
//! Covers `normalized_name` idempotence and whitespace/case folding,
//! `RegistryFilter` and `StandingView` JSON round-trips, `detail` prefix
//! validation and error paths, and `query` boundary behavior on empty inputs.

use id_sync::announcement::Occupancy;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, detail, normalized_name, query,
};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_filter() -> impl Strategy<Value = RegistryFilter> {
    (
        "[ -~]{0,32}",
        proptest::option::of("[a-zA-Z0-9 _-]{0,20}"),
        proptest::option::of(arb_occupancy()),
    )
        .prop_map(|(q, tag, occupancy)| RegistryFilter { q, tag, occupancy })
}

fn arb_standing_view() -> impl Strategy<Value = StandingView> {
    prop_oneof![
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(|(seq, included_at, registry_seq)| {
            StandingView::Listed {
                seq,
                included_at,
                registry_seq,
            }
        }),
        (any::<u64>(), "[ -~]{0,40}", any::<u64>()).prop_map(
            |(removed_at, reason, registry_seq)| StandingView::Delisted {
                removed_at,
                reason,
                registry_seq,
            },
        ),
        Just(StandingView::Silent),
    ]
}

proptest! {
    #[test]
    fn normalized_name_is_idempotent_and_collapses_whitespace(
        raw in "[a-zA-Z0-9 \t\n\r_-]{0,48}"
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert_eq!(once.trim(), once.as_str());
        prop_assert!(!once.contains("  "));
        prop_assert_eq!(once.to_ascii_lowercase(), once.clone());
        let upper = raw.to_ascii_uppercase();
        prop_assert_eq!(normalized_name(&upper), once);
    }

    #[test]
    fn registry_filter_json_round_trip(filter in arb_filter()) {
        let encoded = serde_json::to_string(&filter)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: RegistryFilter = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, filter);
    }

    #[test]
    fn standing_view_json_round_trip(standing in arb_standing_view()) {
        let encoded = serde_json::to_string(&standing)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: StandingView = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, standing);
    }

    #[test]
    fn detail_rejects_non_hex_prefixes_and_reports_not_found_for_hex(
        hex_prefix in "[0-9a-fA-F]{1,64}",
        non_hex_char in "[g-zG-Z!@#$_-]",
        now in any::<u64>(),
    ) {
        let bad = format!("{hex_prefix}{non_hex_char}");
        let err = detail(&[], &bad, now);
        prop_assert_eq!(err, Err(DetailError::NotHex(bad.clone())));
        if let Err(e) = detail(&[], &bad, now) {
            prop_assert!(!e.to_string().is_empty());
        }

        let missing = detail(&[], &hex_prefix, now);
        prop_assert_eq!(
            missing,
            Err(DetailError::NotFound(hex_prefix.to_ascii_lowercase()))
        );
    }

    #[test]
    fn detail_rejects_empty_and_whitespace_only_input(
        ws in "[ \t\n\r]{0,8}",
        now in any::<u64>(),
    ) {
        let res = detail(&[], &ws, now);
        prop_assert_eq!(res, Err(DetailError::NotHex(ws)));
    }

    #[test]
    fn query_on_empty_registries_returns_empty_view(
        filter in arb_filter(),
        now in any::<u64>(),
        lookup_key in "[0-9a-f]{0,16}",
    ) {
        let view = query(&[], &filter, now);
        prop_assert!(view.rows.is_empty());
        prop_assert!(view.lists.is_empty());
        prop_assert!(view.refused.is_empty());
        prop_assert!(view.list(&lookup_key).is_none());
    }
}

#[test]
fn short_id_chars_matches_contract() {
    assert_eq!(SHORT_ID_CHARS, 12);
}
