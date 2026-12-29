//! RelayGate oracle: DedupeSet observe and contains semantics.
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

use id_sync::chained_message::DedupeSet;

#[test]
fn dedupe_set_tracks_first_and_duplicate_observations() {
    let mut set = DedupeSet::new();
    let env = make_envelope(3, "group-dedupe", 0);
    let id = env.message_id().expect("id");

    assert!(!set.contains(&id));
    assert!(set.observe(&env).expect("first observe"));
    assert!(set.contains(&id));
    assert!(!set.observe(&env).expect("second observe"));
}
