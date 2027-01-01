//! Property-based invariants for `federation::slices::b29_receipt_contradiction`.
//!
//! Covers `RecipientSet::Exact` root & membership invariants, `verify_commitment`
//! validity and signature/binding checks, `evaluate_admission` / `evaluate_receipts`
//! (`NonMemberAdmission` vs `Consistent` / `Dimension`), `evaluate_commitments`
//! (`DivergentCommitments`), `ContradictionCounter` collusion threshold and
//! expiry pruning, and `publish_finding` integration with B27 `ClaimLog`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{Issuer, ReceiptContext, verify};
use id_sync::federation::slices::b27_claim_log::ClaimLog;
use id_sync::federation::slices::b29_receipt_contradiction::{
    COLLUSION_WINDOW, CommitmentBody, CommitmentError, ContradictionCase, ContradictionCounter,
    DEFAULT_COLLUSION_THRESHOLD, InsufficientReason, MAX_RECIPIENTS, MismatchDimension,
    RecipientSet, Verdict, evaluate_admission, evaluate_commitments, evaluate_receipts,
    finding_statement, publish_finding, sign_commitment, verify_commitment,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn non_member_admission_and_divergent_commitments_invariants(
        seed_sender in any::<[u8; 32]>(),
        seed_recv_a in any::<[u8; 32]>(),
        seed_recv_b in any::<[u8; 32]>(),
        seed_reporter in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        auth_digest in any::<[u8; 32]>(),
        ret_policy in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        t0 in 100u64..10_000,
    ) {
        let sk_sender = SigningKey::from_bytes(&seed_sender);
        let sk_a = SigningKey::from_bytes(&seed_recv_a);
        let sk_b = SigningKey::from_bytes(&seed_recv_b);
        let sk_rep = SigningKey::from_bytes(&seed_reporter);
        let vk_sender = sk_sender.verifying_key().to_bytes();
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_b = sk_b.verifying_key().to_bytes();
        let vk_rep = sk_rep.verifying_key().to_bytes();
        prop_assume!(
            vk_sender != vk_a && vk_sender != vk_b && vk_sender != vk_rep
                && vk_a != vk_b && vk_a != vk_rep && vk_b != vk_rep
        );

        let scope = "scope-main";
        let digest = payload_digest(&payload);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("sender", vk_sender).is_ok());
        prop_assert!(registry.bind("recv-a", vk_a).is_ok());
        prop_assert!(registry.bind("recv-b", vk_b).is_ok());
        prop_assert!(registry.bind("reporter", vk_rep).is_ok());

        // Commitment names only recv-a (not recv-b).
        let set_a = RecipientSet::Exact(vec![vk_a]);
        prop_assert!(set_a.contains(&vk_a));
        prop_assert!(!set_a.contains(&vk_b));

        let body_a = CommitmentBody {
            transfer_id,
            payload_digest: digest,
            recipients: set_a,
            scope: scope.to_owned(),
            policy_digest,
            authorization: auth_digest,
            issued_at: t0,
            valid_from: t0,
            valid_until: t0.saturating_add(100),
            retention_policy: ret_policy,
            retention_expires: t0.saturating_add(500),
            signer: "sender".to_owned(),
            signer_key: vk_sender,
        };
        let signed_a = sign_commitment(&body_a, &sk_sender);
        let Ok(ver_a) = verify_commitment(&registry, &signed_a, t0) else {
            prop_assert!(false, "expected valid commitment A");
            return Ok(());
        };

        // Validity window checks on verify_commitment.
        prop_assert_eq!(
            verify_commitment(&registry, &signed_a, t0.saturating_sub(1)),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed_a, t0.saturating_add(101)),
            Err(CommitmentError::Expired)
        );

        // Divergent commitment for the same transfer with different recipient set.
        let body_b = CommitmentBody {
            recipients: RecipientSet::Exact(vec![vk_b]),
            ..body_a
        };
        let signed_b = sign_commitment(&body_b, &sk_sender);
        let Ok(ver_b) = verify_commitment(&registry, &signed_b, t0) else {
            prop_assert!(false, "expected valid commitment B");
            return Ok(());
        };

        let (div_verdict, div_finding) = evaluate_commitments(&ver_a, &ver_b);
        prop_assert_eq!(
            div_verdict,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        prop_assert!(div_verdict.is_contradiction());
        prop_assert!(div_finding.is_some());

        // Issue an accepted receipt for recv-b (NOT in ver_a's recipient set).
        let mut scopes = BTreeSet::new();
        scopes.insert(scope.to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "recv-b".to_owned(),
                verifying_key: vk_b,
                scopes,
            }],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 100,
            },
        );
        let issuer = Issuer::new("recv-b", sk_b.clone(), policy_digest, 200);
        let env = sign_envelope(&sk_b, "recv-b", scope, &payload, event_id, t0);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key: vk_b,
            issued_at: t0,
            epoch: 1,
            valid_from: t0,
            valid_until: t0.saturating_add(100),
        };
        let Ok((_, r_acc)) = issuer.accept(&mut gate, IngressPath::Remote, &env, ctx) else {
            prop_assert!(false, "expected accepted receipt");
            return Ok(());
        };
        let Ok(v_acc) = verify(&registry, &r_acc, t0) else {
            prop_assert!(false, "expected verified receipt");
            return Ok(());
        };

        let adm_verdict = evaluate_admission(&ver_a, &v_acc);
        prop_assert_eq!(
            adm_verdict,
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );
        let (batch_verdict, batch_finding) = evaluate_receipts(&ver_a, &[v_acc]);
        prop_assert_eq!(batch_verdict, adm_verdict);
        let Some(finding) = batch_finding else {
            prop_assert!(false, "expected contradiction finding");
            return Ok(());
        };
        prop_assert!(finding.is_live(t0));
        prop_assert!(finding_statement(&finding).is_ok());

        // Publish finding into B27 ClaimLog.
        let mut claim_log = ClaimLog::new();
        prop_assert_eq!(
            publish_finding(&mut claim_log, &registry, &finding, claim_id, "reporter", &sk_rep, t0),
            Ok(claim_id)
        );
        prop_assert_eq!(claim_log.len(), 1);

        // ContradictionCounter collusion threshold & expiry pruning.
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());
        for i in 0u8..3u8 {
            let mut f = finding.clone();
            f.transfer_id[0] = f.transfer_id[0].wrapping_add(i);
            counter.record(&f);
        }
        prop_assert_eq!(counter.len(), 3);
        prop_assert_eq!(counter.count_attributable(&finding.peer, t0), DEFAULT_COLLUSION_THRESHOLD);
        prop_assert!(counter.meets_threshold(&finding.peer, DEFAULT_COLLUSION_THRESHOLD, t0));

        let after_window = t0.saturating_add(COLLUSION_WINDOW).saturating_add(1);
        prop_assert_eq!(counter.count_attributable(&finding.peer, after_window), 0);
        let pruned = counter.prune_expired(finding.retention_expires.saturating_add(1));
        prop_assert_eq!(pruned, 3);
        prop_assert!(counter.is_empty());
    }
}

