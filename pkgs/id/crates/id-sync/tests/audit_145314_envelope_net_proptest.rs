//! Property-based integration tests for [`id_sync::envelope_net`] (#4406, #8794).
//!
//! Run 178 audit (`seed b204bcab66ad3810`, `base_sha d28764a486d594ea0bdd60e678935341f1f8c4a3`).
//! Verifies `Reply` tagged-JSON round-trip serialization across all four variants,
//! rejection of unknown status tags and malformed message shapes, `ENVELOPE_ALPN` and
//! `Debug` formatting stability, and deterministic refusal of arbitrary corrupt carrier
//! units by `reply_for_id_env_ingress` under both revoked and non-revoked callbacks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_sync::canonical_envelope::{Admitted, CanonicalEnvelopeV1, TransportIngress};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_reply_all_variants_json_roundtrip_and_debug_format(
        variant in 0_u8..4_u8,
        msg in "[\\PC]{0,96}",
    ) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
        prop_assert!(ENVELOPE_ALPN.starts_with(b"/"));
        prop_assert!(std::str::from_utf8(ENVELOPE_ALPN).is_ok());

        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused {
                message: msg.clone(),
            },
            _ => Reply::Retry {
                message: msg.clone(),
            },
        };

        let dbg_str = format!("{reply:?}");
        prop_assert!(!dbg_str.is_empty());

        let encoded = serde_json::to_vec(&reply).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
        let decoded: Reply = serde_json::from_slice(&encoded).unwrap();

        match (variant, decoded) {
            (0, Reply::Applied) => {
                prop_assert_eq!(value, serde_json::json!({ "status": "applied" }));
                prop_assert!(dbg_str.contains("Applied"));
            }
            (1, Reply::Duplicate) => {
                prop_assert_eq!(value, serde_json::json!({ "status": "duplicate" }));
                prop_assert!(dbg_str.contains("Duplicate"));
            }
            (2, Reply::Refused { message }) => {
                prop_assert_eq!(
                    value.get("status").and_then(serde_json::Value::as_str),
                    Some("refused")
                );
                prop_assert_eq!(
                    value.get("message").and_then(serde_json::Value::as_str),
                    Some(msg.as_str())
                );
                prop_assert_eq!(message, msg);
                prop_assert!(dbg_str.contains("Refused"));
            }
            (3, Reply::Retry { message }) => {
                prop_assert_eq!(
                    value.get("status").and_then(serde_json::Value::as_str),
                    Some("retry")
                );
                prop_assert_eq!(
                    value.get("message").and_then(serde_json::Value::as_str),
                    Some(msg.as_str())
                );
                prop_assert_eq!(message, msg);
                prop_assert!(dbg_str.contains("Retry"));
            }
            (v, other) => {
                prop_assert!(false, "variant {v} decoded to unexpected Reply: {other:?}");
            }
        }
    }

    #[test]
    fn prop_reply_rejects_unknown_status_tags_and_bad_message_shapes(
        unknown_tag in "[a-zA-Z0-9_-]{1,32}".prop_filter("not a known Reply status", |s| {
            !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry")
        }),
        is_refused in any::<bool>(),
        bad_message in prop_oneof![
            Just(serde_json::Value::Null),
            any::<i64>().prop_map(|n| serde_json::json!(n)),
            any::<bool>().prop_map(|b| serde_json::json!(b)),
            Just(serde_json::json!([])),
            Just(serde_json::json!({})),
        ],
    ) {
        let unknown_bytes = serde_json::to_vec(&serde_json::json!({
            "status": unknown_tag,
            "message": "detail",
        }))
        .unwrap();
        prop_assert!(serde_json::from_slice::<Reply>(&unknown_bytes).is_err());

        let status = if is_refused { "refused" } else { "retry" };
        let missing_msg = serde_json::to_vec(&serde_json::json!({ "status": status })).unwrap();
        prop_assert!(serde_json::from_slice::<Reply>(&missing_msg).is_err());

        let wrong_msg_type = serde_json::to_vec(&serde_json::json!({
            "status": status,
            "message": bad_message,
        }))
        .unwrap();
        prop_assert!(serde_json::from_slice::<Reply>(&wrong_msg_type).is_err());
    }

    #[test]
    fn prop_reply_for_id_env_ingress_refuses_corrupt_units_under_any_revocation(
        unit in prop::collection::vec(any::<u8>(), 0..128),
        now_ms in any::<u64>(),
        min_tier in 0_u8..=4_u8,
        max_waiting in 1_usize..=16_usize,
        revoke_all in any::<bool>(),
    ) {
        let routed = Arc::new(AtomicUsize::new(0));
        let routed_cb = Arc::clone(&routed);
        let mut ingress = TransportIngress::new(
            "quic",
            min_tier,
            max_waiting,
            move |_env: &CanonicalEnvelopeV1, _admitted: Admitted| {
                routed_cb.fetch_add(1, Ordering::SeqCst);
            },
        );

        let first = reply_for_id_env_ingress(&mut ingress, &unit, now_ms, |_| revoke_all);
        match first {
            Reply::Refused { message } => {
                prop_assert!(message.starts_with("ID-ENV ingress refused: "));
            }
            other => {
                prop_assert!(false, "expected Reply::Refused for corrupt unit, got {other:?}");
            }
        }
        prop_assert_eq!(routed.load(Ordering::SeqCst), 0);

        let second = reply_for_id_env_ingress(&mut ingress, &unit, now_ms.saturating_add(1), |_| !revoke_all);
        match second {
            Reply::Refused { message } => {
                prop_assert!(message.starts_with("ID-ENV ingress refused: "));
            }
            other => {
                prop_assert!(false, "expected Reply::Refused on repeated corrupt unit, got {other:?}");
            }
        }
        prop_assert_eq!(routed.load(Ordering::SeqCst), 0);
    }
}
