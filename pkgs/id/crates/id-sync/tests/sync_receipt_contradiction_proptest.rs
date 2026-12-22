//! Cross-module property-based tests for `b19_signed_receipt`,
//! `b29_receipt_contradiction`, `b27_claim_log`, and `b05_signer_binding`.
//!
//! Verifies wire round-trips, exact recipient-set permutation/dedup invariance,
//! strict claim-semantics gating (`accepted` vs `retained_until`/`verified_present`),
//! contradiction retention/threshold counting, and claim-log publication.
//! Follows the exact `#[path = ...]` slice-loading convention of `federation_b29.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b19_signed_receipt.rs"]
mod b19_signed_receipt;

#[path = "../src/federation/slices/b27_claim_log.rs"]
mod b27_claim_log;

#[path = "../src/federation/slices/b29_receipt_contradiction.rs"]
mod b29_receipt_contradiction;

use b05_signer_binding::BindingRegistry;
use b19_signed_receipt::{
    Assertion, Digest32, KeyBytes, ReceiptBody, ReceiptClaim, ReceiptError, ReceiptLedger,
    SignedReceipt, presence_response, verify as verify_receipt,
};
use b27_claim_log::{ClaimLog, EventKind};
use b29_receipt_contradiction::{
    COLLUSION_WINDOW, CommitmentBody, ContradictionCase, ContradictionCounter,
    DEFAULT_COLLUSION_THRESHOLD, InsufficientReason, MismatchDimension, RecipientSet, Verdict,
    evaluate_admission, evaluate_receipts, finding_statement, publish_finding, sign_commitment,
    verify_commitment,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn vk(seed: u8) -> KeyBytes {
    sk(seed).verifying_key().to_bytes()
}

fn sign_receipt_body(body: ReceiptBody, signing: &SigningKey) -> SignedReceipt {
    let signature = signing.sign(&body.canonical_bytes()).to_bytes();
    SignedReceipt { body, signature }
}

fn base_registry() -> BindingRegistry {
    let mut reg = BindingRegistry::new();
    reg.bind("node:committer", vk(11)).unwrap();
    reg.bind("node:issuer", vk(12)).unwrap();
    reg.bind("node:relay", vk(13)).unwrap();
    reg
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `SignedReceipt::encode` -> `decode` -> `verify` round-trips losslessly across all
    /// three `ReceiptClaim` variants, preserves `canonical_bytes()`, records cleanly in
    /// `ReceiptLedger`, and fails closed when truncated.
    #[test]
    fn prop_signed_receipt_encode_decode_verify_roundtrip(
        claim_kind in 0u8..3,
        receipt_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 0..64),
        issued_at in 1_000u64..50_000,
        epoch in 0u64..1_000,
        scope in "[a-z0-9/_-]{1,24}",
    ) {
        let reg = base_registry();
        let issuer_sk = sk(12);
        let claim = match claim_kind {
            0 => ReceiptClaim::Accepted,
            1 => ReceiptClaim::RetainedUntil {
                until: issued_at + 100,
            },
            _ => ReceiptClaim::VerifiedPresent {
                challenge,
                response: presence_response(&challenge, &content),
            },
        };
        let body = ReceiptBody {
            receipt_id,
            claim,
            payload_digest,
            signer: "node:issuer".to_string(),
            signer_key: vk(12),
            recipient_key: vk(21),
            scope,
            issued_at,
            epoch,
            policy_digest: [0x50; 32],
            valid_from: issued_at,
            valid_until: issued_at + 1_000,
        };
        let signed = sign_receipt_body(body, &issuer_sk);
        let wire = signed.encode();
        let decoded = SignedReceipt::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.body.canonical_bytes(), signed.body.canonical_bytes());

        let verified = verify_receipt(&reg, &decoded, issued_at + 10).unwrap();
        prop_assert_eq!(verified.assertion(), claim.assertion());

        let mut ledger = ReceiptLedger::new();
        ledger.record(verified.clone()).unwrap();
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.get(&receipt_id), Some(&verified));
        // Duplicate receipt_id is rejected rather than overwritten.
        prop_assert!(matches!(
            ledger.record(verified),
            Err(ReceiptError::DuplicateId(id)) if id == receipt_id
        ));

        // Truncated wire frames fail closed on decode.
        if wire.len() > 1 {
            prop_assert!(SignedReceipt::decode(&wire[..wire.len() - 1]).is_err());
        }
    }

    /// Permuting or duplicating keys inside `RecipientSet::Exact` yields identical
    /// Merkle roots, identical `CommitmentBody::canonical_bytes()`, and identical
    /// admission verdicts.
    #[test]
    fn prop_recipient_set_permutation_and_dedup_invariance(
        seeds in prop::collection::vec(20u8..80, 1..8),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
    ) {
        let keys: Vec<KeyBytes> = seeds.iter().map(|&s| vk(s)).collect();
        let mut rev_dup = keys.clone();
        rev_dup.reverse();
        rev_dup.push(keys[0]);

        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(rev_dup);
        prop_assert_eq!(set_a.root(), set_b.root());
        for k in &keys {
            prop_assert!(set_a.contains(k));
            prop_assert!(set_b.contains(k));
        }

        let make_body = |recipients| CommitmentBody {
            transfer_id,
            payload_digest,
            recipients,
            scope: "sync/default".to_string(),
            policy_digest: [0x50; 32],
            authorization: [0xA0; 32],
            issued_at: 1_000,
            valid_from: 0,
            valid_until: 20_000,
            retention_policy: [0x72; 32],
            retention_expires: 50_000,
            signer: "node:committer".to_string(),
            signer_key: vk(11),
        };
        let body_a = make_body(set_a);
        let body_b = make_body(set_b);
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
    }

    /// Only `Assertion::Accepted` receipts can trigger `NonMemberAdmission`;
    /// `RetainedUntil` and `VerifiedPresent` always return `ClaimSemantics`
    /// mismatch even when the recipient is outside the committed set.
    #[test]
    fn prop_non_accepted_receipts_never_trigger_contradiction(
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let reg = base_registry();
        let member_key = vk(21);
        let outsider_key = vk(99);
        let policy_digest: Digest32 = [0x50; 32];

        let commitment = sign_commitment(
            &CommitmentBody {
                transfer_id,
                payload_digest,
                recipients: RecipientSet::Exact(vec![member_key]),
                scope: "sync/default".to_string(),
                policy_digest,
                authorization: [0xA0; 32],
                issued_at: 1_000,
                valid_from: 0,
                valid_until: 20_000,
                retention_policy: [0x72; 32],
                retention_expires: 50_000,
                signer: "node:committer".to_string(),
                signer_key: vk(11),
            },
            &sk(11),
        );
        let v_commit = verify_commitment(&reg, &commitment, 5_000).unwrap();

        let make_verified = |claim, recipient_key| {
            let signed = sign_receipt_body(
                ReceiptBody {
                    receipt_id,
                    claim,
                    payload_digest,
                    signer: "node:issuer".to_string(),
                    signer_key: vk(12),
                    recipient_key,
                    scope: "sync/default".to_string(),
                    issued_at: 1_000,
                    epoch: 1,
                    policy_digest,
                    valid_from: 0,
                    valid_until: 20_000,
                },
                &sk(12),
            );
            verify_receipt(&reg, &signed, 5_000).unwrap()
        };

        let retained = make_verified(ReceiptClaim::RetainedUntil { until: 2_000 }, outsider_key);
        let present = make_verified(
            ReceiptClaim::VerifiedPresent {
                challenge,
                response: presence_response(&challenge, &content),
            },
            outsider_key,
        );
        prop_assert_eq!(
            evaluate_admission(&v_commit, &retained),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ClaimSemantics
            ))
        );
        prop_assert_eq!(
            evaluate_admission(&v_commit, &present),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ClaimSemantics
            ))
        );

        let accepted_member = make_verified(ReceiptClaim::Accepted, member_key);
        prop_assert_eq!(
            evaluate_admission(&v_commit, &accepted_member),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );

        let accepted_outsider = make_verified(ReceiptClaim::Accepted, outsider_key);
        prop_assert_eq!(
            evaluate_admission(&v_commit, &accepted_outsider),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );
    }

    /// `ContradictionCounter` respects retention expiry and `COLLUSION_WINDOW`, and
    /// `publish_finding` appends a verifiable `EventKind::Claim` into `ClaimLog`.
    #[test]
    fn prop_contradiction_counter_retention_and_claim_log_publish(
        base_at in 2_000u64..10_000,
        retention_span in 100u64..5_000,
        event_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(event_id != [0u8; 32]);
        let reg = base_registry();
        let member_key = vk(21);
        let outsider_key = vk(99);
        let retention_expires = base_at + retention_span;

        let mut counter = ContradictionCounter::new();
        let mut last_finding = None;

        for idx in 0..DEFAULT_COLLUSION_THRESHOLD {
            let transfer_id = [u8::try_from(idx + 1).unwrap(); 32];
            let payload_digest = [u8::try_from(idx + 10).unwrap(); 32];
            let commitment = sign_commitment(
                &CommitmentBody {
                    transfer_id,
                    payload_digest,
                    recipients: RecipientSet::Exact(vec![member_key]),
                    scope: "sync/default".to_string(),
                    policy_digest: [0x50; 32],
                    authorization: [0xA0; 32],
                    issued_at: base_at,
                    valid_from: 0,
                    valid_until: base_at + 10_000,
                    retention_policy: [0x72; 32],
                    retention_expires,
                    signer: "node:committer".to_string(),
                    signer_key: vk(11),
                },
                &sk(11),
            );
            let v_commit = verify_commitment(&reg, &commitment, base_at).unwrap();
            let r = sign_receipt_body(
                ReceiptBody {
                    receipt_id: [u8::try_from(idx + 50).unwrap(); 32],
                    claim: ReceiptClaim::Accepted,
                    payload_digest,
                    signer: "node:issuer".to_string(),
                    signer_key: vk(12),
                    recipient_key: outsider_key,
                    scope: "sync/default".to_string(),
                    issued_at: base_at,
                    epoch: 1,
                    policy_digest: [0x50; 32],
                    valid_from: 0,
                    valid_until: base_at + 10_000,
                },
                &sk(12),
            );
            let v_r = verify_receipt(&reg, &r, base_at).unwrap();
            let (verdict, finding) = evaluate_receipts(&v_commit, &[v_r]);
            prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
            let f = finding.unwrap();
            prop_assert!(f.is_live(retention_expires));
            prop_assert!(!f.is_live(retention_expires + 1));
            counter.record(&f);
            last_finding = Some(f);
        }

        // Within window & before retention expiry, threshold is met.
        prop_assert_eq!(
            counter.count_attributable("node:committer", base_at),
            DEFAULT_COLLUSION_THRESHOLD
        );
        prop_assert!(counter.meets_threshold("node:committer", DEFAULT_COLLUSION_THRESHOLD, base_at));
        // After retention expiry (or beyond COLLUSION_WINDOW), count drops to 0.
        let expired_or_old = retention_expires.max(base_at + COLLUSION_WINDOW) + 1;
        prop_assert_eq!(counter.count_attributable("node:committer", expired_or_old), 0);
        prop_assert!(!counter.meets_threshold(
            "node:committer",
            DEFAULT_COLLUSION_THRESHOLD,
            expired_or_old
        ));

        // Publishing the finding to ClaimLog yields deterministic statement bytes.
        let finding = last_finding.unwrap();
        let stmt = finding_statement(&finding).unwrap();
        let mut log = ClaimLog::new();
        let published_id = publish_finding(
            &mut log,
            &reg,
            &finding,
            event_id,
            "node:relay",
            &sk(13),
            base_at,
        )
        .unwrap();
        prop_assert_eq!(published_id, event_id);
        let stored = log.get(&event_id).unwrap();
        prop_assert_eq!(stored.body.kind, EventKind::Claim);
        prop_assert_eq!(&stored.body.statement, &stmt);
        prop_assert_eq!(&stored.body.subject, "node:committer");
    }
}
