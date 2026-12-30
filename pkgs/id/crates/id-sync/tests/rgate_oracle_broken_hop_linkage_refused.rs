//! RelayGate oracle: broken hop linkage refusal.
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

use id_sync::chained_message::HopRecord;

#[test]
fn first_hop_with_spurious_previous_hop_returns_invalid_chain() {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-1", &key_id(1));
    let mut gate = RelayGate::new(&key(8), frontier);

    let mut msg = RelayedMessage::new(make_envelope(1, "group-1", 0));
    let id = msg.message_id().expect("id");
    let fake_prev = key_id(99);
    let bad_hop = HopRecord::signed(&key(7), &id, Some(&fake_prev), 2_000).expect("hop");
    msg.hops.push(bad_hop);

    let decision = gate.decide(&msg, 2_005);
    assert!(matches!(
        decision,
        GateDecision::Refuse(GateRefusal::InvalidChain(_))
    ));
    assert_eq!(gate.forwarded(), 0);
}
