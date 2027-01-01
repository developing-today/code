//! Property-based tests for `registry_view`, `registry_signals`, and `registry_query`.
//!
//! Producer batch `20261224-171503` (Run 61, Rank #1).

use id_sync::registry_signals::{Continuity, SignalLists};
use id_sync::registry_view::{RegistryFilter, SHORT_ID_CHARS, normalized_name, query};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_normalized_name_is_idempotent_and_canonical_whitespace(raw in ".{0,96}") {
        let norm = normalized_name(&raw);
        prop_assert_eq!(&norm, &normalized_name(&norm));
        prop_assert!(!norm.starts_with(' '));
        prop_assert!(!norm.ends_with(' '));
        prop_assert!(!norm.contains("  "));
    }

    #[test]
    fn prop_normalized_name_ascii_case_and_whitespace_insensitive(
        w1 in "[A-Za-z0-9]{1,12}",
        w2 in "[A-Za-z0-9]{1,12}",
        pad in "[ \t\n]{1,4}",
    ) {
        let upper = format!("{pad}{}{pad}{}{pad}", w1.to_uppercase(), w2.to_uppercase());
        let lower = format!("{} {}", w1.to_lowercase(), w2.to_lowercase());
        prop_assert_eq!(normalized_name(&upper), lower);
    }

    #[test]
    fn prop_registry_filter_json_roundtrip(
        q in "[A-Za-z0-9 _-]{0,32}",
        tag in prop::option::of("[A-Za-z0-9_-]{0,16}"),
    ) {
        let filter = RegistryFilter {
            q,
            tag,
            occupancy: None,
        };
        let encoded = serde_json::to_string(&filter).expect("RegistryFilter must serialize");
        let decoded: RegistryFilter =
            serde_json::from_str(&encoded).expect("RegistryFilter must deserialize");
        prop_assert_eq!(decoded, filter);
    }

    #[test]
    fn prop_empty_registry_query_and_signal_lists_stay_empty(
        world_id in any::<[u8; 32]>(),
        now in any::<u64>(),
        key_probe in "[a-f0-9]{1,16}",
        q in "[A-Za-z0-9 ]{0,16}",
    ) {
        let filter = RegistryFilter {
            q,
            tag: None,
            occupancy: None,
        };
        let view = query(&[], &filter, now);
        prop_assert!(view.list(&key_probe).is_none());

        let signals = SignalLists::verified(&[]).expect("empty signed list slice must verify");
        prop_assert!(signals.curators(&world_id, now).is_empty());
        prop_assert!(signals.history(&world_id).is_empty());
        let cont = signals.continuity(&world_id);
        prop_assert_eq!(cont.span_seconds(), 0);
        prop_assert!(cont.latest().is_none());
    }
}

#[test]
fn registry_view_constants_and_default_continuity() {
    assert!(SHORT_ID_CHARS > 0);
    let cont = Continuity::default();
    assert_eq!(cont.span_seconds(), 0);
    assert!(cont.latest().is_none());
}
