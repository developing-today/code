//! Cross-module property tests for `id_sync::envelope_net` x `id_sync::canonical_envelope`
//! x `id_sync::wire_frame` (run 20261226-090343, Refs #8794, Refs #21548).
//!
//! Exercises the live-transport `reply_for_id_env_ingress` bridge over valid signed
//! `CanonicalEnvelopeV1` carrier units across all registered carriers, verifying:
//! - Fresh admission (`Reply::Applied`) and idempotent redelivery (`Reply::Duplicate`)
//! - Revoked issuer refusal without consumer routing
//! - Carrier security-tier floor enforcement without consumer routing
//! - Out-of-order journal gap buffering (`Reply::Retry`) and ordered gap-fill draining (`Reply::Applied`)
//! - Bounded journal waiting-buffer overflow (`Reply::Retry`, never `Reply::Refused`)
//! - Validity window (`not_before_ms` / `expires_at_ms`) refusal without consumer routing
//! - Wire JSON tag and `ENVELOPE_ALPN` protocol invariants

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION,
    EnvelopeFieldsV1, IngressConsumer, JournalLinkV1, PayloadV1, ReplyRouteV1, TransportIngress,
};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply, reply_for_id_env_ingress};
use id_sync::wire_frame::FrameV1;
use id_sync::wire_frame::carrier;
use proptest::prelude::*;

const CARRIERS: [&str; 7] = ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"];
const NOT_BEFORE_MS: u64 = 1_000_000;
const EXPIRES_AT_MS: u64 = 1_700_000;
const VALID_NOW_MS: u64 = 1_200_000;

#[derive(Debug, Default)]
struct RecordingConsumer(Vec<([u8; 16], Admitted)>);

