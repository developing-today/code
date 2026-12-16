#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    KeyEventKind, KeyHistoryEvent, KeyStatusError, RevocationReason, SignedKeyHistoryEvent,
};

fn base_intro(key: &SigningKey) -> KeyHistoryEvent {
    KeyHistoryEvent {
        signer_id: "signer-1".to_owned(),
        signer_key_id: "k1".to_owned(),
        kind: KeyEventKind::Introduced,
        key: key.verifying_key().to_bytes(),
        successor_key_id: None,
        successor_key: None,
        reason: None,
        effective_at: 10,
        sequence: 1,
    }
}

#[test]
fn rejects_zero_time_zero_sequence_and_invalid_labels() {
    let sk = SigningKey::from_bytes(&[1; 32]);

    let mut e = base_intro(&sk);
    e.effective_at = 0;
    assert_eq!(
        SignedKeyHistoryEvent::sign(e, &sk).unwrap_err(),
        KeyStatusError::Field {
            field: "effective_at",
            problem: "must be positive",
        }
    );

    let mut e = base_intro(&sk);
    e.sequence = 0;
    assert_eq!(
        SignedKeyHistoryEvent::sign(e, &sk).unwrap_err(),
        KeyStatusError::Field {
            field: "sequence",
            problem: "must be positive",
        }
    );

    let mut e = base_intro(&sk);
    e.signer_id = String::new();
    assert_eq!(
        SignedKeyHistoryEvent::sign(e, &sk).unwrap_err(),
        KeyStatusError::Field {
            field: "signer_id",
            problem: "must not be empty",
        }
    );

    let mut e = base_intro(&sk);
    e.signer_key_id = "k".repeat(257);
    assert_eq!(
        SignedKeyHistoryEvent::sign(e, &sk).unwrap_err(),
        KeyStatusError::Field {
            field: "signer_key_id",
            problem: "is too long",
        }
    );
}

#[test]
fn rejects_cross_kind_forbidden_and_missing_fields() {
    let sk = SigningKey::from_bytes(&[2; 32]);
    let sk2 = SigningKey::from_bytes(&[3; 32]);

    let mut intro_with_reason = base_intro(&sk);
    intro_with_reason.reason = Some(RevocationReason::Retired);
    assert_eq!(
        SignedKeyHistoryEvent::sign(intro_with_reason, &sk).unwrap_err(),
        KeyStatusError::Field {
            field: "reason",
            problem: "must be absent for an introduction",
        }
    );

    let mut self_rotate = base_intro(&sk);
    self_rotate.kind = KeyEventKind::Rotated;
    self_rotate.successor_key_id = Some("k1".to_owned());
    self_rotate.successor_key = Some(sk2.verifying_key().to_bytes());
    assert_eq!(
        SignedKeyHistoryEvent::sign(self_rotate, &sk).unwrap_err(),
        KeyStatusError::Field {
            field: "successor_key_id",
            problem: "must differ from the rotated key",
        }
    );

    let mut revoke_no_reason = base_intro(&sk);
    revoke_no_reason.kind = KeyEventKind::Revoked;
    assert_eq!(
        SignedKeyHistoryEvent::sign(revoke_no_reason, &sk).unwrap_err(),
        KeyStatusError::Field {
            field: "reason",
            problem: "is required for a revocation",
        }
    );
}
