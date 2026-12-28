//! Property-based tests for `id_sync::journal_gossip_net`:
//! `GossipState` opening/answer invariants, selective policy filtering over
//! `tokio::io::duplex`, disjoint-journal isolation, and malformed or truncated
//! wire frame error handling.

use std::collections::BTreeSet;
use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use id_core::frames::write_frame_to;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, MAX_MESSAGES_PER_TURN, MAX_TURNS,
    answer_exchange, open_exchange,
};
use proptest::prelude::*;

fn journal_id(tag: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn writer_key(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn publish_fences(
    log: &mut GossipLog,
    entries: &[(JournalId, u64)],
    seed: u8,
) -> Result<(), String> {
    let key = writer_key(seed);
    for &(jid, seq) in entries {
        log.publish(&GossipRecord::Fence(WriterKeyFence {
            journal_id: jid,
            scope_digest: [seed.wrapping_add(1); 32],
            fenced_writer_key: key,
            fenced_after_seq: seq,
        }))
        .map_err(|err| format!("publish failed: {err:?}"))?;
    }
    Ok(())
}

fn build_filtered_state(
    journals: &[JournalId],
    entries: &[(JournalId, u64)],
    seed: u8,
    min_seq: u64,
) -> Result<Mutex<GossipState>, String> {
    let mut log = GossipLog::new(GossipLimits::default());
    publish_fences(&mut log, entries, seed)?;
    Ok(Mutex::new(GossipState::new(
        log,
        journals,
        move |record| {
            if let GossipRecord::Fence(fence) = record {
                fence.fenced_after_seq >= min_seq
            } else {
                true
            }
        },
    )))
}

fn run_duplex(
    opener: &Mutex<GossipState>,
    answerer: &Mutex<GossipState>,
) -> Result<(ExchangeTally, ExchangeTally), String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("tokio runtime build failed: {err}"))?;
    rt.block_on(async {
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
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn opening_and_empty_turn_preserve_state_and_constants(
        tags in prop::collection::btree_set(1_u8..=200_u8, 1..=6),
    ) {
        prop_assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
        prop_assert!(MAX_TURNS >= 2);
        prop_assert!(MAX_MESSAGES_PER_TURN >= 1);

        let journals: Vec<JournalId> = tags.into_iter().map(journal_id).collect();
        let mut state = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_| true);
        prop_assert_eq!(state.journals().len(), journals.len());

        let opening = match state.opening() {
            Ok(frames) => frames,
            Err(err) => return Err(TestCaseError::fail(format!("opening failed: {err:?}"))),
        };
        prop_assert_eq!(opening.len(), 1);
        prop_assert!(opening.first().is_some_and(|frame| !frame.is_empty()));

        let mut tally = ExchangeTally::default();
        let replies = match state.answer(Vec::new(), &mut tally) {
            Ok(frames) => frames,
            Err(err) => return Err(TestCaseError::fail(format!("empty answer failed: {err:?}"))),
        };
        prop_assert!(replies.is_empty());
        prop_assert_eq!(tally, ExchangeTally::default());
    }

    #[test]
    fn selective_predicate_splits_admitted_and_refused_cleanly(
        seqs_a in prop::collection::btree_set(1_u64..=48_u64, 1..=8),
        threshold in 1_u64..=49_u64,
    ) {
        let j = journal_id(11);
        let entries_a: Vec<(JournalId, u64)> = seqs_a.iter().map(|&s| (j, s)).collect();

        let state_a = match build_filtered_state(&[j], &entries_a, 7, 0) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let state_b = match build_filtered_state(&[j], &[], 7, threshold) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let expected_admitted = seqs_a.iter().filter(|&&s| s >= threshold).count();
        let expected_refused = seqs_a.len().saturating_sub(expected_admitted);

        let (opened, answered) = match run_duplex(&state_a, &state_b) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        prop_assert_eq!(opened.admitted, 0);
        prop_assert_eq!(opened.refused, 0);
        prop_assert_eq!(opened.rejected, 0);
        prop_assert_eq!(answered.admitted, expected_admitted);
        prop_assert_eq!(answered.refused, expected_refused);
        prop_assert_eq!(answered.rejected, 0);
        prop_assert!(opened.turns.saturating_add(answered.turns) <= MAX_TURNS);

        // Repeating the exchange must not admit any previously refused record.
        let (opened2, answered2) = match run_duplex(&state_a, &state_b) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        prop_assert_eq!(opened2.admitted, 0);
        prop_assert_eq!(answered2.admitted, 0);
        prop_assert_eq!(answered2.rejected, 0);
    }

    #[test]
    fn disjoint_followed_journals_do_not_leak_records(
        seqs_a in prop::collection::btree_set(1_u64..=32_u64, 1..=6),
        seqs_b in prop::collection::btree_set(1_u64..=32_u64, 1..=6),
    ) {
        let j1 = journal_id(21);
        let j2 = journal_id(22);
        let entries_a: Vec<(JournalId, u64)> = seqs_a.iter().map(|&s| (j1, s)).collect();
        let entries_b: Vec<(JournalId, u64)> = seqs_b.iter().map(|&s| (j2, s)).collect();

        let state_a = match build_filtered_state(&[j1], &entries_a, 13, 0) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let state_b = match build_filtered_state(&[j2], &entries_b, 17, 0) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let (opened, answered) = match run_duplex(&state_a, &state_b) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        prop_assert_eq!(opened.admitted, 0);
        prop_assert_eq!(opened.refused, 0);
        prop_assert_eq!(opened.rejected, 0);
        prop_assert_eq!(answered.admitted, 0);
        prop_assert_eq!(answered.refused, 0);
        prop_assert_eq!(answered.rejected, 0);
        prop_assert!(opened.turns.saturating_add(answered.turns) <= MAX_TURNS);

        if let (Ok(ga), Ok(gb)) = (state_a.lock(), state_b.lock()) {
            prop_assert_eq!(ga.log().summary(&j2).count, 0);
            prop_assert_eq!(gb.log().summary(&j1).count, 0);
        } else {
            return Err(TestCaseError::fail("gossip state mutex poisoned"));
        }
    }

    #[test]
    fn malformed_frames_and_truncated_turns_return_errors_without_panicking(
        garbage in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        let j = journal_id(31);
        let mut state = GossipState::new(GossipLog::new(GossipLimits::default()), &[j], |_| true);
        let mut tally = ExchangeTally::default();
        // Prefix with 0xFF (invalid CBOR break byte) so decoding always fails.
        let mut bad_frame = Vec::with_capacity(garbage.len().saturating_add(1));
        bad_frame.push(0xFF);
        bad_frame.extend_from_slice(&garbage);

        prop_assert!(state.answer(vec![bad_frame.clone()], &mut tally).is_err());

        // A stream that writes a non-empty frame and closes without the empty
        // turn-terminator frame must fail cleanly in `answer_exchange`.
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(err) => return Err(TestCaseError::fail(format!("runtime build failed: {err}"))),
        };
        let state_mutex = Mutex::new(state);
        let truncated_result = rt.block_on(async {
            let (mut writer_half, reader_half) = tokio::io::duplex(4096);
            let (mut recv, mut send) = tokio::io::split(reader_half);
            let write_res = write_frame_to(&mut writer_half, &bad_frame).await;
            drop(writer_half);
            let _ = write_res;
            answer_exchange(&state_mutex, &mut recv, &mut send).await
        });
        prop_assert!(truncated_result.is_err());
    }

    #[test]
    fn multi_journal_partial_overlap_converges_only_shared_journals(
        shared_a in prop::collection::btree_set(1_u64..=24_u64, 0..=5),
        shared_b in prop::collection::btree_set(1_u64..=24_u64, 0..=5),
        private_a in prop::collection::btree_set(1_u64..=24_u64, 1..=4),
    ) {
        let j_shared = journal_id(41);
        let j_priv = journal_id(42);
        let mut entries_a: Vec<(JournalId, u64)> =
            shared_a.iter().map(|&s| (j_shared, s)).collect();
        entries_a.extend(private_a.iter().map(|&s| (j_priv, s)));
        let entries_b: Vec<(JournalId, u64)> =
            shared_b.iter().map(|&s| (j_shared, s)).collect();

        let state_a = match build_filtered_state(&[j_shared, j_priv], &entries_a, 29, 0) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let state_b = match build_filtered_state(&[j_shared], &entries_b, 29, 0) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let union: BTreeSet<u64> = shared_a.union(&shared_b).copied().collect();
        let expected_a = union.len().saturating_sub(shared_a.len());
        let expected_b = union.len().saturating_sub(shared_b.len());

        let (opened, answered) = match run_duplex(&state_a, &state_b) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        prop_assert_eq!(opened.admitted, expected_a);
        prop_assert_eq!(answered.admitted, expected_b);
        if let (Ok(ga), Ok(gb)) = (state_a.lock(), state_b.lock()) {
            prop_assert_eq!(ga.log().summary(&j_shared), gb.log().summary(&j_shared));
            prop_assert_eq!(gb.log().summary(&j_priv).count, 0);
        } else {
            return Err(TestCaseError::fail("gossip state mutex poisoned"));
        }
    }
}
