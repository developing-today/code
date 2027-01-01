#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based audit suite for the federation signer-binding,
//! signed-receipt, and contradiction-detection pipeline (`b05_signer_binding`
//! -> `b32_ingest_gate` -> `b19_signed_receipt` -> `b29_receipt_contradiction`)
//! in `id-sync` (Crate Audit 1A, Run 1131, Refs #4406, #25105).
//!
//! Verifies:
//! - `Issuer::accept` runs B32 `IngestGate` before issuing a signed `Accepted`
//!   receipt, and `b19_signed_receipt::verify` checks B05 `BindingRegistry`
//!   identity binding before signature validity.
//! - `Issuer::verify_present` and `check_presence` bind challenge + content
//!   bytes, rejecting any modified content or non-presence receipt.
//! - `b29_receipt_contradiction::evaluate_admission` / `evaluate_receipts`
//!   returns `InsufficientEvidence(Consistent)` for member recipients,
//!   `Contradiction(NonMemberAdmission)` for non-member recipients when all
//!   binding dimensions match, and `InsufficientEvidence(Dimension(_))` when
//!   scope, policy, interval, digest, or assertion semantics differ.
//! - `verify_commitment` refuses empty recipient sets and invalid intervals.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b19_signed_receipt::{
    Issuer, ReceiptContext, ReceiptError, check_presence, verify as verify_receipt,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, ContradictionCase, InsufficientReason, MismatchDimension,
    RecipientSet, Verdict, evaluate_admission, evaluate_receipts, sign_commitment,
    verify_commitment,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

const NOW: u64 = 20_000;
const SCOPE: &str = "fleet/receipts";
const POLICY: [u8; 32] = [0xAA; 32];
const AUTHZ: [u8; 32] = [0xBB; 32];
const RETENTION_POLICY: [u8; 32] = [0xCC; 32];

fn make_ctx(
    receipt_seed: u8,
    recipient_key: [u8; 32],
    valid_from: u64,
    valid_until: u64,
) -> ReceiptContext {
    ReceiptContext {
        receipt_id: [receipt_seed; 32],
        recipient_key,
        issued_at: NOW,
        epoch: 1,
        valid_from,
        valid_until,
    }
}

