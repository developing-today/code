#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived table tests for `id_core::world_key_status`.

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    HistoricalValidity, KEY_HISTORY_DOMAIN, KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatus,
    KeyStatusError, RECORD_VERSION, RevocationReason, SignedKeyHistoryEvent, TrustPolicyResult,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn spec_table_world_key_status_constants_and_tokens() {
    assert_eq!(KEY_HISTORY_DOMAIN, "id-world-key-history-v1");
    assert_eq!(RECORD_VERSION, 1);

    for (kind, token) in [
        (KeyEventKind::Introduced, "introduced"),
        (KeyEventKind::Rotated, "rotated"),
        (KeyEventKind::Revoked, "revoked"),
    ] {
        assert_eq!(kind.token(), token);
    }

    for (reason, token) in [
        (RevocationReason::Retired, "retired"),
        (RevocationReason::Compromised, "compromised"),
    ] {
        assert_eq!(reason.token(), token);
    }

    for (status, token) in [
        (KeyStatus::Unknown, "unknown"),
        (KeyStatus::Active, "active"),
        (KeyStatus::Rotated, "rotated"),
        (KeyStatus::Revoked, "revoked"),
        (KeyStatus::Compromised, "compromised"),
    ] {
        assert_eq!(status.token(), token);
    }
}

#[test]
fn spec_table_world_key_history_lifecycle_and_separated_dimensions() {
    let k1 = signing_key(1);
    let k2 = signing_key(2);

    let mut history = KeyHistory::new();
    assert_eq!(history.signer_id(), None);
    assert_eq!(history.next_sequence(), 1);
    assert_eq!(history.status_of("k1"), KeyStatus::Unknown);
    assert_eq!(history.current_key_id(), None);
    assert_eq!(
        history.historical_validity("k1", 100),
        HistoricalValidity::UnknownKey
    );

    let intro = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "signer-1".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Introduced,
            key: k1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: None,
            effective_at: 100,
            sequence: 1,
        },
        &k1,
    )
    .unwrap();
    assert_eq!(intro.domain(), KEY_HISTORY_DOMAIN);
    assert!(intro.verify().is_ok());

    let encoded = intro.encode().unwrap();
    let decoded = SignedKeyHistoryEvent::decode(&encoded).unwrap();
    assert_eq!(decoded, intro);

    history.apply(&intro).unwrap();
    assert_eq!(history.signer_id(), Some("signer-1"));
    assert_eq!(history.next_sequence(), 2);
    assert_eq!(history.status_of("k1"), KeyStatus::Active);
    assert_eq!(history.current_key_id(), Some("k1"));
    assert_eq!(
        history.historical_validity("k1", 99),
        HistoricalValidity::OutsideWindow
    );
    assert_eq!(
        history.historical_validity("k1", 100),
        HistoricalValidity::Valid
    );

    let rotate = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "signer-1".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Rotated,
            key: k1.verifying_key().to_bytes(),
            successor_key_id: Some("k2".to_owned()),
            successor_key: Some(k2.verifying_key().to_bytes()),
            reason: None,
            effective_at: 200,
            sequence: 2,
        },
        &k1,
    )
    .unwrap();
    history.apply(&rotate).unwrap();
    assert_eq!(history.status_of("k1"), KeyStatus::Rotated);
    assert_eq!(history.status_of("k2"), KeyStatus::Active);
    assert_eq!(history.successor_of("k1"), Some("k2"));
    assert_eq!(history.current_key_id(), Some("k2"));
    assert_eq!(
        history.historical_validity("k1", 199),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k1", 200),
        HistoricalValidity::OutsideWindow
    );

    // Successor key k2 revokes compromised k1 retroactively effective at 150.
    let revoke = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "signer-1".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Revoked,
            key: k1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: Some(RevocationReason::Compromised),
            effective_at: 150,
            sequence: 3,
        },
        &k2,
    )
    .unwrap();
    history.apply(&revoke).unwrap();
    assert_eq!(history.status_of("k1"), KeyStatus::Compromised);
    assert_eq!(
        history.historical_validity("k1", 149),
        HistoricalValidity::Valid
    );
    assert_eq!(
        history.historical_validity("k1", 150),
        HistoricalValidity::OutsideWindow
    );

    let rep_k1 = history.evaluate("k1", 149, TrustPolicyResult::Untrusted);
    assert_eq!(rep_k1.key_status, KeyStatus::Compromised);
    assert!(rep_k1.historical_signature_valid);
    assert!(!rep_k1.currently_authorized);
    assert_eq!(rep_k1.trust_policy_result, TrustPolicyResult::Untrusted);

    let rep_k2 = history.evaluate("k2", 250, TrustPolicyResult::Trusted);
    assert_eq!(rep_k2.key_status, KeyStatus::Active);
    assert!(rep_k2.historical_signature_valid);
    assert!(rep_k2.currently_authorized);
    assert_eq!(rep_k2.trust_policy_result, TrustPolicyResult::Trusted);
}

#[test]
fn spec_table_world_key_status_rejection_and_error_classes() {
    let k1 = signing_key(3);
    let k2 = signing_key(4);
    let mut history = KeyHistory::new();

    let mut bad_sig = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "signer-2".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Introduced,
            key: k1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: None,
            effective_at: 100,
            sequence: 1,
        },
        &k1,
    )
    .unwrap();
    bad_sig.signature[0] ^= 0x01;
    assert_eq!(history.apply(&bad_sig), Err(KeyStatusError::BadSignature));

    let out_of_order = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "signer-2".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Introduced,
            key: k1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: None,
            effective_at: 100,
            sequence: 2,
        },
        &k1,
    )
    .unwrap();
    assert_eq!(
        history.apply(&out_of_order),
        Err(KeyStatusError::OutOfOrder {
            expected: 1,
            found: 2,
        })
    );

    let wrong_signer = SignedKeyHistoryEvent::sign(
        KeyHistoryEvent {
            signer_id: "signer-2".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Introduced,
            key: k1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: None,
            effective_at: 100,
            sequence: 1,
        },
        &k2,
    )
    .unwrap();
    assert_eq!(
        history.apply(&wrong_signer),
        Err(KeyStatusError::SignerMismatch)
    );

    let err_cases = [
        (
            KeyStatusError::Field {
                field: "sequence",
                problem: "must be positive",
            },
            "malformed",
        ),
        (KeyStatusError::UnsupportedVersion(2), "unsupported_version"),
        (KeyStatusError::BadSignature, "bad_signature"),
        (KeyStatusError::BadKey, "bad_key"),
        (KeyStatusError::SignerMismatch, "signer_mismatch"),
        (
            KeyStatusError::UnknownKey {
                key_id: "k".to_owned(),
            },
            "unknown_key",
        ),
        (
            KeyStatusError::DuplicateKey {
                key_id: "k".to_owned(),
            },
            "duplicate_key",
        ),
        (
            KeyStatusError::KeyMismatch {
                key_id: "k".to_owned(),
            },
            "key_mismatch",
        ),
        (
            KeyStatusError::KeyNotActive {
                key_id: "k".to_owned(),
            },
            "key_not_active",
        ),
        (
            KeyStatusError::AlreadyRevoked {
                key_id: "k".to_owned(),
            },
            "already_revoked",
        ),
        (
            KeyStatusError::OutOfOrder {
                expected: 1,
                found: 3,
            },
            "out_of_order",
        ),
    ];
    for (err, expected_class) in err_cases {
        assert_eq!(err.class(), expected_class);
        assert!(!err.to_string().is_empty());
    }
}
