#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    HistoricalValidity, KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatus, SignedKeyHistoryEvent,
};

#[test]
fn multi_hop_rotation_preserves_historical_windows_and_successor_links() {
    let sk1 = SigningKey::from_bytes(&[31; 32]);
    let sk2 = SigningKey::from_bytes(&[32; 32]);
    let sk3 = SigningKey::from_bytes(&[33; 32]);
    let mut history = KeyHistory::new();

    let e1 = SignedKeyHistoryEvent::sign(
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
    let e2 = SignedKeyHistoryEvent::sign(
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
    .unwrap();
    let e3 = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k2".to_owned(),
            kind: KeyEventKind::Rotated,
            key: sk2.verifying_key().to_bytes(),
            successor_key_id: Some("k3".to_owned()),
            successor_key: Some(sk3.verifying_key().to_bytes()),
            reason: None,
            effective_at: 300,
            sequence: 3,
        },
        &sk2,
    )
    .unwrap();

    history.apply(&e1).unwrap();
    history.apply(&e2).unwrap();
    history.apply(&e3).unwrap();

    assert_eq!(history.status_of("k1"), KeyStatus::Rotated);
    assert_eq!(history.status_of("k2"), KeyStatus::Rotated);
    assert_eq!(history.status_of("k3"), KeyStatus::Active);
    assert_eq!(history.successor_of("k1"), Some("k2"));
    assert_eq!(history.successor_of("k2"), Some("k3"));
    assert_eq!(history.successor_of("k3"), None);
    assert_eq!(history.current_key_id(), Some("k3"));

    assert_eq!(
        history.historical_validity("k1", 99),
        HistoricalValidity::OutsideWindow
    );
    assert_eq!(
        history.historical_validity("k1", 100),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k1", 199),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k1", 200),
        HistoricalValidity::OutsideWindow
    );

    assert_eq!(
        history.historical_validity("k2", 199),
        HistoricalValidity::OutsideWindow
    );
    assert_eq!(
        history.historical_validity("k2", 200),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k2", 299),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k2", 300),
        HistoricalValidity::OutsideWindow
    );

    assert_eq!(
        history.historical_validity("k3", 299),
        HistoricalValidity::OutsideWindow
    );
    assert_eq!(
        history.historical_validity("k3", 300),
        HistoricalValidity::Valid
    );
}