impl IngressConsumer for RecordingConsumer {
    fn consume(&mut self, envelope: &CanonicalEnvelopeV1, admitted: Admitted) {
        self.0.push((envelope.fields.envelope_id, admitted));
    }
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pubkey(seed: u8) -> [u8; 32] {
    signing_key(seed).verifying_key().to_bytes()
}

fn sample_chain() -> CapabilityChainV1 {
    let mut chain = CapabilityChainV1 {
        root_issuer: pubkey(1),
        root_scope: vec!["world.move".to_owned(), "world.read".to_owned()],
        root_expires_at_ms: 2_000_000,
        links: Vec::new(),
    };
    chain
        .delegate(
            &signing_key(1),
            pubkey(2),
            vec!["world.move".to_owned(), "world.read".to_owned()],
            1_900_000,
        )
        .unwrap();
    chain
        .delegate(
            &signing_key(2),
            pubkey(3),
            vec!["world.move".to_owned()],
            1_800_000,
        )
        .unwrap();
    chain
}

fn sample_route() -> ReplyRouteV1 {
    ReplyRouteV1 {
        adapter: "https-sse".to_owned(),
        address: b"/id/session/42/stream".to_vec(),
        min_security_tier: 2,
        correlation: Some(vec![0x42]),
    }
}

fn sample_frame() -> FrameV1 {
    FrameV1 {
        major: 1,
        minor: 0,
        kind: 2,
        flags: 0x00,
        sender: [0x33; 32],
        recipient: Some([0x44; 32]),
        stream_id: 7,
        sequence: 0,
        timestamp_ms: 1_234_567,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

fn build_action_envelope(
    envelope_id: [u8; 16],
    nonce: u64,
    payload: Vec<u8>,
) -> CanonicalEnvelopeV1 {
    let route = sample_route();
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer: pubkey(3),
        audience: AudienceV1::World([0x57; 32]),
        reply_route_hash: Some(route.hash().unwrap()),
        capability_proof: sample_chain(),
        body_kind: BodyKindV1::WorldAction,
        journal_link: None,
        not_before_ms: NOT_BEFORE_MS,
        expires_at_ms: EXPIRES_AT_MS,
        replay_nonce: nonce,
        payload: PayloadV1::Inline(payload),
    };
    fields.sign(&signing_key(3)).unwrap()
}

fn build_journal_envelope(
    envelope_id: [u8; 16],
    start_id: [u8; 32],
    prev_hash: [u8; 32],
    seq: u64,
    payload: Vec<u8>,
) -> CanonicalEnvelopeV1 {
    let route = sample_route();
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer: pubkey(3),
        audience: AudienceV1::World([0x57; 32]),
        reply_route_hash: Some(route.hash().unwrap()),
        capability_proof: sample_chain(),
        body_kind: BodyKindV1::JournalAppend,
        journal_link: Some(JournalLinkV1 {
            start_id,
            prev_hash,
            seq,
        }),
        not_before_ms: NOT_BEFORE_MS,
        expires_at_ms: EXPIRES_AT_MS,
        replay_nonce: 0,
        payload: PayloadV1::Inline(payload),
    };
    fields.sign(&signing_key(3)).unwrap()
}

fn wrap_for_carrier(envelope: &CanonicalEnvelopeV1, carrier_name: &str) -> Vec<u8> {
    let route = sample_route();
    let frame_bytes = envelope.to_frame(sample_frame(), Some(&route)).unwrap();
    let class = carrier::class_of(carrier_name).unwrap();
    carrier::wrap(class, &frame_bytes).unwrap()
}

fn carrier_strategy() -> impl Strategy<Value = &'static str> {
    (0_usize..CARRIERS.len()).prop_map(|idx| CARRIERS[idx])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_reply_for_id_env_ingress_fresh_then_duplicate_across_all_carriers(
        carrier_name in carrier_strategy(),
        id_byte in any::<u8>(),
        nonce in 1_u64..10_000_u64,
        now_ms in NOT_BEFORE_MS..=EXPIRES_AT_MS,
        payload in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let env_id = [id_byte; 16];
        let env = build_action_envelope(env_id, nonce, payload);
        let unit = wrap_for_carrier(&env, carrier_name);
        let tier = carrier::security_tier_of(carrier_name).unwrap();
        let mut transport =
            TransportIngress::new(carrier_name, tier, 4, RecordingConsumer::default());

        let first = reply_for_id_env_ingress(&mut transport, &unit, now_ms, |_| false);
        prop_assert!(matches!(first, Reply::Applied), "expected Applied, got {first:?}");
        prop_assert_eq!(transport.consumer().0.as_slice(), &[(env_id, Admitted::Fresh)]);

        let second = reply_for_id_env_ingress(&mut transport, &unit, now_ms, |_| false);
        prop_assert!(matches!(second, Reply::Duplicate), "expected Duplicate, got {second:?}");
        prop_assert_eq!(
            transport.consumer().0.as_slice(),
            &[(env_id, Admitted::Fresh), (env_id, Admitted::Duplicate)]
        );
    }

    #[test]
    fn prop_reply_for_id_env_ingress_revoked_capability_refuses_without_routing(
        carrier_name in carrier_strategy(),
        id_byte in any::<u8>(),
        nonce in 1_u64..10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let env = build_action_envelope([id_byte; 16], nonce, payload);
        let unit = wrap_for_carrier(&env, carrier_name);
        let tier = carrier::security_tier_of(carrier_name).unwrap();
        let revoked_capability = env.fields.capability_proof.cap_ids().unwrap()[0];
        let mut transport =
            TransportIngress::new(carrier_name, tier, 4, RecordingConsumer::default());

        let reply = reply_for_id_env_ingress(
            &mut transport,
            &unit,
            VALID_NOW_MS,
            |cap_id| *cap_id == revoked_capability,
        );
        match reply {
            Reply::Refused { message } => {
                prop_assert!(!message.is_empty(), "refusal message should explain reason");
            }
            other => prop_assert!(false, "expected Refused for revoked issuer, got {other:?}"),
        }
        prop_assert!(transport.consumer().0.is_empty());
    }

