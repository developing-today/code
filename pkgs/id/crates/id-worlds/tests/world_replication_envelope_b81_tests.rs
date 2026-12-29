#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    JournalEntry, MAX_REPLICATION_FRAME_BYTES, MAX_REPLICATION_PAYLOAD_BYTES, REPLICATION_DOMAIN,
    REPLICATION_ENVELOPE_VERSION, REPLICATION_FRAME_MAGIC, ReplicationEnvelope, ReplicationKind,
    SESSION_NONCE_BYTES, SignedReplicationEnvelope, advance_cursor, chain_base_cursor,
    frame_digest, journal_entry_line, payload_digest, split_entry_payload,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn replication_constants_and_cursor_chaining_are_deterministic() {
    assert!(!REPLICATION_DOMAIN.is_empty());
    assert_eq!(REPLICATION_ENVELOPE_VERSION, 1);
    // The frame magic is now the full versioned banner
    // `id-world-replication/v1\n` (src/world/replication.rs:104), not a
    // 4-byte tag.
    assert_eq!(REPLICATION_FRAME_MAGIC, b"id-world-replication/v1\n");
    assert_eq!(REPLICATION_FRAME_MAGIC.len(), 24);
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
    // A snapshot payload must be a real journal whose first entry is the
    // `Created` header for this world at the envelope's header version
    // (src/world/replication.rs `validate_payload_journal_header`), and
    // `ReplicationEnvelope::snapshot` now computes both cursors from the
    // payload itself. Build the payload from a real entry line, exactly
    // as the production tests do.
    let payload = journal_entry_line(&JournalEntry::Created {
        version: 1,
        world_id: "world-rep".to_owned(),
    });
    let after = advance_cursor(base, &payload);

    let env =
        ReplicationEnvelope::snapshot("world-rep", source, 1, nonce, [0; 32], payload.clone())
            .unwrap();
    assert_eq!(env.kind, ReplicationKind::Snapshot);
    assert_eq!(env.cursor_before, base);
    assert_eq!(env.cursor_after, after);
    assert_eq!(env.entry_count(), 1);
    assert_eq!(env.payload_digest, payload_digest(&payload));

    // `sign` now takes the envelope first and returns `Option` (it refuses
    // envelopes that fail the envelope-local rules).
    let signed = SignedReplicationEnvelope::sign(env, &key).unwrap();
    let frame = signed.encode_frame().unwrap();
    assert_ne!(frame_digest(&frame), [0_u8; 32]);

    let decoded = SignedReplicationEnvelope::decode_frame(&frame).unwrap();
    assert!(decoded.verify_signature().is_ok());
    assert_eq!(
        split_entry_payload(&decoded.envelope.payload)
            .unwrap()
            .len(),
        1
    );
}
