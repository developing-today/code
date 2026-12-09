#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    DurableReceiver, MAX_STAGED_TRANSFER_BYTES, REPLICA_JOURNAL_FILE, ReceiverError,
    SESSION_NONCE_BYTES,
};

#[test]
fn durable_receiver_opens_clean_and_manages_sessions() {
    assert!(!REPLICA_JOURNAL_FILE.is_empty());
    assert!(MAX_STAGED_TRANSFER_BYTES > 0);

    let dir = tempfile::tempdir().unwrap();
    let key = SigningKey::from_bytes(&[41_u8; 32]);
    let source = key.verifying_key().to_bytes();

    let mut rx = DurableReceiver::open(dir.path(), "world-rx".to_owned(), source).unwrap();
    assert!(!rx.session_active());
    assert_eq!(rx.committed_cursor().ordinal, 0);
    assert!(rx.journal_path().ends_with(REPLICA_JOURNAL_FILE));

    let err = rx.accept_frame(b"dummy").unwrap_err();
    assert!(matches!(err, ReceiverError::NoSession));

    rx.begin_session([0x55_u8; SESSION_NONCE_BYTES]).unwrap();
    assert!(rx.session_active());
    rx.abort_session().unwrap();
    assert!(!rx.session_active());
}
