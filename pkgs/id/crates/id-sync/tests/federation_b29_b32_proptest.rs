//! Property-based tests for federation slices B29 (`b29_receipt_contradiction`)
//! and B32 (`b32_ingest_gate`).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Issuer, ReceiptContext, verify as verify_receipt,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, ContradictionCase, ContradictionCounter, InsufficientReason, RecipientSet,
    Verdict, evaluate_admission, evaluate_commitments, evaluate_receipts, sign_commitment,
    verify_commitment,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b32_ingest_gate_enforces_auth_freshness_integrity_and_replay(
        signer_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 1_000u64..100_000,
        path_idx in 0usize..5,
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let path = IngressPath::ALL[path_idx];

        let mut scopes = BTreeSet::new();
        scopes.insert("scope-a".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "node-a".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 300,
                max_future_skew: 30,
            },
        );

        let valid = sign_envelope(&sk, "node-a", "scope-a", &payload, event_id, issued_at);

        // Unsigned is refused without mutating gate state
        let mut unsigned = valid.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));
        prop_assert_eq!(gate.admitted_count(), 0);

        // Wrong digest is refused as SemanticInvalid
        let mut bad_digest = valid.clone();
        bad_digest.payload_digest[0] ^= 0xFF;
        prop_assert_eq!(gate.admit(path, &bad_digest, issued_at), Err(RejectReason::InvalidSignature));

        // Unauthorized scope is refused
        let wrong_scope = sign_envelope(&sk, "node-a", "scope-forbidden", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &wrong_scope, issued_at),
            Err(RejectReason::NotAuthorized { scope: "scope-forbidden".to_owned() })
        );

        // Stale and future-skew bounds are enforced
        prop_assert_eq!(gate.admit(path, &valid, issued_at + 301), Err(RejectReason::Stale));
        prop_assert_eq!(gate.admit(path, &valid, issued_at - 31), Err(RejectReason::FutureSkew));
        prop_assert_eq!(gate.admitted_count(), 0);

        // Fresh valid envelope is admitted once; second attempt is Replay
        let adm = gate.admit(path, &valid, issued_at + 10).unwrap();
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert_eq!(adm.path, path);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admit(path, &valid, issued_at + 11), Err(RejectReason::Replay));
    }

    #[test]
    fn b29_recipient_set_permutation_and_contradiction_detection(
        committer_seed in any::<[u8; 32]>(),
        r_in_1 in any::<[u8; 32]>(),
        r_in_2 in any::<[u8; 32]>(),
        r_out in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        auth_digest in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        now in 1_000u64..50_000,
    ) {
        prop_assume!(r_in_1 != r_in_2 && r_out != r_in_1 && r_out != r_in_2);

        // RecipientSet::Exact root is order-independent
        let set_ab = RecipientSet::Exact(vec![r_in_1, r_in_2]);
        let set_ba = RecipientSet::Exact(vec![r_in_2, r_in_1]);
        prop_assert_eq!(set_ab.root(), set_ba.root());
        prop_assert!(set_ab.contains(&r_in_1));
        prop_assert!(!set_ab.contains(&r_out));

        let sk = SigningKey::from_bytes(&committer_seed);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("committer", vk).unwrap();

        let digest = payload_digest(&content);
        let body = CommitmentBody {
            transfer_id,
            payload_digest: digest,
            recipients: set_ab,
            scope: "world-sync".to_owned(),
            policy_digest,
            authorization: auth_digest,
            issued_at: now,
            valid_from: now,
            valid_until: now + 500,
            retention_policy,
            retention_expires: now + 1_000,
            signer: "committer".to_owned(),
            signer_key: vk,
        };
        let signed_c1 = sign_commitment(&body, &sk);
        let verified_c1 = verify_commitment(&registry, &signed_c1, now + 10).unwrap();

        // Issue a verified Accepted receipt for r_out (outside the committed recipient set)
        let issuer = Issuer::new("committer", sk.clone(), policy_digest, 600);
        let mut scopes = BTreeSet::new();
        scopes.insert("world-sync".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "committer".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow { max_age: 1_000, max_future_skew: 60 },
        );
        let env = sign_envelope(&sk, "committer", "world-sync", &content, event_id, now);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key: r_out,
            issued_at: now,
            epoch: 1,
            valid_from: now,
            valid_until: now + 500,
        };
        let (_adm, signed_receipt) = issuer.accept(&mut gate, IngressPath::Remote, &env, ctx).unwrap();
        let verified_receipt = verify_receipt(&registry, &signed_receipt, now + 10).unwrap();

        prop_assert_eq!(
            evaluate_admission(&verified_c1, &verified_receipt),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );
        let (verdict, finding_opt) = evaluate_receipts(&verified_c1, &[verified_receipt]);
        prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
        let finding = finding_opt.expect("contradiction finding produced");

        // ContradictionCounter counts live findings and excludes expired findings
        let mut counter = ContradictionCounter::new();
        counter.record(&finding);
        prop_assert_eq!(counter.count_attributable("committer", now + 10), 1);
        prop_assert_eq!(counter.count_attributable("committer", now + 1_001), 0);

        // Divergent commitment on same transfer with different payload digest
        let mut alt_body = body;
        alt_body.payload_digest[0] ^= 0xAA;
        let signed_c2 = sign_commitment(&alt_body, &sk);
        let verified_c2 = verify_commitment(&registry, &signed_c2, now + 10).unwrap();
        let (c_verdict, _) = evaluate_commitments(&verified_c1, &verified_c2);
        prop_assert_eq!(c_verdict, Verdict::Contradiction(ContradictionCase::DivergentCommitments));

        // Identical commitments are consistent
        let (same_verdict, same_finding) = evaluate_commitments(&verified_c1, &verified_c1);
        prop_assert_eq!(same_verdict, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
        prop_assert!(same_finding.is_none());
    }
}
