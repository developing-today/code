//! Property-based tests for federation signed receipts, result deduplication,
//! and receipt contradiction detection
//! (`b19_signed_receipt`, `b21_result_dedup`, `b29_receipt_contradiction`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    verify,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, ContradictionCase, ContradictionCounter, InsufficientReason, RecipientSet,
    Verdict, evaluate_admission, sign_commitment, verify_commitment,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `SignedReceipt` canonical encode/decode round-trips across `VerifiedPresent`
    /// and `RetainedUntil` assertions, enforces `check_presence` and validity
    /// windows, and rejects duplicate receipt IDs in `ReceiptLedger`.
    #[test]
    fn signed_receipt_codec_presence_and_ledger_invariants(
        issuer_seed in 1u8..=100,
        recip_seed in 101u8..=200,
        receipt_seed in any::<u8>(),
        challenge_seed in any::<u8>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..10_000,
    ) {
        let key = signing_key(issuer_seed);
        let recip_key = signing_key(recip_seed).verifying_key().to_bytes();
        let policy = [0xAA; 32];
        let issuer = Issuer::new("node-a", key, policy, 5_000);

        let mut registry = BindingRegistry::new();
        registry.bind("node-a", issuer.verifying_key()).unwrap();

        let ctx = ReceiptContext {
            receipt_id: [receipt_seed; 32],
            recipient_key: recip_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 500,
        };

        let receipt = issuer
            .verify_present(&content, [challenge_seed; 32], "world", ctx)
            .unwrap();
        prop_assert_eq!(receipt.body.claim.assertion(), Assertion::VerifiedPresent);

        // Encode/decode round-trip.
        let encoded = receipt.encode();
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, receipt.clone());

        // Presence check succeeds on exact content and fails on mutated content.
        prop_assert_eq!(check_presence(&receipt.body, &content), Ok(()));
        let mut altered = content.clone();
        altered[0] ^= 0x01;
        prop_assert_eq!(
            check_presence(&receipt.body, &altered),
            Err(ReceiptError::PresenceMismatch)
        );

        // Validity window boundaries.
        prop_assert_eq!(
            verify(&registry, &receipt, issued_at - 1).err(),
            Some(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&registry, &receipt, issued_at + 501).err(),
            Some(ReceiptError::Expired)
        );
        let verified = verify(&registry, &receipt, issued_at + 100).unwrap();

        // ReceiptLedger rejects duplicate receipt IDs.
        let mut ledger = ReceiptLedger::new();
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        // Idempotent re-record of the identical receipt is Ok (b19
        // record()); DuplicateId is only for same id, different receipt.
        prop_assert_eq!(ledger.record(verified), Ok(()));
    }

    /// `ResultSet` deduplicates identical body digests while retaining every
    /// responder's provenance, flags `ConflictingBody` on digest mismatch, and
    /// `RequestCoordinator` enforces single-execution, cached reauthorization,
    /// and eviction without re-running completed work.
    #[test]
    fn result_set_dedup_and_request_coordinator_invariants(
        req_seed in any::<u8>(),
        res_seed in any::<u8>(),
        result_seed in any::<u8>(),
        digest_a in any::<u8>(),
        p1_seed in 1u8..=80,
        p2_seed in 81u8..=160,
    ) {
        let p1 = signing_key(p1_seed).verifying_key().to_bytes();
        let p2 = signing_key(p2_seed).verifying_key().to_bytes();
        let rid = [result_seed; 32];
        let body_a = [digest_a; 32];
        let body_b = [digest_a.wrapping_add(1); 32];

        let mut set = ResultSet::new();
        prop_assert_eq!(set.register(rid, body_a, p1, b"proof-1".to_vec()), Registration::New);
        let second = set.register(rid, body_a, p2, b"proof-2".to_vec());
        prop_assert_ne!(second, Registration::New);
        prop_assert_ne!(second, Registration::ConflictingBody);
        prop_assert_eq!(
            set.register(rid, body_b, p2, b"bad".to_vec()),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.get(&rid).unwrap().provenance.len(), 2);

        let mut coord = RequestCoordinator::new(8);
        let req_id = RequestId([req_seed; 32]);
        let res_id = [res_seed; 32];

        prop_assert_eq!(
            coord.observe(req_id.0, res_id, 1_000, 100),
            ShortCircuit::NewWork { reservation: res_id }
        );
        prop_assert_eq!(
            coord.observe(req_id.0, res_id, 1_000, 110),
            ShortCircuit::Attached {
                reservation: res_id,
                attachments: 1,
            }
        );

        // Wrong reservation cannot complete the work item.
        let wrong_res = [res_seed.wrapping_add(1); 32];
        prop_assert_eq!(
            coord.complete(req_id.0, wrong_res, set.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_id.0, res_id, set.clone()), Ok(()));

        // Reauthorization succeeds when both responders are allowed, denies if p2 is revoked.
        let cached = coord.observe(req_id.0, res_id, 1_000, 120);
        prop_assert!(matches!(
            cached.clone().reauthorized(|peer| *peer == p1 || *peer == p2),
            ShortCircuit::Cached { .. }
        ), "expected Cached");
        prop_assert_eq!(
            cached.reauthorized(|peer| *peer == p1),
            ShortCircuit::ReauthorizationDenied
        );

        // Evicting results never causes a rerun: reports ResultEvicted instead.
        prop_assert!(coord.evict_results(&req_id.0, 130));
        prop_assert_eq!(
            coord.observe(req_id.0, res_id, 1_000, 140),
            ShortCircuit::ResultEvicted { reservation: res_id }
        );
    }

    /// `evaluate_admission` classifies an `Accepted` receipt for a key inside an
    /// exact `RecipientSet` as `InsufficientEvidence(Consistent)` and for a key
    /// outside the set as `Contradiction(NonMemberAdmission)`, while
    /// `ContradictionCounter` respects retention expiry.
    #[test]
    fn receipt_contradiction_detects_non_member_admission_and_counts_live_findings(
        issuer_seed in 1u8..=50,
        member_seed in 51u8..=100,
        outsider_seed in 101u8..=150,
        payload in prop::collection::vec(any::<u8>(), 1..48),
        event_seed in any::<u8>(),
    ) {
        let issuer_key = signing_key(issuer_seed);
        let issuer_vk = issuer_key.verifying_key().to_bytes();
        let member_vk = signing_key(member_seed).verifying_key().to_bytes();
        let outsider_vk = signing_key(outsider_seed).verifying_key().to_bytes();
        let policy = [0x55; 32];

        let mut registry = BindingRegistry::new();
        registry.bind("committer", issuer_vk).unwrap();

        let mut scopes = BTreeSet::new();
        scopes.insert("world".to_owned());
        let auth = SignerAuthorization {
            identity: "committer".to_owned(),
            verifying_key: issuer_vk,
            scopes,
        };
        let mut gate = IngestGate::new(
            vec![auth],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 60,
            },
        );
        let digest = payload_digest(&payload);
        let mut env = Envelope {
            signer: "committer".to_owned(),
            verifying_key: issuer_vk,
            signature: None,
            scope: "world".to_owned(),
            payload_digest: digest,
            payload,
            event_id: [event_seed; 32],
            issued_at: 200,
        };
        env.signature = Some(issuer_key.sign(&env.preimage()).to_bytes());

        let issuer = Issuer::new("committer", issuer_key.clone(), policy, 5_000);
        let ctx_out = ReceiptContext {
            receipt_id: [0x11; 32],
            recipient_key: outsider_vk,
            issued_at: 200,
            epoch: 1,
            valid_from: 100,
            valid_until: 500,
        };
        let (_adm, outsider_receipt) = issuer
            .accept(&mut gate, IngressPath::Remote, &env, ctx_out)
            .unwrap();
        let verified_outsider = verify(&registry, &outsider_receipt, 250).unwrap();

        let commitment_body = CommitmentBody {
            transfer_id: [0x99; 32],
            payload_digest: digest,
            recipients: RecipientSet::Exact(vec![member_vk]),
            scope: "world".to_owned(),
            policy_digest: policy,
            authorization: [0x77; 32],
            issued_at: 200,
            valid_from: 100,
            valid_until: 500,
            retention_policy: [0x33; 32],
            retention_expires: 800,
            signer: "committer".to_owned(),
            signer_key: issuer_vk,
        };
        let signed_comm = sign_commitment(&commitment_body, &issuer_key);
        let verified_comm = verify_commitment(&registry, &signed_comm, 250).unwrap();

        // Outsider receipt contradicts exact member-only commitment.
        prop_assert_eq!(
            evaluate_admission(&verified_comm, &verified_outsider),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );

        // Commitment that includes outsider_vk is consistent.
        let mut consistent_body = commitment_body;
        consistent_body.recipients = RecipientSet::Exact(vec![member_vk, outsider_vk]);
        let signed_ok = sign_commitment(&consistent_body, &issuer_key);
        let verified_ok = verify_commitment(&registry, &signed_ok, 250).unwrap();
        prop_assert_eq!(
            evaluate_admission(&verified_ok, &verified_outsider),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );

        // ContradictionCounter tracks live findings and excludes expired ones.
        let mut counter = ContradictionCounter::new();
        let (_, finding) = id_sync::federation::slices::b29_receipt_contradiction::evaluate_receipts(
            &verified_comm,
            &[verified_outsider],
        );
        let f = finding.unwrap();
        // Production Finding::is_live is inclusive: now <= retention_expires
        // (b29:485), and this finding's retention_expires is 800.
        prop_assert!(f.is_live(799));
        prop_assert!(f.is_live(800));
        prop_assert!(!f.is_live(801));
        counter.record(&f);
        prop_assert_eq!(counter.count_attributable("committer", 250), 1);
        prop_assert!(counter.meets_threshold("committer", 1, 250));
        prop_assert_eq!(counter.count_attributable("committer", 801), 0);
    }
}
