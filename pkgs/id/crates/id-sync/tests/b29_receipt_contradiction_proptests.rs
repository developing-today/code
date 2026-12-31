//! Property-based tests for `id_sync::federation::slices::b29_receipt_contradiction`.
//!
//! Covers `RecipientSet` canonical root and Merkle membership proof checks,
//! `verify_commitment` bounds and error paths, `evaluate_admission`,
//! `evaluate_receipts`, and `evaluate_commitments` dimension gating vs
//! contradiction verdicts, `ContradictionCounter` deduplication and retention
//! expiry, and `finding_statement` / `publish_finding` public-log integration.
//!
//! Refs #10266.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Digest32, KeyBytes, ReceiptBody, ReceiptClaim, SignedReceipt, VerifiedReceipt,
    verify as verify_receipt,
};
use id_sync::federation::slices::b27_claim_log::{ClaimLog, MAX_STATEMENT_BYTES};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    InsufficientReason, MAX_RECIPIENTS, MembershipProof, MismatchDimension, RecipientSet, Verdict,
    evaluate_admission, evaluate_commitments, evaluate_receipts, finding_statement,
    publish_finding, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn verifying_key(seed: u8) -> KeyBytes {
    signing_key(seed).verifying_key().to_bytes()
}

fn build_registry() -> Result<BindingRegistry, TestCaseError> {
    let mut reg = BindingRegistry::new();
    for (name, seed) in [
        ("node:committer", 11_u8),
        ("node:alice", 21_u8),
        ("node:bob", 22_u8),
        ("node:carol", 23_u8),
        ("node:auditor", 44_u8),
    ] {
        if reg.bind(name, verifying_key(seed)).is_err() {
            return Err(TestCaseError::fail("failed to bind key in registry"));
        }
    }
    Ok(reg)
}

fn make_commitment_body(
    recipients: RecipientSet,
    valid_from: u64,
    valid_until: u64,
) -> CommitmentBody {
    CommitmentBody {
        transfer_id: [0x51; 32],
        payload_digest: [0xD2; 32],
        recipients,
        scope: String::from("sync/scope-a"),
        policy_digest: [0x61; 32],
        authorization: [0xA1; 32],
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy: [0x71; 32],
        retention_expires: valid_until.saturating_add(5_000),
        signer: String::from("node:committer"),
        signer_key: verifying_key(11),
    }
}

fn make_receipt(
    reg: &BindingRegistry,
    signer_seed: u8,
    signer_name: &str,
    recipient_key: KeyBytes,
    claim: ReceiptClaim,
    payload_digest: Digest32,
    scope: &str,
    policy_digest: Digest32,
    valid_from: u64,
    valid_until: u64,
) -> Result<VerifiedReceipt, TestCaseError> {
    let body = ReceiptBody {
        receipt_id: [signer_seed; 32],
        claim,
        payload_digest,
        signer: String::from(signer_name),
        signer_key: verifying_key(signer_seed),
        recipient_key,
        scope: String::from(scope),
        issued_at: valid_from,
        epoch: 1,
        policy_digest,
        valid_from,
        valid_until,
    };
    let sig = signing_key(signer_seed)
        .sign(&body.canonical_bytes())
        .to_bytes();
    match verify_receipt(
        reg,
        &SignedReceipt {
            body,
            signature: sig,
        },
        valid_from,
    ) {
        Ok(verified) => Ok(verified),
        Err(_) => Err(TestCaseError::fail("receipt verification failed")),
    }
}

