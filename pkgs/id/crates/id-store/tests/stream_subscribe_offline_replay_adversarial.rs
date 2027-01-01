//! Defensive offline-replay verification tests for `id_store::stream_subscribe` (Refs #10282).
//!
//! Exercises canonical CBOR cursor strictness and genesis discipline, resume
//! cursor validation (equivocated record ID, cursor ahead of head, cursor below
//! retention floor), refresh chain-prefix continuity against rollbacks and
//! forks, retention pruning expiry, record fold signature and scope rejection,
//! per-call authorization re-checks across subscribe/resume/poll/resolve,
//! terminal chunk-drain ordering, and observable cancellation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_store::canonical_cbor::Value;
use id_store::id_shape::{ContentId, HashProfile};
use id_store::signed_envelope::{MAX_LABEL_BYTES, PayloadId};
use id_store::stream_record::{
    ChunkRecord, ChunkRecordId, NamespaceId, StreamDescriptor, StreamError, StreamLifecycle,
    StreamState, TerminalKind, TerminalRecord,
};
use id_store::stream_subscribe::{
    Delivery, ResolutionView, SUBSCRIBE_FORMAT_VERSION, StreamCursor, StreamSubscription,
    SubscribeError, SubscriberContext, TerminalOutcome,
};

fn blake3_profile() -> HashProfile {
    HashProfile::from_token("raw-blake3-256").expect("raw-blake3-256 profile must exist")
}

fn sample_content_id(byte: u8) -> ContentId {
    ContentId::new(blake3_profile(), [byte; 32])
}

fn test_signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn test_context(ns_byte: u8, tenant: &[u8]) -> SubscriberContext {
    SubscriberContext::new(tenant.to_vec(), NamespaceId::new([ns_byte; 32]))
        .expect("valid subscriber context")
}

