//! Property-based tests for `id_sync::registry_view` (Run 232, Refs #18468).

use id_sync::announcement::Occupancy;
use id_sync::registry_query::Standing;
use id_sync::registry_view::{
    AttributionView, DetailError, ListView, RegistryFilter, RegistryView, SHORT_ID_CHARS,
    StandingView, detail, normalized_name, query, statements,
};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_optional_occupancy() -> impl Strategy<Value = Option<Occupancy>> {
    prop_oneof![
        Just(None),
        Just(Some(Occupancy::HasRoom)),
        Just(Some(Occupancy::NearFull)),
        Just(Some(Occupancy::Full)),
    ]
}

fn arb_filter() -> impl Strategy<Value = RegistryFilter> {
    (
        any::<String>(),
        proptest::option::of(any::<String>()),
        arb_optional_occupancy(),
    )
        .prop_map(|(q, tag, occupancy)| RegistryFilter { q, tag, occupancy })
}

fn arb_standing() -> impl Strategy<Value = Standing> {
    prop_oneof![
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(|(seq, included_at, registry_seq)| {
            Standing::Listed {
                seq,
                included_at,
                registry_seq,
            }
        }),
        (any::<u64>(), any::<String>(), any::<u64>()).prop_map(
            |(removed_at, reason, registry_seq)| Standing::Delisted {
                removed_at,
                reason,
                registry_seq,
            },
        ),
        Just(Standing::Silent),
    ]
}

fn arb_hex_string() -> impl Strategy<Value = String> {
    let hex_char = prop_oneof![
        prop::char::range('0', '9'),
        prop::char::range('a', 'f'),
        prop::char::range('A', 'F'),
    ];
    proptest::collection::vec(hex_char, 1..=64)
        .prop_map(|chars| chars.into_iter().collect())
}

fn arb_ascii_ws() -> impl Strategy<Value = String> {
    let ws_char = prop_oneof![Just(' '), Just('\t'), Just('\n'), Just('\r')];
    proptest::collection::vec(ws_char, 0..=4)
        .prop_map(|chars| chars.into_iter().collect())
}

fn arb_non_hex_char() -> impl Strategy<Value = char> {
    prop_oneof![
        prop::char::range('g', 'z'),
        prop::char::range('G', 'Z'),
        Just('-'),
        Just('_'),
        Just('!'),
        Just('@'),
    ]
}

#[test]
fn short_id_chars_and_ambiguous_display_contract() {
    assert_eq!(SHORT_ID_CHARS, 12);

    let err = DetailError::Ambiguous {
        prefix: String::from("ab12"),
        matches: vec![String::from("ab1200"), String::from("ab12ff")],
    };
    let rendered = format!("{err}");
    assert!(rendered.contains("ab12"));
    assert!(rendered.contains('2'));
    assert!(rendered.contains("ab1200, ab12ff"));
}

