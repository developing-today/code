#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `b31_peer_classes`,
//! `b02_key_revocation`, and `b19_signed_receipt` in `id-sync`.
//!
//! Covers peer-class directional enforcement and gate-bypass refusal,
//! key/peer revocation sweep partitioning and quarantine stickiness, and
//! signed receipt canonical round-trips, presence proofs, and ledger counts.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b02_key_revocation::{
    Decision as RevDecision, DenyReason as RevDeny, RecordStatus, RevocationError,
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    verify,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision as ClassDecision, DenyReason as ClassDeny, Direction, GateEvidence, Operation,
    PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn full_ops() -> BTreeSet<Operation> {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    ops.insert(Operation::QueryRelay);
    ops.insert(Operation::CompletenessAuthority);
    ops.insert(Operation::CrossTenantAccess);
    ops
}

proptest! {
    #[test]
    fn prop_b31_peer_classes_never_waive_gate_or_grant_forbidden_ops(
        now in 10_u64..1000_u64,
        sig_ok in any::<bool>(),
        auth_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        relay_granted in any::<bool>(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: full_ops(),
            relay_granted,
            scope: "scope-x".to_owned(),
            policy_version: 1,
            valid_from: Some(1),
            expires_at: Some(2000),
        };
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: auth_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
        prop_assert!(!decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &GateEvidence::all_pass(), now).is_allowed());
        prop_assert!(!decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &GateEvidence::all_pass(), now).is_allowed());

        // Wrong direction always fails with WrongDirection.
        prop_assert_eq!(
            decide(Some(&policy), Operation::SendData, Direction::Inbound, &GateEvidence::all_pass(), now),
            ClassDecision::Deny(ClassDeny::WrongDirection)
        );

        // FullyTrusted inbound acceptance succeeds iff every gate check passed.
        let accept = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        prop_assert_eq!(accept.is_allowed(), gate.passed());

        // QueryRelay requires explicit relay_granted on an outbound-capable class.
        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &GateEvidence::all_pass(), now);
        prop_assert_eq!(relay.is_allowed(), relay_granted);

        // Expired policy is treated as UnknownPeer.
        prop_assert_eq!(
            decide(Some(&policy), Operation::SendData, Direction::Outbound, &GateEvidence::all_pass(), 2000),
            ClassDecision::Deny(ClassDeny::UnknownPeer)
        );
    }

    #[test]
    fn prop_b02_revocation_sweep_partitions_flagged_vs_quarantined_and_blocks_future(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        t_before in 1_u64..100_u64,
        t_eff in 100_u64..200_u64,
        t_after in 200_u64..300_u64,
    ) {
        prop_assume!(key_a != key_b);
        let mut reg = RevocationRegistry::new();

        reg.admit("rec-before".to_owned(), key_a, "peer-a".to_owned(), t_before, 1, None, vec![1])?;
        reg.admit("rec-after".to_owned(), key_a, "peer-a".to_owned(), t_after, 1, None, vec![2])?;
        reg.admit("rec-other".to_owned(), key_b, "peer-b".to_owned(), t_after, 1, None, vec![3])?;

        // Inverted interval must be rejected without mutating state.
        let bad_rev = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(key_a),
            effective_from: t_after,
            effective_until: Some(t_before),
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_after,
        };
        prop_assert!(matches!(
            reg.apply_revocation(bad_rev),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected Err(RevocationError::InvertedInterval)");

        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key_a),
            effective_from: t_eff,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_after,
        };
        let affected = reg.apply_revocation(rev)?;
        prop_assert_eq!(affected.len(), 2);

        // Before effective_from => Flagged; at/after effective_from => Quarantined; other key => Accepted.
        prop_assert!(matches!(
            reg.find_record("rec-before").unwrap().status,
            RecordStatus::Flagged { .. }
        ), "expected RecordStatus::Flagged");
        prop_assert!(matches!(
            reg.find_record("rec-after").unwrap().status,
            RecordStatus::Quarantined { .. }
        ), "expected RecordStatus::Quarantined");
        prop_assert_eq!(
            &reg.find_record("rec-other").unwrap().status,
            &RecordStatus::Accepted
        );

        // Future admission with revoked key at t_eff is denied.
        prop_assert_eq!(
            reg.admission_decision(&key_a, "peer-a", t_eff),
            RevDecision::Deny(RevDeny::RevokedKey)
        );
        let summary = reg.summary_at(t_after);
        prop_assert_eq!(
            summary.accepted_records + summary.flagged_records + summary.quarantined_records + summary.revalidated_records,
            summary.total_records
        );
    }

    #[test]
    fn prop_b19_signed_receipt_encode_decode_verify_and_ledger_counts(
        seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 10_u64..1000_u64,
        span in 10_u64..500_u64,
        flip_idx in 0_usize..64_usize,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let issuer = Issuer::new("issuer-1", sk, policy_digest, 1_000);
        let vk = issuer.verifying_key();

        let mut bindings = BindingRegistry::new();
        bindings.bind("issuer-1", vk)?;

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + span,
        };
        let signed = issuer.verify_present(&content, challenge, "scope-r", ctx).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let encoded = signed.encode();
        let decoded = SignedReceipt::decode(&encoded).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(decoded.clone(), signed);
        prop_assert!(check_presence(&decoded.body, &content).is_ok());

        // Valid inside [valid_from, valid_until], rejected before or after.
        prop_assert_eq!(verify(&bindings, &decoded, issued_at - 1), Err(ReceiptError::NotYetValid));
        prop_assert_eq!(
            verify(&bindings, &decoded, issued_at + span + 1),
            Err(ReceiptError::Expired)
        );

        let mut tampered = decoded.clone();
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(verify(&bindings, &tampered, issued_at), Err(ReceiptError::BadSignature));

        let verified = verify(&bindings, &decoded, issued_at).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);

        let mut ledger = ReceiptLedger::new();
        ledger.record(verified).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let summary = ledger.summary_at(issued_at);
        prop_assert_eq!(summary.total, 1);
        prop_assert_eq!(summary.verified_present, 1);
        prop_assert_eq!(summary.active_at_now, 1);
        prop_assert_eq!(summary.expired_at_now, 0);
    }
}