    #[test]
    fn prop_reply_for_id_env_ingress_carrier_tier_floor_refuses_downgrades(
        carrier_name in carrier_strategy(),
        id_byte in any::<u8>(),
        nonce in 1_u64..10_000_u64,
        extra_floor in 1_u8..=4_u8,
    ) {
        let env = build_action_envelope([id_byte; 16], nonce, b"tier-check".to_vec());
        let unit = wrap_for_carrier(&env, carrier_name);
        let tier = carrier::security_tier_of(carrier_name).unwrap();
        let required_tier = tier.saturating_add(extra_floor);
        prop_assume!(required_tier > tier);

        let mut transport =
            TransportIngress::new(carrier_name, required_tier, 4, RecordingConsumer::default());
        let reply = reply_for_id_env_ingress(&mut transport, &unit, VALID_NOW_MS, |_| false);
        prop_assert!(
            matches!(reply, Reply::Refused { .. }),
            "expected Refused when carrier tier {tier} < required {required_tier}, got {reply:?}"
        );
        prop_assert!(transport.consumer().0.is_empty());
    }

    #[test]
    fn prop_reply_for_id_env_ingress_out_of_order_journal_buffers_then_drains_in_order(
        carrier_name in carrier_strategy(),
        start_byte in any::<u8>(),
        id_base in 0_u8..=250_u8,
        p0 in prop::collection::vec(any::<u8>(), 0..=24),
        p1 in prop::collection::vec(any::<u8>(), 0..=24),
        p2 in prop::collection::vec(any::<u8>(), 0..=24),
    ) {
        let start_id = [start_byte; 32];
        let id0 = [id_base; 16];
        let id1 = [id_base.wrapping_add(1); 16];
        let id2 = [id_base.wrapping_add(2); 16];

        let e0 = build_journal_envelope(id0, start_id, [0_u8; 32], 0, p0);
        let h0 = e0.content_hash().unwrap();
        let e1 = build_journal_envelope(id1, start_id, h0, 1, p1);
        let h1 = e1.content_hash().unwrap();
        let e2 = build_journal_envelope(id2, start_id, h1, 2, p2);

        let u0 = wrap_for_carrier(&e0, carrier_name);
        let u1 = wrap_for_carrier(&e1, carrier_name);
        let u2 = wrap_for_carrier(&e2, carrier_name);

        let tier = carrier::security_tier_of(carrier_name).unwrap();
        let mut transport =
            TransportIngress::new(carrier_name, tier, 4, RecordingConsumer::default());

        let r1 = reply_for_id_env_ingress(&mut transport, &u1, VALID_NOW_MS, |_| false);
        match r1 {
            Reply::Retry { message } => prop_assert!(message.contains("buffered"), "{message}"),
            other => prop_assert!(false, "expected Retry(buffered) for seq=1, got {other:?}"),
        }
        prop_assert!(transport.consumer().0.is_empty());

        let r2 = reply_for_id_env_ingress(&mut transport, &u2, VALID_NOW_MS, |_| false);
        match r2 {
            Reply::Retry { message } => prop_assert!(message.contains("buffered"), "{message}"),
            other => prop_assert!(false, "expected Retry(buffered) for seq=2, got {other:?}"),
        }
        prop_assert!(transport.consumer().0.is_empty());

        let r0 = reply_for_id_env_ingress(&mut transport, &u0, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(r0, Reply::Applied), "expected Applied on gap fill, got {r0:?}");
        prop_assert_eq!(
            transport.consumer().0.as_slice(),
            &[
                (id0, Admitted::Fresh),
                (id1, Admitted::Fresh),
                (id2, Admitted::Fresh),
            ]
        );
    }

