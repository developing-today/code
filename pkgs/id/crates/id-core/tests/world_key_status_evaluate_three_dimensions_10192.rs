#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::world_key_status::{
    KeyEventKind, KeyHistory, KeyHistoryEvent, KeyStatus, KeyStatusError, SignedKeyHistoryEvent,
    TrustPolicyResult,
};

#[test]
fn evaluate_keeps_historical_current_and_trust_dimensions_independent() {
    let sk1 = SigningKey::from_bytes(&[81; 32]);
    let sk2 = SigningKey::from_bytes(&[82; 32]);
    let mut history = KeyHistory::new();

    history
        .apply(
            &SignedKeyHistoryEvent::sign(
                KeyHistoryEvent {
                    signer_id: "alice".to_owned(),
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
                    signer_id: "alice".to_owned(),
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

    let rotated_untrusted = history.evaluate("k1", 150, TrustPolicyResult::Untrusted);
    assert_eq!(rotated_untrusted.signer_id, "alice");
    assert_eq!(rotated_untrusted.key_status, KeyStatus::Rotated);
    assert!(rotated_untrusted.historical_signature_valid);
    assert!(!rotated_untrusted.currently_authorized);
    assert_eq!(
        rotated_untrusted.trust_policy_result,
        TrustPolicyResult::Untrusted
    );

    let active_untrusted = history.evaluate("k2", 250, TrustPolicyResult::Untrusted);
    assert_eq!(active_untrusted.key_status, KeyStatus::Active);
    assert!(active_untrusted.historical_signature_valid);
    assert!(active_untrusted.currently_authorized);
    assert_eq!(
        active_untrusted.trust_policy_result,
        TrustPolicyResult::Untrusted
    );

    let active_before_intro = history.evaluate("k2", 150, TrustPolicyResult::Trusted);
    assert!(!active_before_intro.historical_signature_valid);
    assert!(active_before_intro.currently_authorized);
    assert_eq!(
        active_before_intro.trust_policy_result,
        TrustPolicyResult::Trusted
    );

    assert_eq!(KeyStatusError::BadSignature.class(), "bad_signature");
    assert_eq!(KeyStatusError::SignerMismatch.class(), "signer_mismatch");
    assert_eq!(
        KeyStatusError::OutOfOrder {
            expected: 2,
            found: 5,
        }
        .class(),
        "out_of_order"
    );
}
