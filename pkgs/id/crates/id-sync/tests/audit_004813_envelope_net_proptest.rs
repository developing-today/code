//! Property-based integration tests for [`id_sync::envelope_net`] (#8794).
//!
//! Run 92 audit (`seed 056c249156e47712`, `base_sha 03f49ee5c97d1b6072eb45361929e7701cb1b650`).
//! Verifies `Reply` tagged-JSON round-trip serialization, unknown-tag and missing-field
//! rejection, `ENVELOPE_ALPN` stability, and deterministic refusal of malformed carrier units
//! by `reply_for_id_env_ingress` without routing to the consumer.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_sync::canonical_envelope::{Admitted, CanonicalEnvelopeV1, TransportIngress};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_reply_refused_and_retry_json_roundtrip(msg in ".*") {
        let refused_bytes = serde_json::to_vec(&Reply::Refused {
            message: msg.clone(),
        })
        .unwrap();
        let refused_val: serde_json::Value = serde_json::from_slice(&refused_bytes).unwrap();
        prop_assert_eq!(refused_val.get("status").and_then(serde_json::Value::as_str), Some("refused"));
        prop_assert_eq!(refused_val.get("message").and_then(serde_json::Value::as_str), Some(msg.as_str()));
        match serde_json::from_slice::<Reply>(&refused_bytes).unwrap() {
            Reply::Refused { message } => prop_assert_eq!(message, msg.as_str()),
            other => prop_assert!(false, "expected Reply::Refused, got {other:?}"),
        }

        let retry_bytes = serde_json::to_vec(&Reply::Retry {
            message: msg.clone(),
        })
        .unwrap();
        let retry_val: serde_json::Value = serde_json::from_slice(&retry_bytes).unwrap();
        prop_assert_eq!(retry_val.get("status").and_then(serde_json::Value::as_str), Some("retry"));
        prop_assert_eq!(retry_val.get("message").and_then(serde_json::Value::as_str), Some(msg.as_str()));
        match serde_json::from_slice::<Reply>(&retry_bytes).unwrap() {
            Reply::Retry { message } => prop_assert_eq!(message, msg.as_str()),
            other => prop_assert!(false, "expected Reply::Retry, got {other:?}"),
        }
    }

    #[test]
    fn prop_reply_rejects_unknown_status_tags(
        tag in "[a-zA-Z0-9_-]{1,24}",
        msg in ".*",
    ) {
        prop_assume!(!matches!(
            tag.as_str(),
            "applied" | "duplicate" | "refused" | "retry"
        ));
        let payload = serde_json::json!({
            "status": tag,
            "message": msg,
        });
        let bytes = serde_json::to_vec(&payload).unwrap();
        prop_assert!(serde_json::from_slice::<Reply>(&bytes).is_err());
    }

    #[test]
    fn prop_reply_message_variants_require_string_message(
        is_refused in any::<bool>(),
        bad_value in prop_oneof![
            Just(serde_json::Value::Null),
            any::<i64>().prop_map(|n| serde_json::json!(n)),
            any::<bool>().prop_map(|b| serde_json::json!(b)),
        ],
    ) {
        let status = if is_refused { "refused" } else { "retry" };
        let missing_msg = serde_json::to_vec(&serde_json::json!({ "status": status })).unwrap();
        prop_assert!(serde_json::from_slice::<Reply>(&missing_msg).is_err());

        let wrong_type = serde_json::to_vec(&serde_json::json!({
            "status": status,
            "message": bad_value,
        }))
        .unwrap();
        prop_assert!(serde_json::from_slice::<Reply>(&wrong_type).is_err());
    }

    #[test]
    fn prop_reply_for_id_env_ingress_refuses_corrupt_units_without_routing(
        unit in prop::collection::vec(any::<u8>(), 0..96),
        now_ms in any::<u64>(),
        min_tier in 0_u8..=4,
    ) {
        let routed = Arc::new(AtomicUsize::new(0));
        let routed_cb = Arc::clone(&routed);
        let mut ingress = TransportIngress::new(
            "quic",
            min_tier,
            8,
            move |_env: &CanonicalEnvelopeV1, _admitted: Admitted| {
                routed_cb.fetch_add(1, Ordering::SeqCst);
            },
        );

        let reply = reply_for_id_env_ingress(&mut ingress, &unit, now_ms, |_| false);
        match reply {
            Reply::Refused { message } => {
                prop_assert!(message.starts_with("ID-ENV ingress refused: "));
            }
            other => prop_assert!(false, "expected Reply::Refused for arbitrary bytes, got {other:?}"),
        }
        prop_assert_eq!(routed.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn reply_unit_variants_and_alpn_contract() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");

    let applied_bytes = serde_json::to_vec(&Reply::Applied).unwrap();
    let applied_val: serde_json::Value = serde_json::from_slice(&applied_bytes).unwrap();
    assert_eq!(applied_val, serde_json::json!({ "status": "applied" }));
    assert!(matches!(
        serde_json::from_slice::<Reply>(&applied_bytes).unwrap(),
        Reply::Applied
    ));

    let dup_bytes = serde_json::to_vec(&Reply::Duplicate).unwrap();
    let dup_val: serde_json::Value = serde_json::from_slice(&dup_bytes).unwrap();
    assert_eq!(dup_val, serde_json::json!({ "status": "duplicate" }));
    assert!(matches!(
        serde_json::from_slice::<Reply>(&dup_bytes).unwrap(),
        Reply::Duplicate
    ));
}
