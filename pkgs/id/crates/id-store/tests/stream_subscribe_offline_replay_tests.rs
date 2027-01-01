//! Offline-replay defensive verification tests for `id_store::stream_subscribe`.
//!
//! Exercises `StreamCursor` genesis discipline and canonical CBOR encoding,
//! paged replay and cursor resume continuity, cursor equivocation/ahead/expired
//! rejection, `refresh()` chain-prefix continuity and retention-floor expiry,
//! `fold()` signature and `prev_record_id` verification, namespace and tenant
//! scope isolation, authorization revocation on `poll()` and `resolve_target()`,
//! and terminal completion/abort/cancel ordering (Refs #10282, Refs #9123,
//! Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_store::canonical_cbor::{Value, encode_canonical};
use id_store::id_shape::{ContentId, HashProfile};
use id_store::signed_envelope::{MAX_LABEL_BYTES, PayloadId};
use id_store::stream_record::{
    ChunkRecord, ChunkRecordId, NamespaceId, StreamDescriptor, StreamLifecycle, StreamState,
    TerminalKind, TerminalRecord,
};
use id_store::stream_subscribe::{
    Delivery, ResolutionView, SUBSCRIBE_FORMAT_VERSION, StreamCursor, StreamSubscription,
    SubscribeError, SubscriberContext, TerminalOutcome,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn raw_profile() -> HashProfile {
    HashProfile::from_token("raw-blake3-256").expect("raw-blake3-256 profile exists")
}

fn sample_content_id(byte: u8) -> ContentId {
    ContentId::new(raw_profile(), [byte; 32])
}

fn build_stream(
    key: &SigningKey,
    ns_byte: u8,
    tenant: &[u8],
    chunks: usize,
) -> (StreamLifecycle, Vec<ChunkRecord>, SubscriberContext) {
    let ns = NamespaceId::new([ns_byte; 32]);
    let desc = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        1_735_585_958,
    )
    .expect("open descriptor");
    let stream_id = desc.stream_id;
    let mut lifecycle = StreamLifecycle::new(desc, tenant.to_vec(), None).expect("new lifecycle");
    let mut records = Vec::with_capacity(chunks);
    let mut prev: Option<ChunkRecordId> = None;

    for idx in 0..chunks {
        let seq = u64::try_from(idx).expect("chunk index fits u64");
        let payload =
            PayloadId::of(raw_profile(), format!("chunk-{idx}").as_bytes()).expect("payload id");
        let rec = ChunkRecord::unsigned(
            stream_id,
            tenant.to_vec(),
            seq,
            prev,
            &payload,
            "application/octet-stream",
        )
        .expect("unsigned chunk")
        .sign(key)
        .expect("sign chunk");
        let rec_id = rec.record_id().expect("record id");
        lifecycle.append_chunk(&rec).expect("append chunk");
        prev = Some(rec_id);
        records.push(rec);
    }

    let ctx = SubscriberContext::new(tenant.to_vec(), ns).expect("subscriber context");
    (lifecycle, records, ctx)
}

#[test]
fn offline_replay_cursor_genesis_discipline_and_canonical_cbor_roundtrip() {
    let genesis = StreamCursor::genesis();
    assert!(genesis.is_genesis());
    assert_eq!(genesis.sequence(), 0);
    assert_eq!(genesis.record_id(), None);

    let genesis_bytes = genesis.canonical_bytes().expect("encode genesis");
    assert_eq!(
        StreamCursor::decode(&genesis_bytes).expect("decode genesis"),
        genesis
    );

    let rec_id = ChunkRecordId::from_content_id(sample_content_id(0x42));
    // Genesis discipline: seq 0 with record_id and seq > 0 without record_id both fail.
    assert!(matches!(
        StreamCursor::new(0, Some(rec_id)),
        Err(SubscribeError::Malformed(_))
    ));
    assert!(matches!(
        StreamCursor::new(1, None),
        Err(SubscribeError::Malformed(_))
    ));

    let advanced = StreamCursor::new(3, Some(rec_id)).expect("valid cursor");
    let advanced_bytes = advanced.canonical_bytes().expect("encode advanced");
    assert_eq!(
        StreamCursor::decode(&advanced_bytes).expect("decode advanced"),
        advanced
    );

    // Unsupported version and unknown critical field rejected on decode.
    let bad_ver = encode_canonical(&Value::Map(vec![
        (
            Value::Text(String::from("v")),
            Value::UInt(SUBSCRIBE_FORMAT_VERSION + 1),
        ),
        (Value::Text(String::from("sequence")), Value::UInt(0)),
    ]))
    .expect("encode bad version");
    assert!(matches!(
        StreamCursor::decode(&bad_ver),
        Err(SubscribeError::Malformed(_))
    ));

    let extra_field = encode_canonical(&Value::Map(vec![
        (
            Value::Text(String::from("v")),
            Value::UInt(SUBSCRIBE_FORMAT_VERSION),
        ),
        (Value::Text(String::from("sequence")), Value::UInt(0)),
        (Value::Text(String::from("injected")), Value::UInt(1)),
    ]))
    .expect("encode extra field");
    assert!(matches!(
        StreamCursor::decode(&extra_field),
        Err(SubscribeError::Malformed(_))
    ));
}

