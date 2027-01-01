//! Property-based tests for `id_sync::envelope_net` reply wire encoding,
//! protocol identifier contract, and fail-closed ID-ENV ingress routing.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_sync::canonical_envelope::{Admitted, CanonicalEnvelopeV1, TransportIngress};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use proptest::prelude::*;

#[test]
fn envelope_alpn_and_unit_reply_variants_preserve_wire_contract() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
    assert_eq!(std::str::from_utf8(ENVELOPE_ALPN), Ok("/id-envelope/1"));

    let applied = serde_json::to_vec(&Reply::Applied);
    assert!(applied.is_ok());
    if let Ok(bytes) = applied {
        let decoded = serde_json::from_slice::<Reply>(&bytes);
        assert!(matches!(decoded, Ok(Reply::Applied)));
        let value = serde_json::from_slice::<serde_json::Value>(&bytes);
        assert_eq!(value.ok(), Some(serde_json::json!({ "status": "applied" })));
    }

    let duplicate = serde_json::to_vec(&Reply::Duplicate);
    assert!(duplicate.is_ok());
    if let Ok(bytes) = duplicate {
        let decoded = serde_json::from_slice::<Reply>(&bytes);
        assert!(matches!(decoded, Ok(Reply::Duplicate)));
        let value = serde_json::from_slice::<serde_json::Value>(&bytes);
        assert_eq!(
            value.ok(),
            Some(serde_json::json!({ "status": "duplicate" }))
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reply_refused_and_retry_round_trip_with_exact_tag_and_message(
        message in "[ -~]{0,160}",
    ) {
        let refused_bytes = serde_json::to_vec(&Reply::Refused {
            message: message.clone(),
        });
        prop_assert!(refused_bytes.is_ok());
        if let Ok(bytes) = refused_bytes {
            let decoded = serde_json::from_slice::<Reply>(&bytes);
            prop_assert!(matches!(
                decoded,
                Ok(Reply::Refused { message: ref m }) if m == &message
            ), "expected Refused reply with exact message");
            let val = serde_json::from_slice::<serde_json::Value>(&bytes);
            prop_assert_eq!(
                val.ok(),
                Some(serde_json::json!({ "status": "refused", "message": message }))
            );
        }

        let retry_bytes = serde_json::to_vec(&Reply::Retry {
            message: message.clone(),
        });
        prop_assert!(retry_bytes.is_ok());
        if let Ok(bytes) = retry_bytes {
            let decoded = serde_json::from_slice::<Reply>(&bytes);
            prop_assert!(matches!(
                decoded,
                Ok(Reply::Retry { message: ref m }) if m == &message
            ), "expected Retry reply with exact message");
            let val = serde_json::from_slice::<serde_json::Value>(&bytes);
            prop_assert_eq!(
                val.ok(),
                Some(serde_json::json!({ "status": "retry", "message": message }))
            );
        }
    }

    #[test]
    fn reply_rejects_unknown_status_tags_and_missing_message_fields(
        tag in "[a-z_]{1,24}",
        non_string in any::<i64>(),
    ) {
        prop_assume!(tag != "applied" && tag != "duplicate" && tag != "refused" && tag != "retry");

        let unknown = serde_json::json!({ "status": tag, "message": "info" });
        prop_assert!(serde_json::from_value::<Reply>(unknown).is_err());

        let missing_refused = serde_json::json!({ "status": "refused" });
        prop_assert!(serde_json::from_value::<Reply>(missing_refused).is_err());

        let missing_retry = serde_json::json!({ "status": "retry" });
        prop_assert!(serde_json::from_value::<Reply>(missing_retry).is_err());

        let bad_type_refused = serde_json::json!({ "status": "refused", "message": non_string });
        prop_assert!(serde_json::from_value::<Reply>(bad_type_refused).is_err());

        let bad_type_retry = serde_json::json!({ "status": "retry", "message": non_string });
        prop_assert!(serde_json::from_value::<Reply>(bad_type_retry).is_err());
    }

    #[test]
    fn reply_for_id_env_ingress_refuses_corrupt_units_without_routing(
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
        prop_assert!(matches!(
            reply,
            Reply::Refused { ref message } if message.starts_with("ID-ENV ingress refused: ")
        ), "expected Refused reply with ingress prefix");
        prop_assert_eq!(routed.load(Ordering::SeqCst), 0);
    }
}
