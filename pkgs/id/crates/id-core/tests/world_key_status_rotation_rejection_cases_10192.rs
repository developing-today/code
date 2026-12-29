#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatusError, SignedKeyHistoryEvent,
};

#[test]
fn rejects_unknown_mismatched_unauthorized_duplicate_and_double_rotations() {
    let sk1 = SigningKey::from_bytes(&[41; 32]);
    let sk2 = SigningKey::from_bytes(&[42; 32]);
    let sk3 = SigningKey::from_bytes(&[43; 32]);
    let mut history = KeyHistory::new();

    let intro1 = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Introduced,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: None,
            effective_at: 100,
            sequence: 1,
        },
        &sk1,
    )
    .unwrap();
    history.apply(&intro1).unwrap();

    let unknown_rot = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "ghost".to_owned(),
            kind: KeyEventKind::Rotated,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: Some("k2".to_owned()),
            successor_key: Some(sk2.verifying_key().to_bytes()),
            reason: None,
            effective_at: 110,
            sequence: 2,
        },
        &sk1,
    )
    .unwrap();
    assert_eq!(
        history.apply(&unknown_rot).unwrap_err(),
        KeyStatusError::UnknownKey {
            key_id: "ghost".to_owned()
        }
    );

    let wrong_bytes = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Rotated,
            key: sk2.verifying_key().to_bytes(),
            successor_key_id: Some("k2".to_owned()),
            successor_key: Some(sk2.verifying_key().to_bytes()),
            reason: None,
            effective_at: 110,
            sequence: 2,
        },
        &sk1,
    )
    .unwrap();
    assert_eq!(
        history.apply(&wrong_bytes).unwrap_err(),
        KeyStatusError::KeyMismatch {
            key_id: "k1".to_owned()
        }
    );

    let wrong_author = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Rotated,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: Some("k2".to_owned()),
            successor_key: Some(sk2.verifying_key().to_bytes()),
            reason: None,
            effective_at: 110,
            sequence: 2,
        },
        &sk2,
    )
    .unwrap();
    assert_eq!(
        history.apply(&wrong_author).unwrap_err(),
        KeyStatusError::SignerMismatch
    );

    let ok_rot = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Rotated,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: Some("k2".to_owned()),
            successor_key: Some(sk2.verifying_key().to_bytes()),
            reason: None,
            effective_at: 110,
            sequence: 2,
        },
        &sk1,
    )
    .unwrap();
    history.apply(&ok_rot).unwrap();

    let second_rot = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Rotated,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: Some("k3".to_owned()),
            successor_key: Some(sk3.verifying_key().to_bytes()),
            reason: None,
            effective_at: 120,
            sequence: 3,
        },
        &sk1,
    )
    .unwrap();
    assert_eq!(
        history.apply(&second_rot).unwrap_err(),
        KeyStatusError::KeyNotActive {
            key_id: "k1".to_owned()
        }
    );

    let dup_successor = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k2".to_owned(),
            kind: KeyEventKind::Rotated,
            key: sk2.verifying_key().to_bytes(),
            successor_key_id: Some("k1".to_owned()),
            successor_key: Some(sk1.verifying_key().to_bytes()),
            reason: None,
            effective_at: 120,
            sequence: 3,
        },
        &sk2,
    )
    .unwrap();
    assert_eq!(
        history.apply(&dup_successor).unwrap_err(),
        KeyStatusError::DuplicateKey {
            key_id: "k1".to_owned()
        }
    );
}
