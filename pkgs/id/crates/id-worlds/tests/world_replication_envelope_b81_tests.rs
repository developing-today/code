#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    MAX_REPLICATION_FRAME_BYTES, MAX_REPLICATION_PAYLOAD_BYTES, REPLICATION_DOMAIN,
    REPLICATION_ENVELOPE_VERSION, REPLICATION_FRAME_MAGIC, ReplicationEnvelope, ReplicationKind,
    SESSION_NONCE_BYTES, SignedReplicationEnvelope, advance_cursor, chain_base_cursor,
    frame_digest, payload_digest, split_entry_payload,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn replication_constants_and_cursor_chaining_are_deterministic() {
    assert!(!REPLICATION_DOMAIN.is_empty());
    assert_eq!(REPLICATION_ENVELOPE_VERSION, 1);
    assert_eq!(REPLICATION_FRAME_MAGIC.len(), 4);
    assert_eq!(SESSION_NONCE_BYTES, 16);
    assert!(MAX_REPLICATION_FRAME_BYTES > MAX_REPLICATION_PAYLOAD_BYTES);

    let source = signing_key(21).verifying_key().to_bytes();
    let base = chain_base_cursor("world-rep", &source, 1);
    assert_eq!(base.ordinal, 0);

    let next_a = advance_cursor(base, b"entry-1");
    let next_b = advance_cursor(base, b"entry-1");
    let next_c = advance_cursor(base, b"entry-2");
    assert_eq!(next_a, next_b);
    assert_eq!(next_a.ordinal, 1);
    assert_ne!(next_a.digest, next_c.digest);
}

#[test]
fn signed_replication_envelope_round_trips_and_verifies_signature() {
    let key = signing_key(22);
    let source = key.verifying_key().to_bytes();
    let base = chain_base_cursor("world-rep", &source, 1);
    let nonce = [0xAB_u8; SESSION_NONCE_BYTES];
    let payload = b"{\"kind\":\"created\"}\n".to_vec();
    let after = advance_cursor(base, b"{\"kind\":\"created\"}");

    let env = ReplicationEnvelope::snapshot(
        "world-rep".to_owned(),
        source,
        nonce,
        1,
        base,
        after,
        1,
        payload.clone(),
    );
    assert_eq!(env.kind, ReplicationKind::Snapshot);
    assert_eq!(env.entry_count, 1);
    assert_eq!(env.payload_digest, payload_digest(&payload));

    let signed = SignedReplicationEnvelope::sign(&key, env);
    let frame = signed.encode_frame().unwrap();
    assert_ne!(frame_digest(&frame), [0_u8; 32]);

    let decoded = SignedReplicationEnvelope::decode_frame(&frame).unwrap();
    assert!(decoded.verify_signature().is_ok());
    assert_eq!(split_entry_payload(&decoded.envelope.payload).unwrap().len(), 1);
}
