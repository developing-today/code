//! Property-based tests for `id_sync::canonical_envelope` (`ReplyRouteV1` and
//! `CapabilityChainV1` canonical encoding, domain-separated hashing, monotonic
//! scope/expiry attenuation, holder enforcement, and signature verification).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{CapabilityChainV1, ReplyRouteV1};
use proptest::prelude::*;

fn arb_scope() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set("[a-z]{1,6}", 1..=6)
        .prop_map(|set: BTreeSet<String>| set.into_iter().collect())
}

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9_-]{1,16}",
        prop::collection::vec(any::<u8>(), 0..32),
        any::<u8>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..24)),
    )
        .prop_map(
            |(adapter, address, min_security_tier, correlation)| ReplyRouteV1 {
                adapter,
                address,
                min_security_tier,
                correlation,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reply_route_roundtrips_canonically_and_rejects_trailing_bytes(
        route in arb_reply_route(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = match route.encode() {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "encode failed: {err}");
                unreachable!()
            }
        };
        let decoded = match ReplyRouteV1::decode(&encoded) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "decode failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(&decoded, &route);

        let h1 = route.hash();
        let h2 = decoded.hash();
        prop_assert!(h1.is_ok());
        prop_assert_eq!(h1.ok(), h2.ok());

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(ReplyRouteV1::decode(&with_trailing).is_err());
    }

    #[test]
    fn reply_route_hash_changes_when_min_security_tier_changes(
        route in arb_reply_route(),
        delta in 1_u8..=255_u8,
    ) {
        let mut modified = route.clone();
        modified.min_security_tier = route.min_security_tier.wrapping_add(delta);
        let h_orig = route.hash();
        let h_mod = modified.hash();
        prop_assert!(h_orig.is_ok());
        prop_assert!(h_mod.is_ok());
        prop_assert_ne!(h_orig.ok(), h_mod.ok());
    }

    #[test]
    fn capability_chain_monotonic_two_hop_delegation_verifies(
        root_seed in any::<[u8; 32]>(),
        mid_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        root_scope in arb_scope(),
        root_exp in prop_oneof![Just(0_u64), 1_000_u64..=1_000_000_u64],
        mid_shrink in 0_u64..=500_u64,
        leaf_shrink in 0_u64..=400_u64,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let mid_key = SigningKey::from_bytes(&mid_seed);
        let leaf_key = SigningKey::from_bytes(&leaf_seed);

        let root_pub = root_key.verifying_key().to_bytes();
        let mid_pub = mid_key.verifying_key().to_bytes();
        let leaf_pub = leaf_key.verifying_key().to_bytes();

        let mid_len = (root_scope.len() + 1) / 2;
        let mid_scope: Vec<String> = root_scope.iter().take(mid_len).cloned().collect();
        let leaf_len = (mid_scope.len() + 1) / 2;
        let leaf_scope: Vec<String> = mid_scope.iter().take(leaf_len).cloned().collect();

        let mid_exp = if root_exp == 0 {
            10_000_u64.saturating_add(mid_shrink)
        } else {
            root_exp.saturating_sub(mid_shrink).max(1)
        };
        let leaf_exp = mid_exp.saturating_sub(leaf_shrink).max(1);

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope,
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };

        prop_assert!(chain.delegate(&root_key, mid_pub, mid_scope, mid_exp).is_ok());
        prop_assert!(chain.delegate(&mid_key, leaf_pub, leaf_scope.clone(), leaf_exp).is_ok());
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), leaf_pub);
        prop_assert_eq!(chain.effective_scope(), leaf_scope.as_slice());

        let root_id = chain.root_cap_id();
        let all_ids = chain.cap_ids();
        prop_assert!(root_id.is_ok());
        prop_assert!(all_ids.is_ok());
        if let (Ok(rid), Ok(ids)) = (root_id, all_ids) {
            prop_assert_eq!(ids.len(), 3);
            prop_assert_eq!(ids[0], rid);
        }
    }

    #[test]
    fn capability_chain_rejects_scope_widening(
        root_seed in any::<[u8; 32]>(),
        child_seed in any::<[u8; 32]>(),
        root_scope in arb_scope(),
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let child_key = SigningKey::from_bytes(&child_seed);
        let root_pub = root_key.verifying_key().to_bytes();
        let child_pub = child_key.verifying_key().to_bytes();

        let mut widened_set: BTreeSet<String> = root_scope.iter().cloned().collect();
        widened_set.insert(String::from("zzzz_widened_scope"));
        let widened_scope: Vec<String> = widened_set.into_iter().collect();

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope,
            root_expires_at_ms: 0,
            links: Vec::new(),
        };

        prop_assert!(chain.delegate(&root_key, child_pub, widened_scope, 0).is_ok());
        prop_assert!(chain.verify().is_err());
    }

    #[test]
    fn capability_chain_rejects_expiry_extension(
        root_seed in any::<[u8; 32]>(),
        child_seed in any::<[u8; 32]>(),
        root_scope in arb_scope(),
        root_exp in 1_u64..=1_000_000_u64,
        extra in 1_u64..=10_000_u64,
        use_unbounded in any::<bool>(),
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let child_key = SigningKey::from_bytes(&child_seed);
        let root_pub = root_key.verifying_key().to_bytes();
        let child_pub = child_key.verifying_key().to_bytes();

        let child_exp = if use_unbounded {
            0
        } else {
            root_exp.saturating_add(extra)
        };

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };

        prop_assert!(chain.delegate(&root_key, child_pub, root_scope, child_exp).is_ok());
        prop_assert!(chain.verify().is_err());
    }

    #[test]
    fn capability_chain_delegate_rejects_non_holder_signer(
        root_seed in any::<[u8; 32]>(),
        impostor_seed in any::<[u8; 32]>(),
        delegate_seed in any::<[u8; 32]>(),
        root_scope in arb_scope(),
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let impostor_key = SigningKey::from_bytes(&impostor_seed);
        let delegate_key = SigningKey::from_bytes(&delegate_seed);

        prop_assume!(root_key.verifying_key() != impostor_key.verifying_key());

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: 0,
            links: Vec::new(),
        };

        let res = chain.delegate(
            &impostor_key,
            delegate_key.verifying_key().to_bytes(),
            root_scope,
            0,
        );
        prop_assert!(res.is_err());
        prop_assert!(chain.links.is_empty());
    }

    #[test]
    fn capability_chain_rejects_tampered_link_signature(
        root_seed in any::<[u8; 32]>(),
        child_seed in any::<[u8; 32]>(),
        root_scope in arb_scope(),
        byte_idx in 0_usize..64_usize,
        bit_idx in 0_u8..8_u8,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let child_key = SigningKey::from_bytes(&child_seed);

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: 0,
            links: Vec::new(),
        };

        prop_assert!(
            chain
                .delegate(&root_key, child_key.verifying_key().to_bytes(), root_scope, 0)
                .is_ok()
        );
        chain.links[0].signature.0[byte_idx] ^= 1_u8 << bit_idx;
        prop_assert!(chain.verify().is_err());
    }
}
