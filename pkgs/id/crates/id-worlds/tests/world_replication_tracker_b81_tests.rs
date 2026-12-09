#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    JournalEntry, ReplicationEnvelope, ReplicationError, ReplicationTracker, SESSION_NONCE_BYTES,
    SignedReplicationEnvelope, advance_cursor, chain_base_cursor, journal_entry_line,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn tracker_accepts_valid_snapshot_and_terminal_frames() {
    let key = signing_key(31);
    let source = key.verifying_key().to_bytes();
    let nonce = [0x42_u8; SESSION_NONCE_BYTES];
    let mut tracker = ReplicationTracker::new("world-trk".to_owned(), source, 1, nonce).unwrap();
    let base = chain_base_cursor("world-trk", &source, 1);
    assert_eq!(tracker.cursor(), base);
    assert_eq!(tracker.header_version(), 1);

    let created = JournalEntry::Created {
        version: 1,
        world_id: "world-trk".to_owned(),
    };
    let line = journal_entry_line(&created).unwrap();
    let mut payload = line.as_bytes().to_vec();
    payload.push(b'\n');
    let after = advance_cursor(base, line.as_bytes());

    let snap_env = ReplicationEnvelope::snapshot(
        "world-trk".to_owned(),
        source,
        nonce,
        1,
        base,
        after,
        1,
        payload,
    );
    let snap_frame = SignedReplicationEnvelope::sign(&key, snap_env)
        .encode_frame()
        .unwrap();
    let accepted = tracker.accept(&snap_frame).unwrap();
    assert_eq!(accepted.envelope.cursor_after, after);
    assert_eq!(tracker.cursor(), after);
}

#[test]
fn tracker_rejects_malformed_and_wrong_nonce_frames() {
    let key = signing_key(32);
    let source = key.verifying_key().to_bytes();
    let nonce = [0x11_u8; SESSION_NONCE_BYTES];
    let wrong_nonce = [0x22_u8; SESSION_NONCE_BYTES];
    let mut tracker = ReplicationTracker::new("world-trk".to_owned(), source, 1, nonce).unwrap();

    assert!(matches!(
        tracker.accept(b"not-a-valid-frame"),
        Err(ReplicationError::MalformedFrame)
    ));

    let base = chain_base_cursor("world-trk", &source, 1);
    let term_env = ReplicationEnvelope::terminal(
        "world-trk".to_owned(),
        source,
        wrong_nonce,
        1,
        base,
    );
    let frame = SignedReplicationEnvelope::sign(&key, term_env)
        .encode_frame()
        .unwrap();
    assert!(matches!(
        tracker.accept(&frame),
        Err(ReplicationError::NonceMismatch)
    ));
}
