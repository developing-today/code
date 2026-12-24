#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_key_status::{
    HistoricalValidity, KEY_HISTORY_DOMAIN, KeyEventKind, KeyHistory, KeyStatus, RECORD_VERSION,
    RevocationReason, TrustPolicyResult,
};

#[test]
fn constants_and_wire_tokens_are_stable() {
    assert_eq!(KEY_HISTORY_DOMAIN, "id-world-key-history-v1");
    assert_eq!(RECORD_VERSION, 1);

    assert_eq!(KeyEventKind::Introduced.token(), "introduced");
    assert_eq!(KeyEventKind::Rotated.token(), "rotated");
    assert_eq!(KeyEventKind::Revoked.token(), "revoked");

    assert_eq!(RevocationReason::Retired.token(), "retired");
    assert_eq!(RevocationReason::Compromised.token(), "compromised");

    assert_eq!(KeyStatus::Unknown.token(), "unknown");
    assert_eq!(KeyStatus::Active.token(), "active");
    assert_eq!(KeyStatus::Rotated.token(), "rotated");
    assert_eq!(KeyStatus::Revoked.token(), "revoked");
    assert_eq!(KeyStatus::Compromised.token(), "compromised");
}

#[test]
fn empty_history_treats_unknown_keys_as_never_valid() {
    let history = KeyHistory::new();
    assert_eq!(history.signer_id(), None);
    assert_eq!(history.next_sequence(), 1);
    assert_eq!(history.current_key_id(), None);
    assert_eq!(history.status_of("missing"), KeyStatus::Unknown);
    assert_eq!(history.successor_of("missing"), None);
    assert_eq!(
        history.historical_validity("missing", 100),
        HistoricalValidity::UnknownKey
    );

    let report = history.evaluate("missing", 100, TrustPolicyResult::Trusted);
    assert_eq!(report.key_status, KeyStatus::Unknown);
    assert!(!report.historical_signature_valid);
    assert!(!report.currently_authorized);
    assert_eq!(report.trust_policy_result, TrustPolicyResult::Trusted);
}
