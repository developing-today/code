#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering `federation::record_store`,
//! `federation::slices::b20_request_identity`, and `canonical_envelope`
//! (Run 20261224-082617).

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1,
    PayloadV1, ReplyRouteV1,
};
use id_sync::federation::record_store::{VersionRecord, decode_envelope, encode_envelope};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b32_ingest_gate::{IngressPath, sign_envelope};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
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

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}".prop_map(String::from)
}

proptest! {
    #[test]
    fn record_store_envelope_and_version_record_roundtrip(
        seed in any::<[u8; 32]>(),
        signer in arb_label(),
        scope in arb_label(),
        source in arb_label(),
        payload in prop::collection::vec(any::<u8>(), 0..128),
        event_id in any::<[u8; 32]>(),
        issued_at in 0u64..1_000_000,
        admitted_at in 0u64..1_000_000,
        path in arb_ingress_path(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);

        let env_bytes = encode_envelope(&env);
        prop_assert_eq!(decode_envelope(&env_bytes).unwrap(), env.clone());

        // Trailing byte is rejected.
        let mut bad_env = env_bytes;
        bad_env.push(0xAA);
        prop_assert!(decode_envelope(&bad_env).is_err());

        let rec = VersionRecord {
            envelope: env,
            path,
            source,
            admitted_at,
        };
        let rec_bytes = rec.encode();
        prop_assert_eq!(VersionRecord::decode(&rec_bytes).unwrap(), rec);

        // Truncated bytes are rejected.
        if !rec_bytes.is_empty() {
            prop_assert!(VersionRecord::decode(&rec_bytes[..rec_bytes.len() - 1]).is_err());
        }
    }

    #[test]
    fn b20_request_identity_and_dedup_ledger_invariants(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..32),
        issued_at in 1_000u64..100_000,
        ttl in 10u64..500,
        max_hops in 1u32..8,
        outcome_id in any::<[u8; 32]>(),
    ) {
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: max_hops,
        };
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, RequestId::derive(&origin, &nonce, &binding));

        // Altering max_hops without re-deriving invalidates binding_is_valid.
        let mut altered = identity.clone();
        altered.binding.initial_max_hops = altered.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!altered.binding_is_valid());

        let mut ledger = DedupLedger::new(2, 60);
        prop_assert!(ledger.is_empty());

        // First observation is New; repeat while in-flight is DuplicateInFlight.
        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(
            ledger.observe(&identity, issued_at),
            Classification::DuplicateInFlight
        );

        // Altered binding under same ID is BindingConflict.
        prop_assert_eq!(
            ledger.observe(&altered, issued_at),
            Classification::BindingConflict
        );

        // Completing caches the outcome; subsequent observation is DuplicateCompleted.
        prop_assert!(ledger.complete(&identity.id, outcome_id, issued_at + 1).is_ok());
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_id));
        prop_assert_eq!(
            ledger.observe(&identity, issued_at + 2),
            Classification::DuplicateCompleted
        );

        // At or past expires_at, observation is Expired.
        prop_assert_eq!(
            ledger.observe(&identity, issued_at + ttl),
            Classification::Expired
        );

        // Pruning after expiry + cleanup_grace_secs removes the entry.
        let pruned = ledger.prune(issued_at + ttl + 61);
        prop_assert_eq!(pruned, 1);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn canonical_envelope_and_reply_route_sign_encode_decode_verify(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        adapter in arb_label(),
        addr in prop::collection::vec(any::<u8>(), 0..32),
        body_kind in arb_body_kind(),
        payload in prop::collection::vec(any::<u8>(), 0..128),
        nonce in 1u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let issuer = key.verifying_key().to_bytes();

        let route = ReplyRouteV1 {
            adapter,
            address: addr,
            min_security_tier: 1,
            correlation: Some(vec![1, 2, 3]),
        };
        let route_bytes = route.encode().unwrap();
        prop_assert_eq!(ReplyRouteV1::decode(&route_bytes).unwrap(), route.clone());
        let route_hash = route.hash().unwrap();

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: Some(route_hash),
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["world.write".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce: nonce,
            payload: PayloadV1::Inline(payload),
        };

        let signed = fields.sign(&key).unwrap();
        prop_assert!(signed.verify().is_ok());

        let wire = signed.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&wire).unwrap();
        prop_assert_eq!(decoded, signed.clone());
        prop_assert!(decoded.verify().is_ok());
        prop_assert_eq!(decoded.content_hash().unwrap(), signed.content_hash().unwrap());

        // Flipping a signature byte fails verification.
        let mut tampered = decoded;
        tampered.signature.0[0] ^= 0xFF;
        prop_assert!(tampered.verify().is_err());

        // Trailing byte fails canonical decode.
        let mut trailing = wire;
        trailing.push(0x01);
        prop_assert!(CanonicalEnvelopeV1::decode(&trailing).is_err());
    }
}
