//! Pass-5 property-based audit tests for `id_store::stream_subscribe`
//! (Refs #10282, Refs #10274, Refs #10246).
//!
//! Covers:
//! - `StreamCursor` genesis discipline, canonical CBOR roundtrip, and
//!   rejection of unknown fields or unsupported format versions with
//!   `SubscribeError::Malformed`.
//! - Multi-chunk paged delivery (`max_items`), lag/caught-up accounting,
//!   exact-suffix `StreamSubscription::resume`, and fail-closed rejection of
//!   forged cursor record IDs (`SubscribeError::CursorMismatch`).
//! - Terminal transitions (`Completed`, `Aborted`, `Expired`), per-call
//!   authorization re-checks on `poll` and `resolve_target`, post-terminal
//!   `AlreadyTerminal`, retention-floor pruning (`CursorExpired`), and
//!   diverging-branch continuity rejection (`ChainMismatch`) leaving prior
//!   subscription state untouched.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_store::canonical_cbor::{Value, encode_canonical};
use id_store::id_shape::{ContentId, HashProfile};
use id_store::signed_envelope::PayloadId;
use id_store::stream_record::{
    AppendOutcome, ChunkRecord, ChunkRecordId, NamespaceId, StreamDescriptor, StreamLifecycle,
    TerminalKind, TerminalRecord,
};
use id_store::stream_subscribe::{
    Delivery, ResolutionView, SUBSCRIBE_FORMAT_VERSION, StreamCursor, StreamSubscription,
    SubscribeError, SubscriberContext, TerminalOutcome,
};
use proptest::prelude::*;

const MEDIA: &str = "application/octet-stream";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn content_id(seed: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [seed; 32])
}

fn make_lifecycle(
    ns_byte: u8,
    creator_seed: u8,
    scope: &[u8],
) -> Result<StreamLifecycle, TestCaseError> {
    let key = signing_key(creator_seed);
    let desc = StreamDescriptor::open(
        NamespaceId::new([ns_byte; 32]),
        MEDIA,
        key.verifying_key().to_bytes(),
        1_700_000_000,
    )
    .map_err(|err| TestCaseError::fail(format!("StreamDescriptor::open failed: {err:?}")))?;
    StreamLifecycle::new(desc, scope.to_vec(), None)
        .map_err(|err| TestCaseError::fail(format!("StreamLifecycle::new failed: {err:?}")))
}

fn append_signed_chunks(
    stream: &mut StreamLifecycle,
    creator_seed: u8,
    scope: &[u8],
    count: usize,
    tag: u8,
) -> Result<Vec<ChunkRecord>, TestCaseError> {
    let key = signing_key(creator_seed);
    let mut records = Vec::with_capacity(count);
    for idx in 0..count {
        let payload = [tag, u8::try_from(idx).unwrap_or(u8::MAX)];
        let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload)
            .map_err(|err| TestCaseError::fail(format!("PayloadId::of failed: {err:?}")))?;
        let record = ChunkRecord::unsigned(
            stream.descriptor().stream_id,
            scope.to_vec(),
            stream.descriptor().current_seq,
            stream.last_record_id(),
            &payload_id,
            MEDIA,
        )
        .map_err(|err| TestCaseError::fail(format!("ChunkRecord::unsigned failed: {err:?}")))?
        .sign(&key)
        .map_err(|err| TestCaseError::fail(format!("ChunkRecord::sign failed: {err:?}")))?;
        let outcome = stream
            .append_chunk(&record)
            .map_err(|err| TestCaseError::fail(format!("append_chunk failed: {err:?}")))?;
        if outcome != AppendOutcome::Appended {
            return Err(TestCaseError::fail("expected AppendOutcome::Appended"));
        }
        records.push(record);
    }
    Ok(records)
}