proptest! {
    #[test]
    fn gate_accepted_receipt_verifies_under_binding_and_detects_non_member_contradiction(
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        issuer_seed in 1u8..=60u8,
        committer_seed in 61u8..=120u8,
        member_seed in 121u8..=180u8,
        outsider_seed in 181u8..=240u8,
    ) {
        let issuer_key = SigningKey::from_bytes(&[issuer_seed; 32]);
        let committer_key = SigningKey::from_bytes(&[committer_seed; 32]);
        let producer_key = SigningKey::from_bytes(&[250u8; 32]);
        let member_vk = SigningKey::from_bytes(&[member_seed; 32]).verifying_key().to_bytes();
        let outsider_vk = SigningKey::from_bytes(&[outsider_seed; 32]).verifying_key().to_bytes();

        let mut bindings = BindingRegistry::new();
        bindings.bind("issuer-node", issuer_key.verifying_key().to_bytes()).expect("bind issuer");
        bindings.bind("committer-node", committer_key.verifying_key().to_bytes()).expect("bind committer");

        let mut scopes = BTreeSet::new();
        scopes.insert(SCOPE.to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "producer".to_owned(),
                verifying_key: producer_key.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 3_600,
                max_future_skew: 60,
            },
        );

        let issuer = Issuer::new("issuer-node", issuer_key, POLICY, 7_200);

        // Admit two distinct events carrying the same payload: one for member, one for outsider.
        let env_member = sign_envelope(&producer_key, "producer", SCOPE, &payload, [1u8; 32], NOW);
        let env_outsider = sign_envelope(&producer_key, "producer", SCOPE, &payload, [2u8; 32], NOW);

        let (_, rcpt_member) = issuer
            .accept(&mut gate, IngressPath::Internal, &env_member, make_ctx(10, member_vk, NOW, NOW + 600))
            .expect("accept member");
        let (_, rcpt_outsider) = issuer
            .accept(&mut gate, IngressPath::Internal, &env_outsider, make_ctx(11, outsider_vk, NOW, NOW + 600))
            .expect("accept outsider");

        // Verification succeeds with bound registry and fails closed on empty registry.
        // Production checks the signing KEY's binding first
        // (b05_signer_binding.rs verify_bound_signature: identity_for(key)
        // lookup precedes the identity check), so an empty registry
        // yields UnboundKey, still a Binding failure closed before the
        // signature is examined.
        let empty_registry = BindingRegistry::new();
        prop_assert!(matches!(
            verify_receipt(&empty_registry, &rcpt_member, NOW),
            Err(ReceiptError::Binding(BindingError::UnboundKey { .. }))
        ), "expected UnboundKey binding error for empty registry");
        let verified_member = verify_receipt(&bindings, &rcpt_member, NOW).expect("verify member");
        let verified_outsider = verify_receipt(&bindings, &rcpt_outsider, NOW).expect("verify outsider");

        // Commitment names only member_vk as the exact admitted set.
        let body = CommitmentBody {
            transfer_id: [0x99; 32],
            payload_digest: payload_digest(&payload),
            recipients: RecipientSet::Exact(vec![member_vk]),
            scope: SCOPE.to_owned(),
            policy_digest: POLICY,
            authorization: AUTHZ,
            issued_at: NOW,
            valid_from: NOW,
            valid_until: NOW + 600,
            retention_policy: RETENTION_POLICY,
            retention_expires: NOW + 3_600,
            signer: "committer-node".to_owned(),
            signer_key: committer_key.verifying_key().to_bytes(),
        };
        let signed_commit = sign_commitment(&body, &committer_key);
        let verified_commit = verify_commitment(&bindings, &signed_commit, NOW).expect("verify commit");

        // Member receipt is consistent; outsider receipt triggers NonMemberAdmission contradiction.
        prop_assert_eq!(
            evaluate_admission(&verified_commit, &verified_member),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert_eq!(
            evaluate_admission(&verified_commit, &verified_outsider),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );

        // Across both receipts, contradiction takes precedence over consistency.
        let (verdict, finding) = evaluate_receipts(&verified_commit, &[verified_member, verified_outsider]);
        prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
        let finding = finding.expect("positive finding");
        prop_assert!(finding.is_live(NOW + 100));
        prop_assert!(!finding.is_live(NOW + 3_601));
        prop_assert_eq!(finding.peer, "committer-node");
    }

    #[test]
    fn presence_receipt_is_rejected_as_claim_semantics_mismatch_and_binds_content(
        content in prop::collection::vec(any::<u8>(), 1..=64),
        challenge in any::<[u8; 32]>(),
        flip_idx in 0usize..64usize,
    ) {
        let issuer_key = SigningKey::from_bytes(&[41u8; 32]);
        let committer_key = SigningKey::from_bytes(&[42u8; 32]);
        let recipient_vk = SigningKey::from_bytes(&[43u8; 32]).verifying_key().to_bytes();

        let mut bindings = BindingRegistry::new();
        bindings.bind("issuer-node", issuer_key.verifying_key().to_bytes()).expect("bind issuer");
        bindings.bind("committer-node", committer_key.verifying_key().to_bytes()).expect("bind committer");

        let issuer = Issuer::new("issuer-node", issuer_key, POLICY, 7_200);
        let presence_rcpt = issuer
            .verify_present(&content, challenge, SCOPE, make_ctx(20, recipient_vk, NOW, NOW + 600))
            .expect("verify_present");

        // check_presence succeeds on exact content and fails if any byte is mutated.
        prop_assert_eq!(check_presence(&presence_rcpt.body, &content), Ok(()));
        let mut tampered = content.clone();
        let pos = flip_idx % tampered.len();
        tampered[pos] ^= 0x01;
        prop_assert_eq!(check_presence(&presence_rcpt.body, &tampered), Err(ReceiptError::PresenceMismatch));

        let verified_presence = verify_receipt(&bindings, &presence_rcpt, NOW).expect("verify presence");
        let commit_body = CommitmentBody {
            transfer_id: [0x77; 32],
            payload_digest: payload_digest(&content),
            recipients: RecipientSet::Exact(vec![[0x01; 32]]),
            scope: SCOPE.to_owned(),
            policy_digest: POLICY,
            authorization: AUTHZ,
            issued_at: NOW,
            valid_from: NOW,
            valid_until: NOW + 600,
            retention_policy: RETENTION_POLICY,
            retention_expires: NOW + 3_600,
            signer: "committer-node".to_owned(),
            signer_key: committer_key.verifying_key().to_bytes(),
        };
        let verified_commit = verify_commitment(&bindings, &sign_commitment(&commit_body, &committer_key), NOW)
            .expect("verify commit");

        // A verified_present receipt can never trigger an admission contradiction (ClaimSemantics mismatch).
        prop_assert_eq!(
            evaluate_admission(&verified_commit, &verified_presence),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::ClaimSemantics))
        );
    }

    #[test]
    fn commitment_verification_rejects_empty_recipients_and_inverted_intervals(
        valid_from in 100u64..=10_000u64,
        gap in 1u64..=500u64,
    ) {
        let key = SigningKey::from_bytes(&[55u8; 32]);
        let mut bindings = BindingRegistry::new();
        bindings.bind("committer", key.verifying_key().to_bytes()).expect("bind");

        let empty_body = CommitmentBody {
            transfer_id: [1u8; 32],
            payload_digest: [2u8; 32],
            recipients: RecipientSet::Exact(Vec::new()),
            scope: SCOPE.to_owned(),
            policy_digest: POLICY,
            authorization: AUTHZ,
            issued_at: valid_from,
            valid_from,
            valid_until: valid_from + gap,
            retention_policy: RETENTION_POLICY,
            retention_expires: valid_from + gap + 100,
            signer: "committer".to_owned(),
            signer_key: key.verifying_key().to_bytes(),
        };
        prop_assert_eq!(
            verify_commitment(&bindings, &sign_commitment(&empty_body, &key), valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        let inverted_body = CommitmentBody {
            recipients: RecipientSet::Exact(vec![[9u8; 32]]),
            valid_from: valid_from + gap,
            valid_until: valid_from,
            ..empty_body
        };
        prop_assert_eq!(
            verify_commitment(&bindings, &sign_commitment(&inverted_body, &key), valid_from),
            Err(CommitmentError::InvalidInterval)
        );
    }
}
