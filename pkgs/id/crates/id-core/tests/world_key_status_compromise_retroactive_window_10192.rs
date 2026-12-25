#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    HistoricalValidity, KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatus, KeyStatusError,
    RevocationReason, SignedKeyHistoryEvent,
};

#[test]
fn retroactive_compromise_bounds_history_without_erasing_prior_window() {
    let sk1 = SigningKey::from_bytes(&[61; 32]);
    let sk2 = SigningKey::from_bytes(&[62; 32]);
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
                    effective_at: 300,
                    sequence: 2,
                },
                &sk1,
            )
            .unwrap(),
        )
        .unwrap();

    let too_early = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Revoked,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: Some(RevocationReason::Compromised),
            effective_at: 99,
            sequence: 3,
        },
        &sk2,
    )
    .unwrap();
    assert_eq!(
        history.apply(&too_early).unwrap_err(),
        KeyStatusError::Field {
            field: "effective_at",
            problem: "precedes the key introduction",
        }
    );

    let compromise = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "s".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Revoked,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: Some(RevocationReason::Compromised),
            effective_at: 180,
            sequence: 3,
        },
        &sk2,
    )
    .unwrap();
    history.apply(&compromise).unwrap();

    assert_eq!(history.status_of("k1"), KeyStatus::Compromised);
    assert_eq!(
        history.historical_validity("k1", 100),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k1", 179),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k1", 180),
        HistoricalValidity::OutsideWindow
    );
    assert_eq!(
        history.historical_validity("k1", 250),
        HistoricalValidity::OutsideWindow
    );
}
