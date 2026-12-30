//! Integration property-based tests for [`id_sync::envelope_net`].
//!
//! Audited source: `pkgs/id/crates/id-sync/src/envelope_net.rs` (`Refs #8794`).
//! Run telemetry: model `Gemini` (generic runtime identifier),
//! UTC `2026-12-30T01:00:21Z`, local `2026-12-29T19:00:21-06:00`,
//! seed prefix `1e0ec5c249f846ac` (Rank #1 of 11 unlocked non-recent modules).

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_sync::canonical_envelope::{
    Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION,
    EnvelopeFieldsV1, IngressConsumer, JournalLinkV1, PayloadV1, ReplyRouteV1, TransportIngress,
};
use id_sync::envelope_net::{
    ENVELOPE_ALPN, EnvelopeBoundaryGate, EnvelopeProtocol, Reply, reply_for_id_env_ingress,
};
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope::Envelope;
use id_sync::host::{Availability, EnvelopeReceived, SessionHost};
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

/// Local stand-in for production's UnreachedHost: host.rs:115 keeps that
/// type `#[cfg(test)] pub(crate)` (unit-test support inside the crate), so
/// an integration test cannot import it. Same contract — any call panics —
/// following the local-host idiom of tests/host_contract.rs (BusyHost).
#[derive(Clone, Debug)]
struct UnreachedHost;

#[allow(clippy::panic, clippy::unused_async_trait_impl)]
impl SessionHost for UnreachedHost {
    async fn receive_envelope(
        &self,
        _envelope: Envelope,
    ) -> Result<Availability<Option<EnvelopeReceived>>, anyhow::Error> {
        panic!("a refused envelope reached the host")
    }

    async fn receive_artifact(
        &self,
        _artifact: SignedArtifact,
    ) -> Result<Availability<Option<Stored>>, anyhow::Error> {
        panic!("a refused artifact reached the host")
    }

    async fn read_artifacts(
        &self,
        _account: String,
        _after: u64,
    ) -> Result<Availability<Vec<SignedArtifact>>, anyhow::Error> {
        panic!("a refused read reached the host")
    }
}

#[derive(Debug)]
struct StaticAllowGate;

impl EnvelopeBoundaryGate for StaticAllowGate {
    fn check_envelope(&self, _subject: &str, _world: Option<&str>) -> FrameworkOutcome {
        FrameworkOutcome::Allow
    }
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pubkey(seed: u8) -> [u8; 32] {
    signing_key(seed).verifying_key().to_bytes()
}

fn sample_chain() -> Result<CapabilityChainV1, String> {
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
        .map_err(|e| format!("delegate 1->2 failed: {e}"))?;
    chain
        .delegate(
            &signing_key(2),
            pubkey(3),
            vec!["world.move".to_owned()],
            1_800_000,
        )
        .map_err(|e| format!("delegate 2->3 failed: {e}"))?;
    Ok(chain)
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
    not_before_ms: u64,
    expires_at_ms: u64,
    payload: Vec<u8>,
) -> Result<CanonicalEnvelopeV1, String> {
    let route = sample_route();
    let route_hash = route
        .hash()
        .map_err(|e| format!("route hash failed: {e}"))?;
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer: pubkey(3),
        audience: AudienceV1::World([0x57; 32]),
        reply_route_hash: Some(route_hash),
        capability_proof: sample_chain()?,
        body_kind: BodyKindV1::WorldAction,
        journal_link: None,
        not_before_ms,
        expires_at_ms,
        replay_nonce: nonce,
        payload: PayloadV1::Inline(payload),
    };
    fields
        .sign(&signing_key(3))
        .map_err(|e| format!("sign action envelope failed: {e}"))
}

fn build_journal_envelope(
    envelope_id: [u8; 16],
    start_id: [u8; 32],
    prev_hash: [u8; 32],
    seq: u64,
    payload: Vec<u8>,
) -> Result<CanonicalEnvelopeV1, String> {
    let route = sample_route();
    let route_hash = route
        .hash()
        .map_err(|e| format!("route hash failed: {e}"))?;
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer: pubkey(3),
        audience: AudienceV1::World([0x57; 32]),
        reply_route_hash: Some(route_hash),
        capability_proof: sample_chain()?,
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
    fields
        .sign(&signing_key(3))
        .map_err(|e| format!("sign journal envelope failed: {e}"))
}