fn build_signed_stream(
    key: &SigningKey,
    ns_byte: u8,
    tenant: &[u8],
    created_at: u64,
    chunk_count: u64,
    payload_prefix: &str,
) -> (StreamLifecycle, Vec<ChunkRecord>) {
    let desc = StreamDescriptor::open(
        NamespaceId::new([ns_byte; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        created_at,
    )
    .expect("valid stream descriptor");
    let stream_id = desc.stream_id;
    let mut lifecycle =
        StreamLifecycle::new(desc, tenant.to_vec(), None).expect("valid stream lifecycle");
    let mut records = Vec::new();
    let mut prev_id = None;
    for seq in 0..chunk_count {
        let payload_bytes = format!("{payload_prefix}-{seq}");
        let payload =
            PayloadId::of(blake3_profile(), payload_bytes.as_bytes()).expect("payload id");
        let rec = ChunkRecord::unsigned(
            stream_id,
            tenant.to_vec(),
            seq,
            prev_id,
            &payload,
            "application/octet-stream",
        )
        .expect("unsigned chunk")
        .sign(key)
        .expect("signed chunk");
        let rec_id = rec.record_id().expect("chunk record id");
        lifecycle.append_chunk(&rec).expect("append chunk");
        prev_id = Some(rec_id);
        records.push(rec);
    }
    (lifecycle, records)
}

#[test]
fn offline_replay_cursor_cbor_rejects_unknown_fields_bad_versions_and_genesis_contradictions() {
    let genesis = StreamCursor::genesis();
    let genesis_bytes = genesis.canonical_bytes().expect("encode genesis cursor");
    assert_eq!(
        StreamCursor::decode(&genesis_bytes).expect("decode genesis cursor"),
        genesis
    );

    let rec_id = ChunkRecordId::from_content_id(sample_content_id(0x42));
    let non_genesis = StreamCursor::new(3, Some(rec_id)).expect("valid non-genesis cursor");
    let non_genesis_bytes = non_genesis
        .canonical_bytes()
        .expect("encode non-genesis cursor");
    assert_eq!(
        StreamCursor::decode(&non_genesis_bytes).expect("decode non-genesis cursor"),
        non_genesis
    );

    // Genesis discipline contradictions must fail closed.
    let err_zero_with_id = StreamCursor::new(0, Some(rec_id)).expect_err("seq 0 with id");
    assert_eq!(err_zero_with_id.class(), "malformed");
    let err_nonzero_no_id = StreamCursor::new(1, None).expect_err("seq 1 without id");
    assert_eq!(err_nonzero_no_id.class(), "malformed");

    // Non-map root and non-text keys fail closed.
    assert!(StreamCursor::from_value(&Value::UInt(1)).is_err());
    let non_text_key = Value::Map(vec![(
        Value::UInt(1),
        Value::UInt(SUBSCRIBE_FORMAT_VERSION),
    )]);
    assert!(StreamCursor::from_value(&non_text_key).is_err());

    // Unknown critical field fails closed.
    let unknown_field = Value::Map(vec![
        (
            Value::Text("v".to_owned()),
            Value::UInt(SUBSCRIBE_FORMAT_VERSION),
        ),
        (Value::Text("sequence".to_owned()), Value::UInt(0)),
        (Value::Text("extra_critical".to_owned()), Value::UInt(9)),
    ]);
    assert!(StreamCursor::from_value(&unknown_field).is_err());

    // Unsupported version, missing version, missing sequence, and mistyped fields fail closed.
    let bad_version = Value::Map(vec![
        (
            Value::Text("v".to_owned()),
            Value::UInt(SUBSCRIBE_FORMAT_VERSION + 1),
        ),
        (Value::Text("sequence".to_owned()), Value::UInt(0)),
    ]);
    assert!(StreamCursor::from_value(&bad_version).is_err());

    let missing_version = Value::Map(vec![(Value::Text("sequence".to_owned()), Value::UInt(0))]);
    assert!(StreamCursor::from_value(&missing_version).is_err());

    let missing_seq = Value::Map(vec![(
        Value::Text("v".to_owned()),
        Value::UInt(SUBSCRIBE_FORMAT_VERSION),
    )]);
    assert!(StreamCursor::from_value(&missing_seq).is_err());

    let bad_digest_len = Value::Map(vec![
        (
            Value::Text("v".to_owned()),
            Value::UInt(SUBSCRIBE_FORMAT_VERSION),
        ),
        (Value::Text("sequence".to_owned()), Value::UInt(1)),
        (
            Value::Text("record_id".to_owned()),
            Value::Array(vec![
                Value::Text("raw-blake3-256".to_owned()),
                Value::Bytes(vec![1, 2, 3]),
            ]),
        ),
    ]);
    assert!(StreamCursor::from_value(&bad_digest_len).is_err());
}

#[test]
fn offline_replay_resume_rejects_equivocated_ahead_and_expired_cursors() {
    let key = test_signing_key(0x11);
    let (lifecycle, records) =
        build_signed_stream(&key, 0x05, b"tenant-r174", 1_700_000_000, 4, "p");
    let ctx = test_context(0x05, b"tenant-r174");

    // Valid resume at sequence 2 with chain[1] delivers chunks 2 and 3.
    let valid_cursor = StreamCursor::new(2, Some(lifecycle.chain()[1])).expect("valid cursor");
    let mut sub =
        StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), true, valid_cursor)
            .expect("resume at seq 2");
    assert_eq!(sub.lag(), 2);
    let page = sub.poll(4, true).expect("poll resumed suffix");
    assert_eq!(page.chunk_count(), 2);
    assert!(page.has_heartbeat());
    assert!(!page.truncated());

    // Equivocated / forged record ID at sequence 2 must fail with CursorMismatch.
    let forged_id = ChunkRecordId::from_content_id(sample_content_id(0xFE));
    let forged_cursor = StreamCursor::new(2, Some(forged_id)).expect("forged cursor");
    let err = StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), true, forged_cursor)
        .expect_err("forged cursor must fail");
    assert_eq!(err, SubscribeError::CursorMismatch { sequence: 2 });
    assert_eq!(err.class(), "cursor_mismatch");

    // Cursor past head must fail with CursorAhead.
    let ahead_cursor = StreamCursor::new(5, Some(forged_id)).expect("ahead cursor");
    let err = StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), true, ahead_cursor)
        .expect_err("ahead cursor must fail");
    assert_eq!(err, SubscribeError::CursorAhead { head: 4 });
    assert_eq!(err.class(), "cursor_ahead");

    // Cursor below retention floor must fail with CursorExpired.
    let expired_cursor = StreamCursor::new(1, Some(lifecycle.chain()[0])).expect("expired cursor");
    let err = StreamSubscription::resume(
        &lifecycle,
        &records[2..],
        2,
        ctx.clone(),
        true,
        expired_cursor,
    )
    .expect_err("expired cursor must fail");
    assert_eq!(err, SubscribeError::CursorExpired { retained_from: 2 });
    assert_eq!(err.class(), "cursor_expired");

    // Subscribe with retained_from > head must fail with CursorExpired { retained_from: head }.
    let err = StreamSubscription::subscribe(&lifecycle, &[], 5, ctx, true)
        .expect_err("retained_from > head must fail");
    assert_eq!(err, SubscribeError::CursorExpired { retained_from: 4 });
}