#[test]
fn commitment_error_bounds_and_labels() {
    let sk = SigningKey::from_bytes(&[4u8; 32]);
    let vk = sk.verifying_key().to_bytes();
    let mut registry = BindingRegistry::new();
    assert!(registry.bind("s", vk).is_ok());

    let empty = CommitmentBody {
        transfer_id: [1u8; 32],
        payload_digest: [2u8; 32],
        recipients: RecipientSet::Exact(Vec::new()),
        scope: "sc".to_owned(),
        policy_digest: [3u8; 32],
        authorization: [4u8; 32],
        issued_at: 10,
        valid_from: 10,
        valid_until: 20,
        retention_policy: [5u8; 32],
        retention_expires: 30,
        signer: "s".to_owned(),
        signer_key: vk,
    };
    let signed_empty = sign_commitment(&empty, &sk);
    assert_eq!(
        verify_commitment(&registry, &signed_empty, 10),
        Err(CommitmentError::EmptyRecipients)
    );

    // The cap applies to the canonical (deduplicated) key count, so the
    // over-cap set must hold MAX_RECIPIENTS + 1 *distinct* keys.
    let distinct: Vec<[u8; 32]> = (0..=MAX_RECIPIENTS)
        .map(|i| {
            let mut k = [0u8; 32];
            k[..8].copy_from_slice(&(i as u64).to_le_bytes());
            k
        })
        .collect();
    let too_many = CommitmentBody {
        recipients: RecipientSet::Exact(distinct),
        ..empty
    };
    let signed_many = sign_commitment(&too_many, &sk);
    assert_eq!(
        verify_commitment(&registry, &signed_many, 10),
        Err(CommitmentError::TooManyRecipients {
            len: MAX_RECIPIENTS + 1,
        })
    );

    assert_eq!(CommitmentError::EmptyRecipients.label(), "empty_recipients");
    assert_eq!(MismatchDimension::ObjectDigest.label(), "object_digest");
    assert_eq!(InsufficientReason::Consistent.label(), "consistent");
    assert_eq!(
        ContradictionCase::NonMemberAdmission.label(),
        "non_member_admission"
    );
    assert_eq!(
        Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart).label(),
        "no_counterpart"
    );
}