#[test]
fn offline_replay_paged_delivery_and_cursor_resume_continuity() {
    let key = signing_key(1);
    let (lifecycle, records, ctx) = build_stream(&key, 0x11, b"tenant-alpha", 5);

    let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), true)
        .expect("subscribe");
    assert_eq!(sub.head(), 5);
    assert_eq!(sub.lag(), 5);
    assert!(!sub.is_caught_up());

    // Zero max_items rejected cleanly without advancing cursor.
    assert_eq!(sub.poll(0, true), Err(SubscribeError::InvalidMaxItems));
    assert_eq!(sub.position(), StreamCursor::genesis());

    // Page 1: chunks 0, 1 (truncated = true).
    let p1 = sub.poll(2, true).expect("page 1");
    assert_eq!(p1.chunk_count(), 2);
    assert!(p1.truncated());
    assert!(!p1.has_heartbeat());
    assert_eq!(p1.next_cursor().sequence(), 2);

    // Resume a fresh subscription from p1.next_cursor() over a pruned retention floor (retained_from = 2).
    let mut resumed =
        StreamSubscription::resume(&lifecycle, &records[2..], 2, ctx, true, p1.next_cursor())
            .expect("resume at seq 2");
    assert_eq!(resumed.lag(), 3);

    // Deliver remaining 3 chunks + live heartbeat in one page of max_items = 4.
    let p2 = resumed.poll(4, true).expect("page 2");
    assert_eq!(p2.chunk_count(), 3);
    assert!(!p2.truncated());
    assert!(p2.has_heartbeat());
    assert_eq!(p2.next_cursor().sequence(), 5);
    assert!(resumed.is_caught_up());
    assert_eq!(resumed.lag(), 0);
}

#[test]
fn offline_replay_cursor_mismatch_ahead_and_expired_rejected() {
    let key = signing_key(2);
    let (lifecycle, records, ctx) = build_stream(&key, 0x22, b"tenant-beta", 4);

    // Forged record ID at sequence 2 -> CursorMismatch.
    let forged = StreamCursor::new(
        2,
        Some(ChunkRecordId::from_content_id(sample_content_id(0xee))),
    )
    .expect("forged cursor");
    assert_eq!(
        StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), true, forged).unwrap_err(),
        SubscribeError::CursorMismatch { sequence: 2 }
    );

    // Cursor past chain head -> CursorAhead.
    let ahead = StreamCursor::new(
        5,
        Some(ChunkRecordId::from_content_id(sample_content_id(0xaa))),
    )
    .expect("ahead cursor");
    assert_eq!(
        StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), true, ahead).unwrap_err(),
        SubscribeError::CursorAhead { head: 4 }
    );

    // Cursor below retention floor -> CursorExpired.
    let r0_id = records[0].record_id().expect("r0 id");
    let expired_cursor = StreamCursor::new(1, Some(r0_id)).expect("seq 1 cursor");
    assert_eq!(
        StreamSubscription::resume(&lifecycle, &records[2..], 2, ctx, true, expired_cursor)
            .unwrap_err(),
        SubscribeError::CursorExpired { retained_from: 2 }
    );
}

