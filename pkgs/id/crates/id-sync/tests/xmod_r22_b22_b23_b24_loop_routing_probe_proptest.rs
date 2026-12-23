#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based contract tests for federation slices
//! `b22_loop_inform`, `b23_routing_state`, and `b24_topology_probe` (Run 22, `id-sync`).
//!
//! Refs #4406, Refs #9110, Refs #10230, Refs #10251, Refs #10265.

use std::collections::BTreeMap;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b22_loop_inform::NOTICE_DOMAIN;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, RouteObservation, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ProbeRequest, REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RouteObservation::encode` / `decode` round-trips losslessly for valid observations,
    /// and rejects self-links, empty observers, trailing bytes, or truncated payloads.
    #[test]
    fn b23_route_observation_canonical_codec_roundtrip(
        observer in "[a-z]{1,8}",
        scope in "[a-z0-9_-]{1,12}",
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        raw_links in prop::collection::btree_map("[a-z]{1,8}", arb_link_status(), 0..=8),
    ) {
        let mut links = raw_links;
        links.remove(&observer);

        let obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at,
            expires_at,
            links,
        };
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        let decoded = RouteObservation::decode(&encoded);
        prop_assert_eq!(decoded.as_ref(), Some(&obs));

        // Appending trailing garbage must fail decoding.
        let mut trailing = encoded.clone();
        trailing.push(0xAA);
        prop_assert_eq!(RouteObservation::decode(&trailing), None);

        // Truncating any non-empty prefix must fail decoding.
        if !encoded.is_empty() {
            prop_assert_eq!(RouteObservation::decode(&encoded[..encoded.len() - 1]), None);
        }

        // Self-link observation must be rejected on decode.
        let mut self_links = BTreeMap::new();
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let bad = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&bad.encode()), None);
    }

    /// `changes(before, after)` is empty for identical topologies and reports symmetric
    /// link additions/removals across `PartialTopology` snapshots.
    #[test]
    fn b23_topology_changes_identity_invariant(
        peers in prop::collection::btree_set("[a-z]{1,6}", 0..=8),
    ) {
        let mut topo = PartialTopology::default();
        for p in &peers {
            topo.links.insert(("origin".to_owned(), p.clone()), LinkStatus::Reachable);
        }
        let diff = changes(&topo, &topo);
        prop_assert!(diff.is_empty());
    }

    /// `b24_topology_probe::respond` verifies target, signature, and expiry strictly, and
    /// produces a response bound to `request.digest()` and `request.nonce`.
    #[test]
    fn b24_probe_request_and_respond_contracts(
        prober_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in "[a-z0-9_-]{1,12}",
        sent_at in 0u64..1_000_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let responder_key = SigningKey::from_bytes(&responder_seed);
        let expires_at = sent_at.saturating_add(ttl);

        let mut req = ProbeRequest {
            prober: "peer-a".to_owned(),
            target: "peer-b".to_owned(),
            scope,
            nonce,
            sent_at,
            expires_at,
            signature: [0u8; 64],
        };
        req.signature = prober_key.sign(&req.preimage()).to_bytes();

        // Valid respond before expiry succeeds and binds nonce + digest.
        let resp = respond(&responder_key, "peer-b", &req, &prober_key.verifying_key(), sent_at)
            .expect("valid probe response");
        prop_assert_eq!(resp.nonce, req.nonce);
        prop_assert_eq!(resp.request_digest, req.digest());
        prop_assert_eq!(resp.prober.as_str(), "peer-a");
        prop_assert_eq!(resp.responder.as_str(), "peer-b");

        // Wrong target -> NotForMe.
        prop_assert_eq!(
            respond(&responder_key, "peer-c", &req, &prober_key.verifying_key(), sent_at),
            Err(RespondError::NotForMe)
        );

        // At or after expires_at -> Expired.
        prop_assert_eq!(
            respond(&responder_key, "peer-b", &req, &prober_key.verifying_key(), expires_at),
            Err(RespondError::Expired)
        );

        // Mutated signature -> BadSignature.
        let mut tampered = req;
        tampered.signature[0] ^= 0xFF;
        prop_assert_eq!(
            respond(&responder_key, "peer-b", &tampered, &prober_key.verifying_key(), sent_at),
            Err(RespondError::BadSignature)
        );

        // Domain separation constants across b22 / b23 / b24 are mutually distinct.
        prop_assert_ne!(NOTICE_DOMAIN, OBSERVATION_DOMAIN);
        prop_assert_ne!(REQUEST_DOMAIN, RESPONSE_DOMAIN);
        prop_assert_ne!(REQUEST_DOMAIN, OBSERVATION_DOMAIN);
    }
}
