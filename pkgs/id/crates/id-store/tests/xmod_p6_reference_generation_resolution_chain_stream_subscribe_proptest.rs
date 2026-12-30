//! Cross-module Phase 6 property-based tests spanning `reference_generation`,
//! `resolution_chain`, and `stream_subscribe` (#4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use proptest::prelude::*;

use id_core::id_shape::{ContentId as ShapeContentId, HashProfile};
use id_core::stream_record::{ChunkRecordId, NamespaceId};
use id_store::name_candidates::NameCandidateError;
use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase,
};
use id_store::resolution_chain::QuorumPolicy;
use id_store::stream_subscribe::{
    SUBSCRIBE_FORMAT_VERSION, StreamCursor, SubscribeError, SubscriberContext,
};

proptest! {
    #[test]
    fn reference_generation_register_tombstone_resurrection_never_reuses_keys(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        fence_tick in 0u64..1_000_000u64,
    ) {
        let canonical = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        prop_assert!(!auth.deletion_enabled());
        auth.attest_fence_proven();
        prop_assert!(!auth.deletion_enabled());
        auth.attest_non_reuse_proven();
        prop_assert!(auth.deletion_enabled());

        let key_g1 = auth.register(canonical).unwrap();
        // Registration issues generation 0; resurrection allocates the next.
        prop_assert_eq!(key_g1.generation, 0);
        prop_assert!(key_g1.render().starts_with("gen/"));
        prop_assert!(key_g1.render().ends_with("/0"));
        prop_assert_eq!(auth.canonical(&content_id), Some(canonical));
        prop_assert_eq!(auth.current_generation(&canonical), Ok(0));
        prop_assert_eq!(auth.phase(&canonical, key_g1.generation), Ok(Some(GenerationPhase::Live)));
        prop_assert!(auth.is_retrievable(&canonical));

        // Fencing tombstones generation 1 and stops retrievability.
        let fence = auth.fence_tombstone(&canonical, fence_tick).unwrap();
        prop_assert_eq!(fence.generation, 0);
        prop_assert_eq!(fence.key, key_g1);
        prop_assert_eq!(auth.phase(&canonical, key_g1.generation), Ok(Some(GenerationPhase::Tombstoned)));
        prop_assert!(!auth.is_retrievable(&canonical));

        // Resurrection allocates generation 2 without reusing key_g1.
        let key_g2 = auth.begin_resurrection(&canonical).unwrap();
        prop_assert_eq!(key_g2.generation, 1);
        prop_assert_ne!(key_g2, key_g1);
        prop_assert_eq!(auth.phase(&canonical, key_g2.generation), Ok(Some(GenerationPhase::Allocated)));
        auth.commit_resurrection(&canonical).unwrap();
        prop_assert_eq!(auth.phase(&canonical, key_g2.generation), Ok(Some(GenerationPhase::Live)));
        prop_assert!(auth.is_retrievable(&canonical));

        // Re-registering an already-registered canonical ID fails cleanly.
        prop_assert!(matches!(
            auth.register(canonical),
            Err(GenerationError::AlreadyRegistered(_))
        ));
    }

    #[test]
    fn quorum_policy_enforces_positive_required_count(
        required in 1usize..=64usize,
    ) {
        prop_assert!(matches!(
            QuorumPolicy::new(0),
            Err(NameCandidateError::Invalid(_))
        ));
        let policy = QuorumPolicy::new(required).unwrap();
        prop_assert_eq!(policy.required(), required);
    }

    #[test]
    fn stream_cursor_genesis_discipline_and_canonical_roundtrip(
        seq in 1u64..10_000_000u64,
        chunk_digest in any::<[u8; 32]>(),
        ns_digest in any::<[u8; 32]>(),
        tenant_scope in proptest::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assert_eq!(SUBSCRIBE_FORMAT_VERSION, 1);

        let genesis = StreamCursor::genesis();
        prop_assert_eq!(genesis.sequence(), 0);
        prop_assert!(genesis.record_id().is_none());
        let genesis_bytes = genesis.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&genesis_bytes).unwrap(), genesis);

        let chunk_id = ChunkRecordId::from_content_id(ShapeContentId::new(
            HashProfile::RawBlake3_256,
            chunk_digest,
        ));

        // Genesis discipline violations must be rejected.
        prop_assert!(matches!(
            StreamCursor::new(0, Some(chunk_id)),
            Err(SubscribeError::Malformed(_))
        ));
        prop_assert!(matches!(
            StreamCursor::new(seq, None),
            Err(SubscribeError::Malformed(_))
        ));

        // Valid post-genesis cursor round-trips through canonical CBOR.
        let cursor = StreamCursor::new(seq, Some(chunk_id)).unwrap();
        prop_assert_eq!(cursor.sequence(), seq);
        prop_assert_eq!(cursor.record_id(), Some(chunk_id));
        let encoded = cursor.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&encoded).unwrap(), cursor);

        // SubscriberContext rejects empty tenant scope and preserves valid scope.
        let ns_id = NamespaceId::new(ns_digest);
        prop_assert!(SubscriberContext::new(Vec::new(), ns_id).is_err());
        let ctx = SubscriberContext::new(tenant_scope.clone(), ns_id).unwrap();
        prop_assert_eq!(ctx.tenant_scope(), tenant_scope.as_slice());
        prop_assert_eq!(ctx.namespace_id(), ns_id);
    }
}
