//! Cross-module property-based tests for `canonical_envelope` and `chained_message`
//! (Run 44, `20261224-021404`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, PayloadV1, ReplyRouteV1,
};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, RelayRefusal, RelayedMessage,
    check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn make_fields(issuer: [u8; 32], envelope_id: [u8; 16], payload: Vec<u8>) -> EnvelopeFieldsV1 {
    EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer,
        audience: AudienceV1::World([7_u8; 32]),
        reply_route_hash: None,
        capability_proof: CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world.act".to_owned()],
            root_expires_at_ms: 0,
            links: Vec::new(),
        },
        body_kind: BodyKindV1::WorldAction,
        journal_link: None,
        not_before_ms: 0,
        expires_at_ms: 0,
        replay_nonce: 1,
        payload: PayloadV1::Inline(payload),
    }
}

proptest! {
    #[test]
    fn reply_route_canonical_roundtrip_hash_and_trailing_byte_rejection(
        adapter in "[a-z0-9-]{1,16}",
        address in prop::collection::vec(any::<u8>(), 0..32),
        min_security_tier in 0_u8..=3,
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 0..16)),
        extra in any::<u8>(),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(decoded.hash().unwrap(), route.hash().unwrap());

        let mut with_trailing = encoded;
        with_trailing.push(extra);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn canonical_envelope_sign_encode_decode_verify_and_tamper_guards(
        issuer_seed in prop::array::uniform32(any::<u8>()),
        wrong_seed in prop::array::uniform32(any::<u8>()),
        envelope_id in prop::array::uniform16(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(issuer_seed != wrong_seed);
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let issuer = issuer_key.verifying_key().to_bytes();

        // Signing with a mismatched key fails closed.
        let wrong_sign = make_fields(issuer, envelope_id, payload.clone()).sign(&wrong_key);
        prop_assert_eq!(wrong_sign, Err(EnvelopeError::BadSignature));

        let env = make_fields(issuer, envelope_id, payload).sign(&issuer_key).unwrap();
        prop_assert!(env.verify().is_ok());

        let wire = env.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.content_hash().unwrap(), env.content_hash().unwrap());

        // Unsupported version fails closed on verify.
        let mut bad_ver = env.clone();
        bad_ver.fields.env_version = ENV_VERSION + 1;
        prop_assert_eq!(
            bad_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(ENV_VERSION + 1))
        );

        // Tampered payload fails signature verification.
        let mut tampered = env;
        if let PayloadV1::Inline(ref mut bytes) = tampered.fields.payload {
            bytes[0] ^= 0x01;
        }
        prop_assert_eq!(tampered.verify(), Err(EnvelopeError::BadSignature));
    }

    #[test]
    fn chained_message_hop_chain_enforces_loop_and_cap_rules(
        origin_seed in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        seq in 0_u64..1_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let envelope = ChainedEnvelope::signed(
            &origin_key,
            "group-r44",
            seq,
            Vec::new(),
            "chat.say",
            ChainedContent::Inline { bytes: payload },
            1_763_500_000,
        )
        .unwrap();
        let mut relayed = RelayedMessage {
            envelope,
            hops: Vec::new(),
        };
        let msg_id = relayed.message_id().unwrap();
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());

        let mut relay_keys = Vec::new();
        for idx in 1_u8..=(DEFAULT_MAX_HOPS as u8) {
            let rk = SigningKey::from_bytes(&[idx.wrapping_add(10); 32]);
            relayed.append_hop(&rk, 1_763_500_000 + u64::from(idx)).unwrap();
            relay_keys.push(rk);
        }
        prop_assert_eq!(relayed.hops.len(), DEFAULT_MAX_HOPS);
        prop_assert!(relayed.check_hops().is_ok());

        // Re-adding an already-seen relay is refused as AlreadyInChain.
        let first_relay_hex = relayed.hops[0].relay.clone();
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &first_relay_hex, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert!(relayed.append_hop(&relay_keys[0], 1_763_500_100).is_err());

        // A brand-new relay at cap is refused as CapReached.
        let extra_relay = SigningKey::from_bytes(&[99_u8; 32]);
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "ff".repeat(32).as_str(), DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
        prop_assert!(relayed.append_hop(&extra_relay, 1_763_500_101).is_err());
    }

    #[test]
    fn dedupe_set_bounded_fifo_eviction_and_zero_capacity_noop(
        origin_seed in prop::array::uniform32(any::<u8>()),
        cap in 0_usize..8,
        count in 1_usize..16,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let envelopes: Vec<ChainedEnvelope> = (0..count)
            .map(|i| {
                ChainedEnvelope::signed(
                    &key,
                    "group-dedupe",
                    i as u64,
                    Vec::new(),
                    "chat.say",
                    ChainedContent::Inline {
                        bytes: vec![i as u8],
                    },
                    1_763_500_000 + i as u64,
                )
                .unwrap()
            })
            .collect();

        let mut set = DedupeSet::with_capacity(cap);
        prop_assert_eq!(set.capacity(), cap);
        prop_assert!(set.is_empty());

        for env in &envelopes {
            prop_assert!(set.observe(env).unwrap());
            prop_assert!(set.len() <= cap);
            if cap > 0 {
                let evicted_before = set.evicted();
                // Immediate duplicate must be suppressed and must not evict.
                prop_assert!(!set.observe(env).unwrap());
                prop_assert_eq!(set.evicted(), evicted_before);
            } else {
                prop_assert_eq!(set.len(), 0);
                prop_assert!(set.observe(env).unwrap());
            }
        }

        if cap == 0 {
            prop_assert_eq!(set.evicted(), 0);
        } else {
            let expected_evicted = count.saturating_sub(cap) as u64;
            prop_assert_eq!(set.evicted(), expected_evicted);
        }
    }
}
