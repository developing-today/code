//! Property-based tests for federation slices B21 (`b21_result_dedup`),
//! B29 (`b29_receipt_contradiction`), `federation::record_store`, and
//! `federation::record_join`.
//!
//! Covers result-set deduplication and provenance preservation, coordinator
//! short-circuit/completion/prune invariants, signed commitment contradiction
//! detection, envelope codec round-trips, and fail-closed `check_join`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::record_join::{JoinRefusal, check_join};
use id_sync::federation::record_store::{decode_envelope, encode_envelope};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b21_result_dedup::{
    Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, ContradictionCase, ContradictionCounter, RecipientSet, Verdict,
    evaluate_commitments, sign_commitment, verify_commitment,
};
use id_sync::federation::slices::b32_ingest_gate::sign_envelope;
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b21_result_set_dedup_and_coordinator_lifecycle(
        req_id in any::<[u8; 32]>(),
        res_a in any::<[u8; 32]>(),
        res_b in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_a in any::<[u8; 32]>(),
        peer_b in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
        ttl in 10u64..1_000u64,
    ) {
        prop_assume!(body_a != body_b && peer_a != peer_b && res_a != res_b);

        let mut set = ResultSet::new();
        prop_assert_eq!(set.register(result_id, body_a, peer_a, vec![1, 2]), Registration::New);
        prop_assert_eq!(set.register(result_id, body_a, peer_b, vec![3, 4]), Registration::Merged);
        prop_assert_eq!(
            set.register(result_id, body_b, peer_b, vec![5]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.get(&result_id).unwrap().body_digest, body_a);
        prop_assert!(reauthorize(&set, |p| *p == peer_a || *p == peer_b));
        prop_assert!(!reauthorize(&set, |_| false));

        // Coordinator attaches concurrent duplicate to first reservation, then serves cached results.
        let mut coord = RequestCoordinator::new(8);
        prop_assert_eq!(
            coord.observe(req_id, res_a, now + ttl, now),
            ShortCircuit::NewWork { reservation: res_a }
        );
        prop_assert_eq!(
            coord.observe(req_id, res_b, now + ttl, now),
            ShortCircuit::Attached { reservation: res_a, attachments: 1 }
        );
        prop_assert!(coord.complete(req_id, res_a, set.clone()).is_ok());

        match coord.observe(req_id, res_b, now + ttl, now) {
            ShortCircuit::Cached { results } => {
                prop_assert_eq!(results.digest(), set.digest());
            }
            other => prop_assert!(false, "expected Cached, got {other:?}"),
        }

        // Pruning at expiry drops the completed entry.
        prop_assert_eq!(coord.prune(now + ttl), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn b29_divergent_commitments_and_counter(
        signer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        recip_a in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
    ) {
        prop_assume!(digest_a != digest_b);
        let sk = signing_key(signer_seed);
        let pk = sk.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        registry.bind("issuer-1", pk).unwrap();

        let body_a = CommitmentBody {
            transfer_id,
            payload_digest: digest_a,
            recipients: RecipientSet::Exact(vec![recip_a]),
            scope: "scope-b29".to_owned(),
            policy_digest,
            authorization,
            issued_at: now,
            valid_from: now,
            valid_until: now + 300,
            retention_policy,
            retention_expires: now + 600,
            signer: "issuer-1".to_owned(),
            signer_key: pk,
        };
        let mut body_b = body_a.clone();
        body_b.payload_digest = digest_b;

        let signed_a = sign_commitment(&body_a, &sk);
        let signed_b = sign_commitment(&body_b, &sk);
        let ver_a = verify_commitment(&registry, &signed_a, now + 1).unwrap();
        let ver_b = verify_commitment(&registry, &signed_b, now + 1).unwrap();

        let (verdict, finding) = evaluate_commitments(&ver_a, &ver_b);
        prop_assert_eq!(
            verdict,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        let finding = finding.unwrap();
        prop_assert!(finding.is_live(now + 1));

        let mut counter = ContradictionCounter::new();
        counter.record(&finding);
        prop_assert_eq!(counter.count_attributable("issuer-1", now + 1), 1);
        prop_assert!(counter.meets_threshold("issuer-1", 1, now + 1));
    }

    #[test]
    fn record_store_envelope_roundtrip_and_record_join_fail_closed(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..128),
        issued_at in 1u64..1_000_000u64,
    ) {
        let sk = signing_key(seed);
        let env = sign_envelope(&sk, "peer-rs", "scope-rs", &payload, event_id, issued_at);
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded).unwrap();
        prop_assert_eq!(decoded, env);

        // Truncated envelope bytes must fail closed.
        if !encoded.is_empty() {
            prop_assert!(decode_envelope(&encoded[..encoded.len() - 1]).is_err());
        }

        // check_join fails closed when event_id != blake3(body) or body is not a RecordEnvelope.
        let mut wrong_id = *blake3::hash(&payload).as_bytes();
        wrong_id[0] ^= 0xFF;
        prop_assert_eq!(
            check_join(&wrong_id, &sk.verifying_key().to_bytes(), &object_id, &payload),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
