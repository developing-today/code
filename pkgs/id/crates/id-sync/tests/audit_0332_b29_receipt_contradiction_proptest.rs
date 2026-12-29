//! Property-based audit suite for `id_sync::federation::slices::b29_receipt_contradiction`
//! (Refs #4406, #25105).
//!
//! Covers `RecipientSet::Exact` canonical Merkle root permutation/dedup invariance,
//! `verify_commitment` shape/interval/binding/signature/validity enforcement,
//! `evaluate_commitments` dimension-mismatch and divergence verdicts,
//! `ContradictionCounter` deduplication/expiry/pruning, and B27 `publish_finding`
//! integration with S1.98 reputation-neutral evidence.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{ClaimLog, MAX_STATEMENT_BYTES};
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, DEFAULT_COLLUSION_THRESHOLD, FINDING_STATEMENT_DOMAIN,
    InsufficientReason, MAX_RECIPIENTS, MismatchDimension, RecipientSet, Verdict,
    evaluate_commitments, finding_statement, publish_finding, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn make_body(
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: &str,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    signer: &str,
    key: &SigningKey,
) -> CommitmentBody {
    CommitmentBody {
        transfer_id,
        payload_digest,
        recipients,
        scope: scope.to_owned(),
        policy_digest,
        authorization,
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy: policy_digest,
        retention_expires: valid_until.saturating_add(600),
        signer: signer.to_owned(),
        signer_key: key.verifying_key().to_bytes(),
    }
}

