//! Property-based tests for `canonical_envelope` delegation chains,
//! `Sig64` wire encoding, `ReplyRouteV1` canonical hashing, and domain
//! separation invariants.
//!
//! Refs #5808, #4406.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    CapabilityChainV1, DELEGATION_DOMAIN, EnvelopeError, LINK_CAP_DOMAIN,
    MAX_JOURNAL_BUFFER_STREAMS, RECENT_IDS, REPLY_ROUTE_DOMAIN, ROOT_CAP_DOMAIN, ReplyRouteV1,
    SIGNATURE_DOMAIN, Sig64, delegation_digest,
};
use proptest::prelude::*;

fn arb_ability() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "action.write".to_owned(),
        "cap.delegate".to_owned(),
        "journal.append".to_owned(),
        "journal.read".to_owned(),
        "world.admin".to_owned(),
        "world.join".to_owned(),
        "world.read".to_owned(),
        "world.sync".to_owned(),
    ])
}

fn arb_canonical_scope() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(arb_ability(), 1..=6)
        .prop_map(|set: BTreeSet<String>| set.into_iter().collect())
}

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        prop::sample::select(vec![
            "https-sse".to_owned(),
            "iroh-direct".to_owned(),
            "mqtt-v5".to_owned(),
            "relay-http".to_owned(),
        ]),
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

