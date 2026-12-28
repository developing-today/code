#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::effect_recovery`.
//!
//! Covers `EffectRequest` identity/content digests, `EffectLedger` state
//! transitions, `recover` decision tables across contracts and grants, and
//! `ChannelState` signed version/rollback verification.

use ed25519_dalek::SigningKey;
use id_core::effect_recovery::{
    ChannelDecision, ChannelError, ChannelState, CurrentGrant, EffectError, EffectLedger,
    EffectRequest, EffectState, ProviderContract, RecoveryAction, RequestId,
};

fn make_request(principal: &[u8], operation: &str, arguments: &[u8], effect_id: &[u8]) -> EffectRequest {
    EffectRequest {
        principal: principal.to_vec(),
        operation: operation.to_owned(),
        arguments: arguments.to_vec(),
        effect_id: effect_id.to_vec(),
    }
}

const FULL_GRANT: CurrentGrant = CurrentGrant {
    may_send: true,
    may_read_receipt: true,
    may_see_audit: true,
};

const READ_NO_AUDIT: CurrentGrant = CurrentGrant {
    may_send: false,
    may_read_receipt: true,
    may_see_audit: false,
};

const SEND_ONLY: CurrentGrant = CurrentGrant {
    may_send: true,
    may_read_receipt: false,
    may_see_audit: false,
};

const NO_GRANT: CurrentGrant = CurrentGrant {
    may_send: false,
    may_read_receipt: false,
    may_see_audit: false,
};

#[test]
fn request_identity_ignores_arguments_while_content_digest_binds_them() {
    let base = make_request(b"alice", "pay.send", b"amount=10", b"ord-1");
    let changed_args = make_request(b"alice", "pay.send", b"amount=20", b"ord-1");
    let changed_id = make_request(b"alice", "pay.send", b"amount=10", b"ord-2");
    let changed_principal = make_request(b"bob", "pay.send", b"amount=10", b"ord-1");

    assert_eq!(base.id(), changed_args.id());
    assert_ne!(base.content_digest(), changed_args.content_digest());
    assert_ne!(base.id(), changed_id.id());
    assert_ne!(base.id(), changed_principal.id());
}

#[test]
fn ledger_intend_and_transition_errors_matrix() {
    let mut ledger = EffectLedger::new();
    let req = make_request(b"alice", "pay.send", b"amount=5", b"ord-7");
    let same_id_diff_args = make_request(b"alice", "pay.send", b"amount=9", b"ord-7");
    let unknown_id = RequestId([0xaa; 32]);

    assert_eq!(ledger.committed_count(), 0);
    assert_eq!(ledger.state(&unknown_id), None);
    assert_eq!(ledger.accepted(&unknown_id), Err(EffectError::Unknown));
    assert_eq!(ledger.committed(&unknown_id, [1; 32]), Err(EffectError::Unknown));
    assert_eq!(ledger.not_applied(&unknown_id), Err(EffectError::Unknown));
    assert_eq!(ledger.reply_lost(&unknown_id), Err(EffectError::Unknown));

    let id = ledger.intend(&req, ProviderContract::Idempotent).unwrap();
    assert_eq!(ledger.state(&id), Some(&EffectState::Intended));
    assert_eq!(ledger.intend(&req, ProviderContract::Idempotent), Ok(id));
    assert_eq!(
        ledger.intend(&same_id_diff_args, ProviderContract::Idempotent),
        Err(EffectError::ContentMismatch)
    );

    ledger.accepted(&id).unwrap();
    assert_eq!(ledger.state(&id), Some(&EffectState::RemoteAccepted));

    ledger.not_applied(&id).unwrap();
    assert_eq!(ledger.state(&id), Some(&EffectState::Intended));

    ledger.committed(&id, [7; 32]).unwrap();
    assert_eq!(ledger.committed_count(), 1);
    assert_eq!(ledger.committed(&id, [7; 32]), Ok(()));
    assert_eq!(
        ledger.committed(&id, [8; 32]),
        Err(EffectError::AlreadyCommitted)
    );
    assert_eq!(ledger.accepted(&id), Err(EffectError::AlreadyCommitted));
    assert_eq!(ledger.not_applied(&id), Err(EffectError::AlreadyCommitted));
}