fn wrap_for_carrier(envelope: &CanonicalEnvelopeV1, carrier_name: &str) -> Result<Vec<u8>, String> {
    let route = sample_route();
    let frame_bytes = envelope
        .to_frame(sample_frame(), Some(&route))
        .map_err(|e| format!("to_frame failed: {e}"))?;
    let class = carrier::class_of(carrier_name)
        .ok_or_else(|| format!("unknown carrier {carrier_name}"))?;
    carrier::wrap(class, &frame_bytes).map_err(|e| format!("carrier wrap failed: {e}"))
}

fn reply_strategy() -> impl Strategy<Value = Reply> {
    prop_oneof![
        Just(0_u8).prop_map(|_| Reply::Applied),
        Just(1_u8).prop_map(|_| Reply::Duplicate),
        "\\PC{0,160}".prop_map(|message| Reply::Refused { message }),
        "\\PC{0,160}".prop_map(|message| Reply::Retry { message }),
    ]
}

fn carrier_strategy() -> impl Strategy<Value = &'static str> {
    (0_usize..CARRIERS.len()).prop_map(|idx| CARRIERS[idx])
}

#[test]
fn envelope_alpn_and_protocol_builder_invariants() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");

    let bare = EnvelopeProtocol::new(UnreachedHost);
    let cloned = bare.clone();
    assert!(format!("{cloned:?}").contains("EnvelopeProtocol"));

    let gated = bare.with_boundary_gate(Arc::new(StaticAllowGate));
    let gated_debug = format!("{gated:?}");
    assert!(gated_debug.contains("EnvelopeProtocol"));
    assert!(gated_debug.contains("StaticAllowGate"));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `Reply` JSON serialization emits the exact snake_case `"status"` tag,
    /// omits `"message"` on unit variants, round-trips arbitrary UTF-8 payloads,
    /// and formats its variant name via `Debug`.
    #[test]
    fn reply_json_tag_and_message_roundtrip(reply in reply_strategy()) {
        let Ok(value) = serde_json::to_value(&reply) else {
            return Err(TestCaseError::fail("Reply failed to serialize to serde_json::Value"));
        };
        let expected_tag = match &reply {
            Reply::Applied => "applied",
            Reply::Duplicate => "duplicate",
            Reply::Refused { .. } => "refused",
            Reply::Retry { .. } => "retry",
        };
        prop_assert_eq!(
            value.get("status").and_then(serde_json::Value::as_str),
            Some(expected_tag)
        );

        match &reply {
            Reply::Applied | Reply::Duplicate => {
                prop_assert!(value.get("message").is_none());
            }
            Reply::Refused { message } | Reply::Retry { message } => {
                prop_assert_eq!(
                    value.get("message").and_then(serde_json::Value::as_str),
                    Some(message.as_str())
                );
            }
        }

        let Ok(bytes) = serde_json::to_vec(&reply) else {
            return Err(TestCaseError::fail("Reply failed to serialize to JSON bytes"));
        };
        let Ok(decoded) = serde_json::from_slice::<Reply>(&bytes) else {
            return Err(TestCaseError::fail("Reply failed to deserialize from JSON bytes"));
        };

        match (&reply, &decoded) {
            (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => {}
            (Reply::Refused { message: a }, Reply::Refused { message: b })
            | (Reply::Retry { message: a }, Reply::Retry { message: b }) => {
                prop_assert_eq!(a, b);
            }
            _ => {
                return Err(TestCaseError::fail(format!(
                    "decoded Reply variant mismatch: {reply:?} vs {decoded:?}"
                )));
            }
        }

        let rendered = format!("{reply:?}");
        let expected_variant = match &reply {
            Reply::Applied => "Applied",
            Reply::Duplicate => "Duplicate",
            Reply::Refused { .. } => "Refused",
            Reply::Retry { .. } => "Retry",
        };
        prop_assert!(rendered.contains(expected_variant));
    }

    /// Unknown `"status"` tags and `refused`/`retry` objects missing a string
    /// `"message"` field are deterministically rejected.
    #[test]
    fn reply_rejects_unknown_status_and_missing_message(
        bad_status in "[a-z0-9_-]{1,24}".prop_filter(
            "must not be a valid Reply status",
            |s| !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry"),
        ),
        bad_num in any::<i64>(),
    ) {
        let unknown = serde_json::json!({ "status": bad_status }).to_string();
        prop_assert!(serde_json::from_str::<Reply>(&unknown).is_err());

        let refused_no_msg = r#"{"status":"refused"}"#;
        let retry_no_msg = r#"{"status":"retry"}"#;
        prop_assert!(serde_json::from_str::<Reply>(refused_no_msg).is_err());
        prop_assert!(serde_json::from_str::<Reply>(retry_no_msg).is_err());

        let wrong_type = serde_json::json!({ "status": "retry", "message": bad_num }).to_string();
        prop_assert!(serde_json::from_str::<Reply>(&wrong_type).is_err());
    }

    /// Fresh valid carrier units return `Reply::Applied`, identical redeliveries
    /// return `Reply::Duplicate`, higher nonces advance cleanly, and regressed
    /// nonces are deterministically refused without reaching the consumer.
    #[test]
    fn id_env_ingress_fresh_duplicate_and_nonce_regression(
        carrier_name in carrier_strategy(),
        id1 in any::<[u8; 16]>(),
        id2 in any::<[u8; 16]>(),
        id3 in any::<[u8; 16]>(),
        n1 in 2_u64..10_000,
        delta in 1_u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(id1 != id2 && id2 != id3 && id1 != id3);
        let n2 = n1.saturating_add(delta);
        let n_regressed = n1.saturating_sub(1);

        let Ok(env1) = build_action_envelope(id1, n1, NOT_BEFORE_MS, EXPIRES_AT_MS, payload.clone()) else {
            return Err(TestCaseError::fail("failed to build env1"));
        };
        let Ok(env2) = build_action_envelope(id2, n2, NOT_BEFORE_MS, EXPIRES_AT_MS, payload.clone()) else {
            return Err(TestCaseError::fail("failed to build env2"));
        };
        let Ok(env_regressed) = build_action_envelope(id3, n_regressed, NOT_BEFORE_MS, EXPIRES_AT_MS, payload) else {
            return Err(TestCaseError::fail("failed to build env_regressed"));
        };

        let Ok(unit1) = wrap_for_carrier(&env1, carrier_name) else {
            return Err(TestCaseError::fail("failed to wrap unit1"));
        };
        let Ok(unit2) = wrap_for_carrier(&env2, carrier_name) else {
            return Err(TestCaseError::fail("failed to wrap unit2"));
        };
        let Ok(unit_regressed) = wrap_for_carrier(&env_regressed, carrier_name) else {
            return Err(TestCaseError::fail("failed to wrap unit_regressed"));
        };

        let mut ingress = TransportIngress::new(carrier_name, 0, 8, RecordingConsumer::default());

        let r1 = reply_for_id_env_ingress(&mut ingress, &unit1, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(r1, Reply::Applied), "expected the asserted reply variant");;
        prop_assert_eq!(ingress.consumer().0.as_slice(), &[(id1, Admitted::Fresh)]);

        let r1_dup = reply_for_id_env_ingress(&mut ingress, &unit1, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(r1_dup, Reply::Duplicate), "expected the asserted reply variant");;
        prop_assert_eq!(
            ingress.consumer().0.as_slice(),
            &[(id1, Admitted::Fresh), (id1, Admitted::Duplicate)]
        );

        let r2 = reply_for_id_env_ingress(&mut ingress, &unit2, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(r2, Reply::Applied), "expected the asserted reply variant");;
        prop_assert_eq!(ingress.consumer().0.len(), 3);

        let r_regressed = reply_for_id_env_ingress(&mut ingress, &unit_regressed, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(r_regressed, Reply::Refused { .. }), "expected the asserted reply variant");;
        prop_assert_eq!(ingress.consumer().0.len(), 3);
    }

    /// Out-of-order journal entries buffer with `Reply::Retry` without invoking
    /// the consumer, then drain in strict journal order with `Reply::Applied`
    /// once genesis arrives; replaying any drained entry returns `Reply::Duplicate`.
    #[test]
    fn id_env_ingress_journal_out_of_order_buffers_and_drains_in_order(
        carrier_name in carrier_strategy(),
        start_id in any::<[u8; 32]>(),
        id0 in any::<[u8; 16]>(),
        id1 in any::<[u8; 16]>(),
        id2 in any::<[u8; 16]>(),
        p0 in prop::collection::vec(any::<u8>(), 0..32),
        p1 in prop::collection::vec(any::<u8>(), 0..32),
        p2 in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(id0 != id1 && id1 != id2 && id0 != id2);

        let Ok(e0) = build_journal_envelope(id0, start_id, [0_u8; 32], 0, p0) else {
            return Err(TestCaseError::fail("failed to build e0"));
        };
        let Ok(h0) = e0.content_hash() else {
            return Err(TestCaseError::fail("failed to hash e0"));
        };
        let Ok(e1) = build_journal_envelope(id1, start_id, h0, 1, p1) else {
            return Err(TestCaseError::fail("failed to build e1"));
        };
        let Ok(h1) = e1.content_hash() else {
            return Err(TestCaseError::fail("failed to hash e1"));
        };
        let Ok(e2) = build_journal_envelope(id2, start_id, h1, 2, p2) else {
            return Err(TestCaseError::fail("failed to build e2"));
        };

        let Ok(u0) = wrap_for_carrier(&e0, carrier_name) else {
            return Err(TestCaseError::fail("failed to wrap u0"));
        };
        let Ok(u1) = wrap_for_carrier(&e1, carrier_name) else {
            return Err(TestCaseError::fail("failed to wrap u1"));
        };
        let Ok(u2) = wrap_for_carrier(&e2, carrier_name) else {
            return Err(TestCaseError::fail("failed to wrap u2"));
        };

        let mut ingress = TransportIngress::new(carrier_name, 0, 8, RecordingConsumer::default());

        let r2 = reply_for_id_env_ingress(&mut ingress, &u2, VALID_NOW_MS, |_| false);
        match r2 {
            Reply::Retry { message } => prop_assert!(message.contains("buffered")),
            other => return Err(TestCaseError::fail(format!("expected Retry for seq 2, got {other:?}"))),
        }
        prop_assert!(ingress.consumer().0.is_empty());

        let r1 = reply_for_id_env_ingress(&mut ingress, &u1, VALID_NOW_MS, |_| false);
        match r1 {
            Reply::Retry { message } => prop_assert!(message.contains("buffered")),
            other => return Err(TestCaseError::fail(format!("expected Retry for seq 1, got {other:?}"))),
        }
        prop_assert!(ingress.consumer().0.is_empty());

        let r0 = reply_for_id_env_ingress(&mut ingress, &u0, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(r0, Reply::Applied), "expected the asserted reply variant");;
        prop_assert_eq!(
            ingress.consumer().0.as_slice(),
            &[
                (id0, Admitted::Fresh),
                (id1, Admitted::Fresh),
                (id2, Admitted::Fresh),
            ]
        );

        let r1_dup = reply_for_id_env_ingress(&mut ingress, &u1, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(r1_dup, Reply::Duplicate), "expected the asserted reply variant");;
    }

    /// Exceeding the bounded journal waiting buffer maps to `Reply::Retry`
    /// (never `Reply::Refused`) and routes nothing to the consumer.
    #[test]
    fn id_env_ingress_full_journal_buffer_returns_retry_not_refused(
        carrier_name in carrier_strategy(),
        start_id in any::<[u8; 32]>(),
        limit in 1_usize..=3,
    ) {
        let mut ingress = TransportIngress::new(carrier_name, 0, limit, RecordingConsumer::default());

        let mut prev = [0_u8; 32];
        let Ok(genesis) = build_journal_envelope([0_u8; 16], start_id, prev, 0, b"g".to_vec()) else {
            return Err(TestCaseError::fail("failed to build genesis"));
        };
        let Ok(h0) = genesis.content_hash() else {
            return Err(TestCaseError::fail("failed to hash genesis"));
        };
        prev = h0;

        for idx in 1..=(limit + 1) {
            let mut eid = [0_u8; 16];
            eid[0] = u8::try_from(idx).unwrap_or(u8::MAX);
            let Ok(entry) = build_journal_envelope(eid, start_id, prev, idx as u64, vec![eid[0]]) else {
                return Err(TestCaseError::fail("failed to build waiting journal entry"));
            };
            let Ok(next_hash) = entry.content_hash() else {
                return Err(TestCaseError::fail("failed to hash waiting journal entry"));
            };
            prev = next_hash;

            let Ok(unit) = wrap_for_carrier(&entry, carrier_name) else {
                return Err(TestCaseError::fail("failed to wrap waiting journal entry"));
            };
            let reply = reply_for_id_env_ingress(&mut ingress, &unit, VALID_NOW_MS, |_| false);
            match reply {
                Reply::Retry { message } => {
                    if idx <= limit {
                        prop_assert!(message.contains("buffered"));
                    } else {
                        prop_assert!(message.contains("full"));
                    }
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Retry at waiting entry {idx}/{limit}, got {other:?}"
                    )));
                }
            }
        }

        prop_assert!(ingress.consumer().0.is_empty());
    }

    /// Revoked issuers, unknown carriers, and corrupted carrier bytes are all
    /// deterministically refused without routing to the consumer.
    #[test]
    fn id_env_ingress_refuses_revoked_unknown_carrier_and_corrupted_bytes(
        carrier_name in carrier_strategy(),
        id in any::<[u8; 16]>(),
        nonce in 1_u64..1000,
        garbage in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let Ok(env) = build_action_envelope(id, nonce, NOT_BEFORE_MS, EXPIRES_AT_MS, b"ok".to_vec()) else {
            return Err(TestCaseError::fail("failed to build action envelope"));
        };
        let Ok(unit) = wrap_for_carrier(&env, carrier_name) else {
            return Err(TestCaseError::fail("failed to wrap unit"));
        };

        let mut revoked_ingress = TransportIngress::new(carrier_name, 0, 4, RecordingConsumer::default());
        let revoked_reply = reply_for_id_env_ingress(&mut revoked_ingress, &unit, VALID_NOW_MS, |_| true);
        prop_assert!(matches!(revoked_reply, Reply::Refused { .. }), "expected the asserted reply variant");;
        prop_assert!(revoked_ingress.consumer().0.is_empty());

        let mut unknown_ingress = TransportIngress::new("unknown-carrier-xyz", 0, 4, RecordingConsumer::default());
        let unknown_reply = reply_for_id_env_ingress(&mut unknown_ingress, &unit, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(unknown_reply, Reply::Refused { .. }), "expected the asserted reply variant");;
        prop_assert!(unknown_ingress.consumer().0.is_empty());

        let mut garbage_ingress = TransportIngress::new(carrier_name, 0, 4, RecordingConsumer::default());
        let garbage_reply = reply_for_id_env_ingress(&mut garbage_ingress, &garbage, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(garbage_reply, Reply::Refused { .. }), "expected the asserted reply variant");;
        prop_assert!(garbage_ingress.consumer().0.is_empty());
    }

    /// Validity window boundaries (`not_before_ms` / `expires_at_ms`) refuse
    /// units outside the window without consuming them, and admit units inside.
    #[test]
    fn id_env_ingress_validity_window_boundaries(
        carrier_name in carrier_strategy(),
        id in any::<[u8; 16]>(),
        nonce in 1_u64..1000,
        early_delta in 1_u64..500_000,
        late_delta in 1_u64..500_000,
    ) {
        let Ok(env) = build_action_envelope(id, nonce, NOT_BEFORE_MS, EXPIRES_AT_MS, b"win".to_vec()) else {
            return Err(TestCaseError::fail("failed to build action envelope"));
        };
        let Ok(unit) = wrap_for_carrier(&env, carrier_name) else {
            return Err(TestCaseError::fail("failed to wrap unit"));
        };

        let mut ingress = TransportIngress::new(carrier_name, 0, 4, RecordingConsumer::default());

        let before = NOT_BEFORE_MS.saturating_sub(early_delta);
        let early_reply = reply_for_id_env_ingress(&mut ingress, &unit, before, |_| false);
        prop_assert!(matches!(early_reply, Reply::Refused { .. }), "expected the asserted reply variant");;
        prop_assert!(ingress.consumer().0.is_empty());

        let after = EXPIRES_AT_MS.saturating_add(late_delta);
        let late_reply = reply_for_id_env_ingress(&mut ingress, &unit, after, |_| false);
        prop_assert!(matches!(late_reply, Reply::Refused { .. }), "expected the asserted reply variant");;
        prop_assert!(ingress.consumer().0.is_empty());

        let valid_reply = reply_for_id_env_ingress(&mut ingress, &unit, VALID_NOW_MS, |_| false);
        prop_assert!(matches!(valid_reply, Reply::Applied), "expected the asserted reply variant");;
        prop_assert_eq!(ingress.consumer().0.as_slice(), &[(id, Admitted::Fresh)]);
    }
}
