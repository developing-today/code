#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet,
    MAX_INLINE_CONTENT_BYTES, RelayRefusal, RelayedMessage, chain_contains_relay, check_hop_chain,
    relay_refusal,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn signed_envelope_validates_verifies_and_computes_deterministic_id() {
    assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
    let origin = key(21);
    let env = ChainedEnvelope::signed(
        &origin,
        "group-alpha",
        1,
        vec![],
        "chat",
        ChainedContent::Inline {
            bytes: b"hello".to_vec(),
        },
        1_000,
    )
    .unwrap();
    env.validate().unwrap();
    env.verify().unwrap();
    let id1 = env.message_id().unwrap();
    let id2 = env.message_id().unwrap();
    assert_eq!(id1, id2);
    assert!(!id1.is_empty());
}

#[test]
fn oversized_inline_content_fails_validation() {
    let origin = key(22);
    let env = ChainedEnvelope::signed(
        &origin,
        "group-beta",
        1,
        vec![],
        "chat",
        ChainedContent::Inline {
            bytes: vec![0u8; MAX_INLINE_CONTENT_BYTES + 1],
        },
        1_000,
    );
    assert!(env.is_err());
}

#[test]
fn relayed_message_hop_chain_detects_loops_and_hop_cap() {
    let origin = key(23);
    let relay1 = key(24);
    let relay2 = key(25);
    let env = ChainedEnvelope::signed(
        &origin,
        "group-gamma",
        2,
        vec![],
        "note",
        ChainedContent::Blob {
            hash: "0".repeat(64),
            size: 128,
        },
        2_000,
    )
    .unwrap();
    let mut msg = RelayedMessage::new(env);
    msg.verify_envelope().unwrap();
    let msg_id = msg.message_id().unwrap();

    let hop1 = msg.append_hop(&relay1, 2_010).unwrap();
    let hop2 = msg.append_hop(&relay2, 2_020).unwrap();
    msg.check_hops().unwrap();
    check_hop_chain(&msg_id, &msg.hops, DEFAULT_MAX_HOPS).unwrap();

    assert!(chain_contains_relay(&msg.hops, &hop1.relay));
    assert_eq!(
        relay_refusal(&msg.hops, &hop1.relay, DEFAULT_MAX_HOPS),
        Some(RelayRefusal::AlreadyInChain)
    );
    assert_eq!(
        relay_refusal(&msg.hops, "fresh-relay", 2),
        Some(RelayRefusal::CapReached)
    );
    assert_eq!(hop2.previous_hop.as_deref(), Some(hop1.relay.as_str()));
}

#[test]
fn dedupe_set_tracks_seen_envelopes() {
    let origin = key(26);
    let env = ChainedEnvelope::signed(
        &origin,
        "group-dedupe",
        1,
        vec![],
        "ping",
        ChainedContent::Inline {
            bytes: b"p".to_vec(),
        },
        3_000,
    )
    .unwrap();
    let msg_id = env.message_id().unwrap();

    let mut set = DedupeSet::new();
    assert!(set.is_empty());
    assert!(set.observe(&env).unwrap());
    assert!(!set.observe(&env).unwrap());
    assert!(set.contains(&msg_id));
    assert_eq!(set.len(), 1);
}
