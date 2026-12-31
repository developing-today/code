//! Property-based tests spanning `canonical_envelope`, `chained_message`,
//! `envelope`, and `envelope_outbox` (`id-sync`, Wave 2).
//!
//! ABI drift-audit scope (Run 220, 2026-12-31T09:06:29Z):
//! Pure Rust property-based test suite spanning `canonical_envelope`, `chained_message`,
//! `envelope`, and `envelope_outbox`; defines no `extern "C"` FFI exports, host shims,
//! or Roc platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1,
    PayloadV1, ReplyRouteV1,
};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayRefusal, RelayedMessage, relay_refusal,
};
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, Outbox, Outcome, Payload};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn canonical_envelope_reply_route_and_sign_roundtrip(
        seed in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        nonce in 1_u64..100_000,
        body in prop::collection::vec(any::<u8>(), 0..128),
        addr in prop::collection::vec(any::<u8>(), 1..32),
        tier in 0_u8..4,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let issuer = key.verifying_key().to_bytes();

        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address: addr,
            min_security_tier: tier,
            correlation: Some(vec![0x42, 0x99]),
        };
        let encoded_route = route.encode().map_err(failed("reply route encodes"))?;
        let decoded_route = ReplyRouteV1::decode(&encoded_route).map_err(failed("reply route decodes"))?;
        prop_assert_eq!(&decoded_route, &route);
        let route_hash = route.hash().map_err(failed("reply route hashes"))?;
        prop_assert_eq!(decoded_route.hash().map_err(failed("decoded hashes"))?, route_hash);

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: Some(route_hash),
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["world.write".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce: nonce,
            payload: PayloadV1::Inline(body),
        };

        let signed = fields.sign(&key).map_err(failed("canonical envelope signs"))?;
        let wire = signed.encode().map_err(failed("canonical envelope encodes"))?;
        let decoded = CanonicalEnvelopeV1::decode(&wire).map_err(failed("canonical envelope decodes"))?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        let mut tampered = decoded;
        tampered.fields.replay_nonce = tampered.fields.replay_nonce.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn chained_envelope_hop_invariance_and_dedupe(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        seq in 0_u64..10_000,
        at in 1_u64..1_000_000,
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let relay_id = hex_key(&relay_key);

        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp-alpha",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .map_err(failed("chained envelope signs"))?;
        prop_assert!(env.verify().is_ok());
        let id_before = env.message_id().map_err(failed("message id computes"))?;

        let mut relayed = RelayedMessage::new(env.clone());
        prop_assert_eq!(relayed.message_id().map_err(failed("relayed id"))?, id_before.clone());
        prop_assert_eq!(relay_refusal(&relayed.hops, &relay_id, 4), None);

        relayed
            .append_hop(&relay_key, at.saturating_add(10))
            .map_err(failed("hop appends"))?;
        prop_assert_eq!(relayed.message_id().map_err(failed("id invariant across hops"))?, id_before);
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay_id, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "other-relay", 1),
            Some(RelayRefusal::CapReached)
        );

        let mut dedupe = DedupeSet::with_capacity(8);
        prop_assert!(dedupe.observe(&env).map_err(failed("first observe"))?);
        prop_assert!(!dedupe.observe(&env).map_err(failed("duplicate observe"))?);
        prop_assert_eq!(dedupe.len(), 1);
    }

    #[test]
    fn friend_envelope_and_outbox_delivery_lifecycle(
        sender_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        at in 1_u64..1_000_000,
    ) {
        prop_assume!(sender_seed != other_seed);
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let sender_id = hex_key(&sender_key);
        let other_id = hex_key(&other_key);

        prop_assert!(
            Envelope::signed(
                &sender_key,
                EnvelopeKind::FriendRequest,
                &other_id,
                &sender_id,
                "world-main",
                None,
                at,
            )
            .is_err()
        );

        let env = Envelope::signed(
            &sender_key,
            EnvelopeKind::FriendRequest,
            &sender_id,
            &other_id,
            "world-main",
            None,
            at,
        )
        .map_err(failed("friend envelope signs"))?;
        prop_assert!(env.verify().is_ok());

        let dir = tempfile::tempdir().map_err(failed("tempdir creates"))?;
        let mut outbox = Outbox::open(dir.path().join("outbox.jsonl")).map_err(failed("outbox opens"))?;
        let target = iroh::SecretKey::from_bytes(&other_seed).public().to_string();
        let key = Payload::Envelope(env.clone()).key(&target);
        outbox.enqueue(&target, env.clone()).map_err(failed("first enqueue"))?;
        let dup = outbox.enqueue(&target, env);
        prop_assert!(dup.is_err(), "duplicate enqueue must be refused: {dup:?}");
        prop_assert!(outbox.due(at).contains(&key));

        outbox
            .record(&key, at.saturating_add(5), Outcome::Delivered)
            .map_err(failed("record delivered"))?;
        let entry = outbox.entry(&key).ok_or_else(|| TestCaseError::fail("entry retained"))?;
        prop_assert_eq!(entry.finish, Some(Finish::Delivered));
        prop_assert!(!outbox.due(at.saturating_add(10)).contains(&key));
    }
}