#[test]
fn offline_replay_refresh_enforces_prefix_continuity_and_retention_expiry() {
    let key = signing_key(3);
    let (lifecycle, records, ctx) = build_stream(&key, 0x33, b"tenant-gamma", 3);

    let mut sub =
        StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true).expect("subscribe");
    let _p1 = sub.poll(1, true).expect("consume chunk 0");
    assert_eq!(sub.position().sequence(), 1);

    // A rolled-back lifecycle with fewer chunks (head 1 < previously accepted head 3)
    // must be rejected as ChainMismatch and leave the subscription untouched.
    let ns = NamespaceId::new([0x33; 32]);
    let rollback_desc = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        1_735_585_958,
    )
    .expect("same descriptor");
    let mut rollback_lc = StreamLifecycle::new(rollback_desc, b"tenant-gamma".to_vec(), None)
        .expect("rollback lifecycle");
    rollback_lc.append_chunk(&records[0]).expect("append r0");
    assert_eq!(
        sub.refresh(&rollback_lc, &records[..1], 0),
        Err(SubscribeError::ChainMismatch { sequence: 3 })
    );
    assert_eq!(sub.head(), 3);
    assert!(!sub.is_expired());

    // Pruning retention floor past sub.position (seq 1 < retained_from 2) marks subscription expired.
    assert_eq!(
        sub.refresh(&lifecycle, &records[2..], 2),
        Err(SubscribeError::CursorExpired { retained_from: 2 })
    );
    assert!(sub.is_expired());
    assert_eq!(
        sub.poll(1, true),
        Err(SubscribeError::CursorExpired { retained_from: 2 })
    );
}

#[test]
fn offline_replay_fold_rejects_tampered_signature_and_broken_prev_link() {
    let key = signing_key(4);
    let (lifecycle, records, ctx) = build_stream(&key, 0x44, b"tenant-delta", 2);

    // Tamper signature byte on chunk 1: record_id() changes or verify_signature() fails.
    let mut tampered = records.clone();
    tampered[1].signature[0] ^= 0xff;
    assert!(StreamSubscription::subscribe(&lifecycle, &tampered, 0, ctx.clone(), true).is_err());

    // Truncated retained slice (missing chunk 1) rejected as ChainMismatch.
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &records[..1], 0, ctx.clone(), true).unwrap_err(),
        SubscribeError::ChainMismatch { sequence: 1 }
    );

    // Broken prev_record_id on chunk 1 rejected as ChainMismatch.
    let mut broken_prev = records;
    broken_prev[1].prev_record_id = None;
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &broken_prev, 0, ctx, true).unwrap_err(),
        SubscribeError::ChainMismatch { sequence: 1 }
    );
}

#[test]
fn offline_replay_namespace_and_tenant_scope_isolation() {
    let key = signing_key(5);
    let (lifecycle, records, _ctx) = build_stream(&key, 0x55, b"tenant-one", 2);

    // Empty and over-bound tenant scopes rejected by SubscriberContext::new.
    assert!(matches!(
        SubscriberContext::new(Vec::new(), NamespaceId::new([0x55; 32])),
        Err(SubscribeError::Malformed(_))
    ));
    assert!(matches!(
        SubscriberContext::new(
            vec![b'x'; MAX_LABEL_BYTES + 1],
            NamespaceId::new([0x55; 32])
        ),
        Err(SubscribeError::Malformed(_))
    ));

    // Wrong namespace rejected as ScopeMismatch.
    let wrong_ns = SubscriberContext::new(b"tenant-one".to_vec(), NamespaceId::new([0x99; 32]))
        .expect("wrong ns ctx");
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &records, 0, wrong_ns, true).unwrap_err(),
        SubscribeError::ScopeMismatch
    );

    // Right namespace but wrong tenant scope rejected as ScopeMismatch.
    let wrong_tenant = SubscriberContext::new(b"tenant-two".to_vec(), NamespaceId::new([0x55; 32]))
        .expect("wrong tenant ctx");
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &records, 0, wrong_tenant, true).unwrap_err(),
        SubscribeError::ScopeMismatch
    );
}

