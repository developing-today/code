//! Cross-module property-based tests for `envelope`, `dht`, and
//! `canonical_envelope` (Run 20261224-141109, Refs #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION,
    EnvelopeFieldsV1, PayloadV1, ReplyRouteV1, check_carrier_floor, check_reply_route_floor,
};
use id_sync::dht::DhtPolicy;
use id_sync::envelope::{Envelope, EnvelopeKind};

fn hex32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

proptest! {
    #[test]
    fn friend_envelope_sign_verify_and_tamper_rejection(
        sender_bytes in any::<[u8; 32]>(),
        other_bytes in any::<[u8; 32]>(),
        recipient in "[a-f0-9]{16,32}",
        audience in "[a-z0-9-]{3,16}",
        at in 1_u64..10_000_000_u64,
        is_accept in any::<bool>(),
    ) {
        let sender_key = SigningKey::from_bytes(&sender_bytes);
        let other_key = SigningKey::from_bytes(&other_bytes);
        let from_hex = hex32(&sender_key.verifying_key().to_bytes());
        let other_hex = hex32(&other_key.verifying_key().to_bytes());
        prop_assume!(from_hex != other_hex);

        let kind = if is_accept {
            EnvelopeKind::FriendAccept
        } else {
            EnvelopeKind::FriendRequest
        };
        let req = is_accept.then_some("req-1");

        // Signing with a mismatched account ID must fail.
        prop_assert!(
            Envelope::signed(&sender_key, kind, &other_hex, &recipient, &audience, req, at).is_err()
        );

        let env = Envelope::signed(&sender_key, kind, &from_hex, &recipient, &audience, req, at).unwrap();
        prop_assert!(env.verify().is_ok());

        // Mutating timestamp invalidates the signature.
        let mut tampered = env;
        tampered.at = tampered.at.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn dht_policy_world_membership_and_server_toggle(
        worlds in prop::collection::vec("[a-z0-9-]{2,12}", 0..10),
        probe in "[a-z0-9-]{2,12}",
    ) {
        let off = DhtPolicy::from_server(false);
        prop_assert!(off.is_off());
        prop_assert!(!off.is_on());
        prop_assert!(!off.is_server_wide());
        prop_assert_eq!(off.opted_in_count(), 0);

        let on = DhtPolicy::from_server(true);
        prop_assert!(on.is_on());
        prop_assert!(on.is_server_wide());
        prop_assert!(!on.is_off());

        let policy = DhtPolicy::from_worlds(worlds.iter().cloned());
        let expected_present = worlds.iter().any(|w| w == &probe);
        prop_assert_eq!(policy.has_opted_in_world(&probe), expected_present);
        prop_assert_eq!(policy.is_off(), worlds.is_empty());
        prop_assert_eq!(policy.is_on(), !worlds.is_empty());
    }

    #[test]
    fn canonical_envelope_and_reply_route_roundtrip_and_carrier_floor(
        issuer_bytes in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        address in prop::collection::vec(any::<u8>(), 1..32),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        nonce in any::<u64>(),
        now_ms in 1_000_u64..10_000_000_u64,
        ttl_ms in 1_000_u64..1_000_000_u64,
    ) {
        let issuer_key = SigningKey::from_bytes(&issuer_bytes);
        let issuer = issuer_key.verifying_key().to_bytes();

        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address,
            min_security_tier: 2,
            correlation: Some(vec![1, 2, 3]),
        };
        let route_bytes = route.encode().unwrap();
        prop_assert_eq!(ReplyRouteV1::decode(&route_bytes).unwrap(), route.clone());
        prop_assert!(check_reply_route_floor(&route).is_ok());

        // Carrier floor checks: quic (tier 3) satisfies tier 2; email (tier 1) does not.
        prop_assert!(check_carrier_floor("quic", 2, false).is_ok());
        prop_assert!(check_carrier_floor("email", 2, false).is_err());
        prop_assert!(check_carrier_floor("unregistered-carrier", 1, false).is_err());

        let cap = CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world:write".to_owned()],
            root_expires_at_ms: now_ms.saturating_add(ttl_ms),
            links: Vec::new(),
        };
        prop_assert!(cap.verify().is_ok());
        prop_assert_eq!(cap.holder(), issuer);

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: Some(route.hash().unwrap()),
            capability_proof: cap,
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(ttl_ms),
            replay_nonce: nonce,
            payload: PayloadV1::Inline(payload),
        };
        let signed = fields.sign(&issuer_key).unwrap();
        prop_assert!(signed.verify().is_ok());

        let wire = signed.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.content_hash().unwrap(), signed.content_hash().unwrap());
    }
}
