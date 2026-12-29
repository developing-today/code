//! Integration regression tests for `id_core::effect_recovery` (Refs #22971).

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_core::effect_recovery::{
    ChannelDecision, ChannelError, ChannelState, CurrentGrant, EffectError, EffectLedger,
    EffectRequest, EffectState, ProviderContract, RecoveryAction,
};

fn sample_request(arguments: &[u8]) -> EffectRequest {
    EffectRequest {
        principal: b"user-alice".to_vec(),
        operation: String::from("blob.publish"),
        arguments: arguments.to_vec(),
        effect_id: b"idem-key-2223z".to_vec(),
    }
}

#[test]
fn ledger_prevents_content_smuggling_and_duplicate_commits() -> Result<()> {
    let mut ledger = EffectLedger::new();
    let req = sample_request(b"payload-v1");
    let id = ledger.intend(&req, ProviderContract::Idempotent)?;
    assert_eq!(ledger.state(&id), Some(&EffectState::Intended));
    assert_eq!(ledger.committed_count(), 0);

    // Same request id with identical content is idempotent.
    assert_eq!(ledger.intend(&req, ProviderContract::Idempotent)?, id);

    // Same request id with different arguments must be refused.
    let tampered = sample_request(b"payload-v2");
    assert_eq!(
        ledger.intend(&tampered, ProviderContract::Idempotent),
        Err(EffectError::ContentMismatch)
    );

    let receipt_a = [0xAAu8; 32];
    let receipt_b = [0xBBu8; 32];
    ledger.accepted(&id)?;
    assert_eq!(ledger.state(&id), Some(&EffectState::RemoteAccepted));

    ledger.committed(&id, receipt_a)?;
    assert_eq!(ledger.committed_count(), 1);
    // Re-reporting the same receipt is idempotent; a different receipt is rejected.
    ledger.committed(&id, receipt_a)?;
    assert_eq!(ledger.committed_count(), 1);
    assert_eq!(
        ledger.committed(&id, receipt_b),
        Err(EffectError::AlreadyCommitted)
    );
    Ok(())
}

#[test]
fn recover_enforces_grant_and_provider_contract_table() -> Result<()> {
    let mut ledger = EffectLedger::new();
    let req_idem = sample_request(b"idem");
    let id_idem = ledger.intend(&req_idem, ProviderContract::Idempotent)?;

    let send_grant = CurrentGrant {
        may_send: true,
        may_read_receipt: false,
        may_see_audit: false,
    };
    let revoked_grant = CurrentGrant::default();

    // Idempotent intent with send grant -> Resend; revoked -> Refuse.
    assert_eq!(
        ledger.recover(&req_idem, send_grant)?,
        RecoveryAction::Resend
    );
    assert_eq!(
        ledger.recover(&req_idem, revoked_grant)?,
        RecoveryAction::Refuse
    );

    // Once committed, reading receipt requires may_read_receipt.
    let receipt = [0x11u8; 32];
    ledger.committed(&id_idem, receipt)?;
    assert_eq!(
        ledger.recover(&req_idem, revoked_grant)?,
        RecoveryAction::Refuse
    );
    let read_grant = CurrentGrant {
        may_send: false,
        may_read_receipt: true,
        may_see_audit: true,
    };
    assert_eq!(
        ledger.recover(&req_idem, read_grant)?,
        RecoveryAction::ReadReceipt {
            receipt,
            with_audit: true,
        }
    );

    // ProviderContract::None after lost reply becomes Uncertain.
    let req_none = EffectRequest {
        principal: b"user-bob".to_vec(),
        operation: String::from("external.transfer"),
        arguments: b"amt=10".to_vec(),
        effect_id: b"idem-none-1".to_vec(),
    };
    let id_none = ledger.intend(&req_none, ProviderContract::None)?;
    ledger.reply_lost(&id_none)?;
    assert_eq!(ledger.state(&id_none), Some(&EffectState::Uncertain));
    assert_eq!(
        ledger.recover(&req_none, send_grant)?,
        RecoveryAction::Uncertain
    );
    Ok(())
}

#[test]
fn channel_state_enforces_monotonic_versions_signatures_and_verified_rollbacks() -> Result<()> {
    let key = SigningKey::from_bytes(&[0x33u8; 32]);
    let other_key = SigningKey::from_bytes(&[0x44u8; 32]);
    let mut state = ChannelState::new("stable", key.verifying_key());
    assert_eq!(state.version(), 0);
    assert_eq!(state.current(), None);

    let d1 = [0x01u8; 32];
    let d2 = [0x02u8; 32];
    let checkpoint = [0xCCu8; 32];

    let v1 = ChannelDecision::sign(&key, "stable", 1, d1, None);
    state.apply(&v1, |_, _| true)?;
    assert_eq!(state.version(), 1);
    assert_eq!(state.current(), Some(&d1));

    // Wrong channel and bad signature are rejected without mutating state.
    let wrong_chan = ChannelDecision::sign(&key, "nightly", 2, d2, None);
    assert_eq!(
        state.apply(&wrong_chan, |_, _| true),
        Err(ChannelError::WrongChannel)
    );
    let bad_sig = ChannelDecision::sign(&other_key, "stable", 2, d2, None);
    assert_eq!(
        state.apply(&bad_sig, |_, _| true),
        Err(ChannelError::BadSignature)
    );

    // Replaying version <= current is rejected.
    assert_eq!(
        state.apply(&v1, |_, _| true),
        Err(ChannelError::NotNewer {
            offered: 1,
            accepted: 1,
        })
    );

    let v2 = ChannelDecision::sign(&key, "stable", 2, d2, None);
    state.apply(&v2, |_, _| true)?;
    assert_eq!(state.version(), 2);
    assert_eq!(state.current(), Some(&d2));

    // Rollback to d1 requires higher version, checkpoint, and compatibility check.
    let bad_rb = ChannelDecision::sign(&key, "stable", 3, d1, None);
    assert_eq!(
        state.apply(&bad_rb, |_, _| true),
        Err(ChannelError::BadRollback)
    );

    let incompat_rb = ChannelDecision::sign(&key, "stable", 3, d1, Some(checkpoint));
    assert_eq!(
        state.apply(&incompat_rb, |_, _| false),
        Err(ChannelError::IncompatibleCheckpoint)
    );

    let valid_rb = ChannelDecision::sign(&key, "stable", 3, d1, Some(checkpoint));
    state.apply(&valid_rb, |digest, cp| *digest == d1 && *cp == checkpoint)?;
    assert_eq!(state.version(), 3);
    assert_eq!(state.current(), Some(&d1));
    Ok(())
}
