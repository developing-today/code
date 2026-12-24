//! Cross-module property-based tests for [`id_store::app_graph_sync`],
//! [`id_store::stream_subscribe`], and [`id_store::range`].
//!
//! Covers:
//! - Flagship app graph ID derivation, record parsing, canonicalization, and
//!   fail-closed malformed-input rejection (`app_graph_sync`).
//! - Commutative, idempotent offline replica reconciliation with add-wins
//!   multi-value predicates and deterministic scalar conflict markers
//!   (`app_graph_sync`).
//! - Canonical CBOR `StreamCursor` round-trip and genesis discipline
//!   (`stream_subscribe`).
//! - Signed `StreamLifecycle` / `StreamSubscription` paging, resume suffix
//!   exactness, authorization revocation, tamper rejection, and observable
//!   cancellation (`stream_subscribe`).
//! - `range::Key` 72-byte layout and lexicographic `(author, seq, id)` ordering
//!   (`range`).
//! - End-to-end cross-module bridge from reconciled flagship app triples into
//!   signed stream chunks, resumable CBOR checkpoints, and ordered range-sync
//!   keys.

use ed25519_dalek::SigningKey;
use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, MAX_LINE_BYTES, ParsedTriple,
    ReplicaSnapshot, app_graph_id, parse_app_graph_records, reconcile_app_snapshots,
};
use id_store::id_shape::{ContentId, HashProfile};
use id_store::range::{Id as RangeId, KEY_LEN as RANGE_KEY_LEN, Key as RangeKey};
use id_store::signed_envelope::PayloadId;
use id_store::stream_record::{
    AppendOutcome, ChunkRecord, ChunkRecordId, NamespaceId, StreamDescriptor, StreamLifecycle,
};
use id_store::stream_subscribe::{
    Delivery, ResolutionView, StreamCursor, StreamSubscription, SubscribeError, SubscriberContext,
    TerminalOutcome,
};
use proptest::prelude::*;

const TEST_MEDIA_TYPE: &str = "application/json";
const TEST_CREATED_AT: u64 = 1_700_000_000;

fn app_from_index(idx: usize) -> FlagshipApp {
    FlagshipApp::ALL[idx % FlagshipApp::ALL.len()]
}

fn pack_range_key(author: RangeId, sequence: u64, event_id: RangeId) -> RangeKey {
    let mut key = [0u8; RANGE_KEY_LEN];
    key[0..32].copy_from_slice(&author);
    key[32..40].copy_from_slice(&sequence.to_be_bytes());
    key[40..72].copy_from_slice(&event_id);
    key
}

fn build_signed_stream(
    creator_seed: u8,
    namespace: [u8; 32],
    scope: &[u8],
    payloads: &[Vec<u8>],
) -> Result<(StreamLifecycle, Vec<ChunkRecord>), TestCaseError> {
    let signing_key = SigningKey::from_bytes(&[creator_seed; 32]);
    let creator_pk = signing_key.verifying_key().to_bytes();
    let descriptor = StreamDescriptor::open(
        NamespaceId::new(namespace),
        TEST_MEDIA_TYPE,
        creator_pk,
        TEST_CREATED_AT,
    )
    .map_err(|err| TestCaseError::fail(format!("descriptor open failed: {err}")))?;
    let mut lifecycle = StreamLifecycle::new(descriptor, scope.to_vec(), None)
        .map_err(|err| TestCaseError::fail(format!("lifecycle init failed: {err}")))?;

    let mut records = Vec::with_capacity(payloads.len());
    for payload in payloads {
        let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload)
            .map_err(|err| TestCaseError::fail(format!("payload_id failed: {err}")))?;
        let record = ChunkRecord::unsigned(
            lifecycle.descriptor().stream_id,
            scope.to_vec(),
            lifecycle.descriptor().current_seq,
            lifecycle.last_record_id(),
            &payload_id,
            TEST_MEDIA_TYPE,
        )
        .map_err(|err| TestCaseError::fail(format!("chunk unsigned failed: {err}")))?
        .sign(&signing_key)
        .map_err(|err| TestCaseError::fail(format!("chunk sign failed: {err}")))?;
        let outcome = lifecycle
            .append_chunk(&record)
            .map_err(|err| TestCaseError::fail(format!("append_chunk failed: {err}")))?;
        prop_assert_eq!(outcome, AppendOutcome::Appended);
        records.push(record);
    }

    Ok((lifecycle, records))
}