proptest! {
    #[test]
    fn normalized_name_is_idempotent_and_whitespace_trimmed(name in any::<String>()) {
        let once = normalized_name(&name);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert_eq!(once.trim(), once.as_str());
        prop_assert!(!once.contains("  "));

        let padded = format!("  \t{name}\n  ");
        prop_assert_eq!(normalized_name(&padded), once);
    }

    #[test]
    fn normalized_name_is_ascii_case_invariant(
        bytes in proptest::collection::vec(0x20u8..=0x7eu8, 0..=64),
    ) {
        if let Ok(text) = String::from_utf8(bytes) {
            let lower = text.to_ascii_lowercase();
            let upper = text.to_ascii_uppercase();
            prop_assert_eq!(normalized_name(&lower), normalized_name(&upper));
            prop_assert_eq!(normalized_name(&text), normalized_name(&lower));
        }
    }

    #[test]
    fn detail_rejects_whitespace_only_as_not_hex(
        ws in arb_ascii_ws(),
        now in any::<u64>(),
    ) {
        let result = detail(&[], &ws, now);
        prop_assert_eq!(result, Err(DetailError::NotHex(ws)));
    }

    #[test]
    fn detail_rejects_non_hex_preserving_raw_input(
        head in arb_hex_string(),
        bad in arb_non_hex_char(),
        tail in arb_hex_string(),
        now in any::<u64>(),
    ) {
        let raw = format!("{head}{bad}{tail}");
        let result = detail(&[], &raw, now);
        prop_assert_eq!(result, Err(DetailError::NotHex(raw)));
    }

    #[test]
    fn detail_on_empty_registries_returns_not_found_with_normalized_prefix(
        lead in arb_ascii_ws(),
        hex in arb_hex_string(),
        trail in arb_ascii_ws(),
        now in any::<u64>(),
    ) {
        let input = format!("{lead}{hex}{trail}");
        let expected_prefix = hex.to_ascii_lowercase();
        let result = detail(&[], &input, now);
        prop_assert_eq!(result, Err(DetailError::NotFound(expected_prefix)));
    }

    #[test]
    fn query_and_statements_on_empty_registries_preserve_now_and_filter(
        filter in arb_filter(),
        now in any::<u64>(),
        lookup_key in any::<String>(),
    ) {
        let view = query(&[], &filter, now);
        prop_assert_eq!(view.now, now);
        prop_assert_eq!(&view.filter, &filter);
        prop_assert!(view.lists.is_empty());
        prop_assert!(view.refused.is_empty());
        prop_assert!(view.rows.is_empty());
        prop_assert!(view.list(&lookup_key).is_none());

        let (lists, refused) = statements(&[], now);
        prop_assert!(lists.is_empty());
        prop_assert!(refused.is_empty());
    }

    #[test]
    fn standing_view_conversion_and_json_roundtrip(
        registry_key in arb_hex_string(),
        standing in arb_standing(),
        filter in arb_filter(),
        occupancy in arb_occupancy(),
    ) {
        let view = StandingView::from(&standing);
        match (&standing, &view) {
            (
                Standing::Listed {
                    seq: s1,
                    included_at: i1,
                    registry_seq: r1,
                },
                StandingView::Listed {
                    seq: s2,
                    included_at: i2,
                    registry_seq: r2,
                },
            ) => {
                prop_assert_eq!(s1, s2);
                prop_assert_eq!(i1, i2);
                prop_assert_eq!(r1, r2);
            }
            (
                Standing::Delisted {
                    removed_at: rem1,
                    reason: rsn1,
                    registry_seq: r1,
                },
                StandingView::Delisted {
                    removed_at: rem2,
                    reason: rsn2,
                    registry_seq: r2,
                },
            ) => {
                prop_assert_eq!(rem1, rem2);
                prop_assert_eq!(rsn1, rsn2);
                prop_assert_eq!(r1, r2);
            }
            (Standing::Silent, StandingView::Silent) => {}
            _ => prop_assert!(false, "StandingView variant must match Standing variant"),
        }

        let attr = AttributionView {
            registry_key,
            standing: view,
        };
        let attr_json = serde_json::to_string(&attr);
        prop_assert!(attr_json.is_ok());
        if let Ok(encoded) = attr_json {
            let decoded: Result<AttributionView, _> = serde_json::from_str(&encoded);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, attr);
            }
        }

        let filter_json = serde_json::to_string(&filter);
        prop_assert!(filter_json.is_ok());
        if let Ok(encoded) = filter_json {
            let decoded: Result<RegistryFilter, _> = serde_json::from_str(&encoded);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, filter);
            }
        }

        let occ_json = serde_json::to_string(&occupancy);
        prop_assert!(occ_json.is_ok());
        if let Ok(encoded) = occ_json {
            let decoded: Result<Occupancy, _> = serde_json::from_str(&encoded);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, occupancy);
            }
        }
    }

    #[test]
    fn registry_view_list_lookup_matches_exact_key(
        keys in proptest::collection::vec(arb_hex_string(), 0..=8),
        probe in arb_hex_string(),
        now in any::<u64>(),
    ) {
        let lists: Vec<ListView> = keys
            .iter()
            .enumerate()
            .map(|(idx, key)| ListView {
                registry_key: key.clone(),
                seq: idx as u64,
                published_at: now.saturating_sub(idx as u64),
                copy_age: idx as u64,
                policy: format!("policy-{idx}"),
            })
            .collect();

        let view = RegistryView {
            now,
            filter: RegistryFilter::default(),
            lists: lists.clone(),
            refused: Vec::new(),
            rows: Vec::new(),
        };

        let expected = lists.iter().find(|item| item.registry_key == probe);
        prop_assert_eq!(view.list(&probe), expected);
    }
}
