//! Cross-module property-based tests for the federation slice registry and
//! end-to-end B20 (`b20_request_identity`) x B17 (`b17_query_grants`) query
//! lifecycle (Refs #10160, #10184, #10249, #9106, #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::B_SLICE_REGISTRY;
use id_sync::federation::slices::b17_query_grants::{
    Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, RelayGrant, RelayedResponse,
    SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, PeerKey, QueryBinding, RequestIdentity,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn peer_id(seed: u8) -> PeerKey {
    signing_key(seed).verifying_key().to_bytes()
}

#[test]
fn b_slice_registry_is_sorted_unique_and_well_formed() {
    assert_eq!(B_SLICE_REGISTRY.len(), 26);
    let mut seen = BTreeSet::new();
    for entry in B_SLICE_REGISTRY {
        assert!(
            seen.insert(*entry),
            "duplicate slice registry entry: {entry}"
        );
        let bytes = entry.as_bytes();
        assert!(bytes.len() > 4, "slice name too short: {entry}");
        assert_eq!(bytes[0], b'b');
        assert!(bytes[1].is_ascii_digit() && bytes[2].is_ascii_digit());
        assert_eq!(bytes[3], b'_');
    }
    assert!(
        B_SLICE_REGISTRY.windows(2).all(|w| w[0] < w[1]),
        "B_SLICE_REGISTRY must stay strictly sorted in ascending order"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// An `OriginQuery` signed in B17 produces a B20 `RequestIdentity` with an
    /// identical `RequestId`; `DedupLedger` transitions cleanly through
    /// `New` -> `DuplicateInFlight` -> `DuplicateCompleted` -> `Expired` and
    /// refuses conflicting outcomes.
    #[test]
    fn b17_origin_query_to_b20_dedup_ledger_lifecycle(
        origin_seed in 1u8..=8,
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..=24),
        max_hops in 1u32..=HOP_CEILING,
        alt_byte in 1u8..=255,
    ) {
        let now = 500u64;
        let expires_at = 1000u64;
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at: 100,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&signing_key(origin_seed), nonce, binding.clone());
        prop_assert_eq!(query.verify(now), Ok(()));

        let identity = RequestIdentity::new(query.origin, query.nonce, binding);
        prop_assert_eq!(identity.id, query.request_id);
        prop_assert!(identity.binding_is_valid());

        let mut ledger = DedupLedger::new(16, 60);
        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateInFlight);

        // Produce a direct verified B17 response and record its digest as the B20 outcome.
        let mut resp = SignedResponse {
            request_id: query.request_id,
            responder_id: peer_id(9),
            scope,
            policy_digest: [0xAB; 32],
            completeness: Completeness::Complete,
            results: vec![b"row-1".to_vec()],
            generated_at: now,
            signature: [0; 64],
        };
        resp.sign(&signing_key(9));
        let relayed = RelayedResponse {
            response: resp,
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        let verified = verify_response(&query, &peer_id(9), &relayed, now).unwrap();

        prop_assert_eq!(ledger.complete(&identity, verified.response_digest), Ok(()));
        // Idempotent re-completion with identical digest succeeds.
        prop_assert_eq!(ledger.complete(&identity, verified.response_digest), Ok(()));
        // Conflicting digest is refused.
        let mut conflicting = verified.response_digest;
        conflicting[0] ^= alt_byte;
        prop_assert_eq!(
            ledger.complete(&identity, conflicting),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateCompleted);
        // At/after expiry, the request never reruns.
        prop_assert_eq!(ledger.observe(&identity, expires_at), Classification::Expired);
    }

    /// A verified B17 grant path feeds directly into B20 `observe_with_path`:
    /// every visited relay is classified `Classification::Cycle` without
    /// mutating the ledger, while an unvisited peer is classified `New`.
    #[test]
    fn b17_verified_grant_path_feeds_b20_cycle_detection(
        max_hops in 2u32..=HOP_CEILING,
        depth_raw in 0usize..=6,
        responder_seed in 20u8..=30,
        nonce in any::<[u8; 32]>(),
    ) {
        let now = 500u64;
        let max_depth = usize::try_from(max_hops - 1).unwrap();
        let depth = (depth_raw % max_depth) + 1;
        let relay_seeds: Vec<u8> = (2u8..).take(depth).collect();

        let binding = QueryBinding {
            query_digest: [0x77; 32],
            scope: b"fed".to_vec(),
            issued_at: 100,
            expires_at: 1000,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&signing_key(1), nonce, binding.clone());
        let identity = RequestIdentity::new(query.origin, query.nonce, binding);

        let mut grants: Vec<RelayGrant> = Vec::with_capacity(depth);
        for (i, &r_seed) in relay_seeds.iter().enumerate() {
            let child = relay_seeds.get(i + 1).copied().unwrap_or(responder_seed);
            let g = RelayGrant::issue(
                &signing_key(r_seed),
                &query,
                grants.last(),
                peer_id(child),
                900,
            );
            grants.push(g);
        }

        let path = verify_chain(&query, &grants, now).unwrap();
        let mut ledger = DedupLedger::new(16, 60);

        for &r_seed in &relay_seeds {
            let peer = peer_id(r_seed);
            prop_assert!(path.visits(&peer));
            prop_assert_eq!(
                ledger.observe_with_path(&identity, &path.relays, &peer, now),
                Classification::Cycle
            );
            prop_assert!(ledger.is_empty());
        }

        // Unvisited responder peer registers cleanly as New.
        let unvisited = peer_id(responder_seed);
        prop_assert!(!path.visits(&unvisited));
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &path.relays, &unvisited, now),
            Classification::New
        );
        prop_assert_eq!(ledger.len(), 1);

        // End-to-end relayed response with one receipt per grant also verifies.
        let mut resp = SignedResponse {
            request_id: query.request_id,
            responder_id: unvisited,
            scope: b"fed".to_vec(),
            policy_digest: [0x88; 32],
            completeness: Completeness::Partial,
            results: vec![b"hit".to_vec()],
            generated_at: now,
            signature: [0; 64],
        };
        resp.sign(&signing_key(responder_seed));
        let receipts: Vec<ForwardingReceipt> = relay_seeds
            .iter()
            .zip(&grants)
            .map(|(&r_seed, g)| ForwardingReceipt::issue(&signing_key(r_seed), g, &resp, now))
            .collect();
        let relayed = RelayedResponse {
            response: resp,
            grants,
            receipts,
        };
        let verified = verify_response(&query, &peer_id(relay_seeds[0]), &relayed, now).unwrap();
        prop_assert_eq!(verified.responder, unvisited);
        prop_assert_eq!(verified.relays, path.relays);
    }
}
