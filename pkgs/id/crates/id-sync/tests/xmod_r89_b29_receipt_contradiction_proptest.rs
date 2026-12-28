//! Property-based tests for `id_sync::federation::slices::b29_receipt_contradiction`.
//!
//! Covers recipient-set canonical Merkle roots, commitment verification
//! bounds and validity windows, admission/receipt contradiction evaluation
//! and precedence, commitment divergence symmetry, deduplicating retention-
//! bounded contradiction counters, and public-log claim publication.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b19_signed_receipt::{
    self, Digest32, KeyBytes, ReceiptBody, ReceiptClaim, SignedReceipt, VerifiedReceipt,
};
use id_sync::federation::slices::b27_claim_log::{ClaimLog, EventKind};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    FINDING_STATEMENT_DOMAIN, InsufficientReason, MAX_RECIPIENTS, MismatchDimension, RecipientSet,
    Verdict, evaluate_admission, evaluate_commitments, evaluate_receipts, finding_statement,
    publish_finding, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_commitment_body(
    transfer_id: [u8; 32],
    payload_digest: Digest32,
    recipients: RecipientSet,
    scope: &str,
    policy_digest: Digest32,
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    signer: &str,
    signer_key: KeyBytes,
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
        signer_key,
    }
}

fn make_verified_receipt(
    registry: &BindingRegistry,
    signer_id: &str,
    signing: &SigningKey,
    receipt_id: [u8; 32],
    claim: ReceiptClaim,
    payload_digest: Digest32,
    recipient_key: KeyBytes,
    scope: &str,
    policy_digest: Digest32,
    valid_from: u64,
    valid_until: u64,
    now: u64,
) -> Result<VerifiedReceipt, String> {
    let body = ReceiptBody {
        receipt_id,
        claim,
        payload_digest,
        signer: signer_id.to_owned(),
        signer_key: signing.verifying_key().to_bytes(),
        recipient_key,
        scope: scope.to_owned(),
        issued_at: valid_from,
        epoch: 1,
        policy_digest,
        valid_from,
        valid_until,
    };
    let signature = signing.sign(&body.canonical_bytes()).to_bytes();
    let signed = SignedReceipt { body, signature };
    b19_signed_receipt::verify(registry, &signed, now).map_err(|err| format!("{err:?}"))
}

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_nonempty_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_recipient_set_exact_root_permutation_and_dedup_invariant(
        keys in prop::collection::vec(arb_bytes32(), 1..=12),
        outsider in arb_bytes32(),
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        policy_digest in arb_bytes32(),
        authorization in arb_bytes32(),
        signer_seed in arb_bytes32(),
    ) {
        let mut reversed_with_dups = keys.clone();
        reversed_with_dups.reverse();
        if let Some(first) = keys.first().copied() {
            reversed_with_dups.push(first);
        }

        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(reversed_with_dups);

        prop_assert_eq!(set_a.root(), set_b.root());
        for k in &keys {
            prop_assert!(set_a.contains(k));
            prop_assert!(set_b.contains(k));
        }
        prop_assert_eq!(set_a.contains(&outsider), keys.contains(&outsider));
        prop_assert_eq!(set_b.contains(&outsider), keys.contains(&outsider));

        let sk = signing_key_from_seed(signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let body_a = make_commitment_body(
            transfer_id,
            payload_digest,
            set_a,
            "scope-a",
            policy_digest,
            authorization,
            100,
            200,
            "peer-a",
            vk,
        );
        let body_b = make_commitment_body(
            transfer_id,
            payload_digest,
            set_b,
            "scope-a",
            policy_digest,
            authorization,
            100,
            200,
            "peer-a",
            vk,
        );
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
    }

    #[test]
    fn prop_verify_commitment_bounds_and_time_window(
        signer_seed in arb_bytes32(),
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        policy_digest in arb_bytes32(),
        authorization in arb_bytes32(),
        member_key in arb_bytes32(),
        valid_from in 10u64..10_000u64,
        span in 0u64..10_000u64,
        flip_idx in 0usize..64usize,
    ) {
        let valid_until = valid_from + span;
        let sk = signing_key_from_seed(signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("committer", vk).is_ok());

        let body = make_commitment_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![member_key]),
            "sync.main",
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "committer",
            vk,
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

        let mut bad_sig = signed.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            verify_commitment(&registry, &bad_sig, valid_from),
            Err(CommitmentError::BadSignature)
        );

        let empty_registry = BindingRegistry::new();
        prop_assert!(matches!(
            verify_commitment(&empty_registry, &signed, valid_from),
            Err(CommitmentError::Binding(BindingError::UnknownIdentity(_)))
                | Err(CommitmentError::Binding(BindingError::UnboundKey { .. }))
        ), "expected UnknownIdentity or UnboundKey for empty registry");

        let mut empty_body = body.clone();
        empty_body.recipients = RecipientSet::Exact(Vec::new());
        let empty_signed = sign_commitment(&empty_body, &sk);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        let mut inverted_body = body;
        inverted_body.valid_from = valid_until + 1;
        inverted_body.valid_until = valid_until;
        let inverted_signed = sign_commitment(&inverted_body, &sk);
        prop_assert_eq!(
            verify_commitment(&registry, &inverted_signed, valid_until),
            Err(CommitmentError::InvalidInterval)
        );
    }

    #[test]
    fn prop_evaluate_admission_and_receipts_precedence(
        committer_seed in arb_bytes32(),
        receiver_seed in arb_bytes32(),
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        policy_digest in arb_bytes32(),
        authorization in arb_bytes32(),
        member_key in arb_bytes32(),
        outsider_key in arb_bytes32(),
        receipt_id_a in arb_bytes32(),
        receipt_id_b in arb_bytes32(),
        scope in arb_nonempty_ident(),
    ) {
        prop_assume!(member_key != outsider_key);
        prop_assume!(committer_seed != receiver_seed);

        let committer_sk = signing_key_from_seed(committer_seed);
        let receiver_sk = signing_key_from_seed(receiver_seed);
        let committer_vk = committer_sk.verifying_key().to_bytes();
        let receiver_vk = receiver_sk.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("committer", committer_vk).is_ok());
        prop_assert!(registry.bind("receiver", receiver_vk).is_ok());

        let body = make_commitment_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![member_key]),
            &scope,
            policy_digest,
            authorization,
            100,
            200,
            "committer",
            committer_vk,
        );
        let verified_commitment = match verify_commitment(&registry, &sign_commitment(&body, &committer_sk), 150) {
            Ok(vc) => vc,
            Err(err) => {
                prop_assert!(false, "unexpected commitment verify error: {err}");
                return Ok(());
            }
        };

        let member_receipt = match make_verified_receipt(
            &registry,
            "receiver",
            &receiver_sk,
            receipt_id_a,
            ReceiptClaim::Accepted,
            payload_digest,
            member_key,
            &scope,
            policy_digest,
            150,
            250,
            175,
        ) {
            Ok(vr) => vr,
            Err(err) => {
                prop_assert!(false, "unexpected member receipt error: {err}");
                return Ok(());
            }
        };

        let outsider_receipt = match make_verified_receipt(
            &registry,
            "receiver",
            &receiver_sk,
            receipt_id_b,
            ReceiptClaim::Accepted,
            payload_digest,
            outsider_key,
            &scope,
            policy_digest,
            150,
            250,
            175,
        ) {
            Ok(vr) => vr,
            Err(err) => {
                prop_assert!(false, "unexpected outsider receipt error: {err}");
                return Ok(());
            }
        };

        let retained_receipt = match make_verified_receipt(
            &registry,
            "receiver",
            &receiver_sk,
            receipt_id_b,
            ReceiptClaim::RetainedUntil { until: 300 },
            payload_digest,
            outsider_key,
            &scope,
            policy_digest,
            150,
            250,
            175,
        ) {
            Ok(vr) => vr,
            Err(err) => {
                prop_assert!(false, "unexpected retained receipt error: {err}");
                return Ok(());
            }
        };

        let disjoint_receipt = match make_verified_receipt(
            &registry,
            "receiver",
            &receiver_sk,
            receipt_id_b,
            ReceiptClaim::Accepted,
            payload_digest,
            outsider_key,
            &scope,
            policy_digest,
            201,
            300,
            250,
        ) {
            Ok(vr) => vr,
            Err(err) => {
                prop_assert!(false, "unexpected disjoint receipt error: {err}");
                return Ok(());
            }
        };

        prop_assert_eq!(
            evaluate_admission(&verified_commitment, &member_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert_eq!(
            evaluate_admission(&verified_commitment, &outsider_receipt),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );
        prop_assert_eq!(
            evaluate_admission(&verified_commitment, &retained_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ClaimSemantics
            ))
        );
        prop_assert_eq!(
            evaluate_admission(&verified_commitment, &disjoint_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Interval
            ))
        );

        let (no_counterpart_v, no_counterpart_f) = evaluate_receipts(&verified_commitment, &[]);
        prop_assert_eq!(
            no_counterpart_v,
            Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart)
        );
        prop_assert!(no_counterpart_f.is_none());

        let (mixed_v, mixed_f) = evaluate_receipts(
            &verified_commitment,
            &[member_receipt, retained_receipt, outsider_receipt],
        );
        prop_assert_eq!(
            mixed_v,
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );
        prop_assert!(mixed_f.is_some());
    }

    #[test]
    fn prop_evaluate_commitments_symmetry_and_divergence(
        signer_seed in arb_bytes32(),
        transfer_id in arb_bytes32(),
        digest_a in arb_bytes32(),
        digest_b in arb_bytes32(),
        policy_digest in arb_bytes32(),
        authorization in arb_bytes32(),
        member_a in arb_bytes32(),
        member_b in arb_bytes32(),
        scope in arb_nonempty_ident(),
    ) {
        prop_assume!(digest_a != digest_b);
        prop_assume!(member_a != member_b);

        let sk = signing_key_from_seed(signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("peer-a", vk).is_ok());

        let body_a = make_commitment_body(
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![member_a]),
            &scope,
            policy_digest,
            authorization,
            100,
            200,
            "peer-a",
            vk,
        );
        let mut body_diff_digest = body_a.clone();
        body_diff_digest.payload_digest = digest_b;

        let mut body_diff_set = body_a.clone();
        body_diff_set.recipients = RecipientSet::Exact(vec![member_b]);

        let mut body_diff_auth = body_a.clone();
        body_diff_auth.authorization[0] ^= 0xFF;

        let vc_a = match verify_commitment(&registry, &sign_commitment(&body_a, &sk), 150) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "unexpected verify error: {err}");
                return Ok(());
            }
        };
        let vc_diff_digest = match verify_commitment(&registry, &sign_commitment(&body_diff_digest, &sk), 150) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "unexpected verify error: {err}");
                return Ok(());
            }
        };
        let vc_diff_set = match verify_commitment(&registry, &sign_commitment(&body_diff_set, &sk), 150) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "unexpected verify error: {err}");
                return Ok(());
            }
        };
        let vc_diff_auth = match verify_commitment(&registry, &sign_commitment(&body_diff_auth, &sk), 150) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "unexpected verify error: {err}");
                return Ok(());
            }
        };

        let (same_v, same_f) = evaluate_commitments(&vc_a, &vc_a);
        prop_assert_eq!(same_v, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
        prop_assert!(same_f.is_none());

        let (div_d_v, div_d_f) = evaluate_commitments(&vc_a, &vc_diff_digest);
        prop_assert_eq!(div_d_v, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        prop_assert!(div_d_f.is_some());

        let (div_s_v, div_s_f) = evaluate_commitments(&vc_a, &vc_diff_set);
        prop_assert_eq!(div_s_v, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        prop_assert!(div_s_f.is_some());

        let (auth_v, auth_f) = evaluate_commitments(&vc_a, &vc_diff_auth);
        prop_assert_eq!(
            auth_v,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Authorization
            ))
        );
        prop_assert!(auth_f.is_none());
    }

    #[test]
    fn prop_contradiction_counter_dedup_expiry_and_prune(
        peer_a in arb_nonempty_ident(),
        peer_b in arb_nonempty_ident(),
        entries in prop::collection::vec((arb_bytes32(), arb_bytes32(), 1u64..1_000u64, any::<bool>()), 1..=20),
        now in 1u64..1_000u64,
        threshold in 0u32..10u32,
    ) {
        prop_assume!(peer_a != peer_b);

        let mut counter = ContradictionCounter::new();
        let mut expected_live_a = std::collections::BTreeSet::new();
        let mut expected_expired_total = 0usize;

        for (transfer_id, payload_digest, retention_expires, is_peer_a) in &entries {
            let peer = if *is_peer_a { &peer_a } else { &peer_b };
            let finding = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: *transfer_id,
                payload_digest: *payload_digest,
                peer: peer.clone(),
                at: 1,
                retention_policy: [7u8; 32],
                retention_expires: *retention_expires,
            };
            prop_assert_eq!(finding.is_live(now), now <= *retention_expires);
            counter.record(&finding);
            // Record a duplicate retry of the exact same finding to verify deduplication.
            counter.record(&finding);
            if now <= *retention_expires {
                if *is_peer_a {
                    expected_live_a.insert((*transfer_id, *payload_digest));
                }
            } else {
                expected_expired_total += 2;
            }
        }

        let count_a = counter.count_attributable(&peer_a, now);
        prop_assert_eq!(count_a, expected_live_a.len() as u32);
        prop_assert_eq!(
            counter.meets_threshold(&peer_a, threshold, now),
            count_a >= threshold
        );

        let pruned = counter.prune_expired(now);
        prop_assert_eq!(pruned, expected_expired_total);
        prop_assert_eq!(counter.count_attributable(&peer_a, now), count_a);
    }

    #[test]
    fn prop_publish_finding_appends_claim_with_retention_fields(
        author_seed in arb_bytes32(),
        event_id in arb_bytes32(),
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        retention_policy in arb_bytes32(),
        peer in arb_nonempty_ident(),
        at in 1u64..100_000u64,
        retention_expires in 1u64..100_000u64,
    ) {
        let author_sk = signing_key_from_seed(author_seed);
        let author_vk = author_sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("auditor", author_vk).is_ok());

        let finding = Contradiction {
            case: ContradictionCase::DivergentCommitments,
            transfer_id,
            payload_digest,
            peer: peer.clone(),
            at,
            retention_policy,
            retention_expires,
        };

        let stmt = match finding_statement(&finding) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "finding_statement failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));

        let mut log = ClaimLog::new();
        let published_id = match publish_finding(
            &mut log,
            &registry,
            &finding,
            event_id,
            "auditor",
            &author_sk,
            at,
        ) {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "publish_finding failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(published_id, event_id);
        prop_assert!(log.contains(&event_id));
        prop_assert_eq!(log.len(), 1);

        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 1);
        prop_assert_eq!(evidence[0].event_id, event_id);
        prop_assert_eq!(evidence[0].kind, EventKind::Claim);
        prop_assert_eq!(evidence[0].author.as_str(), "auditor");
        prop_assert_eq!(evidence[0].subject.as_str(), peer.as_str());
    }
}

#[test]
fn verify_commitment_rejects_too_many_recipients() {
    let sk = signing_key_from_seed([42u8; 32]);
    let vk = sk.verifying_key().to_bytes();
    let mut registry = BindingRegistry::new();
    assert!(registry.bind("committer", vk).is_ok());

    let mut keys = Vec::with_capacity(MAX_RECIPIENTS + 1);
    for idx in 0..=(MAX_RECIPIENTS as u32) {
        let mut k = [0u8; 32];
        k[..4].copy_from_slice(&idx.to_be_bytes());
        keys.push(k);
    }
    let body = make_commitment_body(
        [1u8; 32],
        [2u8; 32],
        RecipientSet::Exact(keys),
        "scope",
        [3u8; 32],
        [4u8; 32],
        10,
        20,
        "committer",
        vk,
    );
    let signed = sign_commitment(&body, &sk);
    assert_eq!(
        verify_commitment(&registry, &signed, 15),
        Err(CommitmentError::TooManyRecipients {
            len: MAX_RECIPIENTS + 1
        })
    );
}
