//! Cross-module property-based tests for `canonical_envelope`, `chained_message`, and `artifact`.
//!
//! Producer batch `20261223-210344` (Rank #2, seed `784ed9cc20e9`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{ArtifactLog, Document, Kind, Stored};
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1,
    PayloadV1, ReplyRouteV1,
};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayRefusal, RelayedMessage, relay_refusal,
};
use proptest::prelude::*;
use tempfile::TempDir;

proptest! {
    #[test]
    fn canonical_envelope_reply_route_and_sign_verify_roundtrip(
        issuer_seed in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        adapter in "[a-z0-9_-]{2,16}",
        address in prop::collection::vec(any::<u8>(), 1..32),
        min_tier in 0u8..4,
        payload in prop::collection::vec(any::<u8>(), 0..128),
        nonce in 1u64..10_000,
    ) {
        let sk = SigningKey::from_bytes(&issuer_seed);
        let issuer = sk.verifying_key().to_bytes();

        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier: min_tier,
            correlation: None,
        };
        let route_bytes = route.encode().expect("reply route encodes");
        let route_dec = ReplyRouteV1::decode(&route_bytes).expect("reply route decodes");
        prop_assert_eq!(&route_dec, &route);
        let route_hash = route.hash().expect("reply route hashes");

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: Some(route_hash),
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
            replay_nonce: nonce,
            payload: PayloadV1::Inline(payload),
        };

        let signed = fields.sign(&sk).expect("canonical envelope signs");
        prop_assert!(signed.verify().is_ok());

        let encoded = signed.encode().expect("canonical envelope encodes");
        let decoded = CanonicalEnvelopeV1::decode(&encoded).expect("canonical envelope decodes");
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.content_hash(), signed.content_hash());

        let mut tampered = decoded;
        tampered.fields.replay_nonce = tampered.fields.replay_nonce.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn chained_message_envelope_hops_and_dedupe_set_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{2,16}",
        seq in 1u64..10_000,
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        at in 1_000u64..1_000_000,
    ) {
        prop_assume!(relay1_seed != relay2_seed);
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay1_sk = SigningKey::from_bytes(&relay1_seed);
        let relay2_sk = SigningKey::from_bytes(&relay2_seed);

        let env = ChainedEnvelope::signed(
            &origin_sk,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes },
            at,
        )
        .expect("chained envelope signs");
        prop_assert!(env.verify().is_ok());
        let msg_id = env.message_id().expect("message id computes");

        let mut relayed = RelayedMessage::new(env.clone());
        let h1 = relayed.append_hop(&relay1_sk, at + 10).expect("hop 1 appends");
        let _h2 = relayed.append_hop(&relay2_sk, at + 20).expect("hop 2 appends");
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert_eq!(relayed.message_id().expect("id"), msg_id.clone());

        // Loop detection refuses a relay already in the hop chain.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &h1.relay, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        // Max-hops cap refuses forwarding when hops.len() >= max_hops.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "fresh-relay", 2),
            Some(RelayRefusal::CapReached)
        );

        let mut dedupe = DedupeSet::with_capacity(4);
        prop_assert_eq!(dedupe.observe(&env).expect("first observe"), true);
        prop_assert_eq!(dedupe.observe(&env).expect("second observe"), false);
        prop_assert!(dedupe.contains(&msg_id));
    }

    #[test]
    fn artifact_sign_verify_and_durable_log_roundtrip(
        author_seed in any::<[u8; 32]>(),
        media_type in "[a-z]+/[a-z0-9.+-]+",
        label in "[a-z0-9_-]{1,24}",
    ) {
        let sk = SigningKey::from_bytes(&author_seed);
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("artifacts.jsonl");

        let mut log = ArtifactLog::open(&path).expect("artifact log opens");
        let doc = Kind::Document(Document {
            media_type,
            content: serde_json::json!({ "label": label }),
        });
        let a1 = log.sign(&sk, &doc).expect("artifact 1 signs");
        prop_assert!(a1.verify().is_ok());
        prop_assert_eq!(log.insert(a1.clone()).expect("insert 1"), Stored::New);
        prop_assert_eq!(log.insert(a1.clone()).expect("dup insert"), Stored::Duplicate);
        prop_assert_eq!(log.head_seq(&a1.author), 1);

        let page = log.page(&a1.author, 0);
        prop_assert_eq!(page.len(), 1);
        prop_assert_eq!(page[0].hash.clone(), a1.hash);
    }

    #[test]
    fn cross_module_canonical_chained_artifact_hash_bridge(
        author_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        at in 1_000u64..100_000,
    ) {
        let sk = SigningKey::from_bytes(&author_seed);
        let pk = sk.verifying_key().to_bytes();

        let dir = TempDir::new().expect("tempdir");
        let log = ArtifactLog::open(&dir.path().join("artifacts.jsonl")).expect("log opens");
        let art = log
            .sign(
                &sk,
                &Kind::Document(Document {
                    media_type: "application/json".to_owned(),
                    content: serde_json::json!({ "bridge": true }),
                }),
            )
            .expect("artifact signs");
        prop_assert!(art.verify().is_ok());

        let chained = ChainedEnvelope::signed(
            &sk,
            "bridge-group",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Blob {
                hash: art.hash.clone(),
                size: 64,
            },
            at,
        )
        .expect("chained blob envelope signs");
        prop_assert!(chained.verify().is_ok());

        let digest = *blake3::hash(art.hash.as_bytes()).as_bytes();
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer: pk,
            audience: AudienceV1::Node(pk),
            reply_route_hash: None,
            capability_proof: CapabilityChainV1 {
                root_issuer: pk,
                root_scope: vec!["blob.ref".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce: 1,
            payload: PayloadV1::BlobRef {
                blake3: digest,
                len: 64,
            },
        };
        let canon = fields.sign(&sk).expect("canonical envelope signs");
        prop_assert!(canon.verify().is_ok());
    }
}
