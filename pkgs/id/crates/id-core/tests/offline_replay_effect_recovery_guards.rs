#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Defensive offline-replay verification guards for `id_core::effect_recovery`.
//!
//! Covers double-commit prevention (`AlreadyCommitted`), grant-revocation
//! recovery refusal (`RecoveryAction::Refuse`), non-idempotent lost-reply
//! uncertainty (`RecoveryAction::Uncertain`), and TUF-style `ChannelState`
//! anti-rollback version monotonicity and signature/channel binding.

use ed25519_dalek::SigningKey;
use id_core::effect_recovery::{
    ChannelDecision, ChannelError, ChannelState, CurrentGrant, EffectError, EffectLedger,
    EffectRequest, ProviderContract, RecoveryAction,
};

fn sample_request(op: &str, args: &[u8]) -> EffectRequest {
    EffectRequest {
        principal: b"alice".to_vec(),
        operation: op.to_owned(),
        arguments: args.to_vec(),
        effect_id: b"eff-001".to_vec(),
    }
}

#[test]
fn effect_ledger_blocks_double_commit_and_enforces_revoked_grant_refusal() {
    let mut ledger = EffectLedger::new();
    let req = sample_request("transfer", b"amount=10");
    let id = ledger
        .intend(&req, ProviderContract::Idempotent)
        .expect("intend succeeds");

    let receipt_a = [0xAA; 32];
    let receipt_b = [0xBB; 32];
    ledger
        .committed(&id, receipt_a)
        .expect("first commit succeeds");
    assert_eq!(ledger.committed_count(), 1);

    // Same receipt is idempotent; a conflicting second receipt must fail AlreadyCommitted.
    assert!(ledger.committed(&id, receipt_a).is_ok());
    assert_eq!(
        ledger.committed(&id, receipt_b),
        Err(EffectError::AlreadyCommitted)
    );
    assert_eq!(ledger.committed_count(), 1);

    // Revoked grant must receive Refuse without disclosing the committed receipt.
    let revoked = CurrentGrant {
        may_send: false,
        may_read_receipt: false,
        may_see_audit: false,
    };
    assert_eq!(ledger.recover(&req, revoked), Ok(RecoveryAction::Refuse));

    let read_only = CurrentGrant {
        may_send: false,
        may_read_receipt: true,
        may_see_audit: false,
    };
    assert_eq!(
        ledger.recover(&req, read_only),
        Ok(RecoveryAction::ReadReceipt {
            receipt: receipt_a,
            with_audit: false,
        })
    );
}

#[test]
fn non_idempotent_provider_with_lost_reply_recovers_as_uncertain() {
    let mut ledger = EffectLedger::new();
    let req = sample_request("send_email", b"to=bob");
    let id = ledger
        .intend(&req, ProviderContract::None)
        .expect("intend succeeds");
    ledger.reply_lost(&id).expect("reply_lost recorded");

    let full_grant = CurrentGrant {
        may_send: true,
        may_read_receipt: true,
        may_see_audit: true,
    };
    assert_eq!(
        ledger.recover(&req, full_grant),
        Ok(RecoveryAction::Uncertain)
    );
}

#[test]
fn channel_state_rejects_version_rollback_wrong_channel_and_unverified_rollback_digest() {
    let key = SigningKey::from_bytes(&[0x77; 32]);
    let mut state = ChannelState::new("stable", key.verifying_key());

    let d1 = [0x01; 32];
    let d2 = [0x02; 32];
    let never_seen = [0xFE; 32];
    let cp = [0xCC; 32];

    let v1 = ChannelDecision::sign(&key, "stable", 1, d1, None);
    let v2 = ChannelDecision::sign(&key, "stable", 2, d2, None);
    state.apply(&v1, |_, _| true).expect("v1 accepted");
    state.apply(&v2, |_, _| true).expect("v2 accepted");
    assert_eq!(state.version(), 2);
    assert_eq!(state.current(), Some(&d2));

    // Replaying older or equal version fails NotNewer.
    assert_eq!(
        state.apply(&v1, |_, _| true),
        Err(ChannelError::NotNewer {
            offered: 1,
            accepted: 2,
        })
    );

    // Decision signed for another channel fails WrongChannel.
    let wrong_chan = ChannelDecision::sign(&key, "beta", 3, [0x03; 32], None);
    assert_eq!(
        state.apply(&wrong_chan, |_, _| true),
        Err(ChannelError::WrongChannel)
    );

    // Deliberate rollback to a digest never previously verified fails BadRollback.
    let bad_rb = ChannelDecision::sign(&key, "stable", 3, never_seen, Some(cp));
    assert_eq!(
        state.apply(&bad_rb, |_, _| true),
        Err(ChannelError::BadRollback)
    );

    // Deliberate rollback to previously verified d1 with compatible checkpoint succeeds at v3.
    let good_rb = ChannelDecision::sign(&key, "stable", 3, d1, Some(cp));
    state
        .apply(&good_rb, |dig, chk| *dig == d1 && *chk == cp)
        .expect("valid rollback succeeds");
    assert_eq!(state.version(), 3);
    assert_eq!(state.current(), Some(&d1));
}
