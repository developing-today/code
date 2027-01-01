#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based integration tests for `id_store::policy::History`.
//!
//! Pass 4 audit (`083609`), `Refs #4405`.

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

#[test]
fn history_default_and_recent_zero_boundary_documented() {
    assert_eq!(History::default(), History::Full);

    // Note: History::Recent doc states "N is at least 1", but the current
    // u32 representation allows Recent(0) to round-trip across codecs.
    let zero = History::Recent(0);
    let json = serde_json::to_string(&zero).unwrap();
    assert_eq!(json, "{\"Recent\":0}");
    assert_eq!(serde_json::from_str::<History>(&json).unwrap(), zero);
}

proptest! {
    #[test]
    fn prop_history_multiformat_serde_roundtrip(policy in arb_history()) {
        // JSON string round-trip
        let json = serde_json::to_string(&policy).unwrap();
        let from_json: History = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(from_json, policy);

        // serde_json::Value round-trip
        let val = serde_json::to_value(policy).unwrap();
        let from_val: History = serde_json::from_value(val).unwrap();
        prop_assert_eq!(from_val, policy);

        // Postcard binary round-trip
        let pc_bytes = postcard::to_allocvec(&policy).unwrap();
        let from_pc: History = postcard::from_bytes(&pc_bytes).unwrap();
        prop_assert_eq!(from_pc, policy);

        // MessagePack (rmp-serde) round-trip
        let mp_bytes = rmp_serde::to_vec(&policy).unwrap();
        let from_mp: History = rmp_serde::from_slice(&mp_bytes).unwrap();
        prop_assert_eq!(from_mp, policy);
    }

    #[test]
    fn prop_history_copy_clone_eq_and_debug_invariants(
        a in arb_history(),
        b in arb_history(),
    ) {
        let copied = a;
        let cloned = a.clone();
        prop_assert_eq!(copied, a);
        prop_assert_eq!(cloned, a);
        prop_assert_eq!(a == b, b == a);
        { let a_debug = format!("{a:?}"); prop_assert!(!a_debug.is_empty()); }
    }

    #[test]
    fn prop_history_rejects_malformed_json_payloads(
        bad_tag in "[A-Za-z0-9_]{1,24}".prop_filter("exclude valid variants", |s| {
            s != "Full" && s != "FromJoin" && s != "Causal" && s != "Recent"
        }),
        neg in i64::MIN..0i64,
        over in (u64::from(u32::MAX) + 1)..=u64::MAX,
    ) {
        let bad_str = serde_json::to_string(&bad_tag).unwrap();
        prop_assert!(serde_json::from_str::<History>(&bad_str).is_err());

        let bad_obj = format!("{{\"{bad_tag}\":1}}");
        prop_assert!(serde_json::from_str::<History>(&bad_obj).is_err());

        let neg_recent = format!("{{\"Recent\":{neg}}}");
        prop_assert!(serde_json::from_str::<History>(&neg_recent).is_err());

        let over_recent = format!("{{\"Recent\":{over}}}");
        prop_assert!(serde_json::from_str::<History>(&over_recent).is_err());

        prop_assert!(serde_json::from_str::<History>("null").is_err());
        prop_assert!(serde_json::from_str::<History>("[]").is_err());
        let empty_obj = "{}";
        prop_assert!(serde_json::from_str::<History>(empty_obj).is_err());
    }
}
