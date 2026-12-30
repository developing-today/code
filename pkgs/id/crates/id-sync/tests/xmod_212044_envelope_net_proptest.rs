//! Property-based tests for `id_sync::envelope_net` (`Reply` wire codec,
//! `ENVELOPE_ALPN`, and `reply_for_id_env_ingress` verdict/retry/refusal
//! mapping).
//!
//! Producer batch `id-sync-xmod-212044-envelope-net-proptest-v1`.

#![forbid(unsafe_code)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION,
    EnvelopeFieldsV1, IngressConsumer, JournalLinkV1, PayloadV1, TransportIngress,
};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use id_sync::wire_frame::FrameV1;
use id_sync::wire_frame::carrier::{self, CarrierClass};
use proptest::prelude::*;

#[derive(Debug, Default)]
struct RecordingConsumer {
    events: Vec<([u8; 16], Admitted)>,
}

impl IngressConsumer for RecordingConsumer {
    fn consume(&mut self, envelope: &CanonicalEnvelopeV1, admitted: Admitted) {
        self.events.push((envelope.fields.envelope_id, admitted));
    }
}

fn build_signed_unit(
    key_seed: [u8; 32],
    envelope_id: [u8; 16],
    world_id: [u8; 32],
    nonce: u64,
    not_before_ms: u64,
    expires_at_ms: u64,
    journal_link: Option<JournalLinkV1>,
    payload: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let signing_key = SigningKey::from_bytes(&key_seed);
    let issuer = signing_key.verifying_key().to_bytes();
    let body_kind = if journal_link.is_some() {
        BodyKindV1::JournalAppend
    } else {
        BodyKindV1::WorldAction
    };
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer,
        audience: AudienceV1::World(world_id),
        reply_route_hash: None,
        capability_proof: CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world.move".to_owned()],
            root_expires_at_ms: 0,
            links: Vec::new(),
        },
        body_kind,
        journal_link,
        not_before_ms,
        expires_at_ms,
        replay_nonce: nonce,
        payload: PayloadV1::Inline(payload),
    };
    let signed = fields
        .sign(&signing_key)
        .map_err(|err| format!("sign failed: {err}"))?;
    let frame = FrameV1 {
        major: 1,
        minor: 0,
        kind: 2,
        flags: 0,
        sender: issuer,
        recipient: None,
        stream_id: 1,
        sequence: 0,
        timestamp_ms: not_before_ms,
        extensions: Vec::new(),
        payload: Vec::new(),
    };
    let frame_bytes = signed
        .to_frame(frame, None)
        .map_err(|err| format!("to_frame failed: {err}"))?;
    carrier::wrap(CarrierClass::Stream, &frame_bytes)
        .map_err(|err| format!("carrier wrap failed: {err}"))
}

fn quic_tier() -> Result<u8, String> {
    carrier::security_tier_of("quic")
        .ok_or_else(|| "quic carrier missing from registry".to_owned())
}

#[test]
fn envelope_alpn_constant_is_version_1_wire_id() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
    assert!(ENVELOPE_ALPN.is_ascii());
}

