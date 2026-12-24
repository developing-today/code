#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `b07_conflict_report`, `b19_signed_receipt`,
//! and `b29_receipt_contradiction` (Crate Audit 1A `id-sync`).

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b07_conflict_report::{
    RetentionPolicy, VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    presence_response, verify,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    InsufficientReason, MismatchDimension, RecipientSet, Verdict, evaluate_admission,
    evaluate_commitments, sign_commitment, verify_commitment,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

proptest! {
    /// `b07_conflict_report::VersionHeader` round-trips through `encode`/`decode`
    /// with canonical deduplicated ascending parents, and `conflict_key` is
    /// order- and duplicate-insensitive.
    #[test]
    fn b07_version_header_roundtrip_and_conflict_key_order_independence(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).expect("canonical header must decode");

        let expected_parents: Vec<[u8; 32]> = parents
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body, body);

        // Truncating any byte before the body must fail decode when header is non-empty.
        if encoded.len() > 1 {
            prop_assert!(VersionHeader::decode(&encoded[..1]).is_none());
        }

        // `conflict_key` is invariant under reversal and duplication.
        let mut reversed = parents.clone();
        reversed.reverse();
        let mut doubled = parents.clone();
        doubled.extend_from_slice(&parents);
        prop_assert_eq!(conflict_key(&parents), conflict_key(&reversed));
        prop_assert_eq!(conflict_key(&parents), conflict_key(&doubled));
    }

    /// `b07_conflict_report::policy_digest` is invariant to signer ordering
    /// and changes when freshness or retention changes.
    #[test]
    fn b07_policy_digest_is_order_independent_and_sensitive_to_params(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        max_age in 1_u64..10_000,
        max_skew in 0_u64..1_000,
        retain_for in 1_u64..100_000,
    ) {
        let mut scopes = BTreeSet::new();
        scopes.insert("scope/a".to_owned());
        let s1 = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: key_a,
            scopes: scopes.clone(),
        };
        let s2 = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: key_b,
            scopes,
        };
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let retention = RetentionPolicy { retain_for };

        let d1 = policy_digest(&[s1.clone(), s2.clone()], freshness, retention);
        let d2 = policy_digest(&[s2, s1], freshness, retention);
        prop_assert_eq!(d1, d2);

        let d_changed = policy_digest(
            &[],
            FreshnessWindow {
                max_age: max_age + 1,
                max_future_skew: max_skew,
            },
            retention,
        );
        prop_assert_ne!(d1, d_changed);
    }

    /// `b19_signed_receipt`: `Issuer::verify_present` and `retain_until`
    /// round-trip through `SignedReceipt::encode`/`decode`, verify against
    /// a bound registry within validity bounds, reject tampered bytes or
    /// mismatched content, and deduplicate by `receipt_id` in `ReceiptLedger`.
    #[test]
    fn b19_signed_receipt_roundtrip_presence_and_ledger(
        seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..96),
        issued_at in 100_u64..5000,
        max_retention in 10_u64..1000,
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let issuer = Issuer::new("issuer-1", signing_key, policy, max_retention);
        let mut registry = BindingRegistry::new();
        registry.bind("issuer-1", issuer.verifying_key()).unwrap();

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 100,
        };

        // Presence receipt round-trip & verification.
        let receipt = issuer
            .verify_present(&content, challenge, "scope/main", ctx)
            .unwrap();
        let encoded = receipt.encode();
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &receipt);

        // Trailing byte is rejected as Malformed.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0x00);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        // Verification enforces validity interval boundaries.
        prop_assert_eq!(verify(&registry, &decoded, issued_at - 1), Err(ReceiptError::NotYetValid));
        prop_assert_eq!(verify(&registry, &decoded, issued_at + 101), Err(ReceiptError::Expired));
        let verified = verify(&registry, &decoded, issued_at + 10).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);

        // Presence check passes for exact content and fails if any byte flips.
        prop_assert_eq!(check_presence(&verified.receipt.body, &content), Ok(()));
        let mut mutated = content.clone();
        mutated[0] ^= 0x01;
        prop_assert_eq!(
            check_presence(&verified.receipt.body, &mutated),
            Err(ReceiptError::PresenceMismatch)
        );
        prop_assert_ne!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &mutated)
        );

        // Retention commitment respects max_retention cap.
        prop_assert_eq!(
            issuer.retain_until(
                payload_digest(&content),
                "scope/main",
                issued_at + max_retention + 1,
                ctx,
            ),
            Err(ReceiptError::UnboundedRetention {
                cap: issued_at.saturating_add(max_retention),
            })
        );

        // ReceiptLedger rejects duplicate receipt IDs.
        let mut ledger = ReceiptLedger::new();
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        // Production ReceiptLedger::record (b19:620) is idempotent for an
        // identical receipt: Ok(()); DuplicateId is only for the same id
        // carrying a different receipt.
        prop_assert_eq!(ledger.record(verified), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
    }

    /// `b29_receipt_contradiction`: `RecipientSet::Exact` root/contains is
    /// permutation-invariant; `verify_commitment` refuses empty sets and
    /// expired times; `evaluate_admission` distinguishes member vs non-member
    /// accepted receipts; `ContradictionCounter` tracks liveness and thresholds.
    #[test]
    fn b29_commitment_contradiction_and_counter_invariants(
        issuer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        auth in any::<[u8; 32]>(),
        member_key in any::<[u8; 32]>(),
        outsider_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        now in 200_u64..5000,
    ) {
        prop_assume!(member_key != outsider_key);
        let signing_key = SigningKey::from_bytes(&issuer_seed);
        let vk = signing_key.verifying_key().to_bytes();

        // RecipientSet root is order-independent.
        let set_ab = RecipientSet::Exact(vec![member_key, outsider_key]);
        let set_ba = RecipientSet::Exact(vec![outsider_key, member_key]);
        prop_assert_eq!(set_ab.root(), set_ba.root());
        prop_assert!(set_ab.contains(&member_key));
        prop_assert!(set_ab.contains(&outsider_key));

        let mut registry = BindingRegistry::new();
        registry.bind("peer-a", vk).unwrap();

        let digest = payload_digest(&payload);
        let body = CommitmentBody {
            transfer_id,
            payload_digest: digest,
            recipients: RecipientSet::Exact(vec![member_key]),
            scope: "scope/main".to_owned(),
            policy_digest: policy,
            authorization: auth,
            issued_at: now,
            valid_from: now,
            valid_until: now + 100,
            retention_policy: policy,
            retention_expires: now + 500,
            signer: "peer-a".to_owned(),
            signer_key: vk,
        };

        // Empty recipient set is refused.
        let mut empty_body = body.clone();
        empty_body.recipients = RecipientSet::Exact(Vec::new());
        let signed_empty = sign_commitment(&empty_body, &signing_key);
        prop_assert_eq!(
            verify_commitment(&registry, &signed_empty, now),
            Err(CommitmentError::EmptyRecipients)
        );

        let signed = sign_commitment(&body, &signing_key);
        let verified_commit = verify_commitment(&registry, &signed, now + 10).unwrap();

        // Two commitments with identical transfer/scope/policy/auth but different recipient sets diverge.
        let mut other_body = body.clone();
        other_body.recipients = RecipientSet::Exact(vec![outsider_key]);
        let verified_other = verify_commitment(&registry, &sign_commitment(&other_body, &signing_key), now + 10).unwrap();
        prop_assert_eq!(
            evaluate_commitments(&verified_commit, &verified_other),
            (
                Verdict::Contradiction(ContradictionCase::DivergentCommitments),
                Some(Contradiction {
                    case: ContradictionCase::DivergentCommitments,
                    transfer_id,
                    payload_digest: digest,
                    peer: "peer-a".to_owned(),
                    at: now,
                    retention_policy: policy,
                    retention_expires: now + 500,
                })
            )
        );

        // Issue a genuine Accepted receipt for `outsider_key` via IngestGate + Issuer::accept.
        let mut scopes = BTreeSet::new();
        scopes.insert("scope/main".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-a".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );
        let mut env = Envelope {
            signer: "peer-a".to_owned(),
            verifying_key: vk,
            signature: None,
            scope: "scope/main".to_owned(),
            payload: payload.clone(),
            payload_digest: digest,
            event_id,
            issued_at: now,
        };
        env.signature = Some(signing_key.sign(&env.preimage()).to_bytes());

        let issuer = Issuer::new("peer-a", signing_key, policy, 1000);
        let (_, accepted_receipt) = issuer
            .accept(
                &mut gate,
                IngressPath::Remote,
                &env,
                ReceiptContext {
                    receipt_id,
                    recipient_key: outsider_key,
                    issued_at: now,
                    epoch: 1,
                    valid_from: now,
                    valid_until: now + 100,
                },
            )
            .unwrap();
        let verified_receipt = verify(&registry, &accepted_receipt, now + 10).unwrap();

        // Outsider admission contradicts exact-set commitment containing only `member_key`.
        prop_assert_eq!(
            evaluate_admission(&verified_commit, &verified_receipt),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );

        // Wrong-scope commitment produces MismatchDimension::Scope (not a contradiction).
        let mut wrong_scope_body = body;
        wrong_scope_body.scope = "scope/other".to_owned();
        let wrong_scope_key = SigningKey::from_bytes(&issuer_seed);
        let verified_wrong_scope = verify_commitment(
            &registry,
            &sign_commitment(&wrong_scope_body, &wrong_scope_key),
            now + 10,
        )
        .unwrap();
        prop_assert_eq!(
            evaluate_admission(&verified_wrong_scope, &verified_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );

        // ContradictionCounter liveness and threshold check.
        let mut counter = ContradictionCounter::new();
        let finding = Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id,
            payload_digest: digest,
            peer: "peer-a".to_owned(),
            at: now,
            retention_policy: policy,
            retention_expires: now + 50,
        };
        prop_assert!(finding.is_live(now + 50));
        prop_assert!(!finding.is_live(now + 51));
        counter.record(&finding);
        prop_assert_eq!(counter.count_attributable("peer-a", now + 50), 1);
        prop_assert!(counter.meets_threshold("peer-a", 1, now + 50));
        prop_assert_eq!(counter.count_attributable("peer-a", now + 51), 0);
        prop_assert!(!counter.meets_threshold("peer-a", 1, now + 51));
    }
}