proptest! {
    #[test]
    fn recipient_set_exact_root_is_order_and_duplicate_invariant(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..16),
        extra_key in any::<[u8; 32]>(),
    ) {
        let mut reversed = keys.clone();
        reversed.reverse();

        let mut duplicated = keys.clone();
        duplicated.extend_from_slice(&keys);

        let set_a = RecipientSet::Exact(keys.clone());
        let set_rev = RecipientSet::Exact(reversed);
        let set_dup = RecipientSet::Exact(duplicated);

        prop_assert_eq!(set_a.root(), set_rev.root());
        prop_assert_eq!(set_a.root(), set_dup.root());

        for k in &keys {
            prop_assert!(set_a.contains(k));
        }
        prop_assert_eq!(set_a.contains(&extra_key), keys.contains(&extra_key));
    }

    #[test]
    fn verify_commitment_enforces_shape_interval_binding_signature_and_time(
        seed_bound in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        valid_from in 10_u64..10_000,
        span in 1_u64..1_000,
    ) {
        prop_assume!(seed_bound != seed_unbound);
        let valid_until = valid_from + span;

        let bound_key = SigningKey::from_bytes(&seed_bound);
        let unbound_key = SigningKey::from_bytes(&seed_unbound);
        let mut registry = BindingRegistry::new();
        registry
            .bind("committer-a", bound_key.verifying_key().to_bytes())
            .expect("bind committer");

        // Empty recipients rejected.
        let empty_body = make_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(Vec::new()),
            "scope-a",
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "committer-a",
            &bound_key,
        );
        prop_assert!(empty_body.canonical_bytes().starts_with(COMMITMENT_DOMAIN));
        let empty_signed = sign_commitment(&empty_body, &bound_key);
        let err_empty = verify_commitment(&registry, &empty_signed, valid_from).unwrap_err();
        prop_assert_eq!(err_empty.label(), "empty_recipients");
        prop_assert_eq!(err_empty, CommitmentError::EmptyRecipients);

        // Invalid interval (valid_from > valid_until) rejected.
        let bad_iv_body = make_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient]),
            "scope-a",
            policy_digest,
            authorization,
            valid_until + 1,
            valid_until,
            "committer-a",
            &bound_key,
        );
        let bad_iv_signed = sign_commitment(&bad_iv_body, &bound_key);
        let err_iv = verify_commitment(&registry, &bad_iv_signed, valid_until).unwrap_err();
        prop_assert_eq!(&err_iv, &CommitmentError::InvalidInterval);
        prop_assert_eq!(err_iv.label(), "invalid_interval");

        // Unbound key rejected before signature.
        let unbound_body = make_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient]),
            "scope-a",
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "committer-a",
            &unbound_key,
        );
        let unbound_signed = sign_commitment(&unbound_body, &unbound_key);
        let err_bind = verify_commitment(&registry, &unbound_signed, valid_from).unwrap_err();
        prop_assert_eq!(err_bind.label(), "binding");

        // Valid commitment checks out across [valid_from, valid_until], fails outside.
        let good_body = make_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient]),
            "scope-a",
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "committer-a",
            &bound_key,
        );
        let good_signed = sign_commitment(&good_body, &bound_key);
        prop_assert!(verify_commitment(&registry, &good_signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &good_signed, valid_until).is_ok());
        prop_assert_eq!(
            verify_commitment(&registry, &good_signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &good_signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        // Tampered signature yields BadSignature.
        let mut bad_sig = good_signed;
        bad_sig.signature[0] ^= 0x01;
        let err_sig = verify_commitment(&registry, &bad_sig, valid_from).unwrap_err();
        prop_assert_eq!(&err_sig, &CommitmentError::BadSignature);
        prop_assert_eq!(err_sig.label(), "bad_signature");
    }

    #[test]
    fn evaluate_commitments_classifies_dimensions_consistency_and_divergence(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        policy_a in any::<[u8; 32]>(),
        auth_a in any::<[u8; 32]>(),
        recip_a in any::<[u8; 32]>(),
        recip_b in any::<[u8; 32]>(),
        valid_from in 100_u64..10_000,
    ) {
        prop_assume!(digest_a != digest_b);
        prop_assume!(recip_a != recip_b);

        let key = SigningKey::from_bytes(&seed);
        let mut registry = BindingRegistry::new();
        registry
            .bind("peer-x", key.verifying_key().to_bytes())
            .expect("bind peer-x");

        let valid_until = valid_from + 100;
        let base_body = make_body(
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![recip_a]),
            "scope-1",
            policy_a,
            auth_a,
            valid_from,
            valid_until,
            "peer-x",
            &key,
        );
        let v_base = verify_commitment(&registry, &sign_commitment(&base_body, &key), valid_from)
            .expect("verify base");

        // Identical commitments are Consistent.
        let (verdict_same, finding_same) = evaluate_commitments(&v_base, &v_base);
        prop_assert_eq!(
            verdict_same,
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert!(!verdict_same.is_contradiction());
        prop_assert_eq!(verdict_same.label(), "consistent");
        prop_assert!(finding_same.is_none());

        // Different transfer_id -> ObjectDigest mismatch.
        let mut diff_transfer = base_body.clone();
        diff_transfer.transfer_id[0] ^= 0xFF;
        let v_dt = verify_commitment(&registry, &sign_commitment(&diff_transfer, &key), valid_from)
            .expect("verify dt");
        let (v, f) = evaluate_commitments(&v_base, &v_dt);
        prop_assert_eq!(
            v,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ObjectDigest
            ))
        );
        prop_assert!(f.is_none());

        // Different scope -> Scope mismatch.
        let mut diff_scope = base_body.clone();
        diff_scope.scope = "scope-2".to_owned();
        let v_ds = verify_commitment(&registry, &sign_commitment(&diff_scope, &key), valid_from)
            .expect("verify ds");
        prop_assert_eq!(
            evaluate_commitments(&v_base, &v_ds).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );

        // Different policy -> Policy mismatch.
        let mut diff_pol = base_body.clone();
        diff_pol.policy_digest[0] ^= 0xFF;
        let v_dp = verify_commitment(&registry, &sign_commitment(&diff_pol, &key), valid_from)
            .expect("verify dp");
        prop_assert_eq!(
            evaluate_commitments(&v_base, &v_dp).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy))
        );

        // Different authorization -> Authorization mismatch.
        let mut diff_auth = base_body.clone();
        diff_auth.authorization[0] ^= 0xFF;
        let v_da = verify_commitment(&registry, &sign_commitment(&diff_auth, &key), valid_from)
            .expect("verify da");
        prop_assert_eq!(
            evaluate_commitments(&v_base, &v_da).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Authorization
            ))
        );

        // Disjoint interval -> Interval mismatch.
        let mut diff_iv = base_body.clone();
        diff_iv.valid_from = valid_until + 10;
        diff_iv.valid_until = valid_until + 50;
        let v_di = verify_commitment(
            &registry,
            &sign_commitment(&diff_iv, &key),
            valid_until + 10,
        )
        .expect("verify di");
        prop_assert_eq!(
            evaluate_commitments(&v_base, &v_di).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Interval
            ))
        );

        // Same transfer/scope/policy/auth/interval but different digest -> DivergentCommitments.
        let mut div_digest = base_body;
        div_digest.payload_digest = digest_b;
        let v_div = verify_commitment(&registry, &sign_commitment(&div_digest, &key), valid_from)
            .expect("verify div");
        let (verdict_div, finding_div) = evaluate_commitments(&v_base, &v_div);
        prop_assert_eq!(
            verdict_div,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        prop_assert!(verdict_div.is_contradiction());
        prop_assert_eq!(verdict_div.label(), "divergent_commitments");
        let finding = finding_div.expect("divergent finding present");
        prop_assert_eq!(&finding.peer, &"peer-x");
        prop_assert_eq!(finding.transfer_id, transfer_id);
        prop_assert!(finding.is_live(finding.retention_expires));
        prop_assert!(!finding.is_live(finding.retention_expires.saturating_add(1)));

        // Statement rendering is deterministic, domain-prefixed, and within MAX_STATEMENT_BYTES.
        let stmt = finding_statement(&finding).expect("finding statement fits");
        prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
        prop_assert!(stmt.len() <= MAX_STATEMENT_BYTES);
    }

    #[test]
    fn contradiction_counter_dedup_expiry_pruning_and_public_log_integration(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        transfers in prop::collection::vec(any::<[u8; 32]>(), 1..8),
        digest in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        now in 100_u64..10_000,
    ) {
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        let mut unique_live = BTreeSet::new();
        for (idx, tid) in transfers.iter().enumerate() {
            let expires = if idx % 2 == 0 { now + 50 } else { now - 1 };
            let f = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: *tid,
                payload_digest: digest,
                peer: "peer-accused".to_owned(),
                at: now,
                retention_policy: policy,
                retention_expires: expires,
            };
            // Record twice to assert deduplication.
            counter.record(&f);
            counter.record(&f);
            if expires >= now {
                unique_live.insert((*tid, digest));
            }
        }

        let expected_live = u32::try_from(unique_live.len()).expect("fits u32");
        prop_assert_eq!(counter.count_attributable("peer-accused", now), expected_live);
        prop_assert_eq!(counter.count_attributable("peer-other", now), 0);
        prop_assert_eq!(
            counter.meets_threshold("peer-accused", DEFAULT_COLLUSION_THRESHOLD, now),
            expected_live >= DEFAULT_COLLUSION_THRESHOLD
        );

        // Pruning drops expired findings while preserving live count.
        let before_len = counter.len();
        let pruned = counter.prune_expired(now);
        prop_assert_eq!(counter.len() + pruned, before_len);
        prop_assert_eq!(counter.count_attributable("peer-accused", now), expected_live);

        // Publish one finding to B27 ClaimLog and verify S1.98 reputation neutrality.
        let author_key = SigningKey::from_bytes(&seed);
        let mut registry = BindingRegistry::new();
        registry
            .bind("auditor-1", author_key.verifying_key().to_bytes())
            .expect("bind auditor");
        let mut log = ClaimLog::new();
        let sample = Contradiction {
            case: ContradictionCase::DivergentCommitments,
            transfer_id: transfers[0],
            payload_digest: digest,
            peer: "peer-accused".to_owned(),
            at: now,
            retention_policy: policy,
            retention_expires: now + 600,
        };
        let logged_id = publish_finding(
            &mut log,
            &registry,
            &sample,
            event_id,
            "auditor-1",
            &author_key,
            now,
        )
        .expect("publish finding");
        prop_assert_eq!(logged_id, event_id);
        prop_assert_eq!(log.len(), 1);
        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
            prop_assert_eq!(ev.subject, "peer-accused");
        }

        // MAX_RECIPIENTS bound check.
        prop_assert_eq!(MAX_RECIPIENTS, 1024);
    }
}
