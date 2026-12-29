//! Cross-module property-based tests for the `id-sync` canonical envelope,
//! capability delegation chain, reply-route commitment, carrier wrapping, and
//! journal-ordered ingress pipeline (`canonical_envelope` + `wire_frame`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admitted, AudienceV1, BodyKindV1, CanonicalIngress, CapabilityChainV1, ENV_VERSION,
    EnvelopeFieldsV1, IngressOutcome, JournalLinkV1, PayloadV1, ReplyRouteV1, open_frame,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR, carrier};
use proptest::prelude::*;

const BASE_NOW_MS: u64 = 1_763_500_000_000;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(31));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(13).wrapping_add(7);
    SigningKey::from_bytes(&bytes)
}

fn base_frame(sender: [u8; 32], seq: u64, now_ms: u64) -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender,
        recipient: None,
        stream_id: 1,
        sequence: seq,
        timestamp_ms: now_ms,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

fn arb_carrier_name() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("quic"),
        Just("tor"),
        Just("wss"),
        Just("mqtt"),
        Just("rest"),
        Just("email"),
        Just("idbundle"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_delegated_envelope_reply_route_frame_roundtrip(
        root_seed in 1u8..=40u8,
        delegate_seed in 41u8..=80u8,
        world_id in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..=256),
        addr_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        corr_bytes in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let root_key = key_from_seed(root_seed);
        let delegate_key = key_from_seed(delegate_seed);

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: vec!["chat.read".to_owned(), "chat.write".to_owned()],
            root_expires_at_ms: BASE_NOW_MS + 60_000,
            links: Vec::new(),
        };
        chain
            .delegate(
                &root_key,
                delegate_key.verifying_key().to_bytes(),
                vec!["chat.write".to_owned()],
                BASE_NOW_MS + 30_000,
            )
            .expect("attenuated delegation succeeds");
        prop_assert_eq!(chain.holder(), delegate_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), &["chat.write".to_owned()]);
        prop_assert!(chain.verify().is_ok());

        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address: addr_bytes,
            min_security_tier: 2,
            correlation: Some(corr_bytes),
        };
        let route_hash = route.hash().expect("route hash");

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer: delegate_key.verifying_key().to_bytes(),
            audience: AudienceV1::World(world_id),
            reply_route_hash: Some(route_hash),
            capability_proof: chain,
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: BASE_NOW_MS,
            expires_at_ms: BASE_NOW_MS + 30_000,
            replay_nonce: 1,
            payload: PayloadV1::Inline(payload_bytes.clone()),
        };
        let signed = fields.sign(&delegate_key).expect("sign envelope");
        prop_assert!(signed.verify().is_ok());

        let frame_bytes = signed
            .to_frame(base_frame(delegate_key.verifying_key().to_bytes(), 1, BASE_NOW_MS), Some(&route))
            .expect("to_frame succeeds");
        let (opened_env, opened_route) = open_frame(&frame_bytes).expect("open_frame succeeds");
        prop_assert_eq!(&opened_env, &signed);
        prop_assert_eq!(opened_route, Some(route));

        // Passing None when reply_route_hash is committed must fail closed.
        let missing_route = opened_env.to_frame(
            base_frame(delegate_key.verifying_key().to_bytes(), 2, BASE_NOW_MS),
            None,
        );
        prop_assert!(missing_route.is_err());
    }

    #[test]
    fn prop_canonical_ingress_journal_out_of_order_buffer_and_dedup(
        issuer_seed in 1u8..=40u8,
        start_id in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
        env_id_0 in any::<[u8; 16]>(),
        env_id_1 in any::<[u8; 16]>(),
        body_0 in prop::collection::vec(any::<u8>(), 1..=64),
        body_1 in prop::collection::vec(any::<u8>(), 1..=64),
        carrier_name in arb_carrier_name(),
    ) {
        prop_assume!(env_id_0 != env_id_1);

        let key = key_from_seed(issuer_seed);
        let issuer = key.verifying_key().to_bytes();
        let chain = CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["journal.append".to_owned()],
            root_expires_at_ms: BASE_NOW_MS + 60_000,
            links: Vec::new(),
        };

        let env0 = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id_0,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: None,
            capability_proof: chain.clone(),
            body_kind: BodyKindV1::JournalAppend,
            journal_link: Some(JournalLinkV1 {
                start_id,
                prev_hash: [0u8; 32],
                seq: 0,
            }),
            not_before_ms: BASE_NOW_MS,
            expires_at_ms: BASE_NOW_MS + 60_000,
            replay_nonce: 0,
            payload: PayloadV1::Inline(body_0),
        }
        .sign(&key)
        .expect("sign env0");
        let hash0 = env0.content_hash().expect("hash0");

        let env1 = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id_1,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: None,
            capability_proof: chain,
            body_kind: BodyKindV1::JournalAppend,
            journal_link: Some(JournalLinkV1 {
                start_id,
                prev_hash: hash0,
                seq: 1,
            }),
            not_before_ms: BASE_NOW_MS,
            expires_at_ms: BASE_NOW_MS + 60_000,
            replay_nonce: 0,
            payload: PayloadV1::Inline(body_1),
        }
        .sign(&key)
        .expect("sign env1");

        let class = carrier::class_of(carrier_name).expect("known carrier class");
        let tier = carrier::security_tier_of(carrier_name).expect("known carrier tier");

        let frame0 = env0
            .to_frame(base_frame(issuer, 0, BASE_NOW_MS), None)
            .expect("frame0");
        let frame1 = env1
            .to_frame(base_frame(issuer, 1, BASE_NOW_MS), None)
            .expect("frame1");
        let unit0 = carrier::wrap(class, &frame0).expect("wrap0");
        let unit1 = carrier::wrap(class, &frame1).expect("wrap1");

        let mut ingress = CanonicalIngress::new(16);

        // Deliver seq 1 before seq 0: must buffer until predecessor arrives.
        let out1 = ingress
            .receive(carrier_name, tier, &unit1, BASE_NOW_MS + 10, |_| false)
            .expect("receive seq 1");
        prop_assert_eq!(out1, IngressOutcome::Buffered { waiting: 1 });

        // Deliver seq 0: releases both seq 0 and buffered seq 1 in journal order.
        let out0 = ingress
            .receive(carrier_name, tier, &unit0, BASE_NOW_MS + 20, |_| false)
            .expect("receive seq 0");
        prop_assert_eq!(out0, IngressOutcome::Admitted(vec![Admitted::Fresh, Admitted::Fresh]));

        // Re-delivering seq 0 is admitted as Duplicate, never re-applied as Fresh.
        let dup0 = ingress
            .receive(carrier_name, tier, &unit0, BASE_NOW_MS + 30, |_| false)
            .expect("redeliver seq 0");
        prop_assert_eq!(dup0, IngressOutcome::Admitted(vec![Admitted::Duplicate]));

        // Requesting a higher security tier than the carrier provides fails closed.
        if tier < 3 {
            let downgrade = ingress.receive(
                carrier_name,
                tier + 1,
                &unit0,
                BASE_NOW_MS + 40,
                |_| false,
            );
            prop_assert!(downgrade.is_err());
        }
    }

    #[test]
    fn prop_canonical_ingress_rejects_revoked_capability(
        issuer_seed in 1u8..=40u8,
        world_id in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        body in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let key = key_from_seed(issuer_seed);
        let issuer = key.verifying_key().to_bytes();
        let chain = CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world.act".to_owned()],
            root_expires_at_ms: BASE_NOW_MS + 60_000,
            links: Vec::new(),
        };
        let root_cap = chain.root_cap_id().expect("root cap id");

        let env = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: None,
            capability_proof: chain,
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: BASE_NOW_MS,
            expires_at_ms: BASE_NOW_MS + 60_000,
            replay_nonce: 1,
            payload: PayloadV1::Inline(body),
        }
        .sign(&key)
        .expect("sign env");

        let frame = env
            .to_frame(base_frame(issuer, 1, BASE_NOW_MS), None)
            .expect("frame");
        let class = carrier::class_of("quic").expect("quic class");
        let unit = carrier::wrap(class, &frame).expect("wrap");

        let mut ingress = CanonicalIngress::new(8);
        let res = ingress.receive("quic", 3, &unit, BASE_NOW_MS + 10, |cap| *cap == root_cap);
        prop_assert!(res.is_err());
    }
}
