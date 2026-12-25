#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_cli::chat_presence::{
    Liveness, MAX_FUTURE_SKEW_SECS, MAX_HEARTBEAT_CHANNELS, MAX_PRESENCE_NODES,
    PRESENCE_FRAME_MAGIC, PRESENCE_TTL_SECS, PresenceHeartbeat, PresenceTable, TYPING_TTL_SECS,
    decode_frame, encode_frame,
};
use p2panda_core::Hash;

#[test]
fn presence_heartbeat_sign_verify_and_frame_roundtrip() {
    assert_eq!(PRESENCE_TTL_SECS, 75);
    assert_eq!(MAX_FUTURE_SKEW_SECS, 10);
    assert_eq!(TYPING_TTL_SECS, 12);
    assert_eq!(MAX_HEARTBEAT_CHANNELS, 64);
    assert_eq!(MAX_PRESENCE_NODES, 1_000);
    assert_eq!(PRESENCE_FRAME_MAGIC, b"id-presence/v1\n");

    let key = SigningKey::from_bytes(&[7u8; 32]);
    let node = key.verifying_key().to_bytes();
    let ch = Hash::digest(b"general");

    let mut hb = PresenceHeartbeat::new(node, vec![ch], vec![ch], 1_000);
    assert!(!hb.verify());
    hb.sign(&key);
    assert!(hb.verify());
    assert!(hb.is_typing_in(&ch));

    let wire = encode_frame(&hb);
    assert!(wire.starts_with(PRESENCE_FRAME_MAGIC));
    let decoded = decode_frame(&wire).unwrap();
    assert_eq!(decoded, hb);
    assert!(decode_frame(b"bad-magic").is_none());

    let table = PresenceTable::new();
    assert_eq!(table.count(), 0);
    assert_eq!(table.liveness_at(&node, &ch, 1_000), Liveness::Offline);
    assert_eq!(table.prune_at(2_000), 0);
}
