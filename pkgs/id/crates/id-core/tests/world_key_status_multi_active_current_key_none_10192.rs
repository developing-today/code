#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatus, RevocationReason, SignedKeyHistoryEvent,
};

#[test]
fn multiple_active_keys_yield_none_for_current_key_id_until_one_remains() {
    let sk1 = SigningKey::from_bytes(&[71; 32]);
    let sk2 = SigningKey::from_bytes(&[72; 32]);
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
                    effective_at: 10,
                    sequence: 1,
                },
                &sk1,
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(history.current_key_id(), Some("k1"));

    history
        .apply(
            &SignedKeyHistoryEvent::sign(
                KeyHistoryEvent {
                    signer_id: "s".to_owned(),
                    signer_key_id: "k2".to_owned(),
                    kind: KeyEventKind::Introduced,
                    key: sk2.verifying_key().to_bytes(),
                    successor_key_id: None,
                    successor_key: None,
                    reason: None,
                    effective_at: 20,
                    sequence: 2,
                },
                &sk2,
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(history.status_of("k1"), KeyStatus::Active);
    assert_eq!(history.status_of("k2"), KeyStatus::Active);
    assert_eq!(history.current_key_id(), None);

    history
        .apply(
            &SignedKeyHistoryEvent::sign(
                KeyHistoryEvent {
                    signer_id: "s".to_owned(),
                    signer_key_id: "k1".to_owned(),
                    kind: KeyEventKind::Revoked,
                    key: sk1.verifying_key().to_bytes(),
                    successor_key_id: None,
                    successor_key: None,
                    reason: Some(RevocationReason::Retired),
                    effective_at: 30,
                    sequence: 3,
                },
                &sk1,
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(history.status_of("k1"), KeyStatus::Revoked);
    assert_eq!(history.current_key_id(), Some("k2"));
}
