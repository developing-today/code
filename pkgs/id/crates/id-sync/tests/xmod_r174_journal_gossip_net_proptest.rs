//! Property-based audit suite for `id_sync::journal_gossip_net` (Run 174, Refs #27653).
//!
//! Complements existing stream-convergence coverage by exercising:
//! - dynamic per-record threshold predicates (`admitted` vs. `refused` tallies and idempotence),
//! - asymmetric journal subscriptions (unfollowed journals remain strictly isolated),
//! - fail-closed framing boundaries (mid-turn EOF and malformed CBOR payload frames),
//! - direct `GossipState::opening` / `answer` empty-turn invariants and `JournalGossipProtocol`
//!   constructor / `Debug` formatting smoke checks.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::frames::write_frame_to;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, JournalGossipProtocol, MAX_MESSAGES_PER_TURN,
    MAX_TURNS, answer_exchange, open_exchange,
};
use proptest::prelude::*;

fn journal(tag: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn make_fence(tag: u8, seq: u64) -> GossipRecord {
    let writer = SigningKey::from_bytes(&[11; 32]).verifying_key().to_bytes();
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal(tag),
        scope_digest: [tag; 32],
        fenced_writer_key: writer,
        fenced_after_seq: seq,
    })
}

fn build_state_with_policy(
    entries: &[(u8, Vec<u64>)],
    policy: impl FnMut(&GossipRecord) -> bool + Send + 'static,
) -> Result<Mutex<GossipState>, String> {
    let mut log = GossipLog::new(GossipLimits::default());
    let mut journals = Vec::with_capacity(entries.len());
    for (tag, seqs) in entries {
        journals.push(journal(*tag));
        for &seq in seqs {
            log.publish(&make_fence(*tag, seq))
                .map_err(|err| format!("publish fence failed: {err:?}"))?;
        }
    }
    Ok(Mutex::new(GossipState::new(log, &journals, policy)))
}

fn run_async<F: std::future::Future>(fut: F) -> Result<F::Output, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("build runtime failed: {err}"))?;
    Ok(rt.block_on(fut))
}

async fn exchange_duplex(
    opener: &Mutex<GossipState>,
    answerer: &Mutex<GossipState>,
) -> Result<(ExchangeTally, ExchangeTally), String> {
    let (left, right) = tokio::io::duplex(1 << 16);
    let (mut left_recv, mut left_send) = tokio::io::split(left);
    let (mut right_recv, mut right_send) = tokio::io::split(right);
    let (opened, answered) = tokio::join!(
        open_exchange(opener, &mut left_recv, &mut left_send),
        answer_exchange(answerer, &mut right_recv, &mut right_send),
    );
    let o = opened.map_err(|err| format!("open_exchange failed: {err}"))?;
    let a = answered.map_err(|err| format!("answer_exchange failed: {err}"))?;
    Ok((o, a))
}

