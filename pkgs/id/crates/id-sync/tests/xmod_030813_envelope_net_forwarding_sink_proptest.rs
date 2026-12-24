//! Cross-module property-based tests for `envelope`, `envelope_net`,
//! and `forwarding_sink` (#4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::forwarding_sink::{DropLocal, ForwardingSink, LocalSink, NextPeers};
/// Local copy of the crate's `pub(crate)` hex encoder (identical
/// algorithm): lower-case hex, two characters per byte. The module is
/// crate-private, so the test carries its own copy.
fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}
use id_sync::relay_gate::AllowlistFrontier;
use id_sync::relay_ingest::ChainedSink;
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{RelayMode, presets},
};
use proptest::prelude::*;

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

#[derive(Clone, Default)]
struct RecordingLocal(Arc<Mutex<Vec<RelayedMessage>>>);

impl RecordingLocal {
    fn snapshot(&self) -> Vec<RelayedMessage> {
        self.0.lock().unwrap().clone()
    }
}

impl LocalSink for RecordingLocal {
    fn deliver(&self, forwarded: &RelayedMessage) {
        self.0.lock().unwrap().push(forwarded.clone());
    }
}

proptest! {
    #[test]
    fn friend_envelope_signing_roundtrips_and_rejects_mismatch_or_tamper(
        sender_seed in prop::array::uniform32(any::<u8>()),
        wrong_seed in prop::array::uniform32(any::<u8>()),
        kind in arb_kind(),
        to in "[a-f0-9]{8,24}",
        audience in "[a-z0-9_-]{3,20}",
        request in prop::option::of("[a-f0-9]{8,16}"),
        at in any::<u64>(),
    ) {
        prop_assert!(!FRIEND_ENVELOPE_DOMAIN.is_empty());
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");

        let sender_key = SigningKey::from_bytes(&sender_seed);
        let sender_hex = hex_encode(&sender_key.verifying_key().to_bytes());
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let wrong_hex = hex_encode(&wrong_key.verifying_key().to_bytes());

        let env = Envelope::signed(
            &sender_key,
            kind,
            &sender_hex,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();
        prop_assert!(env.verify().is_ok());

        // JSON wire roundtrip preserves signature validity.
        let bytes = serde_json::to_vec(&env).unwrap();
        let decoded: Envelope = serde_json::from_slice(&bytes).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        // Mutating audience or timestamp invalidates verification.
        let mut tampered_aud = env.clone();
        tampered_aud.audience.push('x');
        prop_assert!(tampered_aud.verify().is_err());

        let mut tampered_at = env.clone();
        tampered_at.at = tampered_at.at.wrapping_add(1);
        prop_assert!(tampered_at.verify().is_err());

        // Signing with mismatched `from` account is refused at sign time.
        if wrong_hex != sender_hex {
            prop_assert!(
                Envelope::signed(
                    &sender_key,
                    kind,
                    &wrong_hex,
                    &to,
                    &audience,
                    request.as_deref(),
                    at,
                )
                .is_err()
            );
        }
    }

    #[test]
    fn envelope_net_reply_json_roundtrips_uniquely_for_all_variants(
        variant in 0_u8..4,
        msg in "[a-zA-Z0-9 .,:_-]{1,48}",
    ) {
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
        let wire = serde_json::to_vec(&reply).unwrap();
        let parsed: Reply = serde_json::from_slice(&wire).unwrap();
        match (variant, parsed) {
            (0, Reply::Applied) | (1, Reply::Duplicate) => {}
            (2, Reply::Refused { message }) | (3, Reply::Retry { message }) => {
                prop_assert_eq!(message, msg);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "Reply roundtrip mismatch: {other:?}"
                )));
            }
        }
    }

    #[test]
    fn forwarding_sink_delivers_locally_and_respects_next_peers_contract(
        origin_seed in prop::array::uniform32(any::<u8>()),
        self_seed in prop::array::uniform32(any::<u8>()),
        seq in 1_u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let self_key = SigningKey::from_bytes(&self_seed);
        let origin_id = hex_encode(&origin_key.verifying_key().to_bytes());
        let self_id = hex_encode(&self_key.verifying_key().to_bytes());

        let env = ChainedEnvelope::signed(
            &origin_key,
            "group-xmod",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline {
                bytes: payload.clone(),
            },
            1_000,
        )
        .unwrap();
        let relayed = RelayedMessage {
            envelope: env,
            hops: Vec::new(),
        };

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async {
            let ep = Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .bind()
                .await
                .unwrap();

            // NextPeers impl on Vec<(String, EndpointAddr)> returns exact clone.
            let peers: Vec<(String, EndpointAddr)> = vec![
                (self_id.clone(), ep.addr()),
                (origin_id.clone(), ep.addr()),
            ];
            assert_eq!(peers.next_peers().len(), 2);

            // Both self_id and origin_id (arrival) are excluded from fan-out targets,
            // while local delivery must record the exact RelayedMessage synchronously.
            let local = RecordingLocal::default();
            let frontier = Arc::new(AllowlistFrontier::new());
            let sink = ForwardingSink::new(self_id.clone(), ep.clone(), peers, local.clone())
                .with_group_frontier(frontier);
            sink.deliver(&relayed);

            let recorded = local.snapshot();
            assert_eq!(recorded.len(), 1);
            assert_eq!(recorded[0], relayed);

            // DropLocal / fanning_out constructor smoke check.
            let drop_sink = ForwardingSink::fanning_out(self_id, ep.clone(), Vec::new());
            drop_sink.deliver(&relayed);
            DropLocal.deliver(&relayed);

            ep.close().await;
        });
    }
}
