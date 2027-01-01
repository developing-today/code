//! Property-based audit suite for [`id_store::stream_subscribe`].
//!
//! Validates `StreamCursor` genesis discipline and canonical CBOR round-trips,
//! `SubscriberContext` boundary lengths and namespace scope isolation,
//! page-size-invariant suffix replay and consumer lag accounting, cursor
//! ahead/expired/mismatch rejection, `refresh()` growth continuity and
//! retention-floor expiry, terminal completion delivery order and live
//! authorization re-checks on `resolve_target()`, and observable cancellation.
//!
//! Refs #10282, #9123, #10246, #10274, #9083, #4405

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_store::canonical_cbor::Value;
use id_store::id_shape::{ContentId, HashProfile};
use id_store::signed_envelope::{MAX_LABEL_BYTES, PayloadId};
use id_store::stream_record::{
    ChunkRecord, ChunkRecordId, NamespaceId, StreamDescriptor, StreamLifecycle, TerminalKind,
    TerminalRecord,
};
use id_store::stream_subscribe::{
    Delivery, ResolutionView, SUBSCRIBE_FORMAT_VERSION, StreamCursor, StreamSubscription,
    SubscribeError, SubscriberContext, TerminalOutcome,
};
use proptest::prelude::*;

fn raw_profile() -> Result<HashProfile, TestCaseError> {
    HashProfile::from_token("raw-blake3-256")
        .ok_or_else(|| TestCaseError::fail("raw-blake3-256 hash profile missing"))
}

fn content_id(digest: [u8; 32]) -> Result<ContentId, TestCaseError> {
    Ok(ContentId::new(raw_profile()?, digest))
}

fn build_signed_stream(
    key_seed: u8,
    ns_byte: u8,
    tenant: &[u8],
    chunks: usize,
) -> Result<
    (
        SigningKey,
        StreamLifecycle,
        Vec<ChunkRecord>,
        SubscriberContext,
    ),
    TestCaseError,
> {
    let key = SigningKey::from_bytes(&[key_seed; 32]);
    let ns = NamespaceId::new([ns_byte; 32]);
    let desc = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        1_735_585_958,
    )
    .map_err(|err| TestCaseError::fail(format!("descriptor open failed: {err}")))?;
    let stream_id = desc.stream_id;
    let mut lifecycle = StreamLifecycle::new(desc, tenant.to_vec(), None)
        .map_err(|err| TestCaseError::fail(format!("lifecycle new failed: {err}")))?;
    let mut records = Vec::with_capacity(chunks);
    let mut prev: Option<ChunkRecordId> = None;
    let profile = raw_profile()?;

    for idx in 0..chunks {
        let seq =
            u64::try_from(idx).map_err(|_| TestCaseError::fail("chunk index overflowed u64"))?;
        let payload = PayloadId::of(profile, format!("chunk-{key_seed}-{idx}").as_bytes())
            .map_err(|err| TestCaseError::fail(format!("payload id failed: {err}")))?;
        let rec = ChunkRecord::unsigned(
            stream_id,
            tenant.to_vec(),
            seq,
            prev,
            &payload,
            "application/octet-stream",
        )
        .map_err(|err| TestCaseError::fail(format!("unsigned chunk failed: {err}")))?
        .sign(&key)
        .map_err(|err| TestCaseError::fail(format!("sign chunk failed: {err}")))?;
        let rec_id = rec
            .record_id()
            .map_err(|err| TestCaseError::fail(format!("record_id failed: {err}")))?;
        lifecycle
            .append_chunk(&rec)
            .map_err(|err| TestCaseError::fail(format!("append_chunk failed: {err}")))?;
        prev = Some(rec_id);
        records.push(rec);
    }

    let ctx = SubscriberContext::new(tenant.to_vec(), ns)
        .map_err(|err| TestCaseError::fail(format!("subscriber context failed: {err}")))?;
    Ok((key, lifecycle, records, ctx))
}

