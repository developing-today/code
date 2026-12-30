//! Pass-4 property-based audit tests for `id_store::stream_subscribe` (Refs #10282, Refs #10274, Refs #10246).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::id_shape::{ContentId, HashProfile};
use id_store::signed_envelope::MAX_LABEL_BYTES;
use id_store::stream_record::{
    ChunkRecordId, NamespaceId, StreamDescriptor, StreamLifecycle, StreamState,
};
use id_store::stream_subscribe::{
    Delivery, ResolutionView, StreamCursor, StreamSubscription, SubscribeError, SubscriberContext,
    TerminalOutcome,
};
use proptest::prelude::*;

fn cid(seed: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `StreamCursor` enforces the genesis discipline (`seq == 0 <=> record_id.is_none()`)
    /// and canonical CBOR roundtrips losslessly.
    #[test]
    fn stream_cursor_genesis_discipline_and_cbor_roundtrip(
        seq in 0u64..10_000u64,
        digest_byte in any::<u8>(),
    ) {
        let rec_id = ChunkRecordId::from_content_id(cid(digest_byte));

        if seq == 0 {
            prop_assert!(StreamCursor::new(0, Some(rec_id)).is_err());
            let c = StreamCursor::new(0, None).unwrap();
            prop_assert_eq!(c, StreamCursor::genesis());
            prop_assert!(c.is_genesis());
            let bytes = c.canonical_bytes().unwrap();
            prop_assert_eq!(StreamCursor::decode(&bytes).unwrap(), c);
        } else {
            prop_assert!(StreamCursor::new(seq, None).is_err());
            let c = StreamCursor::new(seq, Some(rec_id)).unwrap();
            prop_assert!(!c.is_genesis());
            prop_assert_eq!(c.sequence(), seq);
            prop_assert_eq!(c.record_id(), Some(rec_id));
            let bytes = c.canonical_bytes().unwrap();
            prop_assert_eq!(StreamCursor::decode(&bytes).unwrap(), c);
        }
    }

    /// `SubscriberContext` accepts 1..=MAX_LABEL_BYTES tenant scopes and rejects empty or oversized scopes.
    #[test]
    fn subscriber_context_scope_bounds(
        scope in prop::collection::vec(any::<u8>(), 0..(MAX_LABEL_BYTES + 8)),
        ns_byte in any::<u8>(),
    ) {
        let ns = NamespaceId::new([ns_byte; 32]);
        let res = SubscriberContext::new(scope.clone(), ns);
        if scope.is_empty() || scope.len() > MAX_LABEL_BYTES {
            prop_assert!(matches!(res, Err(SubscribeError::Malformed { .. })), "expected the asserted variant");
        } else {
            let ctx = res.unwrap();
            prop_assert_eq!(ctx.tenant_scope(), scope.as_slice());
            prop_assert_eq!(ctx.namespace_id(), ns);
        }
    }

    /// Live empty-stream subscription: authorization re-checks on subscribe/poll/resolve,
    /// `max_items == 0` rejection, heartbeat at head, and observable cancellation terminal page.
    #[test]
    fn subscription_auth_heartbeat_and_cancellation_lifecycle(
        ns_byte in any::<u8>(),
        scope in prop::collection::vec(1u8..127u8, 1..24),
        max_items in 1usize..16usize,
        created_at in 1_000_000u64..2_000_000_000u64,
    ) {
        let ns = NamespaceId::new([ns_byte; 32]);
        let desc = StreamDescriptor::open(ns, "application/octet-stream", [ns_byte; 32], created_at)
            .unwrap();
        let lifecycle = StreamLifecycle::new(desc, scope.clone(), None).unwrap();
        let ctx = SubscriberContext::new(scope.clone(), ns).unwrap();

        // Unauthorized subscribe fails closed.
        prop_assert!(matches!(
            StreamSubscription::subscribe(&lifecycle, &[], 0, ctx.clone(), false),
            Err(SubscribeError::Unauthorized)
        ), "expected the asserted variant");

        // Wrong namespace fails with ScopeMismatch.
        let wrong_ns = NamespaceId::new([ns_byte.wrapping_add(1); 32]);
        let wrong_ctx = SubscriberContext::new(scope, wrong_ns).unwrap();
        prop_assert!(matches!(
            StreamSubscription::subscribe(&lifecycle, &[], 0, wrong_ctx, true),
            Err(SubscribeError::ScopeMismatch { .. })
        ), "expected the asserted variant");

        let mut sub = StreamSubscription::subscribe(&lifecycle, &[], 0, ctx, true).unwrap();
        prop_assert_eq!(sub.head(), 0);
        prop_assert_eq!(sub.lag(), 0);
        prop_assert!(sub.is_caught_up());

        // Unauthorized poll and max_items == 0 both fail closed without advancing terminal state.
        prop_assert!(matches!(sub.poll(max_items, false), Err(SubscribeError::Unauthorized)), "expected the asserted variant");
        prop_assert!(matches!(sub.poll(0, true), Err(SubscribeError::InvalidMaxItems)), "expected the asserted variant");

        // Resolve target re-checks authorization and reports Live at genesis.
        prop_assert!(matches!(sub.resolve_target(false), Err(SubscribeError::Unauthorized)), "expected the asserted variant");
        let view = sub.resolve_target(true).unwrap();
        prop_assert_eq!(
            view,
            ResolutionView::Live {
                state: StreamState::Open,
                head: StreamCursor::genesis(),
            }
        );

        // Poll at live head returns a single Heartbeat page.
        let page = sub.poll(max_items, true).unwrap();
        prop_assert_eq!(page.chunk_count(), 0);
        prop_assert!(page.has_heartbeat());
        prop_assert!(!page.truncated());
        prop_assert!(!page.is_terminal());

        // Cancel emits one terminal Cancelled page, then AlreadyTerminal on subsequent polls.
        sub.cancel();
        prop_assert!(sub.is_cancelled());
        let term = sub.poll(max_items, true).unwrap();
        prop_assert_eq!(term.terminal(), Some(TerminalOutcome::Cancelled));
        prop_assert_eq!(
            term.events(),
            &[Delivery::Terminal {
                outcome: TerminalOutcome::Cancelled
            }]
        );
        prop_assert!(sub.is_terminal_delivered());
        prop_assert!(matches!(
            sub.poll(max_items, true),
            Err(SubscribeError::AlreadyTerminal)
        ), "expected the asserted variant");
    }
}
