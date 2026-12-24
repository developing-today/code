//! Cross-module property-based tests coupling:
//! - `id_sync::federation::slices::b17_query_grants`
//! - `id_sync::federation::slices::b21_result_dedup`
//! - `id_sync::federation::slices::b27_claim_log`
//!
//! Verifies `b17::verify_response` relayed query chains feeding verified results
//! into `b21::{ResultSet, RequestCoordinator}` deduplication, conflict detection,
//! eviction, and reauthorization, alongside `b27::ClaimLog` signed claim/reply
//! round-trips, size bounds, and reputation-neutrality invariants.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b17_query_grants::{
    Completeness, ForwardingReceipt, OriginQuery, RelayGrant, RelayedResponse, SignedResponse,
    verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b21_result_dedup::{
    Registration, RequestCoordinator, ResultSet, ShortCircuit,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A 1-hop relayed `b17::RelayedResponse` verified by `verify_response`
    /// registers cleanly into `b21::ResultSet` and `b21::RequestCoordinator`,
    /// rejects conflicting bodies for the same `result_id`, and obeys
    /// `reauthorized` and `evict_results` transitions.
    #[test]
    fn b17_verified_relayed_response_drives_b21_result_dedup_and_coordinator(
        origin_seed in 1u8..=60,
        relay_seed in 61u8..=120,
        responder_seed in 121u8..=180,
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        reservation in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        now in 1_000u64..10_000,
    ) {
        let origin_key = signing_key(origin_seed);
        let relay_key = signing_key(relay_seed);
        let responder_key = signing_key(responder_seed);
        let relay_id = relay_key.verifying_key().to_bytes();
        let responder_id = responder_key.verifying_key().to_bytes();

        let binding = QueryBinding {
            query_digest,
            scope: b"fed/index".to_vec(),
            issued_at: now,
            expires_at: now + 300,
            initial_max_hops: 3,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let grant = RelayGrant::issue(&relay_key, &query, None, responder_id, now + 200);

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id,
            scope: b"fed/index".to_vec(),
            policy_digest,
            completeness: Completeness::Partial,
            results: vec![payload],
            generated_at: now + 1,
            signature: [0; 64],
        };
        response.sign(&responder_key);
        let receipt = ForwardingReceipt::issue(&relay_key, &grant, &response, now + 2);

        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![grant],
            receipts: vec![receipt],
        };
        let verified = verify_response(&query, &relay_id, &relayed, now + 3)
            .expect("relayed response verifies");
        let body_digest = verified.responder.digest();

        let mut results = ResultSet::new();
        prop_assert_eq!(
            results.register(result_id, body_digest, responder_id, response.signature.to_vec()),
            Registration::Inserted
        );
        // Same result_id + same digest from another responder merges provenance.
        prop_assert_eq!(
            results.register(result_id, body_digest, relay_id, vec![1, 2, 3]),
            Registration::Merged
        );
        // Conflicting body digest under same result_id is refused.
        let mut altered = body_digest;
        altered[0] ^= 0xff;
        prop_assert_eq!(
            results.register(result_id, altered, relay_id, vec![4]),
            Registration::ConflictingBody
        );

        let req_id_bytes = query.request_id.0;
        let mut coord = RequestCoordinator::new(8);
        prop_assert_eq!(
            coord.observe(req_id_bytes, reservation, now + 300, now + 3),
            ShortCircuit::NewWork { reservation }
        );
        prop_assert_eq!(coord.complete(req_id_bytes, reservation, results.clone()), Ok(()));

        // Cached result set is returned and honors reauthorization.
        let cached = coord.observe(req_id_bytes, reservation, now + 300, now + 4);
        prop_assert_eq!(
            cached.clone().reauthorized(|peer| *peer == responder_id || *peer == relay_id),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(
            cached.reauthorized(|peer| *peer == responder_id),
            ShortCircuit::ReauthorizationDenied
        );

        // Evicting results transitions subsequent observe to ResultEvicted.
        prop_assert!(coord.evict_results(&req_id_bytes, now + 5));
        prop_assert_eq!(
            coord.observe(req_id_bytes, reservation, now + 300, now + 6),
            ShortCircuit::ResultEvicted { reservation }
        );
    }

    /// `b27::ClaimLog` appends signed claims and linked replies after wire
    /// `encode`/`decode`, keeps every `Evidence` entry reputation-neutral
    /// (`alters_reputation_score() == false`, `reputation_delta() == 0`), and
    /// rejects statements exceeding `MAX_STATEMENT_BYTES`.
    #[test]
    fn b27_claim_log_roundtrip_reputation_neutrality_and_size_bound(
        claimant_seed in 1u8..=100,
        subject_seed in 101u8..=200,
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        claim_text in prop::collection::vec(any::<u8>(), 1..64),
        reply_text in prop::collection::vec(any::<u8>(), 1..64),
        now in 1_000u64..10_000,
    ) {
        prop_assume!(claim_id != reply_id);
        let claimant_key = signing_key(claimant_seed);
        let subject_key = signing_key(subject_seed);

        let mut registry = BindingRegistry::new();
        registry
            .bind("peer-claimant", claimant_key.verifying_key().to_bytes())
            .expect("bind claimant");
        registry
            .bind("peer-subject", subject_key.verifying_key().to_bytes())
            .expect("bind subject");

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "peer-claimant".to_owned(),
            author_key: claimant_key.verifying_key().to_bytes(),
            subject: "peer-subject".to_owned(),
            in_reply_to: None,
            statement: claim_text,
            issued_at: now,
            policy_digest,
            expires_at: now + 1_000,
        };
        let signed_claim = sign_event(&claim_body, &claimant_key);
        let claim_wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&claim_wire), Ok(signed_claim));

        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "peer-subject".to_owned(),
            author_key: subject_key.verifying_key().to_bytes(),
            subject: "peer-subject".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_text,
            issued_at: now + 5,
            policy_digest,
            expires_at: now + 1_000,
        };
        let signed_reply = sign_event(&reply_body, &subject_key);
        let reply_wire = signed_reply.encode();
        prop_assert_eq!(SignedEvent::decode(&reply_wire), Ok(signed_reply));

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &reply_wire), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        // Oversized statement fails closed with StatementTooLarge.
        let oversized_body = EventBody {
            event_id: [0xee; 32],
            statement: vec![b'a'; MAX_STATEMENT_BYTES + 1],
            ..claim_body
        };
        let oversized_wire = sign_event(&oversized_body, &claimant_key).encode();
        prop_assert!(matches!(
            log.append(&registry, &oversized_wire),
            Err(ClaimError::StatementTooLarge { .. })
        ), "expected Err(StatementTooLarge)");
    }
}
