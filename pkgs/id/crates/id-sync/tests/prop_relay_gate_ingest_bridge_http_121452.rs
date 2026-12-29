//! Property-based tests spanning `relay_gate`, `relay_ingest`, `bridge`,
//! and `bridge_http` (`id-sync`, Wave 2).

use ed25519_dalek::SigningKey;
use id_sync::bridge::{BridgeLimits, auth_transcript, body_hash_hex, decode_batch, encode_batch};
use id_sync::bridge_http::{
    B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, HttpResponse, MAX_LOG_POLL, log_poll_max,
};
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::RelayIngestMetrics;
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn relay_gate_authorization_and_dedupe_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        seq in 0_u64..10_000,
        at in 1_u64..1_000_000,
        body in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_key(&origin_key);

        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp-sync",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: body },
            at,
        )
        .map_err(failed("chained envelope signs"))?;
        let msg = RelayedMessage::new(env);
        let msg_id = msg.message_id().map_err(failed("message id"))?;

        let mut denied_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        match denied_gate.decide(&msg, at.saturating_add(1)) {
            GateDecision::Refuse(GateRefusal::NotAuthorized { origin, group }) => {
                prop_assert_eq!(origin, origin_id.clone());
                prop_assert_eq!(group, "grp-sync");
            }
            other => prop_assert!(false, "expected NotAuthorized, got {other:?}"),
        }

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-sync", &origin_id);
        let mut gate = RelayGate::new(&relay_key, frontier);

        let forwarded = match gate.decide(&msg, at.saturating_add(2)) {
            GateDecision::Forward(f) => f,
            other => {
                prop_assert!(false, "expected Forward, got {other:?}");
                unreachable!()
            }
        };
        prop_assert_eq!(forwarded.message_id().map_err(failed("forwarded id"))?, msg_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        prop_assert_eq!(
            gate.decide(&msg, at.saturating_add(3)),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        let metrics = RelayIngestMetrics {
            forwarded: 1,
            duplicates: 1,
            decode_refused: 2,
            boundary_refused: 3,
            gate_refused: 4,
        };
        prop_assert_eq!(metrics.total_refused(), 9);
        prop_assert_eq!(metrics.total_received(), 11);
    }

    #[test]
    fn bridge_batch_codec_roundtrip_and_limits(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..16),
        binding in "[a-z0-9-]{1,16}",
        nonce_hex in "[0-9a-f]{8,16}",
    ) {
        let limits = BridgeLimits::default();
        let encoded = encode_batch(&events);
        let decoded = decode_batch(&encoded, &limits).map_err(failed("valid batch decodes"))?;
        prop_assert_eq!(&decoded, &events);

        let mut with_trailing = encoded.clone();
        with_trailing.push(0xff);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());

        if !encoded.is_empty() {
            prop_assert!(decode_batch(&encoded[..encoded.len() - 1], &limits).is_err());
        }

        if !events.is_empty() {
            let tight_count = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_count).is_err());

            let tight_bytes = BridgeLimits {
                max_batch_bytes: encoded.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());
        }

        let digest = body_hash_hex(&encoded);
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        let t1 = auth_transcript(&binding, &nonce_hex, "push", &digest);
        let t2 = auth_transcript(&binding, &nonce_hex, "push", &digest);
        prop_assert_eq!(t1, t2);
    }

    #[test]
    fn bridge_http_header_b02_ttl_and_log_poll_bounds(
        ttl_ms in 1_u64..=B02_SNAPSHOT_MAX_TTL_MS,
        now_ms in 0_u64..10_000_000,
        max_event_bytes in 1_usize..131_072,
        max_response_bytes in 0_usize..2_097_152,
    ) {
        let resp = HttpResponse {
            status: 200,
            headers: vec![("X-Bridge-Token".to_owned(), "tok-123".to_owned())],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header("x-bridge-token"), Some("tok-123"));
        prop_assert_eq!(resp.header("X-BRIDGE-TOKEN"), Some("tok-123"));
        prop_assert_eq!(resp.header("x-missing"), None);

        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS + 1).is_err());
        let publisher = B02SnapshotPublisher::new(ttl_ms).map_err(failed("valid ttl constructs"))?;
        prop_assert_eq!(publisher.refresh_due_at_ms(), None);
        prop_assert!(publisher.refresh_due(now_ms));

        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let poll_max = log_poll_max(&limits, max_response_bytes);
        prop_assert!((1..=MAX_LOG_POLL).contains(&poll_max));
    }
}
