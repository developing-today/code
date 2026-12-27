//! Property-based audit tests for `id_sync::canonical_envelope` covering
//! `ReplyRouteV1` canonical encoding/hash determinism, `check_carrier_floor`
//! and `check_reply_route_floor` fail-closed enforcement, `CapabilityChainV1`
//! delegation/holder/attenuation verification, and `CanonicalEnvelopeV1`
//! sign/verify/`to_frame`/`open_frame` round-trips with anti-reflection
//! reply-route binding (Refs #4406, Refs #25105).

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, PayloadV1, ReplyRouteV1, check_carrier_floor, check_reply_route_floor,
    open_frame,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn arb_known_carrier() -> impl Strategy<Value = (&'static str, u8)> {
    prop_oneof![
        Just(("quic", 3u8)),
        Just(("tor", 3u8)),
        Just(("wss", 2u8)),
        Just(("mqtt", 2u8)),
        Just(("rest", 2u8)),
        Just(("https-sse", 2u8)),
        Just(("email", 1u8)),
        Just(("idbundle", 1u8)),
    ]
}

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        arb_known_carrier(),
        prop::collection::vec(any::<u8>(), 0..32),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..24)),
    )
        .prop_map(|((adapter, tier), address, correlation)| ReplyRouteV1 {
            adapter: adapter.to_owned(),
            address,
            min_security_tier: tier,
            correlation,
        })
}

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        prop::array::uniform32(any::<u8>()).prop_map(AudienceV1::World),
        prop::array::uniform32(any::<u8>()).prop_map(AudienceV1::Node),
        "[a-z0-9._-]{1,24}".prop_map(AudienceV1::GraphNamespace),
    ]
}

