//! Cross-module property-based tests for `wire_frame` and `canonical_envelope`
//! (ID-ENV/1 Theorems 1–4, carrier framing parity, reply-route anti-reflection,
//! security-tier floor enforcement, capability attenuation, and receipt-time
//! admission/journal ordering).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CanonicalIngress, CapabilityChainV1, ENV_VERSION, EXT_REPLY_ROUTE, EnvelopeError,
    EnvelopeFieldsV1, IngressError, IngressOutcome, JournalLinkV1, PayloadV1, ReplyRouteV1,
    bind_reply_route, check_carrier_floor, check_reply_route_floor, open_frame,
};
use id_sync::wire_frame::{FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR, carrier};
use proptest::prelude::*;

const ALL_CARRIERS: [&str; 7] = ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"];

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn base_frame(sender: [u8; 32], recipient: Option<[u8; 32]>, stream_id: u64, seq: u64) -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender,
        recipient,
        stream_id,
        sequence: seq,
        timestamp_ms: 1_700_000_000_000,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

fn canonical_scope_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set("[a-z]{1,6}:[a-z]{1,6}", 1..=5)
        .prop_map(|set| set.into_iter().collect())
}

#[allow(clippy::too_many_arguments)]
fn build_signed_envelope(
    key: &SigningKey,
    envelope_id: [u8; 16],
    audience: AudienceV1,
    route: Option<&ReplyRouteV1>,
    scope: Vec<String>,
    not_before_ms: u64,
    expires_at_ms: u64,
    replay_nonce: u64,
    journal_link: Option<JournalLinkV1>,
    payload: Vec<u8>,
) -> CanonicalEnvelopeV1 {
    build_signed_envelope_kind(
        key,
        envelope_id,
        audience,
        route,
        scope,
        not_before_ms,
        expires_at_ms,
        replay_nonce,
        journal_link,
        BodyKindV1::WorldAction,
        payload,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_signed_envelope_kind(
    key: &SigningKey,
    envelope_id: [u8; 16],
    audience: AudienceV1,
    route: Option<&ReplyRouteV1>,
    scope: Vec<String>,
    not_before_ms: u64,
    expires_at_ms: u64,
    replay_nonce: u64,
    journal_link: Option<JournalLinkV1>,
    body_kind: BodyKindV1,
    payload: Vec<u8>,
) -> CanonicalEnvelopeV1 {
    let issuer = key.verifying_key().to_bytes();
    let reply_route_hash = route.map(|r| r.hash().expect("route hash"));
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer,
        audience,
        reply_route_hash,
        capability_proof: CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: scope,
            root_expires_at_ms: expires_at_ms,
            links: Vec::new(),
        },
        body_kind,
        journal_link,
        not_before_ms,
        expires_at_ms,
        replay_nonce,
        payload: PayloadV1::Inline(payload),
    };
    fields.sign(key).expect("envelope sign")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn frame_v1_round_trip_and_trailing_byte_rejection(
        minor in any::<u16>(),
        kind_idx in 0u16..7u16,
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        extra_byte in any::<u8>(),
    ) {
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor,
            kind: kind_idx,
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(0x0020, vec![1, 2, 3])],
            payload,
        };
        let encoded = frame.encode().expect("encode valid frame");
        let decoded = FrameV1::decode(&encoded).expect("decode valid frame");
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(
            FrameKind::from_wire(kind_idx).map(FrameKind::wire),
            Some(kind_idx)
        );
        prop_assert_eq!(decoded.endpoint_kind().expect("known kind").wire(), kind_idx);

        // Trailing bytes must be refused (exact canonical consumption).
        let mut trailing = encoded.clone();
        trailing.push(extra_byte);
        prop_assert!(FrameV1::decode(&trailing).is_err());

        // Truncated bytes must be refused.
        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(FrameV1::decode(truncated).is_err());
        }
    }

    #[test]
    fn unknown_frame_kind_wire_values_are_none(kind in 7u16..=u16::MAX) {
        prop_assert_eq!(FrameKind::from_wire(kind), None);
    }

    #[test]
    fn theorem1_cross_carrier_parity_and_duplicate_idempotence(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        scope in canonical_scope_strategy(),
        nonce in 1u64..10_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let key = signing_key(seed);
        let issuer = key.verifying_key().to_bytes();
        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address: b"https://relay.example/inbox".to_vec(),
            min_security_tier: 2,
            correlation: Some(vec![0xAA, 0xBB]),
        };
        let env = build_signed_envelope(
            &key,
            envelope_id,
            AudienceV1::World(world_id),
            Some(&route),
            scope,
            1_000,
            10_000,
            nonce,
            None,
            payload,
        );
        let frame_bytes = env
            .to_frame(base_frame(issuer, Some(world_id), 1, nonce), Some(&route))
            .expect("to_frame");

        // Every registered carrier must unwrap to identical canonical verdict.
        for carrier_name in ALL_CARRIERS {
            let class = carrier::class_of(carrier_name).expect("registered carrier class");
            let tier = carrier::security_tier_of(carrier_name).expect("registered carrier tier");
            let unit = carrier::wrap(class, &frame_bytes).expect("carrier wrap");
            let unwrapped = carrier::unwrap(class, &unit).expect("carrier unwrap");
            prop_assert_eq!(&unwrapped, &frame_bytes);

            let mut ingress = CanonicalIngress::new(16);
            let first = ingress
                .receive(carrier_name, tier, &unit, 5_000, |_| false)
                .expect("fresh receive at carrier tier");
            prop_assert_eq!(first, IngressOutcome::Admitted(vec![Admitted::Fresh]));

            let second = ingress
                .receive(carrier_name, tier, &unit, 5_001, |_| false)
                .expect("duplicate receive");
            prop_assert_eq!(second, IngressOutcome::Admitted(vec![Admitted::Duplicate]));
        }
    }

    #[test]
    fn theorem2_reply_route_anti_reflection_detects_strip_add_or_mutation(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        addr in prop::collection::vec(any::<u8>(), 1..48),
        alt_addr in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        prop_assume!(addr != alt_addr);
        let key = signing_key(seed);
        let issuer = key.verifying_key().to_bytes();
        let route = ReplyRouteV1 {
            adapter: "quic".to_owned(),
            address: addr,
            min_security_tier: 3,
            correlation: None,
        };
        let alt_route = ReplyRouteV1 {
            adapter: "quic".to_owned(),
            address: alt_addr,
            min_security_tier: 3,
            correlation: None,
        };
        let env = build_signed_envelope(
            &key,
            envelope_id,
            AudienceV1::World(world_id),
            Some(&route),
            vec!["world:write".to_owned()],
            0,
            0,
            1,
            None,
            b"hello".to_vec(),
        );
        let frame_bytes = env
            .to_frame(base_frame(issuer, None, 1, 1), Some(&route))
            .expect("to_frame");
        let (opened_env, opened_route) = open_frame(&frame_bytes).expect("open valid frame");
        prop_assert_eq!(&opened_env, &env);
        prop_assert_eq!(opened_route, Some(route));

        // Stripping TLV 0x0010 fails closed with EnvelopeError::ReplyRoute.
        let mut stripped = FrameV1::decode(&frame_bytes).expect("decode frame");
        stripped.extensions.clear();
        let err = bind_reply_route(&env, &stripped).expect_err("stripped route refused");
        prop_assert!(matches!(err, EnvelopeError::ReplyRoute(_)));

        // Swapping TLV 0x0010 to a different route fails closed with EnvelopeError::ReplyRoute.
        let mut mutated = FrameV1::decode(&frame_bytes).expect("decode frame");
        mutated.extensions = vec![(EXT_REPLY_ROUTE, alt_route.encode().expect("encode alt"))];
        let err = bind_reply_route(&env, &mutated).expect_err("mutated route refused");
        prop_assert!(matches!(err, EnvelopeError::ReplyRoute(_)));

        // Adding a route when envelope committed to None fails closed.
        let env_no_route = build_signed_envelope(
            &key,
            envelope_id,
            AudienceV1::World(world_id),
            None,
            vec!["world:write".to_owned()],
            0,
            0,
            2,
            None,
            b"hello".to_vec(),
        );
        let err = bind_reply_route(&env_no_route, &mutated).expect_err("injected route refused");
        prop_assert!(matches!(err, EnvelopeError::ReplyRoute(_)));
    }

    #[test]
    fn carrier_security_tier_floor_fails_closed_on_downgrade_or_unknown(
        floor in 0u8..=4u8,
        unknown_name in "[a-z]{9,14}",
    ) {
        for carrier_name in ALL_CARRIERS {
            let tier = carrier::security_tier_of(carrier_name).expect("tier");
            let res = check_carrier_floor(carrier_name, floor, false);
            if tier >= floor {
                prop_assert!(res.is_ok());
            } else {
                prop_assert!(matches!(
                    res,
                    Err(EnvelopeError::CarrierDowngrade {
                        tier: actual,
                        required,
                        ..
                    }) if actual == tier && required == floor
                ), "expected CarrierDowngrade");
            }
        }

        // Unknown carrier is always rejected fail-closed.
        if carrier::security_tier_of(&unknown_name).is_none() {
            prop_assert!(matches!(
                check_carrier_floor(&unknown_name, 0, false),
                Err(EnvelopeError::UnknownCarrier(_))
            ));
            let route = ReplyRouteV1 {
                adapter: unknown_name,
                address: vec![1],
                min_security_tier: 0,
                correlation: None,
            };
            prop_assert!(matches!(
                check_reply_route_floor(&route),
                Err(EnvelopeError::UnknownCarrier(_))
            ));
        }
    }

    #[test]
    fn theorem2_capability_chain_enforces_monotonic_attenuation(
        root_seed in any::<[u8; 32]>(),
        del_seed in any::<[u8; 32]>(),
        root_expiry in 1_000u64..100_000u64,
        narrow_delta in 0u64..1_000u64,
        widen_delta in 1u64..1_000u64,
    ) {
        let root_key = signing_key(root_seed);
        let del_key = signing_key(del_seed);
        let root_pub = root_key.verifying_key().to_bytes();
        let del_pub = del_key.verifying_key().to_bytes();

        // Valid narrowing delegation: subset scope + earlier/equal expiry.
        let mut valid_chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: vec!["a:read".to_owned(), "b:write".to_owned()],
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        let child_expiry = root_expiry.saturating_sub(narrow_delta).max(1);
        valid_chain
            .delegate(&root_key, del_pub, vec!["a:read".to_owned()], child_expiry)
            .expect("delegate valid");
        prop_assert!(valid_chain.verify().is_ok());
        prop_assert_eq!(valid_chain.holder(), del_pub);
        prop_assert_eq!(valid_chain.effective_scope(), &["a:read".to_owned()]);

        // Widening scope must be rejected.
        let mut wide_scope = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: vec!["a:read".to_owned()],
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        wide_scope
            .delegate(
                &root_key,
                del_pub,
                vec!["a:read".to_owned(), "z:admin".to_owned()],
                child_expiry,
            )
            .expect("delegate builds link");
        prop_assert!(matches!(wide_scope.verify(), Err(EnvelopeError::Chain(_))));

        // Extending expiry past root_expiry must be rejected.
        let mut extended_expiry = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: vec!["a:read".to_owned()],
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        extended_expiry
            .delegate(
                &root_key,
                del_pub,
                vec!["a:read".to_owned()],
                root_expiry.saturating_add(widen_delta),
            )
            .expect("delegate builds link");
        prop_assert!(matches!(
            extended_expiry.verify(),
            Err(EnvelopeError::Chain(_))
        ));
    }

    #[test]
    fn theorems3_and_4_receipt_validity_revocation_conflict_and_journal_buffering(
        seed in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
        not_before in 100u64..10_000u64,
        span in 10u64..10_000u64,
        p0 in prop::collection::vec(any::<u8>(), 1..32),
        p1 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(p0 != p1);
        let key = signing_key(seed);
        let issuer = key.verifying_key().to_bytes();
        let expires = not_before.saturating_add(span);
        let now_valid = not_before.saturating_add(span / 2);

        let env = build_signed_envelope(
            &key,
            [1u8; 16],
            AudienceV1::World(world_id),
            None,
            vec!["sync:write".to_owned()],
            not_before,
            expires,
            10,
            None,
            p0.clone(),
        );
        let mut admission = Admission::new();

        // Before not_before -> NotYetValid
        prop_assert_eq!(
            admission.admit(&env, not_before - 1, |_| false),
            Err(AdmissionError::NotYetValid(not_before))
        );
        // After expires -> Expired
        prop_assert_eq!(
            admission.admit(&env, expires + 1, |_| false),
            Err(AdmissionError::Expired(expires))
        );
        // Revoked root capability -> Revoked
        let root_cap = env.fields.capability_proof.root_cap_id().expect("root cap id");
        prop_assert_eq!(
            admission.admit(&env, now_valid, |cap| *cap == root_cap),
            Err(AdmissionError::Revoked(root_cap))
        );
        // Valid receipt -> Fresh, then Duplicate, then Conflict on different payload with same ID.
        prop_assert_eq!(
            admission.admit(&env, now_valid, |_| false),
            Ok(Admitted::Fresh)
        );
        prop_assert_eq!(
            admission.admit(&env, now_valid, |_| false),
            Ok(Admitted::Duplicate)
        );
        let conflicting = build_signed_envelope(
            &key,
            [1u8; 16],
            AudienceV1::World(world_id),
            None,
            vec!["sync:write".to_owned()],
            not_before,
            expires,
            11,
            None,
            p1.clone(),
        );
        prop_assert_eq!(
            admission.admit(&conflicting, now_valid, |_| false),
            Err(AdmissionError::Conflict)
        );
        // Stale replay nonce with new ID -> StaleNonce
        let stale = build_signed_envelope(
            &key,
            [2u8; 16],
            AudienceV1::World(world_id),
            None,
            vec!["sync:write".to_owned()],
            not_before,
            expires,
            10,
            None,
            p1.clone(),
        );
        prop_assert_eq!(
            admission.admit(&stale, now_valid, |_| false),
            Err(AdmissionError::StaleNonce { nonce: 10, last: 10 })
        );

        // Journal out-of-order delivery via CanonicalIngress buffers seq=1 then releases [0, 1].
        // Production JournalBuffer::push only accepts envelopes whose
        // body_kind is JournalAppend (canonical_envelope.rs:962 filter);
        // a WorldAction envelope with a journal link is MissingJournalLink.
        let j0 = build_signed_envelope_kind(
            &key,
            [10u8; 16],
            AudienceV1::World(world_id),
            None,
            vec!["journal:append".to_owned()],
            not_before,
            expires,
            0,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: [0u8; 32],
                seq: 0,
            }),
            BodyKindV1::JournalAppend,
            p0,
        );
        let j0_hash = j0.content_hash().expect("j0 hash");
        let j1 = build_signed_envelope_kind(
            &key,
            [11u8; 16],
            AudienceV1::World(world_id),
            None,
            vec!["journal:append".to_owned()],
            not_before,
            expires,
            0,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: j0_hash,
                seq: 1,
            }),
            BodyKindV1::JournalAppend,
            p1,
        );
        let f0 = j0.to_frame(base_frame(issuer, None, 7, 0), None).expect("f0");
        let f1 = j1.to_frame(base_frame(issuer, None, 7, 1), None).expect("f1");
        let u0 = carrier::wrap(carrier::CarrierClass::Message, &f0).expect("u0");
        let u1 = carrier::wrap(carrier::CarrierClass::Message, &f1).expect("u1");

        let mut ingress = CanonicalIngress::new(8);
        prop_assert_eq!(
            ingress.receive("wss", 2, &u1, now_valid, |_| false),
            Ok(IngressOutcome::Buffered { waiting: 1 })
        );
        prop_assert_eq!(
            ingress.receive("wss", 2, &u0, now_valid, |_| false),
            Ok(IngressOutcome::Admitted(vec![Admitted::Fresh, Admitted::Fresh]))
        );

        // Oversized carrier unit is rejected cleanly.
        let oversized = vec![0u8; MAX_FRAME_BYTES + 1];
        prop_assert!(matches!(
            ingress.receive("wss", 2, &oversized, now_valid, |_| false),
            Err(IngressError::Frame(FrameError::Oversized(_)))
        ));
    }
}
