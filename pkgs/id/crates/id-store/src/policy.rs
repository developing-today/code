//! Group policy vocabulary that sits below the groups layer.
//!
//! For now this is only [`History`]: the chat module in this crate narrows
//! a timeline by a channel group's history policy, so the shape lives here
//! (step 2a of the crate split, #4405). The policy record itself stays in
//! the facade's `groups::policy` until step 4 — it names the groups
//! layer's own `Key`/`Role` and its wire helpers — and re-exports this
//! enum at its historical path.

use serde::{Deserialize, Serialize};

/// What a joiner may see of earlier history (design §8.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum History {
    /// The whole history.
    #[default]
    Full,
    /// The last N epochs (P4.5). A joiner reads older messages only by asking a member (P4.6).
    /// N is at least 1.
    Recent(u32),
    /// Only what came after the join.
    FromJoin,
    /// Causal history (deferred).
    Causal,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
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
    fn default_history_is_full() {
        assert_eq!(History::default(), History::Full);
    }

    #[test]
    fn unit_variants_serialize_as_expected_json_strings() {
        assert_eq!(serde_json::to_string(&History::Full).unwrap(), "\"Full\"");
        assert_eq!(
            serde_json::to_string(&History::FromJoin).unwrap(),
            "\"FromJoin\""
        );
        assert_eq!(
            serde_json::to_string(&History::Causal).unwrap(),
            "\"Causal\""
        );
    }

    #[test]
    fn recent_boundary_values_roundtrip() {
        for n in [0u32, 1, u32::MAX] {
            let val = History::Recent(n);
            let json = serde_json::to_string(&val).unwrap();
            let decoded: History = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, val);
        }
    }

    proptest! {
        #[test]
        fn prop_history_json_roundtrip_and_copy_eq(policy in arb_history()) {
            let copied = policy;
            prop_assert_eq!(copied, policy);
            let rendered = format!("{policy:?}");
            prop_assert!(!rendered.is_empty());

            let json = serde_json::to_string(&policy).unwrap();
            let decoded: History = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, policy);
        }

        #[test]
        fn prop_recent_json_object_shape_roundtrips(epochs in any::<u32>()) {
            let expected_json = format!("{{\"Recent\":{epochs}}}");
            let encoded = serde_json::to_string(&History::Recent(epochs)).unwrap();
            prop_assert_eq!(encoded.as_str(), expected_json.as_str());

            let decoded: History = serde_json::from_str(&expected_json).unwrap();
            prop_assert_eq!(decoded, History::Recent(epochs));
        }

        #[test]
        fn prop_unknown_string_variants_are_rejected(
            tag in "[A-Za-z0-9_-]{1,32}"
                .prop_filter("exclude valid unit variants", |s| {
                    s != "Full" && s != "FromJoin" && s != "Causal"
                })
        ) {
            let raw = serde_json::to_string(&tag).unwrap();
            let res: Result<History, _> = serde_json::from_str(&raw);
            prop_assert!(res.is_err());
        }

        #[test]
        fn prop_recent_rejects_negative_and_overflow_epoch_counts(
            neg in i64::MIN..0i64,
            over in (u64::from(u32::MAX) + 1)..=u64::MAX,
        ) {
            let neg_json = format!("{{\"Recent\":{neg}}}");
            prop_assert!(serde_json::from_str::<History>(&neg_json).is_err());

            let over_json = format!("{{\"Recent\":{over}}}");
            prop_assert!(serde_json::from_str::<History>(&over_json).is_err());
        }

        #[test]
        fn prop_distinct_recent_counts_are_not_equal(a in any::<u32>(), b in any::<u32>()) {
            prop_assert_eq!(History::Recent(a) == History::Recent(b), a == b);
            prop_assert_ne!(History::Recent(a), History::Full);
            prop_assert_ne!(History::Recent(a), History::FromJoin);
            prop_assert_ne!(History::Recent(a), History::Causal);
        }
    }
}