fn arb_body_kind() -> impl Strategy<Value = BodyKindV1> {
    prop_oneof![
        Just(BodyKindV1::WorldAction),
        Just(BodyKindV1::JournalAppend),
        Just(BodyKindV1::CapDelegate),
        Just(BodyKindV1::CapRevoke),
        Just(BodyKindV1::SyncRange),
        Just(BodyKindV1::ReceiptAck),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn reply_route_round_trip_hash_determinism_and_trailing_rejection(
        route in arb_reply_route(),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let encoded = match route.encode() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        let decoded = match ReplyRouteV1::decode(&encoded) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(&decoded, &route);

        let h1 = match route.hash() {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("hash 1 failed: {err}"))),
        };
        let h2 = match decoded.hash() {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("hash 2 failed: {err}"))),
        };
        prop_assert_eq!(h1, h2);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn carrier_floor_checks_known_tiers_encryption_elevation_and_unknown_fail_closed(
        (name, tier) in arb_known_carrier(),
        min_tier in 0u8..=4,
        encrypted in any::<bool>(),
        unknown_name in "unknown_[a-z0-9]{1,12}",
    ) {
        let effective = if encrypted { tier.max(3) } else { tier };
        let res = check_carrier_floor(name, min_tier, encrypted);
        if effective < min_tier {
            prop_assert_eq!(
                res,
                Err(EnvelopeError::CarrierDowngrade {
                    carrier: name.to_owned(),
                    tier,
                    required: min_tier,
                })
            );
        } else {
            prop_assert_eq!(res, Ok(effective));
        }

        // Unknown carriers always fail closed regardless of floor or encryption.
        prop_assert_eq!(
            check_carrier_floor(&unknown_name, min_tier, encrypted),
            Err(EnvelopeError::UnknownCarrier(unknown_name))
        );
    }

    #[test]
    fn reply_route_floor_rejects_downgrade_and_accepts_sufficient_tier(
        (name, tier) in arb_known_carrier(),
        address in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let ok_route = ReplyRouteV1 {
            adapter: name.to_owned(),
            address: address.clone(),
            min_security_tier: tier,
            correlation: None,
        };
        prop_assert_eq!(check_reply_route_floor(&ok_route), Ok(()));

        let downgraded_route = ReplyRouteV1 {
            adapter: name.to_owned(),
            address,
            min_security_tier: tier.saturating_add(1),
            correlation: None,
        };
        prop_assert_eq!(
            check_reply_route_floor(&downgraded_route),
            Err(EnvelopeError::CarrierDowngrade {
                carrier: name.to_owned(),
                tier,
                required: tier.saturating_add(1),
            })
        );
    }

    #[test]
    fn capability_chain_delegation_attenuates_scope_and_rejects_non_holder(
        root_seed in prop::array::uniform32(any::<u8>()),
        delegate_seed in prop::array::uniform32(any::<u8>()),
        stranger_seed in prop::array::uniform32(any::<u8>()),
        root_exp in 1_000u64..1_000_000,
        delta in 0u64..500,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let delegate_key = SigningKey::from_bytes(&delegate_seed);
        let stranger_key = SigningKey::from_bytes(&stranger_seed);
        let root_pub = root_key.verifying_key().to_bytes();
        let delegate_pub = delegate_key.verifying_key().to_bytes();
        let stranger_pub = stranger_key.verifying_key().to_bytes();
        prop_assume!(root_pub != stranger_pub);

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: vec!["read".to_owned(), "write".to_owned()],
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        prop_assert_eq!(chain.holder(), root_pub);
        prop_assert_eq!(chain.verify(), Ok(()));

        // Non-holder cannot delegate.
        prop_assert!(matches!(
            chain.delegate(&stranger_key, delegate_pub, vec!["read".to_owned()], root_exp),
            Err(EnvelopeError::Chain(_))
        ));

        // Holder delegates narrowed scope with earlier-or-equal expiry.
        let child_exp = root_exp.saturating_sub(delta);
        if let Err(err) = chain.delegate(&root_key, delegate_pub, vec!["read".to_owned()], child_exp) {
            return Err(TestCaseError::fail(format!("delegate failed: {err}")));
        }
        prop_assert_eq!(chain.holder(), delegate_pub);
        prop_assert_eq!(chain.effective_scope(), &["read".to_owned()]);
        prop_assert_eq!(chain.verify(), Ok(()));

        let cap_ids = match chain.cap_ids() {
            Ok(ids) => ids,
            Err(err) => return Err(TestCaseError::fail(format!("cap_ids failed: {err}"))),
        };
        prop_assert_eq!(cap_ids.len(), 2);
    }

    #[test]
    fn canonical_envelope_sign_to_frame_and_open_frame_round_trip_with_route_binding(
        issuer_seed in prop::array::uniform32(any::<u8>()),
        envelope_id in prop::array::uniform16(any::<u8>()),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        route in arb_reply_route(),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..64),
        replay_nonce in any::<u64>(),
    ) {
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let issuer_pub = issuer_key.verifying_key().to_bytes();
        let route_hash = match route.hash() {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("route hash failed: {err}"))),
        };

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer: issuer_pub,
            audience,
            reply_route_hash: Some(route_hash),
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer_pub,
                root_scope: vec!["sync".to_owned()],
                root_expires_at_ms: 10_000_000,
                links: Vec::new(),
            },
            body_kind,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 10_000_000,
            replay_nonce,
            payload: PayloadV1::Inline(payload_bytes),
        };

        let env: CanonicalEnvelopeV1 = match fields.sign(&issuer_key) {
            Ok(e) => e,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        prop_assert_eq!(env.verify(), Ok(()));

        let outer = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: issuer_pub,
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 1_000,
            extensions: Vec::new(),
            payload: Vec::new(),
        };

        // Omitting the committed route on `to_frame` fails closed.
        prop_assert!(matches!(
            env.to_frame(outer.clone(), None),
            Err(EnvelopeError::ReplyRoute(_))
        ));

        let frame_bytes = match env.to_frame(outer, Some(&route)) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("to_frame failed: {err}"))),
        };
        let (opened_env, opened_route) = match open_frame(&frame_bytes) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("open_frame failed: {err}"))),
        };
        prop_assert_eq!(opened_env, env);
        prop_assert_eq!(opened_route, Some(route));
    }
}