proptest! {
    #[test]
    fn prop_reply_json_round_trip_preserves_status_tag_and_message(
        variant in 0_u8..4_u8,
        msg in ".*",
    ) {
        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused { message: msg.clone() },
            _ => Reply::Retry { message: msg.clone() },
        };

        let encoded = serde_json::to_vec(&reply)
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let value: serde_json::Value = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("value parse failed: {err}")))?;
        let decoded: Reply = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;

        match (variant, decoded) {
            (0, Reply::Applied) => {
                prop_assert_eq!(value.get("status").and_then(serde_json::Value::as_str), Some("applied"));
                prop_assert!(value.get("message").is_none());
            }
            (1, Reply::Duplicate) => {
                prop_assert_eq!(value.get("status").and_then(serde_json::Value::as_str), Some("duplicate"));
                prop_assert!(value.get("message").is_none());
            }
            (2, Reply::Refused { message }) => {
                prop_assert_eq!(value.get("status").and_then(serde_json::Value::as_str), Some("refused"));
                prop_assert_eq!(value.get("message").and_then(serde_json::Value::as_str), Some(msg.as_str()));
                prop_assert_eq!(message, msg);
            }
            (3, Reply::Retry { message }) => {
                prop_assert_eq!(value.get("status").and_then(serde_json::Value::as_str), Some("retry"));
                prop_assert_eq!(value.get("message").and_then(serde_json::Value::as_str), Some(msg.as_str()));
                prop_assert_eq!(message, msg);
            }
            other => {
                return Err(TestCaseError::fail(format!("unexpected variant/reply pair: {other:?}")));
            }
        }
    }

    #[test]
    fn prop_reply_rejects_unknown_status_and_missing_message(
        bad_status in "[a-z_]{1,24}".prop_filter(
            "must not be a valid Reply status tag",
            |s| !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry"),
        ),
        msg in "[a-zA-Z0-9 ]{0,32}",
    ) {
        let unknown_json = serde_json::json!({
            "status": bad_status,
            "message": msg,
        });
        let unknown_res = serde_json::from_value::<Reply>(unknown_json);
        prop_assert!(unknown_res.is_err());

        let missing_refused = serde_json::from_str::<Reply>(r#"{"status":"refused"}"#);
        prop_assert!(missing_refused.is_err());

        let missing_retry = serde_json::from_str::<Reply>(r#"{"status":"retry"}"#);
        prop_assert!(missing_retry.is_err());
    }

    #[test]
    fn prop_id_env_ingress_fresh_then_duplicate_reply_and_consumer_routing(
        key_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        nonce in 1_u64..100_000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let now_ms = 1_500_000_u64;
        let unit = build_signed_unit(
            key_seed,
            envelope_id,
            world_id,
            nonce,
            1_000_000,
            2_000_000,
            None,
            payload,
        )
        .map_err(TestCaseError::fail)?;

        let tier = quic_tier().map_err(TestCaseError::fail)?;
        let mut transport = TransportIngress::new("quic", tier, 4, RecordingConsumer::default());

        let first = reply_for_id_env_ingress(&mut transport, &unit, now_ms, |_| false);
        prop_assert!(matches!(first, Reply::Applied));
        prop_assert_eq!(transport.consumer().events.as_slice(), &[(envelope_id, Admitted::Fresh)]);

        let second = reply_for_id_env_ingress(&mut transport, &unit, now_ms, |_| false);
        prop_assert!(matches!(second, Reply::Duplicate));
        prop_assert_eq!(
            transport.consumer().events.as_slice(),
            &[
                (envelope_id, Admitted::Fresh),
                (envelope_id, Admitted::Duplicate),
            ]
        );
    }

    #[test]
    fn prop_id_env_ingress_revoked_or_expired_is_refused_without_consumer_call(
        key_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        nonce in 1_u64..100_000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        is_revoked in any::<bool>(),
    ) {
        let expires_at_ms = 2_000_000_u64;
        let unit = build_signed_unit(
            key_seed,
            envelope_id,
            world_id,
            nonce,
            1_000_000,
            expires_at_ms,
            None,
            payload,
        )
        .map_err(TestCaseError::fail)?;

        let tier = quic_tier().map_err(TestCaseError::fail)?;
        let mut transport = TransportIngress::new("quic", tier, 4, RecordingConsumer::default());

        let now_ms = if is_revoked { 1_500_000 } else { expires_at_ms + 1 };
        let reply = reply_for_id_env_ingress(&mut transport, &unit, now_ms, |_| is_revoked);

        match reply {
            Reply::Refused { message } => {
                prop_assert!(message.starts_with("ID-ENV ingress refused:"));
            }
            other => {
                return Err(TestCaseError::fail(format!("expected Reply::Refused, got {other:?}")));
            }
        }
        prop_assert!(transport.consumer().events.is_empty());
    }

    #[test]
    fn prop_id_env_ingress_journal_gap_is_retryable_for_buffered_and_full_states(
        key_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
        prev_hash in any::<[u8; 32]>(),
        seq in 1_u64..1000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let gap_link = JournalLinkV1 {
            start_id,
            prev_hash,
            seq,
        };
        let unit = build_signed_unit(
            key_seed,
            envelope_id,
            world_id,
            0,
            1_000_000,
            2_000_000,
            Some(gap_link),
            payload,
        )
        .map_err(TestCaseError::fail)?;

        let tier = quic_tier().map_err(TestCaseError::fail)?;

        let mut buffered = TransportIngress::new("quic", tier, 4, RecordingConsumer::default());
        let buffered_reply = reply_for_id_env_ingress(&mut buffered, &unit, 1_500_000, |_| false);
        match buffered_reply {
            Reply::Retry { message } => {
                prop_assert!(message.contains("ID-ENV journal gap buffered"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected buffered Reply::Retry, got {other:?}"
                )));
            }
        }
        prop_assert!(buffered.consumer().events.is_empty());

        let mut full = TransportIngress::new("quic", tier, 0, RecordingConsumer::default());
        let full_reply = reply_for_id_env_ingress(&mut full, &unit, 1_500_000, |_| false);
        match full_reply {
            Reply::Retry { message } => {
                prop_assert!(message.contains("ID-ENV journal waiting buffer is full"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected full-buffer Reply::Retry, got {other:?}"
                )));
            }
        }
        prop_assert!(full.consumer().events.is_empty());
    }

    #[test]
    fn prop_id_env_ingress_malformed_unit_is_refused_without_consumer_call(
        garbage in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let tier = quic_tier().map_err(TestCaseError::fail)?;
        let mut transport = TransportIngress::new("quic", tier, 4, RecordingConsumer::default());

        let reply = reply_for_id_env_ingress(&mut transport, &garbage, 1_500_000, |_| false);
        match reply {
            Reply::Refused { message } => {
                prop_assert!(message.starts_with("ID-ENV ingress refused:"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Reply::Refused for malformed unit, got {other:?}"
                )));
            }
        }
        prop_assert!(transport.consumer().events.is_empty());
    }
}