#[test]
fn recover_decision_table_across_contracts_states_and_grants() {
    let req = make_request(b"alice", "pay.send", b"amount=5", b"ord-9");
    let tampered = make_request(b"alice", "pay.send", b"amount=99", b"ord-9");

    // Committed state: receipt visibility follows current grant.
    let mut committed = EffectLedger::new();
    let cid = committed.intend(&req, ProviderContract::Lookup).unwrap();
    committed.committed(&cid, [3; 32]).unwrap();
    assert_eq!(
        committed.recover(&req, FULL_GRANT),
        Ok(RecoveryAction::ReadReceipt {
            receipt: [3; 32],
            with_audit: true,
        })
    );
    assert_eq!(
        committed.recover(&req, READ_NO_AUDIT),
        Ok(RecoveryAction::ReadReceipt {
            receipt: [3; 32],
            with_audit: false,
        })
    );
    assert_eq!(committed.recover(&req, SEND_ONLY), Ok(RecoveryAction::Refuse));
    assert_eq!(
        committed.recover(&tampered, FULL_GRANT),
        Err(EffectError::ContentMismatch)
    );

    // Lookup contract after RemoteAccepted + reply_lost.
    let mut lookup = EffectLedger::new();
    let lid = lookup.intend(&req, ProviderContract::Lookup).unwrap();
    lookup.accepted(&lid).unwrap();
    lookup.reply_lost(&lid).unwrap();
    assert_eq!(lookup.recover(&req, READ_NO_AUDIT), Ok(RecoveryAction::Query));
    assert_eq!(lookup.recover(&req, SEND_ONLY), Ok(RecoveryAction::Refuse));
    assert_eq!(lookup.recover(&req, NO_GRANT), Ok(RecoveryAction::Refuse));

    // Idempotent contract after RemoteAccepted + reply_lost.
    let mut idem = EffectLedger::new();
    let iid = idem.intend(&req, ProviderContract::Idempotent).unwrap();
    idem.accepted(&iid).unwrap();
    idem.reply_lost(&iid).unwrap();
    assert_eq!(idem.recover(&req, SEND_ONLY), Ok(RecoveryAction::Resend));
    assert_eq!(idem.recover(&req, READ_NO_AUDIT), Ok(RecoveryAction::Refuse));

    // None contract: Intended may send once; after reply_lost becomes Uncertain.
    let mut none_contract = EffectLedger::new();
    let nid = none_contract.intend(&req, ProviderContract::None).unwrap();
    assert_eq!(none_contract.recover(&req, SEND_ONLY), Ok(RecoveryAction::Resend));
    none_contract.reply_lost(&nid).unwrap();
    assert_eq!(none_contract.state(&nid), Some(&EffectState::Uncertain));
    assert_eq!(
        none_contract.recover(&req, FULL_GRANT),
        Ok(RecoveryAction::Uncertain)
    );
    assert_eq!(
        none_contract.recover(&req, NO_GRANT),
        Ok(RecoveryAction::Refuse)
    );
}

#[test]
fn channel_state_apply_and_rollback_table() {
    let key = SigningKey::from_bytes(&[1u8; 32]);
    let other_key = SigningKey::from_bytes(&[2u8; 32]);
    let mut state = ChannelState::new("stable", key.verifying_key());

    let d1 = [0x11; 32];
    let d2 = [0x22; 32];
    let d3 = [0x33; 32];
    let ckpt = [0xcc; 32];

    assert_eq!(state.version(), 0);
    assert_eq!(state.current(), None);

    // Wrong channel and bad signature are refused without mutating state.
    let wrong_chan = ChannelDecision::sign(&key, "beta", 1, d1, None);
    assert_eq!(
        state.apply(&wrong_chan, |_, _| true),
        Err(ChannelError::WrongChannel)
    );
    let wrong_sig = ChannelDecision::sign(&other_key, "stable", 1, d1, None);
    assert_eq!(
        state.apply(&wrong_sig, |_, _| true),
        Err(ChannelError::BadSignature)
    );
    assert_eq!(state.version(), 0);

    // Monotonic forward updates succeed.
    let v1 = ChannelDecision::sign(&key, "stable", 1, d1, None);
    assert_eq!(state.apply(&v1, |_, _| true), Ok(()));
    assert_eq!(state.version(), 1);
    assert_eq!(state.current(), Some(&d1));

    // Replay or older version is rejected.
    let stale = ChannelDecision::sign(&key, "stable", 1, d2, None);
    assert_eq!(
        state.apply(&stale, |_, _| true),
        Err(ChannelError::NotNewer {
            offered: 1,
            accepted: 1,
        })
    );

    let v2 = ChannelDecision::sign(&key, "stable", 2, d2, None);
    assert_eq!(state.apply(&v2, |_, _| true), Ok(()));
    assert_eq!(state.current(), Some(&d2));

    // Silent rollback to previously verified digest without checkpoint is rejected.
    let silent_rb = ChannelDecision::sign(&key, "stable", 3, d1, None);
    assert_eq!(
        state.apply(&silent_rb, |_, _| true),
        Err(ChannelError::BadRollback)
    );

    // Rollback to never-verified digest or current digest is rejected.
    let unknown_rb = ChannelDecision::sign(&key, "stable", 3, d3, Some(ckpt));
    assert_eq!(
        state.apply(&unknown_rb, |_, _| true),
        Err(ChannelError::BadRollback)
    );
    let current_rb = ChannelDecision::sign(&key, "stable", 3, d2, Some(ckpt));
    assert_eq!(
        state.apply(&current_rb, |_, _| true),
        Err(ChannelError::BadRollback)
    );

    // Incompatible checkpoint is rejected without mutating state.
    let valid_rb = ChannelDecision::sign(&key, "stable", 3, d1, Some(ckpt));
    assert_eq!(
        state.apply(&valid_rb, |_, _| false),
        Err(ChannelError::IncompatibleCheckpoint)
    );
    assert_eq!(state.version(), 2);

    // Compatible checkpoint allows rollback and advances version.
    assert_eq!(
        state.apply(&valid_rb, |digest, cp| *digest == d1 && *cp == ckpt),
        Ok(())
    );
    assert_eq!(state.version(), 3);
    assert_eq!(state.current(), Some(&d1));
}
