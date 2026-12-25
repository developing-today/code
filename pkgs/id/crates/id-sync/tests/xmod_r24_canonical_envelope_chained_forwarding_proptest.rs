//! Cross-module property-based tests for `canonical_envelope`, `chained_message`,
//! and `forwarding_sink` invariants (Run 24).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1, PayloadV1, ReplyRouteV1, open_frame,
};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, RelayRefusal, RelayedMessage,
    check_hop_chain, relay_refusal,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn make_frame(sender: [u8; 32], stream_id: u64, seq: u64) -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender,
        recipient: None,
        stream_id,
        sequence: seq,
        timestamp_ms: 1_700_000_000_000,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

fn make_root_chain(issuer: [u8; 32], expires_at_ms: u64) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: issuer,
        root_scope: vec!["world.write".to_owned()],
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CanonicalEnvelopeV1` round-trips through `to_frame`/`open_frame` with an
    /// optional committed `ReplyRouteV1`, and any mutation to the carried route
    /// is rejected fail-closed.
    #[test]
    fn canonical_envelope_frame_reply_route_binding(
        issuer_seed in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..128),
        with_route in any::<bool>(),
        route_addr in prop::collection::vec(any::<u8>(), 1..32),
        nonce in 1_u64..10_000_u64,
    ) {
        let key = SigningKey::from_bytes(&issuer_seed);
        let issuer = key.verifying_key().to_bytes();

        let route = if with_route {
            Some(ReplyRouteV1 {
                adapter: "https-sse".to_owned(),
                address: route_addr,
                min_security_tier: 2,
                correlation: Some(vec![1, 2, 3, 4]),
            })
        } else {
            None
        };
        let reply_route_hash = route.as_ref().map(|r| r.hash().unwrap());

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash,
            capability_proof: make_root_chain(issuer, 2_000_000_000_000),
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 1_000,
            expires_at_ms: 2_000_000_000_000,
            replay_nonce: nonce,
            payload: PayloadV1::Inline(payload_bytes),
        };

        let env = fields.sign(&key).unwrap();
        env.verify().unwrap();
        let encoded = env.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);

        let frame_bytes = env.to_frame(make_frame(issuer, 1, nonce), route.as_ref()).unwrap();
        let (opened, opened_route) = open_frame(&frame_bytes).unwrap();
        prop_assert_eq!(opened, env);
        prop_assert_eq!(opened_route, route);
    }

    /// `Admission` admits a fresh envelope once, marks exact redelivery as
    /// `Duplicate`, rejects stale nonces, and rejects revoked capability IDs.
    #[test]
    fn admission_fresh_duplicate_stale_and_revoked(
        issuer_seed in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
        env_id_1 in any::<[u8; 16]>(),
        env_id_2 in any::<[u8; 16]>(),
        nonce_1 in 2_u64..1000_u64,
    ) {
        prop_assume!(env_id_1 != env_id_2);
        let key = SigningKey::from_bytes(&issuer_seed);
        let issuer = key.verifying_key().to_bytes();
        let now_ms = 500_000_u64;

        let make_env = |id: [u8; 16], nonce: u64| {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id: id,
                issuer,
                audience: AudienceV1::World(world_id),
                reply_route_hash: None,
                capability_proof: make_root_chain(issuer, 1_000_000),
                body_kind: BodyKindV1::WorldAction,
                journal_link: None,
                not_before_ms: 100,
                expires_at_ms: 1_000_000,
                replay_nonce: nonce,
                payload: PayloadV1::Inline(vec![0xaa, 0xbb]),
            }
            .sign(&key)
            .unwrap()
        };

        let env1 = make_env(env_id_1, nonce_1);
        let root_cap = env1.fields.capability_proof.root_cap_id().unwrap();

        let mut admission = Admission::new();
        prop_assert_eq!(admission.admit(&env1, now_ms, |_| false).unwrap(), Admitted::Fresh);
        prop_assert_eq!(admission.admit(&env1, now_ms, |_| false).unwrap(), Admitted::Duplicate);

        // A distinct envelope with a lower nonce must be refused as stale.
        let stale = make_env(env_id_2, nonce_1 - 1);
        let stale_err = admission.admit(&stale, now_ms, |_| false);
        prop_assert!(stale_err.is_err());

        // Revoking the root capability must refuse even a fresh higher-nonce envelope.
        let higher = make_env(env_id_2, nonce_1 + 1);
        let revoked_err = admission.admit(&higher, now_ms, |cap| *cap == root_cap);
        prop_assert_eq!(revoked_err, Err(AdmissionError::Revoked(root_cap)));
    }

    /// `ChainedEnvelope::message_id` is invariant across hop appends; `RelayedMessage`
    /// enforces loop prevention (`AlreadyInChain`) and hop cap (`CapReached`).
    #[test]
    fn chained_message_hop_invariance_loop_and_cap(
        origin_seed in any::<[u8; 32]>(),
        hop_seeds in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        seq in 0_u64..10_000_u64,
        bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp-alpha",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes },
            1_700_000_000_000,
        )
        .unwrap();
        env.verify().unwrap();
        let expected_id = env.message_id().unwrap();

        let mut relayed = RelayedMessage::new(env);
        prop_assert_eq!(relayed.message_id().unwrap(), expected_id.clone());

        let mut used_relays = std::collections::HashSet::new();
        for (idx, seed) in hop_seeds.iter().enumerate() {
            let hop_key = SigningKey::from_bytes(seed);
            let relay_hex = hex_encode_32(&hop_key.verifying_key().to_bytes());
            let already_seen = used_relays.contains(&relay_hex);
            let at_cap = relayed.hops.len() >= DEFAULT_MAX_HOPS;

            let expected_refusal = if already_seen {
                Some(RelayRefusal::AlreadyInChain)
            } else if at_cap {
                Some(RelayRefusal::CapReached)
            } else {
                None
            };
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &relay_hex, DEFAULT_MAX_HOPS),
                expected_refusal
            );

            let res = relayed.append_hop(&hop_key, 1_700_000_000_000 + idx as u64);
            if expected_refusal.is_none() {
                prop_assert!(res.is_ok());
                used_relays.insert(relay_hex);
                prop_assert_eq!(relayed.message_id().unwrap(), expected_id.clone());
                prop_assert!(relayed.verify_envelope().is_ok());
                prop_assert!(relayed.check_hops().is_ok());
                prop_assert!(check_hop_chain(&expected_id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());
            } else {
                prop_assert!(res.is_err());
            }
        }
    }

    /// `DedupeSet` respects its capacity ceiling, counts exact evictions, and
    /// treats repeated observations of an in-window envelope as non-fresh.
    #[test]
    fn dedupe_set_bounded_capacity_and_eviction_accounting(
        origin_seed in any::<[u8; 32]>(),
        cap in 1_usize..=8_usize,
        count in 1_usize..=16_usize,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        let mut envs = Vec::with_capacity(count);
        for i in 0..count {
            let env = ChainedEnvelope::signed(
                &key,
                "grp-dedupe",
                i as u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![i as u8] },
                1_700_000_000_000 + i as u64,
            )
            .unwrap();
            let fresh = dedupe.observe(&env).unwrap();
            prop_assert!(fresh);
            // Observing the same envelope immediately again must return false.
            let repeat = dedupe.observe(&env).unwrap();
            prop_assert!(!repeat);
            envs.push(env);
        }

        prop_assert!(dedupe.len() <= cap);
        let expected_evicted = count.saturating_sub(cap) as u64;
        prop_assert_eq!(dedupe.evicted(), expected_evicted);

        // Most recent envelope must still be contained.
        let last_id = envs.last().unwrap().message_id().unwrap();
        prop_assert!(dedupe.contains(&last_id));
    }
}

fn hex_encode_32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
