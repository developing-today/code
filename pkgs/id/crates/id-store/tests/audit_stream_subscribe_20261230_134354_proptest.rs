#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::stream_subscribe`
//! (batch `id-store-audit-stream-subscribe-20261230-134354-v1`;
//! Refs #10282, #9123, #10246, #10274, #17999, #9083, #4405).

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::MAX_LABEL_BYTES;
use id_core::stream_record::{
    ChunkRecordId, NamespaceId, StreamDescriptor, StreamLifecycle, StreamState,
};
use id_store::stream_subscribe::{
    Delivery, ResolutionView, SUBSCRIBE_FORMAT_VERSION, StreamCursor, StreamSubscription,
    SubscribeError, SubscriberContext, TerminalOutcome,
};
use proptest::prelude::*;

fn arb_content_id() -> impl Strategy<Value = ContentId> {
    any::<[u8; 32]>().prop_map(|digest| ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn arb_record_id() -> impl Strategy<Value = ChunkRecordId> {
    arb_content_id().prop_map(ChunkRecordId::from_content_id)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn stream_cursor_genesis_discipline_and_canonical_cbor_roundtrip(
        seq in 1u64..=u64::MAX,
        record_id in arb_record_id(),
    ) {
        let genesis = StreamCursor::genesis();
        prop_assert!(genesis.is_genesis());
        prop_assert_eq!(genesis.sequence(), 0);
        prop_assert_eq!(genesis.record_id(), None);
        let genesis_bytes = genesis.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&genesis_bytes).unwrap(), genesis);
        prop_assert_eq!(StreamCursor::from_value(&genesis.to_value()).unwrap(), genesis);

        let cursor = StreamCursor::new(seq, Some(record_id)).unwrap();
        prop_assert!(!cursor.is_genesis());
        prop_assert_eq!(cursor.sequence(), seq);
        prop_assert_eq!(cursor.record_id(), Some(record_id));
        let encoded = cursor.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&encoded).unwrap(), cursor);
        prop_assert_eq!(StreamCursor::from_value(&cursor.to_value()).unwrap(), cursor);

        let err_zero_with_id = StreamCursor::new(0, Some(record_id)).unwrap_err();
        prop_assert_eq!(err_zero_with_id.class(), "malformed");

        let err_nonzero_without_id = StreamCursor::new(seq, None).unwrap_err();
        prop_assert_eq!(err_nonzero_without_id.class(), "malformed");
    }

    #[test]
    fn stream_cursor_from_value_rejects_bad_version_unknown_field_and_wrong_types(
        bad_version in (SUBSCRIBE_FORMAT_VERSION + 1)..=10_000,
        extra_field in "z_unknown_[a-z0-9]{1,10}",
        raw_num in any::<u64>(),
    ) {
        // Non-map value is rejected.
        let err_non_map = StreamCursor::from_value(&Value::UInt(raw_num)).unwrap_err();
        prop_assert_eq!(err_non_map.class(), "malformed");

        // Unknown critical field is rejected.
        let Value::Map(mut with_extra) = StreamCursor::genesis().to_value() else {
            prop_assert!(false, "expected map");
            unreachable!();
        };
        with_extra.push((Value::Text(extra_field), Value::UInt(1)));
        let err_extra = StreamCursor::from_value(&Value::Map(with_extra)).unwrap_err();
        prop_assert_eq!(err_extra.class(), "malformed");

        // Unsupported version is rejected.
        let Value::Map(mut with_bad_ver) = StreamCursor::genesis().to_value() else {
            prop_assert!(false, "expected map");
            unreachable!();
        };
        for (k, v) in &mut with_bad_ver {
            if matches!(k, Value::Text(name) if name == "v") {
                *v = Value::UInt(bad_version);
            }
        }
        let err_ver = StreamCursor::from_value(&Value::Map(with_bad_ver)).unwrap_err();
        prop_assert_eq!(err_ver.class(), "malformed");

        // Wrong type for sequence is rejected.
        let Value::Map(mut with_bad_seq) = StreamCursor::genesis().to_value() else {
            prop_assert!(false, "expected map");
            unreachable!();
        };
        for (k, v) in &mut with_bad_seq {
            if matches!(k, Value::Text(name) if name == "sequence") {
                *v = Value::Text("not-a-uint".to_owned());
            }
        }
        let err_seq = StreamCursor::from_value(&Value::Map(with_bad_seq)).unwrap_err();
        prop_assert_eq!(err_seq.class(), "malformed");
    }

    #[test]
    fn subscriber_context_enforces_tenant_scope_length_bounds(
        ns_bytes in any::<[u8; 32]>(),
        valid_scope in prop::collection::vec(any::<u8>(), 1..=MAX_LABEL_BYTES),
        extra_len in 1usize..=32,
    ) {
        let ns = NamespaceId::new(ns_bytes);

        let ctx = SubscriberContext::new(valid_scope.clone(), ns).unwrap();
        prop_assert_eq!(ctx.tenant_scope(), valid_scope.as_slice());
        prop_assert_eq!(ctx.namespace_id(), ns);

        let err_empty = SubscriberContext::new(Vec::new(), ns).unwrap_err();
        prop_assert_eq!(err_empty.class(), "malformed");

        let overlong = vec![b'x'; MAX_LABEL_BYTES + extra_len];
        let err_long = SubscriberContext::new(overlong, ns).unwrap_err();
        prop_assert_eq!(err_long.class(), "malformed");
    }

    #[test]
    fn subscription_subscribe_resume_poll_cancel_and_resolve_invariants(
        ns_bytes in any::<[u8; 32]>(),
        other_ns_bytes in any::<[u8; 32]>(),
        creator_bytes in any::<[u8; 32]>(),
        tenant_scope in prop::collection::vec(any::<u8>(), 1..=32),
        created_at in 1u64..=2_000_000_000,
        max_items in 1usize..=32,
        ahead_seq in 1u64..=100,
        ahead_record_id in arb_record_id(),
    ) {
        let ns = NamespaceId::new(ns_bytes);
        let desc = StreamDescriptor::open(ns, "text/plain", creator_bytes, created_at).unwrap();
        let lifecycle = StreamLifecycle::new(desc, tenant_scope.clone(), None).unwrap();
        let ctx = SubscriberContext::new(tenant_scope.clone(), ns).unwrap();

        // Unauthorized subscribe is denied.
        let err_unauth =
            StreamSubscription::subscribe(&lifecycle, &[], 0, ctx.clone(), false).unwrap_err();
        prop_assert_eq!(&err_unauth, &SubscribeError::Unauthorized);
        prop_assert_eq!(err_unauth.class(), "unauthorized");

        // Retention floor past head is rejected as CursorExpired.
        let err_floor =
            StreamSubscription::subscribe(&lifecycle, &[], ahead_seq, ctx.clone(), true)
                .unwrap_err();
        prop_assert_eq!(&err_floor, &SubscribeError::CursorExpired { retained_from: 0 });
        prop_assert_eq!(err_floor.class(), "cursor_expired");

        // Mismatched namespace is rejected as ScopeMismatch.
        if other_ns_bytes != ns_bytes {
            let wrong_ctx =
                SubscriberContext::new(tenant_scope, NamespaceId::new(other_ns_bytes)).unwrap();
            let err_scope =
                StreamSubscription::subscribe(&lifecycle, &[], 0, wrong_ctx, true).unwrap_err();
            prop_assert_eq!(&err_scope, &SubscribeError::ScopeMismatch);
            prop_assert_eq!(err_scope.class(), "scope_mismatch");
        }

        // Resuming past head is rejected as CursorAhead.
        let ahead_cursor = StreamCursor::new(ahead_seq, Some(ahead_record_id)).unwrap();
        let err_ahead =
            StreamSubscription::resume(&lifecycle, &[], 0, ctx.clone(), true, ahead_cursor)
                .unwrap_err();
        prop_assert_eq!(&err_ahead, &SubscribeError::CursorAhead { head: 0 });
        prop_assert_eq!(err_ahead.class(), "cursor_ahead");

        // Authorized subscribe at genesis succeeds.
        let mut sub = StreamSubscription::subscribe(&lifecycle, &[], 0, ctx, true).unwrap();
        prop_assert_eq!(sub.stream_id(), lifecycle.descriptor().stream_id);
        prop_assert_eq!(sub.position(), StreamCursor::genesis());
        prop_assert_eq!(sub.state(), StreamState::Open);
        prop_assert_eq!(sub.head(), 0);
        prop_assert_eq!(sub.retained_from(), 0);
        prop_assert_eq!(sub.lag(), 0);
        prop_assert!(sub.is_caught_up());
        prop_assert!(!sub.is_cancelled());
        prop_assert!(!sub.is_expired());
        prop_assert!(!sub.is_terminal_delivered());

        // Zero max_items is rejected as InvalidMaxItems.
        let err_zero = sub.poll(0, true).unwrap_err();
        prop_assert_eq!(&err_zero, &SubscribeError::InvalidMaxItems);
        prop_assert_eq!(err_zero.class(), "invalid_max_items");

        // Unauthorized poll and resolve_target are denied.
        prop_assert_eq!(sub.poll(max_items, false).unwrap_err(), SubscribeError::Unauthorized);
        prop_assert_eq!(sub.resolve_target(false).unwrap_err(), SubscribeError::Unauthorized);

        // Authorized resolve_target returns Live at genesis.
        prop_assert_eq!(
            sub.resolve_target(true).unwrap(),
            ResolutionView::Live {
                state: StreamState::Open,
                head: StreamCursor::genesis(),
            }
        );

        // Authorized poll at head yields a single heartbeat.
        let hb_page = sub.poll(max_items, true).unwrap();
        prop_assert_eq!(hb_page.chunk_count(), 0);
        prop_assert!(hb_page.has_heartbeat());
        prop_assert!(!hb_page.is_terminal());
        prop_assert!(!hb_page.truncated());
        prop_assert_eq!(hb_page.next_cursor(), StreamCursor::genesis());
        prop_assert_eq!(
            hb_page.events(),
            &[Delivery::Heartbeat {
                watermark: StreamCursor::genesis(),
                state: StreamState::Open,
            }]
        );

        // Cancel produces one Cancelled terminal page, then AlreadyTerminal.
        sub.cancel();
        prop_assert!(sub.is_cancelled());
        let cancel_page = sub.poll(max_items, true).unwrap();
        prop_assert!(cancel_page.is_terminal());
        prop_assert_eq!(cancel_page.terminal(), Some(TerminalOutcome::Cancelled));
        prop_assert!(sub.is_terminal_delivered());

        let err_after_term = sub.poll(max_items, true).unwrap_err();
        prop_assert_eq!(&err_after_term, &SubscribeError::AlreadyTerminal);
        prop_assert_eq!(err_after_term.class(), "already_terminal");
    }

    #[test]
    fn subscribe_error_classes_and_display_are_non_empty(
        seq in any::<u64>(),
        detail in "[a-z0-9 _-]{1,32}",
    ) {
        let cases: [(SubscribeError, &str); 9] = [
            (SubscribeError::malformed(detail), "malformed"),
            (SubscribeError::Unauthorized, "unauthorized"),
            (SubscribeError::ScopeMismatch, "scope_mismatch"),
            (SubscribeError::InvalidMaxItems, "invalid_max_items"),
            (SubscribeError::CursorMismatch { sequence: seq }, "cursor_mismatch"),
            (SubscribeError::CursorExpired { retained_from: seq }, "cursor_expired"),
            (SubscribeError::CursorAhead { head: seq }, "cursor_ahead"),
            (SubscribeError::ChainMismatch { sequence: seq }, "chain_mismatch"),
            (SubscribeError::AlreadyTerminal, "already_terminal"),
        ];
        for (err, expected_class) in cases {
            prop_assert_eq!(err.class(), expected_class);
            { let err_text = format!("{err}"); prop_assert!(!err_text.is_empty()); }
        }
    }
}
