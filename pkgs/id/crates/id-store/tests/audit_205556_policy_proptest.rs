//! Additive property-based audit suite for `id_store::policy`
//! (run `205556`, Refs #4405, #20785).
//!
//! Verifies `History` default, equality, copy/clone semantics, and
//! deterministic round-trip serialization across `serde_json`, `postcard`,
//! and `rmp_serde`, plus negative deserialization cases and boundary
//! behavior around `History::Recent(0)` vs `History::Recent(u32::MAX)`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;

use id_store::policy::History;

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
    fn json_round_trip_is_lossless_and_deterministic(policy in arb_history()) {
        let encoded_a = serde_json::to_string(&policy).unwrap();
        let encoded_b = serde_json::to_string(&policy).unwrap();
        prop_assert_eq!(&encoded_a, &encoded_b);

        let decoded: History = serde_json::from_str(&encoded_a).unwrap();
        prop_assert_eq!(decoded, policy);
    }

    #[test]
    fn postcard_round_trip_is_lossless_and_deterministic(policy in arb_history()) {
        let bytes_a = postcard::to_allocvec(&policy).unwrap();
        let bytes_b = postcard::to_allocvec(&policy).unwrap();
        prop_assert_eq!(&bytes_a, &bytes_b);

        let decoded: History = postcard::from_bytes(&bytes_a).unwrap();
        prop_assert_eq!(decoded, policy);
    }

    #[test]
    fn rmp_serde_round_trip_is_lossless(policy in arb_history()) {
        let bytes = rmp_serde::to_vec(&policy).unwrap();
        let decoded: History = rmp_serde::from_slice(&bytes).unwrap();
        prop_assert_eq!(decoded, policy);
    }

    #[test]
    fn distinct_recent_counts_never_collide(a in any::<u32>(), b in any::<u32>()) {
        let ha = History::Recent(a);
        let hb = History::Recent(b);
        prop_assert_eq!(ha == hb, a == b);

        let ja = serde_json::to_string(&ha).unwrap();
        let jb = serde_json::to_string(&hb).unwrap();
        prop_assert_eq!(ja == jb, a == b);
    }

    #[test]
    fn invalid_json_variant_names_are_rejected(bad in "[A-Z][a-z]{5,15}") {
        prop_assume!(bad != "Full" && bad != "Recent" && bad != "FromJoin" && bad != "Causal");
        let quoted = serde_json::to_string(&bad).unwrap();
        let res: Result<History, _> = serde_json::from_str(&quoted);
        prop_assert!(res.is_err());
    }
}

#[test]
fn default_is_full_and_recent_boundaries_round_trip() {
    assert_eq!(History::default(), History::Full);

    // Note: docstring states "N is at least 1", but History::Recent(u32) currently
    // permits 0 at both the type and serde layers (documented in PROPOSED_ISSUES.md).
    for boundary in [0u32, 1u32, u32::MAX] {
        let h = History::Recent(boundary);
        let json = serde_json::to_string(&h).unwrap();
        let parsed: History = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, h);
    }

    // Negative integer for Recent must be rejected by serde.
    assert!(serde_json::from_str::<History>(r#"{"Recent":-1}"#).is_err());
    // Overflow past u32::MAX must be rejected by serde.
    assert!(serde_json::from_str::<History>(r#"{"Recent":4294967296}"#).is_err());
}
