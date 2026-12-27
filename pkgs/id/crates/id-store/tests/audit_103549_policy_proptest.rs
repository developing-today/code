#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::policy`
//! (`pkgs/id/crates/id-store/src/policy.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T10:35:49Z,
//! local=2026-12-26T04:35:49-06:00.

use id_store::policy::History;
use proptest::prelude::*;

fn arb_history() -> impl Strategy<Value = History> {
    prop_oneof![
        Just(History::Full),
        any::<u32>().prop_map(History::Recent),
        Just(History::FromJoin),
        Just(History::Causal),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_history_json_value_and_slice_roundtrip_deterministic(policy in arb_history()) {
        prop_assert_eq!(History::default(), History::Full);

        let text_a = serde_json::to_string(&policy).unwrap();
        let text_b = serde_json::to_string(&policy).unwrap();
        prop_assert_eq!(&text_a, &text_b);

        let from_str: History = serde_json::from_str(&text_a).unwrap();
        prop_assert_eq!(from_str, policy);

        let bytes = serde_json::to_vec(&policy).unwrap();
        let from_slice: History = serde_json::from_slice(&bytes).unwrap();
        prop_assert_eq!(from_slice, policy);

        let val = serde_json::to_value(policy).unwrap();
        let from_val: History = serde_json::from_value(val).unwrap();
        prop_assert_eq!(from_val, policy);
    }

    #[test]
    fn prop_history_postcard_binary_roundtrip(policy in arb_history()) {
        let encoded = postcard::to_allocvec(&policy).unwrap();
        prop_assert!(!encoded.is_empty());
        let decoded: History = postcard::from_bytes(&encoded).unwrap();
        prop_assert_eq!(decoded, policy);
    }

    #[test]
    fn prop_history_recent_wire_shape_and_equality_semantics(a in any::<u32>(), b in any::<u32>()) {
        let recent_a = History::Recent(a);
        let recent_b = History::Recent(b);
        prop_assert_eq!(recent_a == recent_b, a == b);
        prop_assert_eq!(recent_b == recent_a, a == b);
        prop_assert_ne!(recent_a, History::Full);
        prop_assert_ne!(recent_a, History::FromJoin);
        prop_assert_ne!(recent_a, History::Causal);

        let expected = format!("{{\"Recent\":{a}}}");
        let actual = serde_json::to_string(&recent_a).unwrap();
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn prop_history_rejects_invalid_json_variants_and_bounds(
        bad_tag in "[A-Za-z0-9_-]{1,24}".prop_filter("exclude valid unit variants", |s| {
            !matches!(s.as_str(), "Full" | "FromJoin" | "Causal")
        }),
        bad_obj_key in "[A-Za-z0-9_-]{1,24}".prop_filter("exclude Recent", |s| s != "Recent"),
        neg in i64::MIN..0i64,
        over in (u64::from(u32::MAX) + 1)..=u64::MAX,
    ) {
        let str_json = serde_json::to_string(&bad_tag).unwrap();
        prop_assert!(serde_json::from_str::<History>(&str_json).is_err());

        let obj_json = format!("{{\"{bad_obj_key}\":1}}");
        prop_assert!(serde_json::from_str::<History>(&obj_json).is_err());

        let neg_json = format!("{{\"Recent\":{neg}}}");
        prop_assert!(serde_json::from_str::<History>(&neg_json).is_err());

        let over_json = format!("{{\"Recent\":{over}}}");
        prop_assert!(serde_json::from_str::<History>(&over_json).is_err());

        prop_assert!(serde_json::from_str::<History>("null").is_err());
        prop_assert!(serde_json::from_str::<History>("true").is_err());
        prop_assert!(serde_json::from_str::<History>("[]").is_err());
    }
}
