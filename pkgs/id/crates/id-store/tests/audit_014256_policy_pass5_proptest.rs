//! Pass-5 property-based audit tests for `id_store::policy::History`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-31T01:42:56Z, local=2026-12-30T19:42:56-06:00.
//! Refs #4405.

#![forbid(unsafe_code)]

use id_store::policy::History;
use proptest::prelude::*;
use serde_json::Value;

fn arb_history() -> impl Strategy<Value = History> {
    prop_oneof![
        Just(History::Full),
        any::<u32>().prop_map(History::Recent),
        Just(History::FromJoin),
        Just(History::Causal),
    ]
}

proptest! {
    #[test]
    fn prop_history_json_value_shape_and_roundtrip(policy in arb_history()) {
        let value = serde_json::to_value(policy)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        match policy {
            History::Full => prop_assert_eq!(&value, &Value::String("Full".to_owned())),
            History::FromJoin => prop_assert_eq!(&value, &Value::String("FromJoin".to_owned())),
            History::Causal => prop_assert_eq!(&value, &Value::String("Causal".to_owned())),
            History::Recent(n) => {
                let Value::Object(map) = &value else {
                    return Err(TestCaseError::fail("expected JSON object for History::Recent"));
                };
                prop_assert_eq!(map.len(), 1);
                prop_assert_eq!(map.get("Recent").and_then(Value::as_u64), Some(u64::from(n)));
            }
        }
        let decoded: History = serde_json::from_value(value)
            .map_err(|err| TestCaseError::fail(format!("from_value failed: {err}")))?;
        prop_assert_eq!(decoded, policy);
    }

    #[test]
    fn prop_history_vec_roundtrip_preserves_order_and_length(
        items in proptest::collection::vec(arb_history(), 0..=32),
    ) {
        let encoded = serde_json::to_string(&items)
            .map_err(|err| TestCaseError::fail(format!("to_string failed: {err}")))?;
        let decoded: Vec<History> = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("from_str failed: {err}")))?;
        prop_assert_eq!(decoded, items);
    }

    #[test]
    fn prop_recent_rejects_malformed_json_scalars(
        flag in any::<bool>(),
        text in "[A-Za-z0-9_ -]{0,24}",
    ) {
        let bool_json = format!("{{\"Recent\":{flag}}}");
        prop_assert!(serde_json::from_str::<History>(&bool_json).is_err());

        let quoted = serde_json::to_string(&text)
            .map_err(|err| TestCaseError::fail(format!("quote failed: {err}")))?;
        let str_json = format!("{{\"Recent\":{quoted}}}");
        prop_assert!(serde_json::from_str::<History>(&str_json).is_err());

        let null_payload = serde_json::from_str::<History>("{\"Recent\":null}").is_err();
        let array_payload = serde_json::from_str::<History>("{\"Recent\":[]}").is_err();
        let float_payload = serde_json::from_str::<History>("{\"Recent\":1.5}").is_err();
        let extra_payload =
            serde_json::from_str::<History>("{\"Recent\":1,\"Extra\":2}").is_err();
        prop_assert!(null_payload);
        prop_assert!(array_payload);
        prop_assert!(float_payload);
        prop_assert!(extra_payload);
    }

    #[test]
    fn prop_unknown_object_tag_is_rejected(
        tag in "[A-Za-z_][A-Za-z0-9_-]{0,24}"
            .prop_filter("exclude valid Recent tag", |s| s != "Recent"),
        n in any::<u32>(),
    ) {
        let quoted = serde_json::to_string(&tag)
            .map_err(|err| TestCaseError::fail(format!("quote failed: {err}")))?;
        let raw = format!("{{{quoted}:{n}}}");
        prop_assert!(serde_json::from_str::<History>(&raw).is_err());
    }

    #[test]
    fn prop_recent_boundary_counts_and_default_invariants(
        n in prop_oneof![
            Just(0u32),
            Just(1u32),
            Just(u32::MAX - 1),
            Just(u32::MAX),
            any::<u32>(),
        ],
    ) {
        prop_assert_eq!(History::default(), History::Full);
        let h = History::Recent(n);
        let json = serde_json::to_string(&h)
            .map_err(|err| TestCaseError::fail(format!("to_string failed: {err}")))?;
        let decoded: History = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("from_str failed: {err}")))?;
        prop_assert_eq!(decoded, h);
    }
}
