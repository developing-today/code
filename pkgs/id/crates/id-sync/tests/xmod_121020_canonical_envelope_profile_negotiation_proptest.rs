//! Cross-module property-based tests for `canonical_envelope` and `profile_negotiation`
//! (audit batch `20261223-121020`, slice `canonical_envelope_profile_negotiation`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1,
    PayloadV1, ReplyRouteV1,
};
use id_sync::profile_negotiation::{
    NegotiationConfig, QosTier, SyncState, WireProfile, validate_room_id,
};
use proptest::prelude::*;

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
    fn prop_reply_route_encode_decode_hash_and_trailing_rejection(
        adapter in "[a-z0-9-]{1,16}",
        address in prop::collection::vec(any::<u8>(), 0..32),
        min_security_tier in any::<u8>(),
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 0..16)),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let encoded = route.encode()?;
        let decoded = ReplyRouteV1::decode(&encoded)?;
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(decoded.hash()?, route.hash()?);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(ReplyRouteV1::decode(&with_trailing).is_err());
    }

    #[test]
    fn prop_canonical_envelope_sign_encode_decode_verify_roundtrip(
        key_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        body_kind in arb_body_kind(),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..64),
        replay_nonce in 1_u64..u64::MAX,
        not_before_ms in 0_u64..1_000_000_u64,
        ttl_ms in 1_u64..1_000_000_u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let issuer = key.verifying_key().to_bytes();
        let cap = CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world:act".to_owned()],
            root_expires_at_ms: 0,
            links: Vec::new(),
        };
        prop_assert_eq!(cap.holder(), issuer);
        prop_assert!(cap.verify().is_ok());

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: None,
            capability_proof: cap,
            body_kind,
            journal_link: None,
            not_before_ms,
            expires_at_ms: not_before_ms + ttl_ms,
            replay_nonce,
            payload: PayloadV1::Inline(payload_bytes),
        };
        let signed = fields.sign(&key)?;
        prop_assert!(signed.verify().is_ok());

        let encoded = signed.encode()?;
        let decoded = CanonicalEnvelopeV1::decode(&encoded)?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.content_hash()?, signed.content_hash()?);
        prop_assert!(decoded.verify().is_ok());

        // Mutating replay_nonce must invalidate signature verification.
        let mut tampered = decoded;
        tampered.fields.replay_nonce = tampered.fields.replay_nonce.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn prop_profile_qos_sync_state_wire_bijections_and_limits_monotonic(
        byte in any::<u8>(),
        room_ok in "[a-zA-Z0-9_-]{1,24}",
    ) {
        match WireProfile::from_wire(byte) {
            Some(p) => {
                prop_assert_eq!(p.wire(), byte);
                prop_assert!(byte <= 3);
                let cfg = NegotiationConfig::for_profile(p);
                prop_assert!(cfg.validate().is_ok());
            }
            None => prop_assert!(byte > 3),
        }

        match QosTier::from_wire(byte) {
            Some(q) => {
                prop_assert_eq!(q.wire(), byte);
                prop_assert_eq!(q.priority_rank(), byte);
                prop_assert!(byte <= 3);
            }
            None => prop_assert!(byte > 3),
        }

        match SyncState::from_wire(byte) {
            Some(s) => {
                prop_assert_eq!(s.wire(), byte);
                prop_assert!(byte <= 2);
                prop_assert!(matches!(s.badge_suffix(), "" | "~" | "*"));
            }
            None => prop_assert!(byte > 2),
        }

        prop_assert!(NegotiationConfig::server_all_profiles().validate().is_ok());
        prop_assert!(validate_room_id(&room_ok).is_ok());
        prop_assert!(validate_room_id("").is_err());

        // Profile resource limits are strictly monotonic Thin < Standard < Rich < Server.
        let thin = WireProfile::Thin.limits();
        let std_l = WireProfile::Standard.limits();
        let rich = WireProfile::Rich.limits();
        let srv = WireProfile::Server.limits();
        prop_assert!(thin.max_frame_bytes < std_l.max_frame_bytes);
        prop_assert!(std_l.max_frame_bytes < rich.max_frame_bytes);
        prop_assert!(rich.max_frame_bytes < srv.max_frame_bytes);
        prop_assert!(thin.max_rooms < std_l.max_rooms);
        prop_assert!(std_l.max_rooms < rich.max_rooms);
        prop_assert!(rich.max_rooms < srv.max_rooms);
    }
}
