//! Property-based tests for `id_sync::envelope_net` reply wire encoding,
//! protocol identifier invariants, and synchronous ID-ENV ingress error mapping
//! (`Refs #4406`, `Refs #20785`).
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side property test
//! suite executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.

use id_sync::canonical_envelope::{Admitted, CanonicalEnvelopeV1, TransportIngress};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use proptest::prelude::*;
use serde_json::json;

#[test]
fn envelope_alpn_is_versioned_utf8_protocol_id() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
    let as_str = std::str::from_utf8(ENVELOPE_ALPN);
    assert!(as_str.is_ok());
    assert!(ENVELOPE_ALPN.starts_with(b"/"));
}

proptest! {
    #[test]
    fn reply_json_round_trip_preserves_variant_and_message(
        variant in 0_u8..4_u8,
        message in ".*",
    ) {
        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused {
                message: message.clone(),
            },
            _ => Reply::Retry {
                message: message.clone(),
            },
        };

        let value = serde_json::to_value(&reply);
        prop_assert!(value.is_ok());
        let Ok(value) = value else {
            return Ok(());
        };

        let expected_status = match variant {
            0 => "applied",
            1 => "duplicate",
            2 => "refused",
            _ => "retry",
        };
        prop_assert_eq!(value.get("status").and_then(serde_json::Value::as_str), Some(expected_status));

        let encoded = serde_json::to_vec(&reply);
        prop_assert!(encoded.is_ok());
        let Ok(encoded) = encoded else {
            return Ok(());
        };

        let decoded: Result<Reply, _> = serde_json::from_slice(&encoded);
        prop_assert!(decoded.is_ok());
        let Ok(decoded) = decoded else {
            return Ok(());
        };

        match (variant, decoded) {
            (0, Reply::Applied) | (1, Reply::Duplicate) => {}
            (2, Reply::Refused { message: actual }) | (_, Reply::Retry { message: actual }) => {
                prop_assert_eq!(actual, message);
            }
            (tag, other) => {
                prop_assert!(false, "variant mismatch for tag {tag}: {other:?}");
            }
        }
    }

    #[test]
    fn reply_json_rejects_unknown_status_tags(
        tag in "[a-z_]{1,24}".prop_filter("exclude valid reply statuses", |s| {
            !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry")
        }),
        message in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let payload = json!({
            "status": tag,
            "message": message,
        });
        let decoded: Result<Reply, _> = serde_json::from_value(payload);
        prop_assert!(decoded.is_err());
    }

    #[test]
    fn reply_json_rejects_missing_message_on_refused_and_retry(is_retry in any::<bool>()) {
        let status = if is_retry { "retry" } else { "refused" };
        let payload = json!({ "status": status });
        let decoded: Result<Reply, _> = serde_json::from_value(payload);
        prop_assert!(decoded.is_err());
    }

    #[test]
    fn reply_for_id_env_ingress_refuses_malformed_units_without_delivering(
        unit in prop::collection::vec(any::<u8>(), 0..256),
        now_ms in any::<u64>(),
        revoked in any::<bool>(),
        min_tier in 0_u8..=4_u8,
        max_waiting in 0_usize..=8_usize,
    ) {
        let mut delivered = 0_usize;
        let mut ingress = TransportIngress::new(
            "quic",
            min_tier,
            max_waiting,
            |_env: &CanonicalEnvelopeV1, _admitted: Admitted| {
                delivered += 1;
            },
        );

        let reply = reply_for_id_env_ingress(&mut ingress, &unit, now_ms, |_| revoked);
        prop_assert_eq!(delivered, 0);
        match reply {
            Reply::Refused { message } => {
                prop_assert!(!message.is_empty());
                prop_assert!(message.contains("ID-ENV ingress refused"));
            }
            other => {
                prop_assert!(false, "expected deterministic Reply::Refused, got {other:?}");
            }
        }
    }

    #[test]
    fn reply_debug_format_includes_variant_name(message in "[a-zA-Z0-9 _-]{0,64}") {
        prop_assert!(format!("{:?}", Reply::Applied).contains("Applied"), "condition must hold");
        prop_assert!(format!("{:?}", Reply::Duplicate).contains("Duplicate"), "condition must hold");
        let refused = Reply::Refused {
            message: message.clone(),
        };
        let retry = Reply::Retry { message };
        prop_assert!(format!("{refused:?}").contains("Refused"), "condition must hold");
        prop_assert!(format!("{retry:?}").contains("Retry"), "condition must hold");
    }
}
