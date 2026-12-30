//! RelayGate oracle: ChainedContent::Blob forwarding.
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
fn blob_content_envelope_forwards_and_verifies() -> Result<(), &'static str> {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-blob", &key_id(2));
    let mut gate = RelayGate::new(&key(9), frontier);

    let blob_hash = "a".repeat(64);
    let env = ChainedEnvelope::signed(
        &key(2),
        "group-blob",
        0,
        Vec::new(),
        "durable",
        ChainedContent::Blob {
            hash: blob_hash,
            size: 4096,
        },
        3_000,
    )
    .expect("blob envelope");

    let msg = RelayedMessage::new(env);
    let GateDecision::Forward(out) = gate.decide(&msg, 3_010) else {
        return Err("blob message must forward");
    };
    assert_eq!(out.hops.len(), 1);
    out.verify_envelope().expect("envelope verifies");

    Ok(())
}