fn summary_count(state: &Mutex<GossipState>, tag: u8) -> Result<u64, String> {
    let guard = state
        .lock()
        .map_err(|err| format!("state mutex poisoned: {err}"))?;
    Ok(guard.log().summary(&journal(tag)).count)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn selective_threshold_predicate_admits_exact_subset_and_refuses_remainder(
        seqs_raw in prop::collection::vec(1_u64..=32_u64, 1..=10),
        threshold in 1_u64..=33_u64,
    ) {
        let seqs: BTreeSet<u64> = seqs_raw.into_iter().collect();
        let expected_admitted = seqs.iter().filter(|&&s| s >= threshold).count();
        let expected_refused = seqs.len().saturating_sub(expected_admitted);
        let expected_admitted_u64 = u64::try_from(expected_admitted).unwrap_or(0);

        let opener_entries = vec![(1_u8, seqs.iter().copied().collect())];
        let answerer_entries = vec![(1_u8, Vec::new())];

        let outcome = run_async(async {
            let opener = build_state_with_policy(&opener_entries, |_| true)?;
            let answerer = build_state_with_policy(&answerer_entries, move |record| {
                matches!(
                    record,
                    GossipRecord::Fence(fence) if fence.fenced_after_seq >= threshold
                )
            })?;

            let (_open_tally, ans_tally) = exchange_duplex(&opener, &answerer).await?;
            let count_after_first = summary_count(&answerer, 1)?;
            let (_open_second, ans_second) = exchange_duplex(&opener, &answerer).await?;
            let count_after_second = summary_count(&answerer, 1)?;

            Ok::<_, String>((ans_tally, ans_second, count_after_first, count_after_second))
        });

        let (ans_tally, ans_second, count_after_first, count_after_second) =
            outcome.map_err(TestCaseError::fail)?.map_err(TestCaseError::fail)?;

        prop_assert_eq!(ans_tally.admitted, expected_admitted);
        prop_assert_eq!(ans_tally.refused, expected_refused);
        prop_assert_eq!(ans_tally.rejected, 0);
        prop_assert_eq!(count_after_first, expected_admitted_u64);
        prop_assert_eq!(ans_second.admitted, 0);
        prop_assert_eq!(count_after_second, expected_admitted_u64);
    }

    #[test]
    fn unfollowed_journal_records_stay_isolated_across_asymmetric_subscriptions(
        shared_raw in prop::collection::vec(1_u64..=24_u64, 0..=8),
        private_raw in prop::collection::vec(1_u64..=24_u64, 1..=8),
    ) {
        let shared: BTreeSet<u64> = shared_raw.into_iter().collect();
        let private: BTreeSet<u64> = private_raw.into_iter().collect();
        let expected_shared = u64::try_from(shared.len()).unwrap_or(0);
        let expected_private = u64::try_from(private.len()).unwrap_or(0);

        let opener_entries = vec![
            (10_u8, shared.iter().copied().collect()),
            (20_u8, private.iter().copied().collect()),
        ];
        let answerer_entries = vec![(10_u8, Vec::new())];

        let outcome = run_async(async {
            let opener = build_state_with_policy(&opener_entries, |_| true)?;
            let answerer = build_state_with_policy(&answerer_entries, |_| true)?;

            let (_o, a) = exchange_duplex(&opener, &answerer).await?;
            let ans_shared = summary_count(&answerer, 10)?;
            let ans_unfollowed = summary_count(&answerer, 20)?;
            let open_private = summary_count(&opener, 20)?;
            Ok::<_, String>((a, ans_shared, ans_unfollowed, open_private))
        });

        let (ans_tally, ans_shared, ans_unfollowed, open_private) =
            outcome.map_err(TestCaseError::fail)?.map_err(TestCaseError::fail)?;

        prop_assert_eq!(ans_tally.admitted, shared.len());
        prop_assert_eq!(ans_shared, expected_shared);
        prop_assert_eq!(ans_unfollowed, 0);
        prop_assert_eq!(open_private, expected_private);
    }

    #[test]
    fn malformed_frames_and_mid_turn_eof_fail_closed(
        bad_payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let outcome = run_async(async {
            // Case 1: Mid-turn EOF (non-empty frame without terminating empty frame).
            let state_eof = build_state_with_policy(&[(3_u8, Vec::new())], |_| true)?;
            let (left, right) = tokio::io::duplex(4096);
            let (mut recv, mut send) = tokio::io::split(left);
            let (peer_recv, mut peer_send) = tokio::io::split(right);
            write_frame_to(&mut peer_send, &bad_payload)
                .await
                .map_err(|err| format!("write_frame_to failed: {err}"))?;
            // EOF reaches the answerer only when the peer side is FULLY
            // dropped: tokio::io::split halves share one DuplexStream, so
            // holding the peer's read half open keeps the stream alive and
            // read_turn waits forever (this hung the stem past the runner's
            // 60-minute cap in verify runs 52649120929/52658270555/
            // 52667840720 — the "mid-turn EOF" never arrived). Production
            // fails closed on a real EOF: read_turn bails "stream ended
            // inside a turn" (journal_gossip_net.rs:215).
            drop(peer_send);
            drop(peer_recv);
            let eof_res = answer_exchange(&state_eof, &mut recv, &mut send).await;

            // Case 2: Complete turn carrying malformed message bytes.
            let state_bad = build_state_with_policy(&[(3_u8, Vec::new())], |_| true)?;
            let (left2, right2) = tokio::io::duplex(4096);
            let (mut recv2, mut send2) = tokio::io::split(left2);
            let (peer_recv2, mut peer_send2) = tokio::io::split(right2);
            drop(peer_recv2);
            // Prefix with 0xFF (invalid CBOR break byte) so it cannot decode as a valid message.
            let mut invalid = Vec::with_capacity(bad_payload.len().saturating_add(1));
            invalid.push(0xFF);
            invalid.extend_from_slice(&bad_payload);
            write_frame_to(&mut peer_send2, &invalid)
                .await
                .map_err(|err| format!("write_frame_to invalid failed: {err}"))?;
            write_frame_to(&mut peer_send2, &[])
                .await
                .map_err(|err| format!("write_frame_to terminator failed: {err}"))?;
            drop(peer_send2);
            let bad_res = answer_exchange(&state_bad, &mut recv2, &mut send2).await;

            Ok::<_, String>((eof_res.is_err(), bad_res.is_err()))
        });

        let (eof_errored, bad_errored) =
            outcome.map_err(TestCaseError::fail)?.map_err(TestCaseError::fail)?;

        prop_assert!(eof_errored, "mid-turn EOF must fail closed");
        prop_assert!(bad_errored, "malformed message frame must fail closed");
    }

    #[test]
    fn opening_determinism_and_direct_empty_turn_leave_tally_unchanged(
        tags_raw in prop::collection::vec(1_u8..=16_u8, 1..=4),
    ) {
        let tags: BTreeSet<u8> = tags_raw.into_iter().collect();
        let entries: Vec<(u8, Vec<u64>)> = tags.iter().map(|&t| (t, vec![1])).collect();
        let state_mutex = build_state_with_policy(&entries, |_| true)
            .map_err(TestCaseError::fail)?;
        let mut guard = state_mutex
            .lock()
            .map_err(|err| TestCaseError::fail(format!("lock failed: {err}")))?;

        let first_opening = guard
            .opening()
            .map_err(|err| TestCaseError::fail(format!("opening failed: {err}")))?;
        let second_opening = guard
            .opening()
            .map_err(|err| TestCaseError::fail(format!("second opening failed: {err}")))?;

        prop_assert_eq!(first_opening.len(), 1);
        prop_assert!(!first_opening[0].is_empty());
        prop_assert_eq!(first_opening, second_opening);
        prop_assert_eq!(guard.journals().len(), tags.len());

        let mut tally = ExchangeTally::default();
        let replies = guard
            .answer(Vec::new(), &mut tally)
            .map_err(|err| TestCaseError::fail(format!("empty answer failed: {err}")))?;
        prop_assert!(replies.is_empty());
        prop_assert_eq!(tally, ExchangeTally::default());
    }
}

#[test]
fn protocol_constants_and_debug_wrapper_are_well_formed() -> Result<(), String> {
    if JOURNAL_GOSSIP_ALPN != b"/id-journal-gossip/1" {
        return Err(format!("unexpected ALPN: {JOURNAL_GOSSIP_ALPN:?}"));
    }
    if MAX_TURNS == 0 || MAX_MESSAGES_PER_TURN == 0 {
        return Err("protocol limits must be non-zero".to_owned());
    }
    let state = Arc::new(build_state_with_policy(&[(1_u8, Vec::new())], |_| true)?);
    let plain = JournalGossipProtocol::new(Arc::clone(&state));
    let with_hook = plain.with_after_exchange(|_state, _tally| {});
    let debug_text = format!("{with_hook:?}");
    if !debug_text.contains("JournalGossipProtocol") || !debug_text.contains("after: true") {
        return Err(format!("unexpected Debug output: {debug_text}"));
    }
    Ok(())
}
