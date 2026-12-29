//! Property-based tests for `id_sync::envelope_net` (Run 105).
//!
//! Covers `Reply` JSON round-trips and status-tag invariants across Unicode
//! messages, `ENVELOPE_ALPN` protocol identifier guarantees, malformed JSON
//! error-path rejections, and `reply_for_id_env_ingress` deterministic refusal
//! on arbitrary malformed/random carrier units without invoking the consumer.
//!
//! Refs #4406, #20785

use id_sync::canonical_envelope::{Admitted, CanonicalEnvelopeV1, TransportIngress};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use proptest::prelude::*;

fn arb_reply() -> impl Strategy<Value = Reply> {
    prop_oneof![
        Just(()).prop_map(|()| Reply::Applied),
        Just(()).prop_map(|()| Reply::Duplicate),
        "\\PC{0,160}".prop_map(|message| Reply::Refused { message }),
        "\\PC{0,160}".prop_map(|message| Reply::Retry { message }),
    ]
}

fn replies_match(lhs: &Reply, rhs: &Reply) -> bool {
    match (lhs, rhs) {
        (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => true,
        (Reply::Refused { message: a }, Reply::Refused { message: b })
        | (Reply::Retry { message: a }, Reply::Retry { message: b }) => a == b,
        _ => false,
    }
}

fn expected_tag(reply: &Reply) -> &'static str {
    match reply {
        Reply::Applied => "applied",
        Reply::Duplicate => "duplicate",
        Reply::Refused { .. } => "refused",
        Reply::Retry { .. } => "retry",
    }
}

proptest! {
    /// Every `Reply` variant encodes with the exact snake_case `status` tag,
    /// round-trips losslessly through JSON, and preserves `ENVELOPE_ALPN`.
    #[test]
    fn prop_reply_json_roundtrip_and_alpn(reply in arb_reply()) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
        prop_assert!(std::str::from_utf8(ENVELOPE_ALPN).is_ok());

        let Ok(value) = serde_json::to_value(&reply) else {
            return Err(TestCaseError::fail("Reply failed to serialize to serde_json::Value"));
        };
        prop_assert_eq!(value.get("status").and_then(serde_json::Value::as_str), Some(expected_tag(&reply)));

        let Ok(bytes) = serde_json::to_vec(&reply) else {
            return Err(TestCaseError::fail("Reply failed to serialize to JSON bytes"));
        };
        let Ok(decoded) = serde_json::from_slice::<Reply>(&bytes) else {
            return Err(TestCaseError::fail("Reply JSON failed to deserialize"));
        };
        prop_assert!(replies_match(&decoded, &reply));
    }

    /// Malformed `Reply` JSON (unknown status tags, missing `message` on
    /// `refused`/`retry`, or wrong type for `message`) is always rejected.
    #[test]
    fn prop_reply_rejects_invalid_wire_shapes(
        bad_tag in "[a-z0-9_-]{1,24}".prop_filter(
            "must not match a valid Reply status tag",
            |s| !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry"),
        ),
        variant in prop_oneof![Just("refused"), Just("retry")],
        numeric_msg in any::<i64>(),
    ) {
        let unknown = serde_json::json!({ "status": bad_tag, "message": "detail" });
        prop_assert!(serde_json::from_value::<Reply>(unknown).is_err());

        let missing_msg = serde_json::json!({ "status": variant });
        prop_assert!(serde_json::from_value::<Reply>(missing_msg).is_err());

        let wrong_type = serde_json::json!({ "status": variant, "message": numeric_msg });
        prop_assert!(serde_json::from_value::<Reply>(wrong_type).is_err());
    }

    /// Arbitrary non-ID-ENV carrier bytes always yield a deterministic
    /// `Reply::Refused` from `reply_for_id_env_ingress` without invoking the
    /// consumer callback, across arbitrary timestamps and buffer limits.
    #[test]
    fn prop_ingress_refuses_malformed_units_without_consuming(
        unit in prop::collection::vec(any::<u8>(), 0..=256),
        now_ms in any::<u64>(),
        min_security_tier in 0_u8..=4,
        max_waiting in 0_usize..=16,
        revoke_all in any::<bool>(),
    ) {
        let mut consumed = 0_usize;
        let mut ingress = TransportIngress::new(
            "quic",
            min_security_tier,
            max_waiting,
            |_envelope: &CanonicalEnvelopeV1, _admitted: Admitted| {
                consumed = consumed.saturating_add(1);
            },
        );
        let reply = reply_for_id_env_ingress(&mut ingress, &unit, now_ms, |_| revoke_all);
        prop_assert_eq!(consumed, 0);
        match reply {
            Reply::Refused { message } => {
                prop_assert!(message.starts_with("ID-ENV ingress refused: "));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Reply::Refused for malformed unit, got {other:?}"
                )));
            }
        }
    }
}