#[test]
fn offline_replay_refresh_rejects_chain_rollback_fork_rewrite_and_stream_mismatch_without_mutation()
{
    let key = test_signing_key(0x22);
    let (lc_3, recs_3) = build_signed_stream(&key, 0x07, b"tenant-a", 1_700_000_100, 3, "orig");
    let ctx = test_context(0x07, b"tenant-a");

    let mut sub = StreamSubscription::subscribe(&lc_3, &recs_3, 0, ctx, true).expect("subscribe");
    let first_page = sub.poll(1, true).expect("poll chunk 0");
    assert_eq!(first_page.chunk_count(), 1);
    assert_eq!(sub.position().sequence(), 1);
    assert_eq!(sub.head(), 3);

    // 1. Rollback lifecycle (only 2 chunks) must be rejected with ChainMismatch { sequence: 3 }.
    let (lc_2, recs_2) = build_signed_stream(&key, 0x07, b"tenant-a", 1_700_000_100, 2, "orig");
    let err = sub
        .refresh(&lc_2, &recs_2, 0)
        .expect_err("rollback refresh must fail");
    assert_eq!(err, SubscribeError::ChainMismatch { sequence: 3 });
    assert_eq!(sub.head(), 3);
    assert_eq!(sub.position().sequence(), 1);

    // 2. Forked lifecycle (same stream_id, different chunk 2) must be rejected with ChainMismatch.
    let (lc_fork, recs_fork) =
        build_signed_stream(&key, 0x07, b"tenant-a", 1_700_000_100, 3, "forked");
    assert_eq!(lc_fork.descriptor().stream_id, lc_3.descriptor().stream_id);
    let err = sub
        .refresh(&lc_fork, &recs_fork, 0)
        .expect_err("forked refresh must fail");
    assert_eq!(err, SubscribeError::ChainMismatch { sequence: 3 });
    assert_eq!(sub.head(), 3);
    assert_eq!(sub.position().sequence(), 1);

    // 3. Different stream ID must be rejected with StreamMismatch.
    let (lc_other, recs_other) =
        build_signed_stream(&key, 0x07, b"tenant-a", 1_700_000_999, 3, "orig");
    assert_ne!(lc_other.descriptor().stream_id, lc_3.descriptor().stream_id);
    let err = sub
        .refresh(&lc_other, &recs_other, 0)
        .expect_err("different stream refresh must fail");
    assert_eq!(err, SubscribeError::Stream(StreamError::StreamMismatch));

    // Original subscription remains intact and delivers original chunks 1 and 2.
    let rest = sub.poll(4, true).expect("poll remaining original chunks");
    assert_eq!(rest.chunk_count(), 2);
    assert!(rest.has_heartbeat());
}

#[test]
fn offline_replay_refresh_pruning_past_position_marks_subscription_permanently_expired() {
    let key = test_signing_key(0x33);
    let (lifecycle, records) = build_signed_stream(&key, 0x08, b"tenant-b", 1_700_000_200, 4, "pr");
    let ctx = test_context(0x08, b"tenant-b");

    let mut sub =
        StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true).expect("subscribe");
    let p1 = sub.poll(1, true).expect("poll chunk 0");
    assert_eq!(p1.chunk_count(), 1);
    assert_eq!(sub.position().sequence(), 1);
    assert!(!sub.is_expired());

    // Prune chunks 0 and 1 (retained_from = 2 > position 1).
    let err = sub
        .refresh(&lifecycle, &records[2..], 2)
        .expect_err("pruning past consumer position must return CursorExpired");
    assert_eq!(err, SubscribeError::CursorExpired { retained_from: 2 });
    assert!(sub.is_expired());

    // Subsequent poll fails closed with CursorExpired and does not advance position.
    let pos_before = sub.position();
    assert_eq!(
        sub.poll(4, true),
        Err(SubscribeError::CursorExpired { retained_from: 2 })
    );
    assert_eq!(sub.position(), pos_before);
}

