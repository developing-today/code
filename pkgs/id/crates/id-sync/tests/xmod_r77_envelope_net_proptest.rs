#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::canonical_envelope::{
    Admitted, CanonicalEnvelopeV1, IngressConsumer, TransportIngress,
};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use proptest::prelude::*;

#[derive(Debug, Default)]
struct CountingConsumer(usize);

impl IngressConsumer for CountingConsumer {
    fn consume(&mut self, _envelope: &CanonicalEnvelopeV1, _admitted: Admitted) {
        self.0 += 1;
    }
}

#[derive(Clone, Debug)]
enum ReplySpec {
    Applied,
    Duplicate,
    Refused(String),
    Retry(String),
}

impl ReplySpec {
    fn into_reply(self) -> Reply {
        match self {
            Self::Applied => Reply::Applied,
            Self::Duplicate => Reply::Duplicate,
            Self::Refused(message) => Reply::Refused { message },
            Self::Retry(message) => Reply::Retry { message },
        }
    }

    fn expected_tag(&self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Duplicate => "duplicate",
            Self::Refused(_) => "refused",
            Self::Retry(_) => "retry",
        }
    }
}

fn reply_spec_strategy() -> impl Strategy<Value = ReplySpec> {
    prop_oneof![
        Just(ReplySpec::Applied),
        Just(ReplySpec::Duplicate),
        ".{0,128}".prop_map(ReplySpec::Refused),
        ".{0,128}".prop_map(ReplySpec::Retry),
    ]
}

#[test]
fn test_envelope_alpn_is_v1() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
}

#[test]
fn test_reply_refused_and_retry_require_message_field() {
    let refused_missing = serde_json::json!({ "status": "refused" });
    assert!(serde_json::from_value::<Reply>(refused_missing).is_err());

    let retry_missing = serde_json::json!({ "status": "retry" });
    assert!(serde_json::from_value::<Reply>(retry_missing).is_err());
}

proptest! {
    /// Every `Reply` variant round-trips losslessly through JSON with the exact
    /// snake_case `"status"` tag required on the `/id-envelope/1` wire format.
    #[test]
    fn prop_reply_serde_json_roundtrip_all_variants(spec in reply_spec_strategy()) {
        let expected_tag = spec.expected_tag();
        let reply = spec.clone().into_reply();

        let value = serde_json::to_value(&reply).unwrap();
        prop_assert_eq!(
            value.get("status").and_then(serde_json::Value::as_str),
            Some(expected_tag)
        );

        let encoded = serde_json::to_string(&reply).unwrap();
        let decoded: Reply = serde_json::from_str(&encoded).unwrap();

        match (spec, decoded) {
            (ReplySpec::Applied, Reply::Applied) | (ReplySpec::Duplicate, Reply::Duplicate) => {}
            (ReplySpec::Refused(want), Reply::Refused { message })
            | (ReplySpec::Retry(want), Reply::Retry { message }) => {
                prop_assert_eq!(message, want);
            }
            (want, got) => {
                prop_assert!(false, "reply variant mismatch: want {want:?}, got {got:?}");
            }
        }
    }

    /// Unknown `"status"` tags are rejected during `Reply` deserialization.
    #[test]
    fn prop_reply_rejects_unknown_status_tags(
        status in "[a-z0-9_-]{1,32}".prop_filter(
            "must not be a valid Reply status tag",
            |s| !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry"),
        ),
        message in ".{0,64}",
    ) {
        let payload = serde_json::json!({
            "status": status,
            "message": message,
        });
        prop_assert!(serde_json::from_value::<Reply>(payload).is_err());
    }

    /// Arbitrary unauthenticated carrier bytes handed to `reply_for_id_env_ingress`
    /// never panic, never route an envelope to the consumer, and deterministically
    /// yield `Reply::Refused` with a non-empty diagnostic message.
    #[test]
    fn prop_reply_for_id_env_ingress_refuses_arbitrary_bytes(
        unit in prop::collection::vec(any::<u8>(), 0..256),
        now_ms in any::<u64>(),
        min_security_tier in 0_u8..=4,
        max_waiting in 0_usize..16,
        revoked_flag in any::<bool>(),
    ) {
        let mut ingress = TransportIngress::new(
            "quic",
            min_security_tier,
            max_waiting,
            CountingConsumer::default(),
        );

        let reply = reply_for_id_env_ingress(&mut ingress, &unit, now_ms, |_| revoked_flag);

        match reply {
            Reply::Refused { message } => {
                prop_assert!(!message.is_empty());
            }
            other => {
                prop_assert!(false, "expected Reply::Refused for arbitrary bytes, got {other:?}");
            }
        }
        prop_assert_eq!(ingress.consumer().0, 0);
    }
}
