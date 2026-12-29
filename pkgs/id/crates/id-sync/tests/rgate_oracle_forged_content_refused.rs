//! RelayGate oracle: forged envelope content refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    hex_encode(key(seed).verifying_key().as_bytes())
}

fn make_envelope(origin_seed: u8, group: &str, sequence: u64) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: b"hello-relay".to_vec(),
        },
        1_000,
    )
    .expect("signed envelope")
}

#[test]
fn forged_content_is_refused_before_forwarding() {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-1", &key_id(1));
    let mut gate = RelayGate::new(&key(7), frontier);

    let mut env = make_envelope(1, "group-1", 0);
    env.content = ChainedContent::Inline {
        bytes: b"tampered".to_vec(),
    };
    let decision = gate.decide(&RelayedMessage::new(env), 2_000);
    assert!(matches!(
        decision,
        GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
    ));
    assert_eq!(gate.forwarded(), 0);
}