proptest! {
    #[test]
    fn app_graph_id_and_parse_records_round_trip_and_reject_malformed(
        app_idx in 0usize..4,
        namespace in "[a-z0-9_-]{1,24}",
        subject_suffix in "[a-z0-9_-]{1,20}",
        predicate in "[a-z_]{1,16}",
        val_text in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let app = app_from_index(app_idx);
        let other_app = app_from_index(app_idx + 1);

        let graph_id = app_graph_id(app, &namespace);
        prop_assert_eq!(graph_id, app_graph_id(app, &namespace));
        prop_assert_ne!(graph_id, app_graph_id(other_app, &namespace));
        let graph_as_range_id: RangeId = *graph_id.as_bytes();
        prop_assert_eq!(graph_as_range_id.len(), 32);

        let subject = format!("{}{}", app.prefix(), subject_suffix);
        let json_obj = serde_json::to_string(&val_text)
            .map_err(|err| TestCaseError::fail(format!("json encode failed: {err}")))?;
        let line = format!("{subject}\t{predicate}\t{json_obj}");
        let raw_with_dups = format!("\n{line}\n\n{line}\n");

        let parsed = parse_app_graph_records(app, &raw_with_dups)
            .map_err(|err| TestCaseError::fail(format!("valid parse failed: {err}")))?;
        prop_assert_eq!(parsed.len(), 1);
        prop_assert_eq!(&parsed[0].subject, &subject);
        prop_assert_eq!(&parsed[0].predicate, &predicate);
        prop_assert_eq!(&parsed[0].object_json, &json_obj);

        let empty_parsed = parse_app_graph_records(app, "  GRAPH_EXPORT empty  ")
            .map_err(|err| TestCaseError::fail(format!("empty export parse failed: {err}")))?;
        prop_assert!(empty_parsed.is_empty(), "assertion failed");

        let wrong_prefix = format!("{}{subject_suffix}\t{predicate}\t{json_obj}", other_app.prefix());
        let mismatch = parse_app_graph_records(app, &wrong_prefix);
        prop_assert!(matches!(mismatch, Err(AppGraphSyncError::NamespaceMismatch { .. })), "assertion failed");

        let bad_fields = format!("{subject}\t{predicate}");
        prop_assert!(matches!(
            parse_app_graph_records(app, &bad_fields),
            Err(AppGraphSyncError::BadFieldCount { line: 1 })
        ), "assertion failed");

        let empty_field = format!("{subject}\t\t{json_obj}");
        prop_assert!(matches!(
            parse_app_graph_records(app, &empty_field),
            Err(AppGraphSyncError::EmptyField { line: 1 })
        ), "assertion failed");

        let ctrl_line = format!("{subject}\t{predicate}\t\"bad\x07ctrl\"");
        prop_assert!(matches!(
            parse_app_graph_records(app, &ctrl_line),
            Err(AppGraphSyncError::ControlChar { line: 1 })
        ), "assertion failed");

        let bad_json = format!("{subject}\t{predicate}\t{{not-json");
        prop_assert!(matches!(
            parse_app_graph_records(app, &bad_json),
            Err(AppGraphSyncError::InvalidJson { line: 1, .. })
        ), "assertion failed");

        let oversized_val = "x".repeat(MAX_LINE_BYTES);
        let oversized_line = format!("{subject}\t{predicate}\t\"{oversized_val}\"");
        prop_assert!(matches!(
            parse_app_graph_records(app, &oversized_line),
            Err(AppGraphSyncError::LineTooLong { line: 1 })
        ), "assertion failed");
    }

    #[test]
    fn reconcile_app_snapshots_is_commutative_idempotent_and_marks_conflicts(
        app_idx in 0usize..4,
        subject_suffix in "[a-z0-9_-]{1,16}",
        replica_a in "rep-[a-z0-9]{1,8}",
        replica_b in "rep-[a-z0-9]{1,8}",
        clock_a in 0u64..1000,
        clock_b in 0u64..1000,
        val_a in "[a-z0-9]{1,12}",
        val_b in "[a-z0-9]{1,12}",
        tag_a in "[a-z0-9]{1,10}",
        tag_b in "[a-z0-9]{1,10}",
    ) {
        let app = app_from_index(app_idx);
        let subject = format!("{}{}", app.prefix(), subject_suffix);
        let json_a = serde_json::to_string(&val_a)
            .map_err(|err| TestCaseError::fail(format!("json_a failed: {err}")))?;
        let json_b = serde_json::to_string(&val_b)
            .map_err(|err| TestCaseError::fail(format!("json_b failed: {err}")))?;
        let tag_json_a = serde_json::to_string(&tag_a)
            .map_err(|err| TestCaseError::fail(format!("tag_json_a failed: {err}")))?;
        let tag_json_b = serde_json::to_string(&tag_b)
            .map_err(|err| TestCaseError::fail(format!("tag_json_b failed: {err}")))?;

        let snap_a = ReplicaSnapshot {
            replica_id: replica_a.clone(),
            logical_clock: clock_a,
            triples: vec![
                ParsedTriple {
                    subject: subject.clone(),
                    predicate: "title".to_owned(),
                    object_json: json_a.clone(),
                },
                ParsedTriple {
                    subject: subject.clone(),
                    predicate: "tagged".to_owned(),
                    object_json: tag_json_a.clone(),
                },
            ],
        };
        let snap_b = ReplicaSnapshot {
            replica_id: replica_b.clone(),
            logical_clock: clock_b,
            triples: vec![
                ParsedTriple {
                    subject: subject.clone(),
                    predicate: "title".to_owned(),
                    object_json: json_b.clone(),
                },
                ParsedTriple {
                    subject: subject.clone(),
                    predicate: "tagged".to_owned(),
                    object_json: tag_json_b.clone(),
                },
            ],
        };

        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(&ab, &ba);

        let self_reconciled = reconcile_app_snapshots(app, &snap_a, &snap_a);
        prop_assert!(self_reconciled.conflicts.is_empty(), "assertion failed");
        prop_assert_eq!(self_reconciled.triples.len(), 2);

        let has_tag_a = ab
            .triples
            .iter()
            .any(|t| t.predicate == "tagged" && t.object_json == tag_json_a);
        let has_tag_b = ab
            .triples
            .iter()
            .any(|t| t.predicate == "tagged" && t.object_json == tag_json_b);
        prop_assert!(has_tag_a && has_tag_b, "assertion failed");

        if json_a == json_b {
            prop_assert!(ab.conflicts.is_empty(), "assertion failed");
            prop_assert!(!ab.triples.iter().any(|t| t.predicate == CONFLICT_PREDICATE), "assertion failed");
        } else {
            prop_assert_eq!(ab.conflicts.len(), 1);
            let conflict_markers = ab
                .triples
                .iter()
                .filter(|t| t.predicate == CONFLICT_PREDICATE)
                .count();
            prop_assert_eq!(conflict_markers, 1);

            let expected_winner = if (clock_a, json_a.as_str(), replica_a.as_str())
                >= (clock_b, json_b.as_str(), replica_b.as_str())
            {
                &json_a
            } else {
                &json_b
            };
            prop_assert_eq!(&ab.conflicts[0].winning_value, expected_winner);
        }
    }

    #[test]
    fn stream_cursor_cbor_round_trip_and_genesis_discipline(
        sequence in 1u64..=u64::MAX,
        digest in prop::array::uniform32(any::<u8>()),
    ) {
        let genesis = StreamCursor::genesis();
        prop_assert_eq!(genesis.sequence(), 0);
        prop_assert_eq!(genesis.record_id(), None);
        let genesis_bytes = genesis
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("genesis encode failed: {err}")))?;
        let genesis_decoded = StreamCursor::decode(&genesis_bytes)
            .map_err(|err| TestCaseError::fail(format!("genesis decode failed: {err}")))?;
        prop_assert_eq!(genesis_decoded, genesis);

        let cid = ContentId::new(HashProfile::RawBlake3_256, digest);
        let rid = ChunkRecordId::from_content_id(cid);

        let cursor = StreamCursor::new(sequence, Some(rid))
            .map_err(|err| TestCaseError::fail(format!("cursor new failed: {err}")))?;
        prop_assert_eq!(cursor.sequence(), sequence);
        prop_assert_eq!(cursor.record_id(), Some(rid));
        let encoded = cursor
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("cursor encode failed: {err}")))?;
        prop_assert_eq!(
            &encoded,
            &cursor
                .canonical_bytes()
                .map_err(|err| TestCaseError::fail(format!("second encode failed: {err}")))?
        );
        let decoded = StreamCursor::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("cursor decode failed: {err}")))?;
        prop_assert_eq!(decoded, cursor);

        let bad_genesis = StreamCursor::new(0, Some(rid));
        prop_assert!(matches!(bad_genesis, Err(SubscribeError::Malformed(_))), "assertion failed");
        if let Err(err) = bad_genesis {
            prop_assert_eq!(err.class(), "malformed");
        }

        let bad_nonzero = StreamCursor::new(sequence, None);
        prop_assert!(matches!(bad_nonzero, Err(SubscribeError::Malformed(_))), "assertion failed");
        if let Err(err) = bad_nonzero {
            prop_assert_eq!(err.class(), "malformed");
        }
    }

    #[test]
    fn subscriber_context_and_stream_subscription_paging_resume_auth_invariants(
        creator_seed in any::<u8>(),
        namespace in prop::array::uniform32(any::<u8>()),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        chunk_count in 1usize..=6,
        max_items in 1usize..=4,
        resume_offset in 0usize..=6,
    ) {
        let empty_ctx = SubscriberContext::new(Vec::new(), NamespaceId::new(namespace));
        prop_assert!(matches!(empty_ctx, Err(SubscribeError::Malformed(_))), "assertion failed");

        let ctx = SubscriberContext::new(scope.clone(), NamespaceId::new(namespace))
            .map_err(|err| TestCaseError::fail(format!("context init failed: {err}")))?;

        let payloads: Vec<Vec<u8>> = (0..chunk_count)
            .map(|i| format!("{{\"chunk\":{i}}}").into_bytes())
            .collect();
        let (lifecycle, records) = build_signed_stream(creator_seed, namespace, &scope, &payloads)?;

        let unauth = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), false);
        prop_assert_eq!(unauth.err(), Some(SubscribeError::Unauthorized));

        let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), true)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;
        prop_assert_eq!(sub.poll(0, true).err(), Some(SubscribeError::InvalidMaxItems));
        prop_assert_eq!(sub.poll(max_items, false).err(), Some(SubscribeError::Unauthorized));
        prop_assert_eq!(sub.resolve_target(false).err(), Some(SubscribeError::Unauthorized));
        prop_assert!(matches!(sub.resolve_target(true), Ok(ResolutionView::Live { .. })), "assertion failed");

        let mut delivered_seqs = Vec::new();
        let mut checkpoints = vec![StreamCursor::genesis()];
        let mut saw_heartbeat = false;
        for _ in 0..=chunk_count {
            let page = sub
                .poll(max_items, true)
                .map_err(|err| TestCaseError::fail(format!("poll failed: {err}")))?;
            for event in page.events() {
                match event {
                    Delivery::Chunk {
                        sequence,
                        record_id,
                        ..
                    } => {
                        delivered_seqs.push(*sequence);
                        let cp = StreamCursor::new(*sequence + 1, Some(*record_id))
                            .map_err(|err| TestCaseError::fail(format!("cp build failed: {err}")))?;
                        checkpoints.push(cp);
                    }
                    Delivery::Heartbeat { watermark, .. } => {
                        saw_heartbeat = true;
                        prop_assert_eq!(*watermark, page.next_cursor());
                    }
                    Delivery::Terminal { .. } => {
                        return Err(TestCaseError::fail("unexpected terminal on live stream"));
                    }
                }
            }
            if !page.truncated() {
                break;
            }
        }

        let expected_seqs: Vec<u64> = (0..chunk_count as u64).collect();
        prop_assert_eq!(delivered_seqs, expected_seqs);
        prop_assert!(saw_heartbeat, "assertion failed");

        let resume_idx = resume_offset.min(chunk_count);
        let resume_cursor = checkpoints[resume_idx];
        let mut resumed =
            StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), true, resume_cursor)
                .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;
        let mut suffix_seqs = Vec::new();
        for _ in 0..=chunk_count {
            let page = resumed
                .poll(max_items, true)
                .map_err(|err| TestCaseError::fail(format!("resumed poll failed: {err}")))?;
            for event in page.events() {
                if let Delivery::Chunk { sequence, .. } = event {
                    suffix_seqs.push(*sequence);
                }
            }
            if !page.truncated() {
                break;
            }
        }
        let expected_suffix: Vec<u64> = (resume_idx as u64..chunk_count as u64).collect();
        prop_assert_eq!(suffix_seqs, expected_suffix);

        if resume_idx > 0 {
            let forged_cid = ContentId::of_bytes(HashProfile::RawBlake3_256, b"forged-cursor")
                .map_err(|err| TestCaseError::fail(format!("forged cid failed: {err}")))?;
            let forged = StreamCursor::new(
                resume_idx as u64,
                Some(ChunkRecordId::from_content_id(forged_cid)),
            )
            .map_err(|err| TestCaseError::fail(format!("forged cursor failed: {err}")))?;
            let mismatch = StreamSubscription::resume(&lifecycle, &records, 0, ctx.clone(), true, forged);
            prop_assert_eq!(
                mismatch.err(),
                Some(SubscribeError::CursorMismatch {
                    sequence: resume_idx as u64,
                })
            );
        }

        let ahead_cid = ContentId::of_bytes(HashProfile::RawBlake3_256, b"ahead-cursor")
            .map_err(|err| TestCaseError::fail(format!("ahead cid failed: {err}")))?;
        let ahead = StreamCursor::new(
            (chunk_count as u64) + 1,
            Some(ChunkRecordId::from_content_id(ahead_cid)),
        )
        .map_err(|err| TestCaseError::fail(format!("ahead cursor failed: {err}")))?;
        let ahead_res = StreamSubscription::resume(&lifecycle, &records, 0, ctx, true, ahead);
        prop_assert_eq!(
            ahead_res.err(),
            Some(SubscribeError::CursorAhead {
                head: chunk_count as u64,
            })
        );

        resumed.cancel();
        let cancel_page = resumed
            .poll(1, true)
            .map_err(|err| TestCaseError::fail(format!("cancel poll failed: {err}")))?;
        prop_assert_eq!(cancel_page.terminal(), Some(TerminalOutcome::Cancelled));
        prop_assert_eq!(resumed.poll(1, true).err(), Some(SubscribeError::AlreadyTerminal));
    }

    #[test]
    fn range_key_layout_and_lexicographic_sequence_ordering(
        author in prop::array::uniform32(any::<u8>()),
        seq_a in any::<u64>(),
        seq_b in any::<u64>(),
        id_a in prop::array::uniform32(any::<u8>()),
        id_b in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assert_eq!(RANGE_KEY_LEN, 72);
        let key_a = pack_range_key(author, seq_a, id_a);
        let key_b = pack_range_key(author, seq_b, id_b);

        prop_assert_eq!(&key_a[0..32], &author);
        prop_assert_eq!(&key_a[32..40], &seq_a.to_be_bytes());
        prop_assert_eq!(&key_a[40..72], &id_a);

        if seq_a < seq_b {
            prop_assert!(key_a < key_b, "assertion failed");
        } else if seq_a > seq_b {
            prop_assert!(key_a > key_b, "assertion failed");
        } else {
            prop_assert_eq!(key_a.cmp(&key_b), id_a.cmp(&id_b));
        }
    }

    #[test]
    fn xmod_reconciled_app_graph_stream_checkpoint_and_range_key_bridge(
        app_idx in 0usize..4,
        namespace in "[a-z0-9_-]{1,16}",
        subject_suffix in "[a-z0-9_-]{1,12}",
        val_local in "[a-z0-9]{1,10}",
        val_remote in "[a-z0-9]{1,10}",
        clock_local in 0u64..100,
        clock_remote in 0u64..100,
        creator_seed in any::<u8>(),
    ) {
        let app = app_from_index(app_idx);
        let graph_id = app_graph_id(app, &namespace);
        let graph_bytes: RangeId = *graph_id.as_bytes();
        let subject = format!("{}{}", app.prefix(), subject_suffix);

        let local_raw = format!("{subject}\ttitle\t\"{val_local}\"\n{subject}\tlinks_to\t\"note-a\"\n");
        let remote_raw = format!("{subject}\ttitle\t\"{val_remote}\"\n{subject}\tlinks_to\t\"note-b\"\n");
        let local_triples = parse_app_graph_records(app, &local_raw)
            .map_err(|err| TestCaseError::fail(format!("local parse failed: {err}")))?;
        let remote_triples = parse_app_graph_records(app, &remote_raw)
            .map_err(|err| TestCaseError::fail(format!("remote parse failed: {err}")))?;

        let reconciled = reconcile_app_snapshots(
            app,
            &ReplicaSnapshot {
                replica_id: "replica-local".to_owned(),
                logical_clock: clock_local,
                triples: local_triples,
            },
            &ReplicaSnapshot {
                replica_id: "replica-remote".to_owned(),
                logical_clock: clock_remote,
                triples: remote_triples,
            },
        );
        prop_assert!(!reconciled.triples.is_empty(), "assertion failed");

        let payloads: Vec<Vec<u8>> = reconciled
            .triples
            .iter()
            .map(|t| format!("{}\t{}\t{}", t.subject, t.predicate, t.object_json).into_bytes())
            .collect();
        let scope = app.as_str().as_bytes();
        let (lifecycle, records) = build_signed_stream(creator_seed, graph_bytes, scope, &payloads)?;
        let ctx = SubscriberContext::new(scope.to_vec(), NamespaceId::new(graph_bytes))
            .map_err(|err| TestCaseError::fail(format!("ctx failed: {err}")))?;
        let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), true)
            .map_err(|err| TestCaseError::fail(format!("sub failed: {err}")))?;

        let mut range_keys = Vec::with_capacity(payloads.len());
        let mut final_cursor = StreamCursor::genesis();
        for _ in 0..=payloads.len() {
            let page = sub
                .poll(2, true)
                .map_err(|err| TestCaseError::fail(format!("poll failed: {err}")))?;
            final_cursor = page.next_cursor();
            for event in page.events() {
                if let Delivery::Chunk {
                    sequence,
                    record_id,
                    ..
                } = event
                {
                    let cp = StreamCursor::new(*sequence + 1, Some(*record_id))
                        .map_err(|err| TestCaseError::fail(format!("cp failed: {err}")))?;
                    let cp_bytes = cp
                        .canonical_bytes()
                        .map_err(|err| TestCaseError::fail(format!("cp encode failed: {err}")))?;
                    let event_id: RangeId = *blake3::hash(&cp_bytes).as_bytes();
                    let rk = pack_range_key(graph_bytes, *sequence, event_id);
                    prop_assert_eq!(&rk[32..40], &sequence.to_be_bytes());
                    range_keys.push(rk);
                }
            }
            if !page.truncated() {
                break;
            }
        }

        prop_assert_eq!(range_keys.len(), reconciled.triples.len());
        for pair in range_keys.windows(2) {
            prop_assert!(pair[0] < pair[1], "assertion failed");
        }

        let encoded_final = final_cursor
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("final cursor encode failed: {err}")))?;
        let decoded_final = StreamCursor::decode(&encoded_final)
            .map_err(|err| TestCaseError::fail(format!("final cursor decode failed: {err}")))?;
        prop_assert_eq!(decoded_final, final_cursor);

        let mut at_head =
            StreamSubscription::resume(&lifecycle, &records, 0, ctx, true, decoded_final)
                .map_err(|err| TestCaseError::fail(format!("head resume failed: {err}")))?;
        let head_page = at_head
            .poll(4, true)
            .map_err(|err| TestCaseError::fail(format!("head poll failed: {err}")))?;
        prop_assert!(!head_page.truncated(), "assertion failed");
        prop_assert_eq!(head_page.events().len(), 1);
        prop_assert!(matches!(head_page.events()[0], Delivery::Heartbeat { .. }), "assertion failed");
    }
}
