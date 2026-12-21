#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatus, KeyStatusError, RevocationReason,
    SignedKeyHistoryEvent,
};

#[test]
fn successor_may_revoke_rotated_predecessor_and_double_revocation_fails() {
    let sk1 = SigningKey::from_bytes(&[51; 32]);
    let sk2 = SigningKey::from_bytes(&[52; 32]);
    let sk3 = SigningKey::from_bytes(&[53; 32]);
    let mut history = KeyHistory::new();

    history
        .apply(
            &SignedKeyHistoryEvent::sign(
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
            .unwrap(),
        )
        .unwrap();
    history
        .apply(
            &SignedKeyHistoryEvent::sign(
                KeyHistoryEvent {
                    signer_id: "s".to_owned(),
                    signer_key_id: "k1".to_owned(),
                    kind: KeyEventKind::Rotated,
                    key: sk1.verifying_key().to_bytes(),
                    successor_key_id: Some("k2".to_owned()),
                    successor_key: Some(sk2.verifying_key().to_bytes()),
                    reason: None,
                    effective_at: 200,
                    sequence: 2,
                },
                &sk1,
            )
            .unwrap(),
        )
        .unwrap();

    let unrelated = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Revoked,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: Some(RevocationReason::Retired),
            effective_at: 200,
            sequence: 3,
        },
        &sk3,
    )
    .unwrap();
    assert_eq!(
        history.apply(&unrelated).unwrap_err(),
        KeyStatusError::SignerMismatch
    );

    let by_successor = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Revoked,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: Some(RevocationReason::Retired),
            effective_at: 200,
            sequence: 3,
        },
        &sk2,
    )
    .unwrap();
    history.apply(&by_successor).unwrap();
    assert_eq!(history.status_of("k1"), KeyStatus::Revoked);
    assert_eq!(history.current_key_id(), Some("k2"));

    let again = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Revoked,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: Some(RevocationReason::Compromised),
            effective_at: 150,
            sequence: 4,
        },
        &sk2,
    )
    .unwrap();
    assert_eq!(
        history.apply(&again).unwrap_err(),
        KeyStatusError::AlreadyRevoked {
            key_id: "k1".to_owned()
        }
    );
}