    #[test]
    fn prop_reply_for_id_env_ingress_buffer_full_returns_retry_not_refused(
        carrier_name in carrier_strategy(),
        limit in 0_usize..=3_usize,
        start_byte in any::<u8>(),
    ) {
        let start_id = [start_byte; 32];
        let tier = carrier::security_tier_of(carrier_name).unwrap();
        let mut transport =
            TransportIngress::new(carrier_name, tier, limit, RecordingConsumer::default());

        for idx in 0..limit {
            let seq = (idx as u64) + 1;
            let id = [idx as u8; 16];
            let env = build_journal_envelope(id, start_id, [0x99; 32], seq, vec![idx as u8]);
            let unit = wrap_for_carrier(&env, carrier_name);
            let reply = reply_for_id_env_ingress(&mut transport, &unit, VALID_NOW_MS, |_| false);
            prop_assert!(
                matches!(reply, Reply::Retry { .. }),
                "expected Retry while filling waiting buffer, got {reply:?}"
            );
        }

        let overflow_seq = (limit as u64) + 1;
        let overflow_env =
            build_journal_envelope([0xFE; 16], start_id, [0x88; 32], overflow_seq, vec![0xFE]);
        let overflow_unit = wrap_for_carrier(&overflow_env, carrier_name);
        let overflow_reply =
            reply_for_id_env_ingress(&mut transport, &overflow_unit, VALID_NOW_MS, |_| false);
        match overflow_reply {
            Reply::Retry { message } => {
                prop_assert!(message.contains("full"), "expected full-buffer retry, got {message}");
            }
            other => prop_assert!(false, "expected Retry(full), got {other:?}"),
        }
        prop_assert!(transport.consumer().0.is_empty());
    }

    #[test]
    fn prop_reply_for_id_env_ingress_outside_validity_window_refuses_without_routing(
        carrier_name in carrier_strategy(),
        id_byte in any::<u8>(),
        nonce in 1_u64..10_000_u64,
        outside_now in prop_oneof![
            0_u64..NOT_BEFORE_MS,
            (EXPIRES_AT_MS + 1)..=2_500_000_u64,
        ],
    ) {
        let env = build_action_envelope([id_byte; 16], nonce, b"window".to_vec());
        let unit = wrap_for_carrier(&env, carrier_name);
        let tier = carrier::security_tier_of(carrier_name).unwrap();
        let mut transport =
            TransportIngress::new(carrier_name, tier, 4, RecordingConsumer::default());

        let reply = reply_for_id_env_ingress(&mut transport, &unit, outside_now, |_| false);
        prop_assert!(
            matches!(reply, Reply::Refused { .. }),
            "expected Refused at now_ms={outside_now}, got {reply:?}"
        );
        prop_assert!(transport.consumer().0.is_empty());
    }

    #[test]
    fn prop_reply_json_tag_contract_and_alpn_invariants(
        msg in ".{0,96}",
        kind in 0_u8..4_u8,
    ) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");

        let reply = match kind {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused { message: msg.clone() },
            _ => Reply::Retry { message: msg.clone() },
        };

        let val = serde_json::to_value(&reply).unwrap();
        let obj = val.as_object().unwrap();
        match kind {
            0 => {
                prop_assert_eq!(obj.get("status").and_then(|v| v.as_str()), Some("applied"));
                prop_assert!(!obj.contains_key("message"));
            }
            1 => {
                prop_assert_eq!(obj.get("status").and_then(|v| v.as_str()), Some("duplicate"));
                prop_assert!(!obj.contains_key("message"));
            }
            2 => {
                prop_assert_eq!(obj.get("status").and_then(|v| v.as_str()), Some("refused"));
                prop_assert_eq!(obj.get("message").and_then(|v| v.as_str()), Some(msg.as_str()));
            }
            _ => {
                prop_assert_eq!(obj.get("status").and_then(|v| v.as_str()), Some("retry"));
                prop_assert_eq!(obj.get("message").and_then(|v| v.as_str()), Some(msg.as_str()));
            }
        }

        let wire = serde_json::to_vec(&reply).unwrap();
        let decoded: Reply = serde_json::from_slice(&wire).unwrap();
        match (kind, decoded) {
            (0, Reply::Applied) | (1, Reply::Duplicate) => {}
            (2, Reply::Refused { message }) | (3, Reply::Retry { message }) => {
                prop_assert_eq!(message, msg);
            }
            (_, other) => prop_assert!(false, "variant mismatch after roundtrip: {other:?}"),
        }
    }
}
