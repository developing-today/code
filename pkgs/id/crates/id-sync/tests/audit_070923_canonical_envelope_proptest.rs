#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    missing_docs
)]

//! Property-based tests for `id_sync::canonical_envelope` (#21548).
//!
//! Covers `ReplyRouteV1` canonical encode/decode round-trips, hash sensitivity,
//! trailing-byte rejection, and `CapabilityChainV1` delegation continuity,
//! monotonic scope/expiry attenuation, and tamper rejection.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{CapabilityChainV1, EnvelopeError, ReplyRouteV1};
use proptest::prelude::*;

fn signing_key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9_-]{1,24}",
        prop::collection::vec(any::<u8>(), 0..=48),
        any::<u8>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..=32)),
    )
        .prop_map(|(adapter, address, min_security_tier, correlation)| {
            ReplyRouteV1 {
                adapter,
                address,
                min_security_tier,
                correlation,
            }
        })
}

fn arb_sorted_scope(max_len: usize) -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set("[a-z]{1,8}:[a-z]{1,8}", 1..=max_len)
        .prop_map(|set: BTreeSet<String>| set.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reply_route_encode_decode_roundtrip_and_trailing_byte_rejection(
        route in arb_reply_route(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().unwrap(), decoded.hash().unwrap());

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(ReplyRouteV1::decode(&with_trailing).is_err());
    }

    #[test]
    fn reply_route_hash_is_sensitive_to_tier_and_adapter(route in arb_reply_route()) {
        let base_hash = route.hash().unwrap();

        let mut tier_mutated = route.clone();
        tier_mutated.min_security_tier = tier_mutated.min_security_tier.wrapping_add(1);
        prop_assert_ne!(base_hash, tier_mutated.hash().unwrap());

        let mut adapter_mutated = route;
        adapter_mutated.adapter.push('x');
        prop_assert_ne!(base_hash, adapter_mutated.hash().unwrap());
    }

    #[test]
    fn capability_chain_attenuation_and_cap_ids_invariant(
        root_scope in arb_sorted_scope(6),
        root_expiry in 100_u64..=10_000_u64,
        delta1 in 0_u64..=50_u64,
        delta2 in 0_u64..=40_u64,
        root_seed in 1_u8..=80_u8,
    ) {
        let root_key = signing_key_from_seed(root_seed);
        let mid_key = signing_key_from_seed(root_seed.wrapping_add(1));
        let leaf_key = signing_key_from_seed(root_seed.wrapping_add(2));

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), root_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), root_scope.as_slice());

        let mid_scope: Vec<String> = root_scope.iter().take(root_scope.len().max(1)).cloned().collect();
        let mid_expiry = root_expiry.saturating_sub(delta1).max(1);
        chain
            .delegate(
                &root_key,
                mid_key.verifying_key().to_bytes(),
                mid_scope.clone(),
                mid_expiry,
            )
            .unwrap();

        let leaf_scope: Vec<String> = mid_scope.iter().take(1).cloned().collect();
        let leaf_expiry = mid_expiry.saturating_sub(delta2).max(1);
        chain
            .delegate(
                &mid_key,
                leaf_key.verifying_key().to_bytes(),
                leaf_scope.clone(),
                leaf_expiry,
            )
            .unwrap();

        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), leaf_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), leaf_scope.as_slice());

        let cap_ids = chain.cap_ids().unwrap();
        prop_assert_eq!(cap_ids.len(), 3);
        prop_assert_eq!(cap_ids[0], chain.root_cap_id().unwrap());
    }

    #[test]
    fn capability_chain_rejects_widening_non_holder_and_tamper(
        root_scope in arb_sorted_scope(4),
        root_expiry in 10_u64..=10_000_u64,
        root_seed in 1_u8..=80_u8,
        flip_idx in 0_usize..64_usize,
    ) {
        let root_key = signing_key_from_seed(root_seed);
        let delegate_key = signing_key_from_seed(root_seed.wrapping_add(1));
        let intruder_key = signing_key_from_seed(root_seed.wrapping_add(2));

        let mut non_holder_chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        let err = non_holder_chain
            .delegate(
                &intruder_key,
                delegate_key.verifying_key().to_bytes(),
                root_scope.clone(),
                root_expiry,
            )
            .unwrap_err();
        prop_assert!(matches!(err, EnvelopeError::Chain(_)));

        let mut widened_scope = root_scope.clone();
        widened_scope.push(String::from("zzz:extra"));
        widened_scope.sort();
        widened_scope.dedup();
        let mut scope_widen_chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        scope_widen_chain
            .delegate(
                &root_key,
                delegate_key.verifying_key().to_bytes(),
                widened_scope,
                root_expiry,
            )
            .unwrap();
        prop_assert!(matches!(
            scope_widen_chain.verify(),
            Err(EnvelopeError::Chain(_))
        ));

        let mut expiry_widen_chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        expiry_widen_chain
            .delegate(
                &root_key,
                delegate_key.verifying_key().to_bytes(),
                root_scope.clone(),
                0,
            )
            .unwrap();
        prop_assert!(matches!(
            expiry_widen_chain.verify(),
            Err(EnvelopeError::Chain(_))
        ));

        let mut tampered_chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        tampered_chain
            .delegate(
                &root_key,
                delegate_key.verifying_key().to_bytes(),
                root_scope,
                root_expiry,
            )
            .unwrap();
        tampered_chain.links[0].signature.0[flip_idx] ^= 0x01;
        prop_assert!(matches!(
            tampered_chain.verify(),
            Err(EnvelopeError::Chain(_))
        ));
    }

    #[test]
    fn capability_chain_rejects_unsorted_or_duplicate_root_scope(
        a in "[a-m]{2,6}",
        b in "[n-z]{2,6}",
        seed in 1_u8..=200_u8,
    ) {
        let key = signing_key_from_seed(seed);

        let unsorted = CapabilityChainV1 {
            root_issuer: key.verifying_key().to_bytes(),
            root_scope: vec![b, a.clone()],
            root_expires_at_ms: 0,
            links: Vec::new(),
        };
        prop_assert!(matches!(unsorted.verify(), Err(EnvelopeError::Chain(_))));

        let duplicate = CapabilityChainV1 {
            root_issuer: key.verifying_key().to_bytes(),
            root_scope: vec![a.clone(), a],
            root_expires_at_ms: 0,
            links: Vec::new(),
        };
        prop_assert!(matches!(duplicate.verify(), Err(EnvelopeError::Chain(_))));
    }
}
