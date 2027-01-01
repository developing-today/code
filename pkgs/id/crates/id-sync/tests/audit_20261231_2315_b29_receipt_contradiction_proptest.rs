//! Property-based audit tests for `id_sync::federation::slices::b29_receipt_contradiction`.
//!
//! Covers `RecipientSet` canonical root/membership order-invariance,
//! `verify_commitment` validation and rejection paths, `evaluate_commitments`
//! dimension-mismatch vs `DivergentCommitments` vs `Consistent` verdicts,
//! `ContradictionCounter` deduplication and expiry pruning, and `publish_finding`
//! integration into `b27_claim_log::ClaimLog` with neutral reputation evidence.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b27_claim_log::ClaimLog;
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    InsufficientReason, MismatchDimension, RecipientSet, Verdict, evaluate_commitments,
    evaluate_receipts, finding_statement, publish_finding, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

#[allow(clippy::too_many_arguments)]
fn make_commitment_body(
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: String,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    signer: String,
    signer_key: [u8; 32],
) -> CommitmentBody {
    CommitmentBody {
        transfer_id,
        payload_digest,
        recipients,
        scope,
        policy_digest,
        authorization,
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy: [9u8; 32],
        retention_expires: valid_until.saturating_add(600),
        signer,
        signer_key,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `RecipientSet::Exact` canonicalizes order and duplicates: reversing or
    /// duplicating keys yields the exact same `root()` and `canonical_bytes()`.
    #[test]
    fn recipient_set_root_and_canonical_bytes_are_order_and_dup_invariant(
        signer_seed in arb_bytes32(),
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        policy_digest in arb_bytes32(),
        authorization in arb_bytes32(),
        keys in prop::collection::vec(arb_bytes32(), 1..=8),
        valid_from in 10u64..=10_000,
        span in 0u64..=1_000,
    ) {
        let sk = key_from_seed(signer_seed);
        let pk = sk.verifying_key().to_bytes();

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

        let valid_until = valid_from.saturating_add(span);
        let body_a = make_commitment_body(
            transfer_id,
            payload_digest,
            set_a,
            "scope-a".to_owned(),
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "srv-a".to_owned(),
            pk,
        );
        let body_b = make_commitment_body(
            transfer_id,
            payload_digest,
            set_b,
            "scope-a".to_owned(),
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "srv-a".to_owned(),
            pk,
        );
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
    }

    /// `verify_commitment` accepts valid commitments inside `[valid_from, valid_until]`
    /// and rejects empty recipients, inverted intervals, unbound keys, corrupted
    /// signatures, `NotYetValid`, and `Expired`.
    #[test]
    fn verify_commitment_validates_shape_binding_signature_and_window(
        signer_seed in arb_bytes32(),
        unbound_seed in arb_bytes32(),
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        rcpt in arb_bytes32(),
        valid_from in 100u64..=10_000,
        span in 1u64..=1_000,
        flip_byte in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let sk = key_from_seed(signer_seed);
        let pk = sk.verifying_key().to_bytes();
        let unbound_sk = key_from_seed(unbound_seed);
        let unbound_pk = unbound_sk.verifying_key().to_bytes();
        prop_assume!(pk != unbound_pk);

        let mut registry = BindingRegistry::new();
        registry.bind("srv-a", pk).unwrap();

        let valid_until = valid_from + span;
        let body = make_commitment_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![rcpt]),
            "scope-1".to_owned(),
            [1u8; 32],
            [2u8; 32],
            valid_from,
            valid_until,
            "srv-a".to_owned(),
            pk,
        );
        let signed = sign_commitment(&body, &sk);

        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &signed, valid_until).is_ok());
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        // Empty recipients -> EmptyRecipients.
        let mut empty_body = body.clone();
        empty_body.recipients = RecipientSet::Exact(Vec::new());
        prop_assert_eq!(
            verify_commitment(&registry, &sign_commitment(&empty_body, &sk), valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted interval -> InvalidInterval.
        let mut bad_interval = body.clone();
        bad_interval.valid_from = valid_until + 1;
        bad_interval.valid_until = valid_from;
        prop_assert_eq!(
            verify_commitment(&registry, &sign_commitment(&bad_interval, &sk), valid_from),
            Err(CommitmentError::InvalidInterval)
        );

        // Unbound key -> Binding(UnboundKey).
        let mut unbound_body = body;
        unbound_body.signer_key = unbound_pk;
        let err = verify_commitment(&registry, &sign_commitment(&unbound_body, &unbound_sk), valid_from).unwrap_err();
        let err_is_unbound_key =
            matches!(err, CommitmentError::Binding(BindingError::UnboundKey { .. }));
        prop_assert!(err_is_unbound_key);

        // Bad signature -> BadSignature.
        let mut bad_sig = signed;
        bad_sig.signature[flip_byte] ^= flip_mask;
        prop_assert_eq!(
            verify_commitment(&registry, &bad_sig, valid_from),
            Err(CommitmentError::BadSignature)
        );
    }

    /// `evaluate_commitments` reports `Consistent` for matching commitments,
    /// `Dimension(...)` when any binding dimension differs, and
    /// `DivergentCommitments` when all binding dimensions match but payload
    /// digest or recipient set diverges; `publish_finding` logs a neutral B27 claim.
    #[test]
    fn evaluate_commitments_and_publish_finding_invariants(
        signer_seed in arb_bytes32(),
        auditor_seed in arb_bytes32(),
        transfer_id in arb_bytes32(),
        digest_a in arb_bytes32(),
        digest_b in arb_bytes32(),
        rcpt_a in arb_bytes32(),
        rcpt_b in arb_bytes32(),
        policy_digest in arb_bytes32(),
        authorization in arb_bytes32(),
        event_id in arb_bytes32(),
        valid_from in 100u64..=10_000,
    ) {
        prop_assume!(digest_a != digest_b && rcpt_a != rcpt_b);
        let sk = key_from_seed(signer_seed);
        let pk = sk.verifying_key().to_bytes();
        let aud_sk = key_from_seed(auditor_seed);
        let aud_pk = aud_sk.verifying_key().to_bytes();
        prop_assume!(pk != aud_pk);

        let mut registry = BindingRegistry::new();
        registry.bind("srv-committer", pk).unwrap();
        registry.bind("srv-auditor", aud_pk).unwrap();

        let valid_until = valid_from + 100;
        let base_body = make_commitment_body(
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![rcpt_a]),
            "scope-x".to_owned(),
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "srv-committer".to_owned(),
            pk,
        );
        let vc1 = verify_commitment(&registry, &sign_commitment(&base_body, &sk), valid_from).unwrap();

        // Identical commitment -> Consistent, no finding.
        let (v_same, f_same) = evaluate_commitments(&vc1, &vc1);
        prop_assert_eq!(v_same, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
        prop_assert!(f_same.is_none());

        // Empty receipt list -> NoCounterpart.
        let (v_none, f_none) = evaluate_receipts(&vc1, &[]);
        prop_assert_eq!(v_none, Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart));
        prop_assert!(f_none.is_none());

        // Scope mismatch -> Dimension(Scope).
        let mut diff_scope = base_body.clone();
        diff_scope.scope = "scope-y".to_owned();
        let vc_scope = verify_commitment(&registry, &sign_commitment(&diff_scope, &sk), valid_from).unwrap();
        let (v_scope, _) = evaluate_commitments(&vc1, &vc_scope);
        prop_assert_eq!(
            v_scope,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );

        // Divergent payload digest under identical bindings -> DivergentCommitments.
        let mut div_body = base_body;
        div_body.payload_digest = digest_b;
        div_body.recipients = RecipientSet::Exact(vec![rcpt_b]);
        let vc_div = verify_commitment(&registry, &sign_commitment(&div_body, &sk), valid_from).unwrap();
        let (v_div, finding_opt) = evaluate_commitments(&vc1, &vc_div);
        prop_assert_eq!(v_div, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        prop_assert!(v_div.is_contradiction());

        let finding = finding_opt.unwrap();
        prop_assert!(finding.is_live(valid_until));
        prop_assert!(finding_statement(&finding).is_ok());

        // Counter deduplicates re-reports of the same (transfer_id, payload_digest).
        let mut counter = ContradictionCounter::new();
        counter.record(&finding);
        counter.record(&finding);
        prop_assert_eq!(counter.count_attributable("srv-committer", valid_from), 1);
        prop_assert!(counter.meets_threshold("srv-committer", 1, valid_from));
        prop_assert!(!counter.meets_threshold("srv-committer", 2, valid_from));
        prop_assert_eq!(
            counter.count_attributable("srv-committer", finding.retention_expires + 1),
            0
        );

        // Publishing to ClaimLog creates a verifiable claim with neutral reputation evidence.
        let mut log = ClaimLog::new();
        let logged_id = publish_finding(
            &mut log,
            &registry,
            &finding,
            event_id,
            "srv-auditor",
            &aud_sk,
            valid_from,
        )
        .unwrap();
        prop_assert_eq!(logged_id, event_id);
        prop_assert_eq!(log.len(), 1);
        let ev = log.evidence().next().unwrap();
        prop_assert!(!ev.alters_reputation_score());
        prop_assert_eq!(ev.reputation_delta(), 0);
        prop_assert_eq!(ev.subject, "srv-committer");
    }
}

#[test]
fn contradiction_is_live_boundary() {
    let finding = Contradiction {
        case: ContradictionCase::NonMemberAdmission,
        transfer_id: [1u8; 32],
        payload_digest: [2u8; 32],
        peer: "peer-1".to_owned(),
        at: 10,
        retention_policy: [3u8; 32],
        retention_expires: 100,
    };
    assert!(finding.is_live(100));
    assert!(!finding.is_live(101));
}
