#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::stream_subscribe` covering
//! `StreamCursor` genesis discipline and canonical CBOR round-trips,
//! `SubscriberContext` bounds validation, and `StreamSubscription`
//! authorization, heartbeat, cancellation, and resolution invariants.

use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::MAX_LABEL_BYTES;
use id_core::stream_record::{
    ChunkRecordId, NamespaceId, StreamDescriptor, StreamLifecycle, StreamState,
};
use id_store::stream_subscribe::{
    ResolutionView, StreamCursor, StreamSubscription, SubscribeError, SubscriberContext,
    TerminalOutcome,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn stream_cursor_genesis_discipline_and_canonical_cbor_roundtrip(
        seq in 1u64..u64::MAX,
        digest in prop::array::uniform32(any::<u8>()),
    ) {
        let rid = ChunkRecordId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest));

        // Genesis cursor (0, None) round-trips cleanly.
        let genesis = StreamCursor::genesis();
        prop_assert!(genesis.is_genesis());
        prop_assert_eq!(genesis.sequence(), 0);
        prop_assert_eq!(genesis.record_id(), None);
        let g_bytes = genesis.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&g_bytes).unwrap(), genesis);

        // Non-zero cursor with record_id round-trips cleanly.
        let cursor = StreamCursor::new(seq, Some(rid)).unwrap();
        prop_assert!(!cursor.is_genesis());
        prop_assert_eq!(cursor.sequence(), seq);
        prop_assert_eq!(cursor.record_id(), Some(rid));
        let c_bytes = cursor.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&c_bytes).unwrap(), cursor);

        // Genesis with Some(rid) or non-zero with None must fail with Malformed.
        prop_assert!(matches!(StreamCursor::new(0, Some(rid)), Err(SubscribeError::Malformed(_))));
        prop_assert!(matches!(StreamCursor::new(seq, None), Err(SubscribeError::Malformed(_))));
    }

    #[test]
    fn subscriber_context_enforces_tenant_scope_length_bounds(
        valid_scope in prop::collection::vec(any::<u8>(), 1..=MAX_LABEL_BYTES),
        extra in 1usize..64,
        ns_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let ns = NamespaceId::new(ns_bytes);
        let ctx = SubscriberContext::new(valid_scope.clone(), ns).unwrap();
        prop_assert_eq!(ctx.tenant_scope(), valid_scope.as_slice());
        prop_assert_eq!(ctx.namespace_id(), ns);

        prop_assert!(matches!(SubscriberContext::new(Vec::new(), ns), Err(SubscribeError::Malformed(_))));
        let too_long = vec![b'a'; MAX_LABEL_BYTES + extra];
        prop_assert!(matches!(SubscriberContext::new(too_long, ns), Err(SubscribeError::Malformed(_))));
    }

    #[test]
    fn subscription_enforces_authorization_scope_heartbeat_and_cancellation(
        ns_bytes in prop::array::uniform32(any::<u8>()),
        other_ns_bytes in prop::array::uniform32(any::<u8>()),
        key_bytes in prop::array::uniform32(any::<u8>()),
        tenant in prop::collection::vec(b'a'..=b'z', 1..24),
        max_items in 1usize..16,
    ) {
        prop_assume!(ns_bytes != other_ns_bytes);
        let ns = NamespaceId::new(ns_bytes);
        let other_ns = NamespaceId::new(other_ns_bytes);

        let desc = StreamDescriptor::open(ns, "application/octet-stream", key_bytes, 1_700_000_000).unwrap();
        let lifecycle = StreamLifecycle::new(desc, tenant.clone(), None).unwrap();

        let ctx = SubscriberContext::new(tenant.clone(), ns).unwrap();
        let wrong_ctx = SubscriberContext::new(tenant, other_ns).unwrap();

        // Unauthorized subscribe must fail with Unauthorized.
        prop_assert_eq!(
            StreamSubscription::subscribe(&lifecycle, &[], 0, ctx.clone(), false).unwrap_err(),
            SubscribeError::Unauthorized
        );

        // Wrong namespace must fail with ScopeMismatch.
        prop_assert_eq!(
            StreamSubscription::subscribe(&lifecycle, &[], 0, wrong_ctx, true).unwrap_err(),
            SubscribeError::ScopeMismatch
        );

        let mut sub = StreamSubscription::subscribe(&lifecycle, &[], 0, ctx, true).unwrap();
        prop_assert!(sub.is_caught_up());
        prop_assert_eq!(sub.lag(), 0);
        prop_assert_eq!(sub.state(), StreamState::Open);

        // max_items == 0 must fail with InvalidMaxItems.
        prop_assert_eq!(sub.poll(0, true).unwrap_err(), SubscribeError::InvalidMaxItems);
        // Revoked authorization on poll or resolve_target must fail with Unauthorized.
        prop_assert_eq!(sub.poll(max_items, false).unwrap_err(), SubscribeError::Unauthorized);
        prop_assert_eq!(sub.resolve_target(false).unwrap_err(), SubscribeError::Unauthorized);

        // Live empty stream poll yields a Heartbeat and Live resolution view.
        let page = sub.poll(max_items, true).unwrap();
        prop_assert!(page.has_heartbeat());
        prop_assert!(!page.is_terminal());
        prop_assert_eq!(page.chunk_count(), 0);
        prop_assert!(matches!(sub.resolve_target(true).unwrap(), ResolutionView::Live { state: StreamState::Open, .. }), "expected Live Open");

        // Cancellation yields one Cancelled terminal page, then AlreadyTerminal.
        sub.cancel();
        prop_assert!(sub.is_cancelled());
        let term = sub.poll(max_items, true).unwrap();
        prop_assert_eq!(term.terminal(), Some(TerminalOutcome::Cancelled));
        prop_assert!(sub.is_terminal_delivered());
        prop_assert_eq!(sub.poll(max_items, true).unwrap_err(), SubscribeError::AlreadyTerminal);
    }
}