fn sign_terminal(
    stream: &StreamLifecycle,
    kind: TerminalKind,
    creator_seed: u8,
    final_id: Option<ContentId>,
) -> Result<TerminalRecord, TestCaseError> {
    let key = signing_key(creator_seed);
    TerminalRecord::unsigned(kind, stream.descriptor().stream_id, final_id)
        .map_err(|err| TestCaseError::fail(format!("TerminalRecord::unsigned failed: {err:?}")))?
        .sign(&key)
        .map_err(|err| TestCaseError::fail(format!("TerminalRecord::sign failed: {err:?}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `StreamCursor` canonical CBOR roundtrips losslessly, enforces the
    /// genesis discipline, and rejects unknown fields or bad versions with
    /// `SubscribeError::Malformed` (`class() == "malformed"`).
    #[test]
    fn prop_cursor_cbor_roundtrip_and_malformed_rejection(
        seq in 1u64..=10_000u64,
        digest_byte in any::<u8>(),
        bad_version in 2u64..=100u64,
    ) {
        let rec_id = ChunkRecordId::from_content_id(content_id(digest_byte));
        let cursor = StreamCursor::new(seq, Some(rec_id))
            .map_err(|err| TestCaseError::fail(format!("StreamCursor::new failed: {err}")))?;
        let bytes = cursor
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;
        let decoded = StreamCursor::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("StreamCursor::decode failed: {err}")))?;
        prop_assert_eq!(decoded, cursor);

        // Unsupported format version fails closed as Malformed.
        let bad_ver_val = Value::Map(vec![
            (Value::Text("v".to_owned()), Value::UInt(bad_version)),
            (Value::Text("sequence".to_owned()), Value::UInt(0)),
        ]);
        let bad_ver_bytes = encode_canonical(&bad_ver_val)
            .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err:?}")))?;
        let bad_ver_err = StreamCursor::decode(&bad_ver_bytes)
            .err()
            .ok_or_else(|| TestCaseError::fail("expected bad version error"))?;
        prop_assert_eq!(bad_ver_err.class(), "malformed");

        // Unknown critical field fails closed as Malformed.
        let unknown_field_val = Value::Map(vec![
            (
                Value::Text("v".to_owned()),
                Value::UInt(SUBSCRIBE_FORMAT_VERSION),
            ),
            (Value::Text("sequence".to_owned()), Value::UInt(0)),
            (Value::Text("extra".to_owned()), Value::UInt(1)),
        ]);
        let unknown_err = StreamCursor::from_value(&unknown_field_val)
            .err()
            .ok_or_else(|| TestCaseError::fail("expected unknown field error"))?;
        prop_assert_eq!(unknown_err.class(), "malformed");
    }

    /// Paging respects `max_items`, maintains exact `lag()`/`is_caught_up()`
    /// accounting, delivers the exact suffix on `resume`, and rejects forged
    /// cursor record IDs with `SubscribeError::CursorMismatch`.
    #[test]
    fn prop_paged_delivery_exact_suffix_resume_and_forged_cursor_rejection(
        ns_byte in 1u8..=200u8,
        creator_seed in 1u8..=200u8,
        chunk_count in 2usize..=6usize,
        max_items in 1usize..=4usize,
    ) {
        let scope = b"tenant-pass5";
        let mut lifecycle = make_lifecycle(ns_byte, creator_seed, scope)?;
        let records = append_signed_chunks(&mut lifecycle, creator_seed, scope, chunk_count, 1)?;
        let ctx = SubscriberContext::new(scope.to_vec(), NamespaceId::new([ns_byte; 32]))
            .map_err(|err| TestCaseError::fail(format!("SubscriberContext::new failed: {err}")))?;

        let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), true)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;
        prop_assert_eq!(sub.head(), u64::try_from(chunk_count).unwrap_or(u64::MAX));
        prop_assert_eq!(sub.lag(), sub.head());
        prop_assert!(!sub.is_caught_up());

        let mut delivered_seqs = Vec::new();
        let mut first_resume_cursor = None;
        loop {
            let page = sub
                .poll(max_items, true)
                .map_err(|err| TestCaseError::fail(format!("poll failed: {err}")))?;
            prop_assert!(page.chunk_count() <= max_items);
            prop_assert_eq!(page.truncated(), !sub.is_caught_up());
            prop_assert_eq!(sub.lag(), sub.head() - sub.position().sequence());
            for ev in page.events() {
                if let Delivery::Chunk { sequence, .. } = ev {
                    delivered_seqs.push(*sequence);
                }
            }
            if first_resume_cursor.is_none() {
                first_resume_cursor = Some(page.next_cursor());
            }
            if !page.truncated() {
                prop_assert!(page.has_heartbeat());
                break;
            }
        }
        let expected_all: Vec<u64> = (0..u64::try_from(chunk_count).unwrap_or(0)).collect();
        prop_assert_eq!(delivered_seqs, expected_all);

        // Resuming from the first page's next_cursor delivers the exact suffix.
        let resume_cursor = first_resume_cursor
            .ok_or_else(|| TestCaseError::fail("expected first_resume_cursor"))?;
        let mut resumed =
            StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), true, resume_cursor)
                .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;
        let mut suffix_seqs = Vec::new();
        loop {
            let page = resumed
                .poll(max_items, true)
                .map_err(|err| TestCaseError::fail(format!("resumed poll failed: {err}")))?;
            for ev in page.events() {
                if let Delivery::Chunk { sequence, .. } = ev {
                    suffix_seqs.push(*sequence);
                }
            }
            if !page.truncated() {
                break;
            }
        }
        let expected_suffix: Vec<u64> =
            (resume_cursor.sequence()..u64::try_from(chunk_count).unwrap_or(0)).collect();
        prop_assert_eq!(suffix_seqs, expected_suffix);

        // Forging the record ID at sequence 1 must fail closed with CursorMismatch.
        let forged_id = ChunkRecordId::from_content_id(content_id(ns_byte.wrapping_add(77)));
        let forged_cursor = StreamCursor::new(1, Some(forged_id))
            .map_err(|err| TestCaseError::fail(format!("forged cursor failed: {err}")))?;
        let mismatch = StreamSubscription::resume(&lifecycle, &records, 0, ctx, true, forged_cursor);
        let matched = matches!(
            mismatch,
            Err(SubscribeError::CursorMismatch { sequence: 1 })
        );
        prop_assert!(matched);
    }

    /// Terminal completion/abort/expiry deliver remaining chunks before the
    /// terminal outcome, re-check authorization on `resolve_target` and `poll`,
    /// reject post-terminal polls with `AlreadyTerminal`, and reject both
    /// diverging refreshes (`ChainMismatch`) and over-pruned floors (`CursorExpired`).
    #[test]
    fn prop_terminal_resolution_auth_revocation_and_refresh_guards(
        ns_byte in 1u8..=200u8,
        creator_seed in 1u8..=200u8,
        terminal_mode in 0u8..=2u8,
    ) {
        let scope = b"tenant-term";
        let mut lifecycle = make_lifecycle(ns_byte, creator_seed, scope)?;
        let records = append_signed_chunks(&mut lifecycle, creator_seed, scope, 2, 10)?;
        let ctx = SubscriberContext::new(scope.to_vec(), NamespaceId::new([ns_byte; 32]))
            .map_err(|err| TestCaseError::fail(format!("SubscriberContext::new failed: {err}")))?;

        let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;

        // A diverging branch with the same stream_id must fail refresh with
        // ChainMismatch and leave the subscription untouched.
        let mut diverging = make_lifecycle(ns_byte, creator_seed, scope)?;
        let diverging_records =
            append_signed_chunks(&mut diverging, creator_seed, scope, 2, 99)?;
        let diverge_err = sub.refresh(&diverging, &diverging_records, 0);
        let matched = matches!(diverge_err, Err(SubscribeError::ChainMismatch { .. }));
        prop_assert!(matched);
        prop_assert!(!sub.is_expired());

        // Transition to terminal state.
        let final_cid = content_id(ns_byte.wrapping_add(5));
        let expected_outcome = match terminal_mode {
            0 => {
                lifecycle
                    .begin_finalize()
                    .map_err(|err| TestCaseError::fail(format!("begin_finalize: {err:?}")))?;
                let term = sign_terminal(
                    &lifecycle,
                    TerminalKind::Completed,
                    creator_seed,
                    Some(final_cid),
                )?;
                lifecycle
                    .complete(term)
                    .map_err(|err| TestCaseError::fail(format!("complete: {err:?}")))?;
                TerminalOutcome::Completed {
                    final_id: final_cid,
                }
            }
            1 => {
                let term =
                    sign_terminal(&lifecycle, TerminalKind::Aborted, creator_seed, None)?;
                lifecycle
                    .abort(term)
                    .map_err(|err| TestCaseError::fail(format!("abort: {err:?}")))?;
                TerminalOutcome::Aborted
            }
            _ => {
                let term =
                    sign_terminal(&lifecycle, TerminalKind::Expired, creator_seed, None)?;
                lifecycle
                    .expire(term)
                    .map_err(|err| TestCaseError::fail(format!("expire: {err:?}")))?;
                TerminalOutcome::Expired
            }
        };

        sub.refresh(&lifecycle, &records, 0)
            .map_err(|err| TestCaseError::fail(format!("refresh terminal failed: {err}")))?;

        // Revoked authorization fails closed on both poll and resolve_target.
        prop_assert!(matches!(
            sub.poll(4, false),
            Err(SubscribeError::Unauthorized)
        ));
        prop_assert!(matches!(
            sub.resolve_target(false),
            Err(SubscribeError::Unauthorized)
        ));

        let resolved = sub
            .resolve_target(true)
            .map_err(|err| TestCaseError::fail(format!("resolve_target(true) failed: {err}")))?;
        if terminal_mode == 0 {
            prop_assert_eq!(resolved, ResolutionView::Completed { final_id: final_cid });
        } else {
            let matched = matches!(resolved, ResolutionView::Live { .. });
            prop_assert!(matched);
        }

        // Poll delivers both chunks followed by the terminal outcome.
        let final_page = sub
            .poll(4, true)
            .map_err(|err| TestCaseError::fail(format!("final poll failed: {err}")))?;
        prop_assert_eq!(final_page.chunk_count(), 2);
        prop_assert!(final_page.is_terminal());
        prop_assert_eq!(final_page.terminal(), Some(expected_outcome));
        prop_assert!(sub.is_terminal_delivered());

        // Polling after terminal delivery returns AlreadyTerminal.
        prop_assert!(matches!(
            sub.poll(1, true),
            Err(SubscribeError::AlreadyTerminal)
        ));

        // Pruning past an unconsumed cursor marks a fresh subscription expired.
        let mut live = make_lifecycle(ns_byte.wrapping_add(1), creator_seed, scope)?;
        let live_records = append_signed_chunks(&mut live, creator_seed, scope, 2, 20)?;
        let live_ctx = SubscriberContext::new(
            scope.to_vec(),
            NamespaceId::new([ns_byte.wrapping_add(1); 32]),
        )
        .map_err(|err| TestCaseError::fail(format!("live ctx failed: {err}")))?;
        let mut expiring_sub =
            StreamSubscription::subscribe(&live, &live_records, 0, live_ctx, true)
                .map_err(|err| TestCaseError::fail(format!("live subscribe failed: {err}")))?;
        let exp_res = expiring_sub.refresh(&live, &live_records[1..], 1);
        let matched = matches!(
            exp_res,
            Err(SubscribeError::CursorExpired { retained_from: 1 })
        );
        prop_assert!(matched);
        prop_assert!(expiring_sub.is_expired());
        let matched = matches!(
            expiring_sub.poll(1, true),
            Err(SubscribeError::CursorExpired { retained_from: 1 })
        );
        prop_assert!(matched);
    }
}
