//! Property-based tests for `id_sync::envelope_net` (`Reply` tagged JSON wire
//! representation, unknown/malformed tag rejection, `ENVELOPE_ALPN` constant,
//! and deterministic `reply_for_id_env_ingress` refusal of invalid carrier units).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::canonical_envelope::{Admitted, CanonicalEnvelopeV1, TransportIngress};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use proptest::prelude::*;

fn arb_reply() -> impl Strategy<Value = Reply> {
    prop_oneof![
        any::<bool>().prop_map(|_| Reply::Applied),
        any::<bool>().prop_map(|_| Reply::Duplicate),
        "[ -~]{0,120}".prop_map(|message| Reply::Refused { message }),
        "[ -~]{0,120}".prop_map(|message| Reply::Retry { message }),
    ]
}

fn reply_status(reply: &Reply) -> &'static str {
    match reply {
        Reply::Applied => "applied",
        Reply::Duplicate => "duplicate",
        Reply::Refused { .. } => "refused",
        Reply::Retry { .. } => "retry",
    }
}

proptest! {
    #[test]
    fn reply_json_roundtrip_preserves_status_and_message(reply in arb_reply()) {
        let value = serde_json::to_value(&reply).unwrap();
        prop_assert_eq!(value["status"].as_str(), Some(reply_status(&reply)));

        let encoded = serde_json::to_vec(&reply).unwrap();
        let decoded: Reply = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(reply_status(&decoded), reply_status(&reply));

        match (&reply, &decoded) {
            (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => {}
            (Reply::Refused { message: a }, Reply::Refused { message: b })
            | (Reply::Retry { message: a }, Reply::Retry { message: b }) => {
                prop_assert_eq!(a, b);
            }
            _ => prop_assert!(false, "decoded reply variant diverged"),
        }
    }

    #[test]
    fn reply_rejects_unknown_status_tags(
        bad_status in "[a-z_]{1,20}".prop_filter(
            "must not be a valid status",
            |s| !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry"),
        ),
    ) {
        let json = serde_json::json!({ "status": bad_status });
        prop_assert!(serde_json::from_value::<Reply>(json).is_err());
    }

    #[test]
    fn reply_for_id_env_ingress_refuses_garbage_carrier_units(
        unit in prop::collection::vec(any::<u8>(), 0..=128),
        now_ms in any::<u64>(),
    ) {
        let mut consumed = 0_usize;
        let mut ingress = TransportIngress::new(
            "quic",
            0,
            8,
            |_env: &CanonicalEnvelopeV1, _admitted: Admitted| {
                consumed += 1;
            },
        );
        let reply = reply_for_id_env_ingress(&mut ingress, &unit, now_ms, |_| false);
        match reply {
            Reply::Refused { message } => {
                prop_assert!(message.starts_with("ID-ENV ingress refused:"));
            }
            other => {
                prop_assert!(
                    false,
                    "expected deterministic Refused for invalid carrier bytes, got {other:?}"
                );
            }
        }
        prop_assert_eq!(consumed, 0);
    }
}

#[test]
fn envelope_alpn_and_missing_message_rejection() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");

    // Refused and Retry require a `message` field.
    assert!(serde_json::from_str::<Reply>(r#"{"status":"refused"}"#).is_err());
    assert!(serde_json::from_str::<Reply>(r#"{"status":"retry"}"#).is_err());

    // Applied and Duplicate decode cleanly with only `status`.
    assert!(matches!(
        serde_json::from_str::<Reply>(r#"{"status":"applied"}"#).unwrap(),
        Reply::Applied
    ));
    assert!(matches!(
        serde_json::from_str::<Reply>(r#"{"status":"duplicate"}"#).unwrap(),
        Reply::Duplicate
    ));
}
