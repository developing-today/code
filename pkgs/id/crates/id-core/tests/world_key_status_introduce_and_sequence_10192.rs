#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatus, KeyStatusError, SignedKeyHistoryEvent,
};

fn intro(
    signer_id: &str,
    key_id: &str,
    subject_key: &SigningKey,
    author_key: &SigningKey,
    effective_at: u64,
    sequence: u64,
) -> SignedKeyHistoryEvent {
    SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: signer_id.to_owned(),
            signer_key_id: key_id.to_owned(),
            kind: KeyEventKind::Introduced,
            key: subject_key.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: None,
            effective_at,
            sequence,
        },
        author_key,
    )
    .unwrap()
}

#[test]
fn introduction_sets_signer_and_advances_sequence() {
    let sk1 = SigningKey::from_bytes(&[21; 32]);
    let mut history = KeyHistory::new();
    history
        .apply(&intro("alice", "k1", &sk1, &sk1, 100, 1))
        .unwrap();

    assert_eq!(history.signer_id(), Some("alice"));
    assert_eq!(history.next_sequence(), 2);
    assert_eq!(history.current_key_id(), Some("k1"));
    assert_eq!(history.status_of("k1"), KeyStatus::Active);
}

#[test]
fn rejected_introductions_leave_history_unchanged() {
    let sk1 = SigningKey::from_bytes(&[22; 32]);
    let sk2 = SigningKey::from_bytes(&[23; 32]);
    let mut history = KeyHistory::new();
    history
        .apply(&intro("alice", "k1", &sk1, &sk1, 100, 1))
        .unwrap();
    let snapshot = history.clone();

    assert_eq!(
        history
            .apply(&intro("alice", "k2", &sk2, &sk2, 110, 3))
            .unwrap_err(),
        KeyStatusError::OutOfOrder {
            expected: 2,
            found: 3
        }
    );
    assert_eq!(
        history
            .apply(&intro("bob", "k2", &sk2, &sk2, 110, 2))
            .unwrap_err(),
        KeyStatusError::SignerMismatch
    );
    assert_eq!(
        history
            .apply(&intro("alice", "k1", &sk1, &sk1, 110, 2))
            .unwrap_err(),
        KeyStatusError::DuplicateKey {
            key_id: "k1".to_owned()
        }
    );
    assert_eq!(
        history
            .apply(&intro("alice", "k2", &sk2, &sk1, 110, 2))
            .unwrap_err(),
        KeyStatusError::SignerMismatch
    );
    assert_eq!(
        history
            .apply(&intro("alice", "k2", &sk2, &sk2, 99, 2))
            .unwrap_err(),
        KeyStatusError::Field {
            field: "effective_at",
            problem: "precedes the previous history event",
        }
    );
    assert_eq!(history, snapshot);
}