fn hex_lower(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_sig64_postcard_roundtrip_and_short_buffer_rejected(
        raw in prop::array::uniform32(any::<u8>()),
        raw_hi in prop::array::uniform32(any::<u8>()),
        cut in 0_usize..64,
    ) {
        let mut bytes = [0_u8; 64];
        bytes[..32].copy_from_slice(&raw);
        bytes[32..].copy_from_slice(&raw_hi);
        let sig = Sig64(bytes);

        let Ok(encoded) = postcard::to_allocvec(&sig) else {
            return Err(TestCaseError::fail("Sig64 postcard encode failed"));
        };
        prop_assert_eq!(encoded.len(), 64);
        prop_assert_eq!(encoded.as_slice(), &bytes);

        let Ok(decoded) = postcard::from_bytes::<Sig64>(&encoded) else {
            return Err(TestCaseError::fail("Sig64 postcard decode failed"));
        };
        prop_assert_eq!(decoded, sig);

        let expected_debug = format!("Sig64({})", hex_lower(&bytes));
        prop_assert_eq!(format!("{sig:?}"), expected_debug);

        prop_assert!(postcard::from_bytes::<Sig64>(&encoded[..cut]).is_err());
    }

    #[test]
    fn prop_reply_route_canonical_roundtrip_and_domain_hash(
        route in arb_reply_route(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let Ok(encoded) = route.encode() else {
            return Err(TestCaseError::fail("ReplyRouteV1::encode failed"));
        };
        let Ok(decoded) = ReplyRouteV1::decode(&encoded) else {
            return Err(TestCaseError::fail("ReplyRouteV1::decode failed"));
        };
        prop_assert_eq!(&decoded, &route);

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(ReplyRouteV1::decode(&with_trailing).is_err());

        let Ok(route_hash) = route.hash() else {
            return Err(TestCaseError::fail("ReplyRouteV1::hash failed"));
        };
        let mut expected = blake3::Hasher::new();
        expected.update(REPLY_ROUTE_DOMAIN);
        expected.update(&encoded);
        prop_assert_eq!(route_hash, *expected.finalize().as_bytes());

        let undomained = *blake3::hash(&encoded).as_bytes();
        prop_assert_ne!(route_hash, undomained);
    }

    #[test]
    fn prop_delegation_digest_deterministic_and_field_sensitive(
        root_cap in prop::array::uniform32(any::<u8>()),
        index in any::<u32>(),
        delegator in prop::array::uniform32(any::<u8>()),
        delegate in prop::array::uniform32(any::<u8>()),
        scope in arb_canonical_scope(),
        expires_at_ms in any::<u64>(),
    ) {
        let Ok(d1) = delegation_digest(&root_cap, index, &delegator, &delegate, &scope, expires_at_ms) else {
            return Err(TestCaseError::fail("delegation_digest failed"));
        };
        let Ok(d2) = delegation_digest(&root_cap, index, &delegator, &delegate, &scope, expires_at_ms) else {
            return Err(TestCaseError::fail("delegation_digest repeat failed"));
        };
        prop_assert_eq!(d1, d2);

        let mut flipped_root = root_cap;
        flipped_root[0] ^= 0x01;
        let Ok(d_root) = delegation_digest(&flipped_root, index, &delegator, &delegate, &scope, expires_at_ms) else {
            return Err(TestCaseError::fail("delegation_digest root flip failed"));
        };
        prop_assert_ne!(d1, d_root);

        let Ok(d_index) = delegation_digest(&root_cap, index.wrapping_add(1), &delegator, &delegate, &scope, expires_at_ms) else {
            return Err(TestCaseError::fail("delegation_digest index flip failed"));
        };
        prop_assert_ne!(d1, d_index);

        let mut flipped_delegator = delegator;
        flipped_delegator[0] ^= 0x80;
        let Ok(d_delegator) = delegation_digest(&root_cap, index, &flipped_delegator, &delegate, &scope, expires_at_ms) else {
            return Err(TestCaseError::fail("delegation_digest delegator flip failed"));
        };
        prop_assert_ne!(d1, d_delegator);

        let mut flipped_delegate = delegate;
        flipped_delegate[31] ^= 0x01;
        let Ok(d_delegate) = delegation_digest(&root_cap, index, &delegator, &flipped_delegate, &scope, expires_at_ms) else {
            return Err(TestCaseError::fail("delegation_digest delegate flip failed"));
        };
        prop_assert_ne!(d1, d_delegate);

        let mut extended_scope = scope;
        extended_scope.push("zz.extra".to_owned());
        let Ok(d_scope) = delegation_digest(&root_cap, index, &delegator, &delegate, &extended_scope, expires_at_ms) else {
            return Err(TestCaseError::fail("delegation_digest scope flip failed"));
        };
        prop_assert_ne!(d1, d_scope);

        let Ok(d_expiry) = delegation_digest(&root_cap, index, &delegator, &delegate, &extended_scope[..extended_scope.len() - 1], expires_at_ms.wrapping_add(1)) else {
            return Err(TestCaseError::fail("delegation_digest expiry flip failed"));
        };
        prop_assert_ne!(d1, d_expiry);
    }

    #[test]
    fn prop_capability_chain_multi_hop_attenuation_and_cap_ids(
        seed0 in prop::array::uniform32(any::<u8>()),
        seed1 in prop::array::uniform32(any::<u8>()),
        seed2 in prop::array::uniform32(any::<u8>()),
        seed3 in prop::array::uniform32(any::<u8>()),
        root_scope in arb_canonical_scope(),
        unbounded_root in any::<bool>(),
        base_expiry in 10_000_u64..1_000_000_000,
        delta1 in 0_u64..1_000,
        delta2 in 0_u64..1_000,
        delta3 in 0_u64..1_000,
    ) {
        let k0 = SigningKey::from_bytes(&seed0);
        let k1 = SigningKey::from_bytes(&seed1);
        let k2 = SigningKey::from_bytes(&seed2);
        let k3 = SigningKey::from_bytes(&seed3);

        let root_expires_at_ms = if unbounded_root { 0 } else { base_expiry };
        let exp1 = base_expiry.saturating_sub(delta1).max(1);
        let exp2 = exp1.saturating_sub(delta2).max(1);
        let exp3 = exp2.saturating_sub(delta3).max(1);

        let scope1 = root_scope.clone();
        let scope2: Vec<String> = scope1.iter().step_by(2).cloned().collect();
        let scope3: Vec<String> = scope2.iter().take(1).cloned().collect();

        let mut chain = CapabilityChainV1 {
            root_issuer: k0.verifying_key().to_bytes(),
            root_scope,
            root_expires_at_ms,
            links: Vec::new(),
        };

        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), k0.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), chain.root_scope.as_slice());

        if let Err(err) = chain.delegate(&k0, k1.verifying_key().to_bytes(), scope1, exp1) {
            return Err(TestCaseError::fail(format!("hop 1 delegate failed: {err}")));
        }
        if let Err(err) = chain.delegate(&k1, k2.verifying_key().to_bytes(), scope2, exp2) {
            return Err(TestCaseError::fail(format!("hop 2 delegate failed: {err}")));
        }
        if let Err(err) = chain.delegate(&k2, k3.verifying_key().to_bytes(), scope3.clone(), exp3) {
            return Err(TestCaseError::fail(format!("hop 3 delegate failed: {err}")));
        }

        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), k3.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), scope3.as_slice());

        let Ok(root_cap) = chain.root_cap_id() else {
            return Err(TestCaseError::fail("root_cap_id failed"));
        };
        let Ok(cap_ids) = chain.cap_ids() else {
            return Err(TestCaseError::fail("cap_ids failed"));
        };
        prop_assert_eq!(cap_ids.len(), 4);
        prop_assert_eq!(cap_ids[0], root_cap);

        let unique_ids: BTreeSet<[u8; 32]> = cap_ids.iter().copied().collect();
        prop_assert_eq!(unique_ids.len(), cap_ids.len());
    }

    #[test]
    fn prop_capability_chain_rejects_violations(
        seed0 in prop::array::uniform32(any::<u8>()),
        seed1 in prop::array::uniform32(any::<u8>()),
        seed_other in prop::array::uniform32(any::<u8>()),
        root_scope in arb_canonical_scope(),
        root_expiry in 100_u64..1_000_000,
        tamper_byte in 0_usize..64,
        tamper_bit in 0_u8..8,
    ) {
        let k0 = SigningKey::from_bytes(&seed0);
        let k1 = SigningKey::from_bytes(&seed1);
        let k_other = SigningKey::from_bytes(&seed_other);

        // 1. Non-holder cannot delegate.
        if k_other.verifying_key().to_bytes() != k0.verifying_key().to_bytes() {
            let mut wrong_signer_chain = CapabilityChainV1 {
                root_issuer: k0.verifying_key().to_bytes(),
                root_scope: root_scope.clone(),
                root_expires_at_ms: root_expiry,
                links: Vec::new(),
            };
            let err = wrong_signer_chain.delegate(
                &k_other,
                k1.verifying_key().to_bytes(),
                root_scope.clone(),
                root_expiry,
            );
            prop_assert!(matches!(err, Err(EnvelopeError::Chain(_))));
        }

        // 2. Duplicate root scope is rejected.
        let mut dup_scope = root_scope.clone();
        dup_scope.push(root_scope[0].clone());
        let dup_chain = CapabilityChainV1 {
            root_issuer: k0.verifying_key().to_bytes(),
            root_scope: dup_scope,
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        prop_assert!(matches!(dup_chain.verify(), Err(EnvelopeError::Chain(_))));

        // 3. Scope widening is rejected even when properly signed by holder.
        let mut widened_scope = root_scope.clone();
        widened_scope.push("zz.widened".to_owned());
        widened_scope.sort();
        widened_scope.dedup();
        let mut widened_chain = CapabilityChainV1 {
            root_issuer: k0.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        if let Err(err) = widened_chain.delegate(
            &k0,
            k1.verifying_key().to_bytes(),
            widened_scope,
            root_expiry,
        ) {
            return Err(TestCaseError::fail(format!("widened delegate failed: {err}")));
        }
        prop_assert!(matches!(widened_chain.verify(), Err(EnvelopeError::Chain(_))));

        // 4. Expiry outliving bounded parent (both strictly greater and 0/unbounded) is rejected.
        for bad_expiry in [root_expiry.saturating_add(1), 0] {
            let mut bad_exp_chain = CapabilityChainV1 {
                root_issuer: k0.verifying_key().to_bytes(),
                root_scope: root_scope.clone(),
                root_expires_at_ms: root_expiry,
                links: Vec::new(),
            };
            if let Err(err) = bad_exp_chain.delegate(
                &k0,
                k1.verifying_key().to_bytes(),
                root_scope.clone(),
                bad_expiry,
            ) {
                return Err(TestCaseError::fail(format!("bad expiry delegate failed: {err}")));
            }
            prop_assert!(matches!(bad_exp_chain.verify(), Err(EnvelopeError::Chain(_))));
        }

        // 5. Valid chain fails on single-bit signature tamper or broken delegator continuity.
        let mut valid_chain = CapabilityChainV1 {
            root_issuer: k0.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        if let Err(err) = valid_chain.delegate(
            &k0,
            k1.verifying_key().to_bytes(),
            root_scope,
            root_expiry,
        ) {
            return Err(TestCaseError::fail(format!("valid delegate failed: {err}")));
        }
        prop_assert!(valid_chain.verify().is_ok());

        let mut sig_tampered = valid_chain.clone();
        sig_tampered.links[0].signature.0[tamper_byte] ^= 1_u8 << tamper_bit;
        prop_assert!(matches!(sig_tampered.verify(), Err(EnvelopeError::Chain(_))));

        let mut broken_continuity = valid_chain;
        broken_continuity.links[0].delegator[0] ^= 0xff;
        prop_assert!(matches!(broken_continuity.verify(), Err(EnvelopeError::Chain(_))));
    }
}

#[test]
fn domain_prefixes_and_bounds_are_distinct_and_nonzero() {
    let domains: [&[u8]; 5] = [
        SIGNATURE_DOMAIN,
        REPLY_ROUTE_DOMAIN,
        DELEGATION_DOMAIN,
        ROOT_CAP_DOMAIN,
        LINK_CAP_DOMAIN,
    ];
    let mut seen = BTreeSet::new();
    for domain in domains {
        assert!(!domain.is_empty());
        assert!(domain.ends_with(b"\0"));
        assert!(seen.insert(domain));
    }
    assert!(RECENT_IDS > 0);
    assert!(MAX_JOURNAL_BUFFER_STREAMS > 0);
}
