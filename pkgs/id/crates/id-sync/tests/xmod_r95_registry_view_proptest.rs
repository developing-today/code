//! Property-based tests for `id_sync::registry_view` (`normalized_name`
//! idempotency, ASCII case-insensitivity, whitespace collapsing, `StandingView`
//! and `RegistryFilter` serde JSON round-trips, and `RegistryView::list` lookup).
//!
//! # ABI Boundary Note
//!
//! Host-side Rust property tests exercising `id_sync::registry_view`
//! (`Occupancy`, `ListView`, `RegistryFilter`, `RegistryView`, `StandingView`,
//! `normalized_name`) strictly above the Roc host ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-world/platform.roc`.
//! No C/Wasm FFI symbols or Roc platform bindings are declared or crossed here.

use id_sync::announcement::Occupancy;
use id_sync::registry_view::{
    ListView, RegistryFilter, RegistryView, StandingView, normalized_name,
};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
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
        (any::<u64>(), "[a-zA-Z0-9 _.-]{0,32}", any::<u64>()).prop_map(
            |(removed_at, reason, registry_seq)| StandingView::Delisted {
                removed_at,
                reason,
                registry_seq,
            }
        ),
        Just(StandingView::Silent),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn normalized_name_is_idempotent_lowercase_and_collapses_whitespace(
        words in prop::collection::vec("[a-zA-Z0-9]{1,10}", 0..=6),
        leading_spaces in 0_usize..=4_usize,
        trailing_spaces in 0_usize..=4_usize,
    ) {
        let mut raw = " ".repeat(leading_spaces);
        for (i, w) in words.iter().enumerate() {
            if i > 0 {
                raw.push_str("  \t\n ");
            }
            raw.push_str(w);
        }
        raw.push_str(&" ".repeat(trailing_spaces));

        let norm = normalized_name(&raw);
        let norm_twice = normalized_name(&norm);
        prop_assert_eq!(&norm, &norm_twice);
        prop_assert!(!norm.starts_with(' '));
        prop_assert!(!norm.ends_with(' '));
        prop_assert!(!norm.contains("  "));

        // Case-insensitive equivalence for ASCII names.
        let upper = raw.to_ascii_uppercase();
        let lower = raw.to_ascii_lowercase();
        prop_assert_eq!(normalized_name(&upper), norm);
        prop_assert_eq!(normalized_name(&lower), norm_twice);
    }

    #[test]
    fn registry_filter_and_standing_view_roundtrip_json(
        q in "[a-zA-Z0-9 _-]{0,24}",
        tag in prop::option::of("[a-zA-Z0-9_-]{1,16}"),
        occupancy in prop::option::of(arb_occupancy()),
        standing in arb_standing_view(),
    ) {
        let filter = RegistryFilter { q, tag, occupancy };
        let f_json = serde_json::to_string(&filter);
        prop_assert!(f_json.is_ok());
        if let Ok(s) = f_json {
            let decoded: Result<RegistryFilter, _> = serde_json::from_str(&s);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, filter);
            }
        }

        let s_json = serde_json::to_string(&standing);
        prop_assert!(s_json.is_ok());
        if let Ok(s) = s_json {
            let decoded: Result<StandingView, _> = serde_json::from_str(&s);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, standing);
            }
        }
    }

    #[test]
    fn registry_view_list_lookup_finds_matching_key_and_misses_absent_key(
        keys in prop::collection::btree_set("[a-f0-9]{16,32}", 0..=8),
        now in 1_u64..=10_000_000_u64,
    ) {
        let lists: Vec<ListView> = keys
            .iter()
            .enumerate()
            .map(|(idx, key)| ListView {
                registry_key: key.clone(),
                seq: idx as u64 + 1,
                published_at: now.saturating_sub(10),
                copy_age: 10,
                policy: String::from("open"),
            })
            .collect();

        let view = RegistryView {
            now,
            filter: RegistryFilter::default(),
            lists,
            refused: Vec::new(),
            rows: Vec::new(),
        };

        for key in &keys {
            let found = view.list(key);
            prop_assert!(found.is_some());
            if let Some(lv) = found {
                prop_assert_eq!(&lv.registry_key, key);
            }
        }
        prop_assert!(view.list("zzzz_nonexistent_registry_key").is_none());
    }
}
