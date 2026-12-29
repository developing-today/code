//! RelayGate oracle: RelayRefusal conversion, Display, and chain_contains_relay.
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

use id_sync::chained_message::{RelayRefusal, chain_contains_relay};

#[test]
fn relay_refusal_converts_and_chain_contains_relay_matches() -> Result<(), &'static str> {
    assert_eq!(
        GateRefusal::from(RelayRefusal::AlreadyInChain),
        GateRefusal::AlreadyInChain
    );
    assert_eq!(
        GateRefusal::from(RelayRefusal::CapReached),
        GateRefusal::CapReached
    );
    assert!(!GateRefusal::Duplicate.to_string().is_empty());
    assert!(!GateRefusal::CapReached.to_string().is_empty());

    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-1", &key_id(1));
    let mut gate = RelayGate::new(&key(7), frontier);
    let GateDecision::Forward(out) =
        gate.decide(&RelayedMessage::new(make_envelope(1, "group-1", 0)), 10)
    else {
        return Err("expected Forward");
    };
    assert!(chain_contains_relay(&out.hops, &gate.relay_id()));
    assert!(!chain_contains_relay(&out.hops, &key_id(99)));

    Ok(())
}
