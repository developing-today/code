//! Integration regression tests for `id_core::world_key_status` (Refs #10283).

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    HistoricalValidity, KEY_HISTORY_DOMAIN, KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatus,
    RECORD_VERSION, RevocationReason, SignedKeyHistoryEvent,
};

#[test]
fn key_history_tracks_introduction_rotation_and_revocation() -> Result<()> {
    assert_eq!(KEY_HISTORY_DOMAIN, "id-world-key-history-v1");
    assert_eq!(RECORD_VERSION, 1);

    let key1 = SigningKey::from_bytes(&[0x11u8; 32]);
    let key2 = SigningKey::from_bytes(&[0x22u8; 32]);
    let pub1 = key1.verifying_key().to_bytes();
    let pub2 = key2.verifying_key().to_bytes();

    let mut history = KeyHistory::new();
    assert_eq!(history.signer_id(), None);
    assert_eq!(history.next_sequence(), 1);
    assert_eq!(history.status_of("k1"), KeyStatus::Unknown);
    assert_eq!(
        history.historical_validity("k1", 100),
        HistoricalValidity::UnknownKey
    );

    // 1. Introduce k1 at t=100.
    let intro = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: String::from("signer-alpha"),
            signer_key_id: String::from("k1"),
            kind: KeyEventKind::Introduced,
            key: pub1,
            successor_key_id: None,
            successor_key: None,
            reason: None,
            effective_at: 100,
            sequence: 1,
        },
        &key1,
    )?;
    intro.verify()?;
    let encoded = intro.encode()?;
    let decoded = SignedKeyHistoryEvent::decode(&encoded)?;
    assert_eq!(decoded, intro);

    history.apply(&decoded)?;
    assert_eq!(history.signer_id(), Some("signer-alpha"));
    assert_eq!(history.next_sequence(), 2);
    assert_eq!(history.current_key_id(), Some("k1"));
    assert_eq!(history.status_of("k1"), KeyStatus::Active);
    assert_eq!(
        history.historical_validity("k1", 99),
        HistoricalValidity::OutsideWindow
    );
    assert_eq!(
        history.historical_validity("k1", 100),
        HistoricalValidity::Valid
    );

    // 2. Rotate k1 -> k2 at t=200.
    let rotate = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: String::from("signer-alpha"),
            signer_key_id: String::from("k1"),
            kind: KeyEventKind::Rotated,
            key: pub1,
            successor_key_id: Some(String::from("k2")),
            successor_key: Some(pub2),
            reason: None,
            effective_at: 200,
            sequence: 2,
        },
        &key1,
    )?;
    history.apply(&rotate)?;
    assert_eq!(history.status_of("k1"), KeyStatus::Rotated);
    assert_eq!(history.status_of("k2"), KeyStatus::Active);
    assert_eq!(history.successor_of("k1"), Some("k2"));
    assert_eq!(history.current_key_id(), Some("k2"));
    assert_eq!(
        history.historical_validity("k1", 150),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k1", 200),
        HistoricalValidity::OutsideWindow
    );
    assert_eq!(
        history.historical_validity("k2", 200),
        HistoricalValidity::Valid
    );

    // 3. Revoke k2 as compromised effective at t=250.
    let revoke = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: String::from("signer-alpha"),
            signer_key_id: String::from("k2"),
            kind: KeyEventKind::Revoked,
            key: pub2,
            successor_key_id: None,
            successor_key: None,
            reason: Some(RevocationReason::Compromised),
            effective_at: 250,
            sequence: 3,
        },
        &key2,
    )?;
    history.apply(&revoke)?;
    assert_eq!(history.status_of("k2"), KeyStatus::Compromised);
    assert_eq!(history.current_key_id(), None);
    assert_eq!(
        history.historical_validity("k2", 249),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k2", 250),
        HistoricalValidity::OutsideWindow
    );
    Ok(())
}