#[test]
fn offline_replay_fold_rejects_tampered_signature_scope_mismatch_and_truncated_records() {
    let key = test_signing_key(0x44);
    let (lifecycle, records) = build_signed_stream(&key, 0x09, b"tenant-c", 1_700_000_300, 3, "fl");
    let ctx = test_context(0x09, b"tenant-c");

    // Empty or over-bound tenant scope rejected by SubscriberContext::new.
    assert!(SubscriberContext::new(Vec::new(), NamespaceId::new([0x09; 32])).is_err());
    assert!(
        SubscriberContext::new(
            vec![b'a'; MAX_LABEL_BYTES + 1],
            NamespaceId::new([0x09; 32])
        )
        .is_err()
    );

    // Wrong namespace rejected with ScopeMismatch.
    let wrong_ns_ctx = test_context(0x0A, b"tenant-c");
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &records, 0, wrong_ns_ctx, true).unwrap_err(),
        SubscribeError::ScopeMismatch
    );

    // Wrong tenant scope on a retained record rejected with ScopeMismatch.
    let mut bad_scope = records.clone();
    bad_scope[1].tenant_scope = b"tenant-evil".to_vec();
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &bad_scope, 0, ctx.clone(), true).unwrap_err(),
        SubscribeError::ScopeMismatch
    );

    // Truncated retained slice rejected with ChainMismatch.
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &records[..2], 0, ctx.clone(), true).unwrap_err(),
        SubscribeError::ChainMismatch { sequence: 2 }
    );

    // Tampered prev_record_id link rejected with ChainMismatch.
    let mut bad_prev = records.clone();
    bad_prev[1].prev_record_id = Some(ChunkRecordId::from_content_id(sample_content_id(0xCC)));
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &bad_prev, 0, ctx.clone(), true).unwrap_err(),
        SubscribeError::ChainMismatch { sequence: 1 }
    );

    // Single-bit signature tamper rejected fail-closed by verify_signature().
    let mut bad_sig = records;
    bad_sig[2].signature[0] ^= 0x01;
    let err = StreamSubscription::subscribe(&lifecycle, &bad_sig, 0, ctx, true)
        .expect_err("tampered signature must fail");
    // record_id() is the content ID of the complete signed encoding
    // (id-core stream_record.rs record_id), so a tampered signature byte
    // changes the record ID and the fold's chain check — which runs
    // before verify_signature in stream_subscribe.rs — rejects it as
    // ChainMismatch at that record's sequence, still fail-closed.
    assert_eq!(err, SubscribeError::ChainMismatch { sequence: 2 });
}

#[test]
fn offline_replay_revoked_authorization_blocks_subscribe_resume_poll_and_resolve_target() {
    let key = test_signing_key(0x55);
    let (mut lifecycle, records) =
        build_signed_stream(&key, 0x0B, b"tenant-d", 1_700_000_400, 2, "az");
    let ctx = test_context(0x0B, b"tenant-d");

    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), false).unwrap_err(),
        SubscribeError::Unauthorized
    );
    let c1 = StreamCursor::new(1, Some(lifecycle.chain()[0])).expect("cursor 1");
    assert_eq!(
        StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), false, c1).unwrap_err(),
        SubscribeError::Unauthorized
    );

    // Complete the stream with a typed final_id.
    let final_id = sample_content_id(0x77);
    lifecycle.begin_finalize().expect("begin finalize");
    let term = TerminalRecord::unsigned(
        TerminalKind::Completed,
        lifecycle.descriptor().stream_id,
        Some(final_id),
    )
    .expect("unsigned completed terminal")
    .sign(&key)
    .expect("signed completed terminal");
    lifecycle.complete(term).expect("complete stream");

    let mut sub =
        StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true).expect("subscribe");
    assert_eq!(
        sub.resolve_target(true),
        Ok(ResolutionView::Completed { final_id })
    );

    // Revoking authorization denies both poll (without advancing cursor) and resolve_target.
    let pos_before = sub.position();
    assert_eq!(sub.poll(2, false), Err(SubscribeError::Unauthorized));
    assert_eq!(sub.position(), pos_before);
    assert_eq!(sub.resolve_target(false), Err(SubscribeError::Unauthorized));
}