#[test]
fn offline_replay_authorization_revocation_on_poll_and_resolve_target() {
    let key = signing_key(6);
    let (mut lifecycle, records, ctx) = build_stream(&key, 0x66, b"tenant-auth", 2);

    // Denied subscribe returns Unauthorized.
    assert_eq!(
        StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), false).unwrap_err(),
        SubscribeError::Unauthorized
    );

    let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true)
        .expect("authorized subscribe");

    // Live resolve_target succeeds when authorized and fails when revoked.
    assert!(matches!(
        sub.resolve_target(true),
        Ok(ResolutionView::Live {
            state: StreamState::Open,
            ..
        })
    ));
    assert_eq!(sub.resolve_target(false), Err(SubscribeError::Unauthorized));

    // Revocation mid-stream blocks poll without advancing cursor.
    let p1 = sub.poll(1, true).expect("first chunk authorized");
    assert_eq!(p1.next_cursor().sequence(), 1);
    assert_eq!(sub.poll(1, false), Err(SubscribeError::Unauthorized));
    assert_eq!(sub.position().sequence(), 1);

    // Complete stream, refresh, and verify revoked caller cannot resolve the final target.
    let final_id = sample_content_id(0x77);
    let done = TerminalRecord::unsigned(
        TerminalKind::Completed,
        lifecycle.descriptor().stream_id,
        Some(final_id),
    )
    .expect("unsigned completion")
    .sign(&key)
    .expect("sign completion");
    lifecycle.begin_finalize().expect("begin finalize");
    lifecycle.complete(done).expect("complete stream");
    sub.refresh(&lifecycle, &records, 0)
        .expect("refresh completed");

    assert_eq!(sub.resolve_target(false), Err(SubscribeError::Unauthorized));
    assert_eq!(
        sub.resolve_target(true),
        Ok(ResolutionView::Completed { final_id })
    );
}

#[test]
fn offline_replay_terminal_completion_abort_and_cancel_ordering() {
    let key = signing_key(7);
    let (mut lifecycle, records, ctx) = build_stream(&key, 0x77, b"tenant-term", 2);
    let final_id = sample_content_id(0x88);
    let done = TerminalRecord::unsigned(
        TerminalKind::Completed,
        lifecycle.descriptor().stream_id,
        Some(final_id),
    )
    .expect("unsigned completion")
    .sign(&key)
    .expect("sign completion");
    lifecycle.begin_finalize().expect("begin finalize");
    lifecycle.complete(done).expect("complete");

    // Chunks must be delivered BEFORE Terminal::Completed when max_items splits pages.
    let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), true)
        .expect("subscribe completed");
    let first_page = sub.poll(1, true).expect("first chunk page");
    assert_eq!(first_page.chunk_count(), 1);
    assert!(first_page.truncated());
    assert!(!first_page.is_terminal());

    let final_page = sub.poll(2, true).expect("final page");
    assert_eq!(final_page.chunk_count(), 1);
    assert!(!final_page.truncated());
    assert_eq!(
        final_page.terminal(),
        Some(TerminalOutcome::Completed { final_id })
    );
    assert!(matches!(
        final_page.events().last(),
        Some(Delivery::Terminal {
            outcome: TerminalOutcome::Completed { final_id: id }
        }) if *id == final_id
    ));
    assert!(sub.is_terminal_delivered());
    assert_eq!(sub.poll(1, true), Err(SubscribeError::AlreadyTerminal));

    // Aborted stream delivers TerminalOutcome::Aborted with no final content.
    let (mut abort_lc, abort_recs, abort_ctx) = build_stream(&key, 0x78, b"tenant-abort", 1);
    let abort_rec =
        TerminalRecord::unsigned(TerminalKind::Aborted, abort_lc.descriptor().stream_id, None)
            .expect("unsigned abort")
            .sign(&key)
            .expect("sign abort");
    abort_lc.abort(abort_rec).expect("abort");
    let mut abort_sub = StreamSubscription::subscribe(&abort_lc, &abort_recs, 0, abort_ctx, true)
        .expect("subscribe aborted");
    let abort_page = abort_sub.poll(4, true).expect("abort page");
    assert_eq!(abort_page.chunk_count(), 1);
    assert_eq!(abort_page.terminal(), Some(TerminalOutcome::Aborted));
    assert_eq!(
        abort_sub.poll(1, true),
        Err(SubscribeError::AlreadyTerminal)
    );

    // Explicit cancel emits TerminalOutcome::Cancelled and rejects subsequent polls.
    let (live_lc, live_recs, _) = build_stream(&key, 0x77, b"tenant-term", 2);
    let mut cancel_sub =
        StreamSubscription::subscribe(&live_lc, &live_recs, 0, ctx, true).expect("subscribe live");
    cancel_sub.cancel();
    let cancel_page = cancel_sub.poll(4, true).expect("cancel page");
    assert_eq!(cancel_page.chunk_count(), 0);
    assert_eq!(cancel_page.terminal(), Some(TerminalOutcome::Cancelled));
    assert_eq!(
        cancel_sub.poll(1, true),
        Err(SubscribeError::AlreadyTerminal)
    );
}
