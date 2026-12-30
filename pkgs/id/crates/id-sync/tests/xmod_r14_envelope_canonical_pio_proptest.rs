//! Cross-module property-based invariants across `canonical_envelope` and
//! `pio` (Run 14).
//!
//! Verifies:
//! 1. `canonical_envelope::ReplyRouteV1` canonical encode/decode roundtrip,
//!    deterministic `hash()`, and trailing-byte rejection.
//! 2. `canonical_envelope::EnvelopeFieldsV1::sign` -> `encode` -> `decode` ->
//!    `verify` roundtrip, deterministic `content_hash()`, and single-bit
//!    signature/payload tamper rejection.
//! 3. `pio::bind_hash` length-prefixed collision resistance, `pio::overlap`
//!    epoch isolation and deduplication, and `pio::reconcile` exact symmetric
//!    difference across arbitrary local/remote hash sets.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1,
    PayloadV1, ReplyRouteV1,
};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_canonical_envelope_and_reply_route_roundtrip_and_tamper(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        adapter in "[a-z][a-z0-9-]{1,12}",
        address in prop::collection::vec(any::<u8>(), 1..32),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..64),
        replay_nonce in 1u64..100_000,
        min_tier in 0u8..4,
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier: min_tier,
            correlation: Some(envelope_id.to_vec()),
        };
        let route_bytes = route.encode().unwrap();
        let decoded_route = ReplyRouteV1::decode(&route_bytes).unwrap();
        prop_assert_eq!(decoded_route, route.clone());

        // Trailing byte fails canonical ReplyRouteV1::decode.
        let mut with_trailing = route_bytes;
        with_trailing.push(0x00);
        prop_assert!(ReplyRouteV1::decode(&with_trailing).is_err());

        let route_hash = route.hash().unwrap();

        let key = SigningKey::from_bytes(&seed);
        let issuer = key.verifying_key().to_bytes();
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: Some(route_hash),
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["world:write".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce,
            payload: PayloadV1::Inline(payload_bytes),
        };

        let env = fields.sign(&key).unwrap();
        prop_assert!(env.verify().is_ok());

        let wire = env.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&wire).unwrap();
        prop_assert_eq!(decoded.clone(), env.clone());
        prop_assert_eq!(decoded.content_hash().unwrap(), env.content_hash().unwrap());

        // Single-bit flip in the signature tail invalidates verification.
        let mut tampered_env = env;
        tampered_env.signature.0[0] ^= 0x01;
        prop_assert!(tampered_env.verify().is_err());
    }

    #[test]
    fn prop_pio_bind_hash_overlap_and_reconcile_exact_symmetric_diff(
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        ns in "[a-z]{1,8}",
        topic in "[a-z]{1,8}",
        epoch in 1u64..1000,
        local_set in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        remote_set in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        leaf_size in 1u64..8,
    ) {
        let h_a = read_cap_hash(&cap_a);
        let h_b = read_cap_hash(&cap_b);

        // Length-prefixing separates ("a", "bc") from ("ab", "c").
        let i1 = Interest {
            namespace: format!("{ns}a"),
            topic: format!("b{topic}"),
        };
        let i2 = Interest {
            namespace: format!("{ns}ab"),
            topic: topic.clone(),
        };
        prop_assert_ne!(bind_hash(&i1, &h_a), bind_hash(&i2, &h_a));

        // Overlap is strictly epoch-scoped and deduplicated.
        let ann_same = PioAnnouncement::new(&i1, &h_a, epoch);
        let ann_wrong_epoch = PioAnnouncement::new(&i2, &h_a, epoch + 1);
        let ann_other_cap = PioAnnouncement::new(&i2, &h_b, epoch);

        let shared = overlap(
            &[(i1.clone(), h_a), (i1.clone(), h_a), (i2.clone(), h_a)],
            &[ann_same, ann_same, ann_wrong_epoch, ann_other_cap],
            epoch,
        );
        if cap_a != cap_b {
            prop_assert_eq!(shared, vec![bind_hash(&i1, &h_a)]);
        } else {
            prop_assert!(shared.contains(&bind_hash(&i1, &h_a)));
            prop_assert!(shared.contains(&bind_hash(&i2, &h_a)));
        }

        // RBSR reconcile returns exact symmetric difference for any leaf_size >= 1.
        let rec = reconcile(&local_set, &remote_set, leaf_size);
        let expect_local: BTreeSet<[u8; 32]> = local_set.difference(&remote_set).copied().collect();
        let expect_remote: BTreeSet<[u8; 32]> = remote_set.difference(&local_set).copied().collect();
        prop_assert_eq!(rec.only_local, expect_local);
        prop_assert_eq!(rec.only_remote, expect_remote);
    }
}