#[test]
fn offline_replay_terminal_completed_stream_drains_chunks_before_terminal_and_blocks_post_terminal_polls()
 {
    let key = test_signing_key(0x66);
    let (mut lifecycle, records) =
        build_signed_stream(&key, 0x0C, b"tenant-e", 1_700_000_500, 3, "tm");
    let ctx = test_context(0x0C, b"tenant-e");
    let final_id = sample_content_id(0x88);

    lifecycle.begin_finalize().expect("begin finalize");
    let term = TerminalRecord::unsigned(
        TerminalKind::Completed,
        lifecycle.descriptor().stream_id,
        Some(final_id),
    )
    .expect("unsigned terminal")
    .sign(&key)
    .expect("signed terminal");
    lifecycle.complete(term).expect("complete");

    let mut sub =
        StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true).expect("subscribe");

    // max_items == 0 must fail with InvalidMaxItems.
    let err = sub.poll(0, true).expect_err("zero max_items must fail");
    assert_eq!(err, SubscribeError::InvalidMaxItems);
    assert_eq!(err.class(), "invalid_max_items");

    // Page 1: 2 chunks, truncated = true, no terminal yet.
    let p1 = sub.poll(2, true).expect("page 1");
    assert_eq!(p1.chunk_count(), 2);
    assert!(p1.truncated());
    assert!(!p1.is_terminal());
    assert!(!p1.has_heartbeat());
    assert_eq!(p1.next_cursor().sequence(), 2);

    // Page 2: final chunk + TerminalOutcome::Completed { final_id }.
    let p2 = sub.poll(2, true).expect("page 2");
    assert_eq!(p2.chunk_count(), 1);
    assert!(!p2.truncated());
    assert!(p2.is_terminal());
    assert_eq!(p2.terminal(), Some(TerminalOutcome::Completed { final_id }));
    assert!(matches!(
        p2.events().last(),
        Some(Delivery::Terminal {
            outcome: TerminalOutcome::Completed { final_id: id }
        }) if *id == final_id
    ));
    assert!(sub.is_terminal_delivered());

    // Page 3: post-terminal poll fails closed with AlreadyTerminal.
    let err = sub.poll(1, true).expect_err("post-terminal poll must fail");
    assert_eq!(err, SubscribeError::AlreadyTerminal);
    assert_eq!(err.class(), "already_terminal");
}

#[test]
fn offline_replay_aborted_expired_and_cancelled_streams_claim_no_final_content() {
    let key = test_signing_key(0x77);
    let ctx = test_context(0x0D, b"tenant-f");

    // 1. Aborted stream drains chunks then emits TerminalOutcome::Aborted.
    let (mut lc_abort, recs_abort) =
        build_signed_stream(&key, 0x0D, b"tenant-f", 1_700_000_600, 1, "ab");
    let abort_rec =
        TerminalRecord::unsigned(TerminalKind::Aborted, lc_abort.descriptor().stream_id, None)
            .expect("unsigned abort")
            .sign(&key)
            .expect("signed abort");
    lc_abort.abort(abort_rec).expect("abort stream");
    let mut sub_abort = StreamSubscription::subscribe(&lc_abort, &recs_abort, 0, ctx.clone(), true)
        .expect("subscribe aborted");
    let p_abort = sub_abort.poll(4, true).expect("poll aborted");
    assert_eq!(p_abort.chunk_count(), 1);
    assert_eq!(p_abort.terminal(), Some(TerminalOutcome::Aborted));
    assert_eq!(
        sub_abort.resolve_target(true),
        Ok(ResolutionView::Live {
            state: StreamState::Aborted,
            head: StreamCursor::new(1, Some(lc_abort.chain()[0])).expect("head cursor"),
        })
    );

    // 2. Expired stream drains chunks then emits TerminalOutcome::Expired.
    let (mut lc_exp, recs_exp) =
        build_signed_stream(&key, 0x0D, b"tenant-f", 1_700_000_700, 1, "ex");
    let exp_rec =
        TerminalRecord::unsigned(TerminalKind::Expired, lc_exp.descriptor().stream_id, None)
            .expect("unsigned expire")
            .sign(&key)
            .expect("signed expire");
    lc_exp.expire(exp_rec).expect("expire stream");
    let mut sub_exp = StreamSubscription::subscribe(&lc_exp, &recs_exp, 0, ctx.clone(), true)
        .expect("subscribe expired");
    let p_exp = sub_exp.poll(4, true).expect("poll expired");
    assert_eq!(p_exp.chunk_count(), 1);
    assert_eq!(p_exp.terminal(), Some(TerminalOutcome::Expired));

    // 3. Cancelled live stream emits TerminalOutcome::Cancelled without delivering unread chunks.
    let (lc_live, recs_live) = build_signed_stream(&key, 0x0D, b"tenant-f", 1_700_000_800, 3, "cn");
    let mut sub_cancel =
        StreamSubscription::subscribe(&lc_live, &recs_live, 0, ctx, true).expect("subscribe live");
    let first = sub_cancel.poll(1, true).expect("poll 1 chunk");
    assert_eq!(first.chunk_count(), 1);
    let pos_at_cancel = sub_cancel.position();
    sub_cancel.cancel();
    assert!(sub_cancel.is_cancelled());
    let cancelled = sub_cancel.poll(4, true).expect("poll cancelled terminal");
    assert_eq!(cancelled.chunk_count(), 0);
    assert_eq!(cancelled.terminal(), Some(TerminalOutcome::Cancelled));
    assert_eq!(cancelled.next_cursor(), pos_at_cancel);
    assert!(sub_cancel.is_terminal_delivered());
    assert_eq!(
        sub_cancel.poll(1, true),
        Err(SubscribeError::AlreadyTerminal)
    );
}