fn append_more_chunks(
    key: &SigningKey,
    lifecycle: &mut StreamLifecycle,
    records: &mut Vec<ChunkRecord>,
    tenant: &[u8],
    extra: usize,
) -> Result<(), TestCaseError> {
    let stream_id = lifecycle.descriptor().stream_id;
    let profile = raw_profile()?;
    let mut prev = lifecycle.chain().last().copied();
    let base = records.len();
    for offset in 0..extra {
        let idx = base.saturating_add(offset);
        let seq = u64::try_from(idx)
            .map_err(|_| TestCaseError::fail("extended chunk index overflowed u64"))?;
        let payload = PayloadId::of(profile, format!("ext-chunk-{idx}").as_bytes())
            .map_err(|err| TestCaseError::fail(format!("payload id failed: {err}")))?;
        let rec = ChunkRecord::unsigned(
            stream_id,
            tenant.to_vec(),
            seq,
            prev,
            &payload,
            "application/octet-stream",
        )
        .map_err(|err| TestCaseError::fail(format!("unsigned chunk failed: {err}")))?
        .sign(key)
        .map_err(|err| TestCaseError::fail(format!("sign chunk failed: {err}")))?;
        let rec_id = rec
            .record_id()
            .map_err(|err| TestCaseError::fail(format!("record_id failed: {err}")))?;
        lifecycle
            .append_chunk(&rec)
            .map_err(|err| TestCaseError::fail(format!("append_chunk failed: {err}")))?;
        prev = Some(rec_id);
        records.push(rec);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn cursor_genesis_discipline_and_canonical_cbor_roundtrip(
        seq in 1u64..=1_000_000u64,
        digest in any::<[u8; 32]>(),
        bad_version in (0u64..=10u64).prop_filter("must differ from v1", |v| *v != SUBSCRIBE_FORMAT_VERSION),
    ) {
        let genesis = StreamCursor::genesis();
        prop_assert!(genesis.is_genesis());
        prop_assert_eq!(genesis.sequence(), 0);
        prop_assert_eq!(genesis.record_id(), None);
        let genesis_bytes = genesis
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("genesis encode failed: {err}")))?;
        let decoded_genesis = StreamCursor::decode(&genesis_bytes)
            .map_err(|err| TestCaseError::fail(format!("genesis decode failed: {err}")))?;
        prop_assert_eq!(decoded_genesis, genesis);

        let rec_id = ChunkRecordId::from_content_id(content_id(digest)?);

        // Genesis discipline rejections.
        let bad_zero = StreamCursor::new(0, Some(rec_id));
        prop_assert!(matches!(bad_zero, Err(SubscribeError::Malformed(_))));
        if let Err(err) = bad_zero {
            prop_assert_eq!(err.class(), "malformed");
        }
        let bad_nonzero = StreamCursor::new(seq, None);
        prop_assert!(matches!(bad_nonzero, Err(SubscribeError::Malformed(_))));

        // Valid non-genesis cursor round-trip.
        let cursor = StreamCursor::new(seq, Some(rec_id))
            .map_err(|err| TestCaseError::fail(format!("cursor new failed: {err}")))?;
        prop_assert!(!cursor.is_genesis());
        prop_assert_eq!(cursor.sequence(), seq);
        prop_assert_eq!(cursor.record_id(), Some(rec_id));
        let encoded = cursor
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("cursor encode failed: {err}")))?;
        let decoded = StreamCursor::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("cursor decode failed: {err}")))?;
        prop_assert_eq!(decoded, cursor);

        // Unsupported version rejected.
        let bad_ver_val = Value::Map(vec![
            (Value::Text(String::from("v")), Value::UInt(bad_version)),
            (Value::Text(String::from("sequence")), Value::UInt(0)),
        ]);
        prop_assert!(matches!(
            StreamCursor::from_value(&bad_ver_val),
            Err(SubscribeError::Malformed(_))
        ));

        // Unknown critical field rejected.
        let extra_field_val = Value::Map(vec![
            (Value::Text(String::from("v")), Value::UInt(SUBSCRIBE_FORMAT_VERSION)),
            (Value::Text(String::from("sequence")), Value::UInt(0)),
            (Value::Text(String::from("extra")), Value::UInt(1)),
        ]);
        prop_assert!(matches!(
            StreamCursor::from_value(&extra_field_val),
            Err(SubscribeError::Malformed(_))
        ));
    }

    #[test]
    fn subscriber_context_boundary_lengths_and_scope_mismatch(
        valid_len in 1usize..=MAX_LABEL_BYTES,
        fill_byte in 1u8..=126u8,
        ns_a in 1u8..=200u8,
        ns_delta in 1u8..=50u8,
    ) {
        let ns = NamespaceId::new([ns_a; 32]);
        let other_ns = NamespaceId::new([ns_a.wrapping_add(ns_delta); 32]);

        prop_assert!(matches!(
            SubscriberContext::new(Vec::new(), ns),
            Err(SubscribeError::Malformed(_))
        ));
        prop_assert!(matches!(
            SubscriberContext::new(vec![fill_byte; MAX_LABEL_BYTES + 1], ns),
            Err(SubscribeError::Malformed(_))
        ));

        let tenant = vec![fill_byte; valid_len];
        let ctx = SubscriberContext::new(tenant.clone(), ns)
            .map_err(|err| TestCaseError::fail(format!("valid context failed: {err}")))?;
        prop_assert_eq!(ctx.tenant_scope(), tenant.as_slice());
        prop_assert_eq!(ctx.namespace_id(), ns);

        let (_key, lifecycle, records, _good_ctx) =
            build_signed_stream(7, ns_a, b"tenant-scope-check", 2)?;
        let wrong_ns_ctx = SubscriberContext::new(b"tenant-scope-check".to_vec(), other_ns)
            .map_err(|err| TestCaseError::fail(format!("wrong_ns_ctx failed: {err}")))?;
        let res = StreamSubscription::subscribe(&lifecycle, &records, 0, wrong_ns_ctx, true);
        prop_assert!(matches!(res, Err(SubscribeError::ScopeMismatch)));
        if let Err(err) = res {
            prop_assert_eq!(err.class(), "scope_mismatch");
        }
    }

    #[test]
    fn paged_poll_reconstructs_exact_suffix_independent_of_page_size(
        chunk_count in 0usize..=10usize,
        floor_raw in 0usize..=10usize,
        resume_raw in 0usize..=10usize,
        page_size in 1usize..=6usize,
        key_seed in 1u8..=200u8,
    ) {
        let (_key, lifecycle, records, ctx) =
            build_signed_stream(key_seed, 11, b"tenant-paging", chunk_count)?;
        let floor = floor_raw.min(chunk_count);
        let resume_pos = floor + (resume_raw % (chunk_count - floor + 1));
        let floor_u64 = u64::try_from(floor)
            .map_err(|_| TestCaseError::fail("floor overflow"))?;
        let resume_u64 = u64::try_from(resume_pos)
            .map_err(|_| TestCaseError::fail("resume overflow"))?;
        let head_u64 = u64::try_from(chunk_count)
            .map_err(|_| TestCaseError::fail("head overflow"))?;

        let cursor = if resume_pos == 0 {
            StreamCursor::genesis()
        } else {
            let prev_id = lifecycle.chain().get(resume_pos - 1).copied();
            StreamCursor::new(resume_u64, prev_id)
                .map_err(|err| TestCaseError::fail(format!("cursor new failed: {err}")))?
        };

        let retained_slice = records
            .get(floor..)
            .ok_or_else(|| TestCaseError::fail("retained slice out of bounds"))?;
        let mut sub = StreamSubscription::resume(
            &lifecycle,
            retained_slice,
            floor_u64,
            ctx,
            true,
            cursor,
        )
        .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;

        prop_assert_eq!(sub.head(), head_u64);
        prop_assert_eq!(sub.retained_from(), floor_u64);
        prop_assert_eq!(sub.lag(), head_u64.saturating_sub(resume_u64));

        // max_items == 0 must fail cleanly without advancing position.
        let zero_err = sub.poll(0, true);
        prop_assert!(matches!(zero_err, Err(SubscribeError::InvalidMaxItems)));
        if let Err(err) = zero_err {
            prop_assert_eq!(err.class(), "invalid_max_items");
        }
        prop_assert_eq!(sub.position(), cursor);

        let mut delivered = Vec::new();
        loop {
            let page = sub
                .poll(page_size, true)
                .map_err(|err| TestCaseError::fail(format!("poll failed: {err}")))?;
            prop_assert!(page.chunk_count() <= page_size);
            for event in page.events() {
                if let Delivery::Chunk { sequence, .. } = event {
                    delivered.push(*sequence);
                }
            }
            if !page.truncated() {
                prop_assert!(page.has_heartbeat());
                prop_assert!(!page.is_terminal());
                prop_assert!(sub.is_caught_up());
                prop_assert_eq!(sub.lag(), 0);
                break;
            }
            prop_assert!(!page.has_heartbeat());
            prop_assert!(!sub.is_caught_up());
        }

        let expected: Vec<u64> = (resume_u64..head_u64).collect();
        prop_assert_eq!(delivered, expected);
    }

    #[test]
    fn cursor_ahead_expired_and_mismatch_rejected(
        chunk_count in 1usize..=8usize,
        floor_raw in 1usize..=8usize,
        ahead_delta in 1u64..=100u64,
        forged_byte in 1u8..=250u8,
    ) {
        let (_key, lifecycle, records, ctx) =
            build_signed_stream(19, 22, b"tenant-cursor-check", chunk_count)?;
        let floor = floor_raw.min(chunk_count);
        let floor_u64 = u64::try_from(floor)
            .map_err(|_| TestCaseError::fail("floor overflow"))?;
        let head_u64 = u64::try_from(chunk_count)
            .map_err(|_| TestCaseError::fail("head overflow"))?;
        let retained_slice = records
            .get(floor..)
            .ok_or_else(|| TestCaseError::fail("retained slice out of bounds"))?;

        // 1. Cursor ahead of head -> CursorAhead { head }
        let ahead_seq = head_u64.saturating_add(ahead_delta);
        let forged_id = ChunkRecordId::from_content_id(content_id([forged_byte; 32])?);
        let ahead_cursor = StreamCursor::new(ahead_seq, Some(forged_id))
            .map_err(|err| TestCaseError::fail(format!("ahead cursor failed: {err}")))?;
        let err_ahead = StreamSubscription::resume(
            &lifecycle,
            retained_slice,
            floor_u64,
            ctx.clone(),
            true,
            ahead_cursor,
        );
        let cursor_ahead = matches!(
            err_ahead,
            Err(SubscribeError::CursorAhead { head }) if head == head_u64
        );
        prop_assert!(cursor_ahead);
        if let Err(err) = err_ahead {
            prop_assert_eq!(err.class(), "cursor_ahead");
        }

        // 2. Cursor below retention floor (genesis when floor >= 1) -> CursorExpired
        let err_expired = StreamSubscription::resume(
            &lifecycle,
            retained_slice,
            floor_u64,
            ctx.clone(),
            true,
            StreamCursor::genesis(),
        );
        let cursor_expired = matches!(
            err_expired,
            Err(SubscribeError::CursorExpired { retained_from }) if retained_from == floor_u64
        );
        prop_assert!(cursor_expired);
        if let Err(err) = err_expired {
            prop_assert_eq!(err.class(), "cursor_expired");
        }

        // 3. Cursor at valid sequence with forged record ID -> CursorMismatch
        let real_id = lifecycle
            .chain()
            .get(floor - 1)
            .copied()
            .ok_or_else(|| TestCaseError::fail("chain missing floor-1"))?;
        let mut wrong_digest = *real_id.content_id().digest();
        wrong_digest[0] ^= 0xff;
        let wrong_id = ChunkRecordId::from_content_id(content_id(wrong_digest)?);
        let mismatch_cursor = StreamCursor::new(floor_u64, Some(wrong_id))
            .map_err(|err| TestCaseError::fail(format!("mismatch cursor failed: {err}")))?;
        let err_mismatch = StreamSubscription::resume(
            &lifecycle,
            retained_slice,
            floor_u64,
            ctx,
            true,
            mismatch_cursor,
        );
        let cursor_mismatch = matches!(
            err_mismatch,
            Err(SubscribeError::CursorMismatch { sequence }) if sequence == floor_u64
        );
        prop_assert!(cursor_mismatch);
        if let Err(err) = err_mismatch {
            prop_assert_eq!(err.class(), "cursor_mismatch");
        }
    }

    #[test]
    fn refresh_growth_continuity_and_retention_expiry(
        initial_chunks in 1usize..=4usize,
        growth_chunks in 1usize..=4usize,
        consume_raw in 0usize..=4usize,
    ) {
        let tenant = b"tenant-refresh";
        let (key, mut lifecycle, mut records, ctx) =
            build_signed_stream(31, 33, tenant, initial_chunks)?;
        let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;

        let to_consume = consume_raw.min(initial_chunks);
        if to_consume > 0 {
            let page = sub
                .poll(to_consume, true)
                .map_err(|err| TestCaseError::fail(format!("initial poll failed: {err}")))?;
            prop_assert_eq!(page.chunk_count(), to_consume);
        }

        // Grow stream and refresh with retained_from <= position -> succeeds.
        append_more_chunks(&key, &mut lifecycle, &mut records, tenant, growth_chunks)?;
        let total = initial_chunks + growth_chunks;
        let total_u64 = u64::try_from(total)
            .map_err(|_| TestCaseError::fail("total overflow"))?;
        let consumed_u64 = u64::try_from(to_consume)
            .map_err(|_| TestCaseError::fail("consumed overflow"))?;
        let safe_slice = records
            .get(to_consume..)
            .ok_or_else(|| TestCaseError::fail("safe_slice out of bounds"))?;
        sub.refresh(&lifecycle, safe_slice, consumed_u64)
            .map_err(|err| TestCaseError::fail(format!("valid refresh failed: {err}")))?;
        prop_assert_eq!(sub.head(), total_u64);
        prop_assert_eq!(sub.lag(), total_u64.saturating_sub(consumed_u64));
        prop_assert!(!sub.is_expired());

        // Refreshing with a different stream fails with StreamMismatch and preserves state.
        let (_other_key, other_lc, other_recs, _other_ctx) =
            build_signed_stream(99, 33, tenant, 1)?;
        let mismatch_err = sub.refresh(&other_lc, &other_recs, 0);
        prop_assert!(matches!(mismatch_err, Err(SubscribeError::Stream(_))));
        prop_assert!(!sub.is_expired());

        // Refreshing past position marks subscription expired and blocks subsequent polls.
        let prune_floor = to_consume + 1;
        let prune_floor_u64 = u64::try_from(prune_floor)
            .map_err(|_| TestCaseError::fail("prune_floor overflow"))?;
        let pruned_slice = records
            .get(prune_floor..)
            .ok_or_else(|| TestCaseError::fail("pruned_slice out of bounds"))?;
        let exp_err = sub.refresh(&lifecycle, pruned_slice, prune_floor_u64);
        let refresh_expired = matches!(
            exp_err,
            Err(SubscribeError::CursorExpired { retained_from }) if retained_from == prune_floor_u64
        );
        prop_assert!(refresh_expired);
        prop_assert!(sub.is_expired());
        let poll_expired = matches!(
            sub.poll(1, true),
            Err(SubscribeError::CursorExpired { retained_from }) if retained_from == prune_floor_u64
        );
        prop_assert!(poll_expired);
    }

    #[test]
    fn completed_stream_delivers_remaining_chunks_then_terminal_and_enforces_auth(
        chunk_count in 1usize..=6usize,
        page_size in 1usize..=4usize,
        final_digest in any::<[u8; 32]>(),
    ) {
        let tenant = b"tenant-complete";
        let (key, mut lifecycle, records, ctx) =
            build_signed_stream(41, 44, tenant, chunk_count)?;
        let final_id = content_id(final_digest)?;
        let done = TerminalRecord::unsigned(
            TerminalKind::Completed,
            lifecycle.descriptor().stream_id,
            Some(final_id),
        )
        .map_err(|err| TestCaseError::fail(format!("terminal unsigned failed: {err}")))?
        .sign(&key)
        .map_err(|err| TestCaseError::fail(format!("terminal sign failed: {err}")))?;
        lifecycle
            .begin_finalize()
            .map_err(|err| TestCaseError::fail(format!("begin_finalize failed: {err}")))?;
        lifecycle
            .complete(done)
            .map_err(|err| TestCaseError::fail(format!("complete failed: {err}")))?;

        let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;

        // Live authorization enforcement on resolve_target.
        let unauth_res = sub.resolve_target(false);
        prop_assert!(matches!(unauth_res, Err(SubscribeError::Unauthorized)));
        if let Err(err) = unauth_res {
            prop_assert_eq!(err.class(), "unauthorized");
        }
        prop_assert_eq!(
            sub.resolve_target(true),
            Ok(ResolutionView::Completed { final_id })
        );

        let mut seen_chunks = 0usize;
        let saw_terminal = loop {
            let page = sub
                .poll(page_size, true)
                .map_err(|err| TestCaseError::fail(format!("poll failed: {err}")))?;
            seen_chunks += page.chunk_count();
            if page.is_terminal() {
                prop_assert!(!page.truncated());
                prop_assert!(!page.has_heartbeat());
                break page.terminal();
            }
            prop_assert!(page.truncated());
        };

        prop_assert_eq!(seen_chunks, chunk_count);
        prop_assert_eq!(saw_terminal, Some(TerminalOutcome::Completed { final_id }));
        prop_assert!(sub.is_terminal_delivered());

        let after_term = sub.poll(1, true);
        prop_assert!(matches!(after_term, Err(SubscribeError::AlreadyTerminal)));
        if let Err(err) = after_term {
            prop_assert_eq!(err.class(), "already_terminal");
        }
    }

    #[test]
    fn cancel_emits_single_cancelled_terminal_page_and_blocks_further_polls(
        chunk_count in 0usize..=6usize,
        pre_consume in 0usize..=3usize,
        page_size in 1usize..=4usize,
    ) {
        let (_key, lifecycle, records, ctx) =
            build_signed_stream(53, 55, b"tenant-cancel", chunk_count)?;
        let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;

        if pre_consume > 0 && chunk_count > 0 {
            let _ = sub
                .poll(pre_consume, true)
                .map_err(|err| TestCaseError::fail(format!("pre-poll failed: {err}")))?;
        }
        let pos_before_cancel = sub.position();

        sub.cancel();
        prop_assert!(sub.is_cancelled());
        prop_assert!(!sub.is_terminal_delivered());

        // Unauthorized poll still fails without delivering terminal page.
        prop_assert_eq!(sub.poll(page_size, false), Err(SubscribeError::Unauthorized));
        prop_assert!(!sub.is_terminal_delivered());

        let page = sub
            .poll(page_size, true)
            .map_err(|err| TestCaseError::fail(format!("cancel poll failed: {err}")))?;
        prop_assert_eq!(page.chunk_count(), 0);
        prop_assert!(!page.truncated());
        prop_assert!(!page.has_heartbeat());
        prop_assert_eq!(page.terminal(), Some(TerminalOutcome::Cancelled));
        prop_assert_eq!(page.next_cursor(), pos_before_cancel);
        prop_assert_eq!(
            page.events(),
            &[Delivery::Terminal {
                outcome: TerminalOutcome::Cancelled,
            }]
        );
        prop_assert!(sub.is_terminal_delivered());
        prop_assert_eq!(sub.poll(page_size, true), Err(SubscribeError::AlreadyTerminal));
    }
}