proptest! {
    #[test]
    fn exact_set_and_single_leaf_merkle_proof_invariants(
        seeds in prop::collection::vec(1_u8..=45_u8, 1..=12),
        query_seed in 1_u8..=60_u8,
    ) {
        let keys: Vec<KeyBytes> = seeds.iter().map(|&s| verifying_key(s)).collect();
        let mut reversed_duped = keys.clone();
        reversed_duped.reverse();
        reversed_duped.extend(keys.iter().copied());

        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(reversed_duped);
        prop_assert_eq!(set_a.root(), set_b.root());

        let qk = verifying_key(query_seed);
        prop_assert_eq!(set_a.contains(&qk), set_b.contains(&qk));
        prop_assert_eq!(set_a.contains(&qk), keys.contains(&qk));

        let body_a = make_commitment_body(set_a, 100, 500);
        let body_b = make_commitment_body(set_b, 100, 500);
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());

        // Single-leaf RecipientSet::Root matches Exact([leaf]) root and validates proof.
        let leaf = verifying_key(query_seed);
        let singleton_root = RecipientSet::Exact(vec![leaf]).root();
        let root_set = RecipientSet::Root {
            root: singleton_root,
            proof: MembershipProof {
                leaf_key: leaf,
                path: Vec::new(),
            },
        };
        prop_assert_eq!(root_set.root(), singleton_root);
        prop_assert!(root_set.contains(&leaf));
        let other_key = verifying_key(query_seed.wrapping_add(1).max(1));
        if other_key != leaf {
            prop_assert!(!root_set.contains(&other_key));
        }
    }

    #[test]
    fn verify_commitment_bounds_time_windows_and_error_paths(
        valid_from in 20_u64..=5_000,
        span in 0_u64..=2_000,
    ) {
        let reg = build_registry()?;
        let sk = signing_key(11);
        let valid_until = valid_from.saturating_add(span);

        // EmptyRecipients.
        let empty_body = make_commitment_body(RecipientSet::Exact(Vec::new()), valid_from, valid_until);
        let empty_signed = sign_commitment(&empty_body, &sk);
        prop_assert_eq!(
            verify_commitment(&reg, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );
        prop_assert_eq!(CommitmentError::EmptyRecipients.label(), "empty_recipients");

        // TooManyRecipients (MAX_RECIPIENTS + 1 distinct keys).
        let mut too_many = Vec::with_capacity(MAX_RECIPIENTS + 1);
        for idx in 0..=MAX_RECIPIENTS {
            let mut k = [0_u8; 32];
            let bytes = u64::try_from(idx).unwrap_or(0).to_be_bytes();
            k[..8].copy_from_slice(&bytes);
            too_many.push(k);
        }
        let many_body = make_commitment_body(RecipientSet::Exact(too_many), valid_from, valid_until);
        let many_signed = sign_commitment(&many_body, &sk);
        prop_assert_eq!(
            verify_commitment(&reg, &many_signed, valid_from),
            Err(CommitmentError::TooManyRecipients { len: MAX_RECIPIENTS + 1 })
        );

        // InvalidInterval (valid_from > valid_until).
        let bad_iv = make_commitment_body(
            RecipientSet::Exact(vec![verifying_key(21)]),
            valid_until.saturating_add(1),
            valid_until,
        );
        let bad_iv_signed = sign_commitment(&bad_iv, &sk);
        prop_assert_eq!(
            verify_commitment(&reg, &bad_iv_signed, valid_from),
            Err(CommitmentError::InvalidInterval)
        );

        // Valid commitment checks inclusive [valid_from, valid_until], NotYetValid, Expired, BadSignature.
        let body = make_commitment_body(
            RecipientSet::Exact(vec![verifying_key(21), verifying_key(22)]),
            valid_from,
            valid_until,
        );
        let signed = sign_commitment(&body, &sk);
        prop_assert!(verify_commitment(&reg, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&reg, &signed, valid_until).is_ok());
        prop_assert_eq!(
            verify_commitment(&reg, &signed, valid_from.saturating_sub(1)),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&reg, &signed, valid_until.saturating_add(1)),
            Err(CommitmentError::Expired)
        );

        let mut tampered = signed;
        tampered.signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_commitment(&reg, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );
    }

    #[test]
    fn evaluate_admission_and_receipts_dimension_gating_and_contradiction(
        valid_from in 100_u64..=2_000,
        span in 50_u64..=500,
    ) {
        let reg = build_registry()?;
        let sk = signing_key(11);
        let valid_until = valid_from.saturating_add(span);
        let body = make_commitment_body(
            RecipientSet::Exact(vec![verifying_key(21), verifying_key(22)]),
            valid_from,
            valid_until,
        );
        let signed = sign_commitment(&body, &sk);
        let Ok(verified) = verify_commitment(&reg, &signed, valid_from) else {
            return Err(TestCaseError::fail("commitment verification failed"));
        };

        // Empty receipt list -> NoCounterpart.
        let (empty_verdict, empty_finding) = evaluate_receipts(&verified, &[]);
        prop_assert_eq!(
            empty_verdict,
            Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart)
        );
        prop_assert!(empty_finding.is_none());
        prop_assert!(!empty_verdict.is_contradiction());

        // Non-Accepted receipt -> ClaimSemantics mismatch.
        let retained = make_receipt(
            &reg,
            23,
            "node:carol",
            verifying_key(23),
            ReceiptClaim::RetainedUntil { until: valid_until },
            body.payload_digest,
            &body.scope,
            body.policy_digest,
            valid_from,
            valid_until,
        )?;
        prop_assert_eq!(
            evaluate_admission(&verified, &retained),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ClaimSemantics
            ))
        );

        // Single-dimension mismatches yield InsufficientEvidence, never Contradiction.
        let diff_digest = make_receipt(
            &reg,
            23,
            "node:carol",
            verifying_key(23),
            ReceiptClaim::Accepted,
            [0xEE; 32],
            &body.scope,
            body.policy_digest,
            valid_from,
            valid_until,
        )?;
        prop_assert_eq!(
            evaluate_admission(&verified, &diff_digest),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ObjectDigest
            ))
        );

        let diff_scope = make_receipt(
            &reg,
            23,
            "node:carol",
            verifying_key(23),
            ReceiptClaim::Accepted,
            body.payload_digest,
            "sync/other-scope",
            body.policy_digest,
            valid_from,
            valid_until,
        )?;
        prop_assert_eq!(
            evaluate_admission(&verified, &diff_scope),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Scope
            ))
        );

        let diff_policy = make_receipt(
            &reg,
            23,
            "node:carol",
            verifying_key(23),
            ReceiptClaim::Accepted,
            body.payload_digest,
            &body.scope,
            [0x99; 32],
            valid_from,
            valid_until,
        )?;
        prop_assert_eq!(
            evaluate_admission(&verified, &diff_policy),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Policy
            ))
        );

        let disjoint_iv = make_receipt(
            &reg,
            23,
            "node:carol",
            verifying_key(23),
            ReceiptClaim::Accepted,
            body.payload_digest,
            &body.scope,
            body.policy_digest,
            valid_until.saturating_add(1),
            valid_until.saturating_add(50),
        )?;
        prop_assert_eq!(
            evaluate_admission(&verified, &disjoint_iv),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Interval
            ))
        );

        // Member accepted receipt -> Consistent.
        let member_ok = make_receipt(
            &reg,
            21,
            "node:alice",
            verifying_key(21),
            ReceiptClaim::Accepted,
            body.payload_digest,
            &body.scope,
            body.policy_digest,
            valid_from,
            valid_until,
        )?;
        prop_assert_eq!(
            evaluate_admission(&verified, &member_ok),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );

        // Non-member accepted receipt with all dimensions aligned -> NonMemberAdmission.
        let non_member = make_receipt(
            &reg,
            23,
            "node:carol",
            verifying_key(23),
            ReceiptClaim::Accepted,
            body.payload_digest,
            &body.scope,
            body.policy_digest,
            valid_from,
            valid_until,
        )?;
        prop_assert_eq!(
            evaluate_admission(&verified, &non_member),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );

        // evaluate_receipts elevates Contradiction over Consistent.
        let (verdict, finding_opt) = evaluate_receipts(&verified, &[member_ok, non_member]);
        prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
        prop_assert!(verdict.is_contradiction());
        prop_assert_eq!(verdict.label(), "non_member_admission");
        let Some(finding) = finding_opt else {
            return Err(TestCaseError::fail("expected contradiction finding"));
        };
        prop_assert_eq!(finding.peer, "node:committer");
        prop_assert_eq!(finding.transfer_id, body.transfer_id);
        prop_assert_eq!(finding.payload_digest, body.payload_digest);
    }

    #[test]
    fn evaluate_commitments_dimension_gating_and_divergence(
        valid_from in 100_u64..=2_000,
        span in 50_u64..=500,
        diverge_digest in any::<bool>(),
    ) {
        let reg = build_registry()?;
        let sk = signing_key(11);
        let valid_until = valid_from.saturating_add(span);
        let body_a = make_commitment_body(
            RecipientSet::Exact(vec![verifying_key(21)]),
            valid_from,
            valid_until,
        );
        let Ok(ver_a) = verify_commitment(&reg, &sign_commitment(&body_a, &sk), valid_from) else {
            return Err(TestCaseError::fail("verify_commitment a failed"));
        };

        // Identical commitment -> Consistent.
        let (same_v, same_f) = evaluate_commitments(&ver_a, &ver_a);
        prop_assert_eq!(same_v, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
        prop_assert!(same_f.is_none());

        // Mismatched authorization -> Dimension(Authorization).
        let mut diff_auth = body_a.clone();
        diff_auth.authorization = [0xBB; 32];
        let Ok(ver_auth) = verify_commitment(&reg, &sign_commitment(&diff_auth, &sk), valid_from) else {
            return Err(TestCaseError::fail("verify_commitment auth failed"));
        };
        let (auth_v, auth_f) = evaluate_commitments(&ver_a, &ver_auth);
        prop_assert_eq!(
            auth_v,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Authorization
            ))
        );
        prop_assert!(auth_f.is_none());

        // Divergent payload digest or recipient set under matching bindings -> DivergentCommitments.
        let mut body_b = body_a;
        if diverge_digest {
            body_b.payload_digest = [0xFE; 32];
        } else {
            body_b.recipients = RecipientSet::Exact(vec![verifying_key(22)]);
        }
        let Ok(ver_b) = verify_commitment(&reg, &sign_commitment(&body_b, &sk), valid_from) else {
            return Err(TestCaseError::fail("verify_commitment b failed"));
        };
        let (div_v, div_f) = evaluate_commitments(&ver_a, &ver_b);
        prop_assert_eq!(div_v, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        prop_assert!(div_f.is_some());
    }

    #[test]
    fn contradiction_counter_dedup_expiry_and_public_log_publish(
        tx_a in any::<[u8; 32]>(),
        tx_b in any::<[u8; 32]>(),
        tx_c in any::<[u8; 32]>(),
        now in 100_u64..=5_000,
        ttl in 10_u64..=500,
    ) {
        prop_assume!(tx_a != tx_b && tx_a != tx_c && tx_b != tx_c);
        let reg = build_registry()?;
        let expires = now.saturating_add(ttl);
        let make_finding = |tx: [u8; 32], peer: &str, ret_exp: u64| Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id: tx,
            payload_digest: [0xD2; 32],
            peer: String::from(peer),
            at: now,
            retention_policy: [0x71; 32],
            retention_expires: ret_exp,
        };

        let f_a = make_finding(tx_a, "node:committer", expires);
        let f_b = make_finding(tx_b, "node:committer", expires);
        let f_c = make_finding(tx_c, "node:committer", expires.saturating_add(100));
        let f_other = make_finding(tx_a, "node:bob", expires);

        prop_assert!(f_a.is_live(expires));
        prop_assert!(!f_a.is_live(expires.saturating_add(1)));

        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());
        // Recording f_a twice still deduplicates to 1 attributable finding.
        counter.record(&f_a);
        counter.record(&f_a);
        counter.record(&f_b);
        counter.record(&f_c);
        counter.record(&f_other);

        prop_assert_eq!(counter.len(), 5);
        prop_assert_eq!(counter.count_attributable("node:committer", expires), 3);
        prop_assert!(counter.meets_threshold("node:committer", 3, expires));
        prop_assert_eq!(counter.count_attributable("node:bob", expires), 1);

        // After expires + 1, only f_c remains live for node:committer; prune_expired drops 4 entries.
        let after = expires.saturating_add(1);
        prop_assert_eq!(counter.count_attributable("node:committer", after), 1);
        prop_assert!(!counter.meets_threshold("node:committer", 2, after));
        prop_assert_eq!(counter.prune_expired(after), 4);
        prop_assert_eq!(counter.len(), 1);

        // Statement determinism and StatementTooLarge bound.
        let stmt_1 = finding_statement(&f_a);
        let stmt_2 = finding_statement(&f_a);
        prop_assert!(stmt_1.is_ok());
        prop_assert_eq!(&stmt_1, &stmt_2);

        let oversized = make_finding(tx_a, &"x".repeat(MAX_STATEMENT_BYTES + 1), expires);
        prop_assert!(matches!(
            finding_statement(&oversized),
            Err(CommitmentError::StatementTooLarge { .. })
        ), "expected the statement to be refused as too large");

        // Public-log integration via publish_finding.
        let mut log = ClaimLog::new();
        let auditor_sk = signing_key(44);
        let event_id = [0x42; 32];
        let pub_res = publish_finding(
            &mut log,
            &reg,
            &f_a,
            event_id,
            "node:auditor",
            &auditor_sk,
            now,
        );
        prop_assert_eq!(pub_res, Ok(event_id));
    }
}
