#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::journal_gossip_net`].
//!
//! Covers stream-level set-union convergence and idempotence over
//! [`open_exchange`] / [`answer_exchange`], refusing-policy isolation,
//! deterministic [`GossipState::opening`] and journal listing, fail-closed
//! malformed turn handling, and empty-turn termination invariants.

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

fn journal(n: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn state_with(j_id: u8, seqs: &[u64], accept: bool) -> Mutex<GossipState> {
    let mut log = GossipLog::new(GossipLimits::default());
    let writer = SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes();
    for &seq in seqs {
        log.publish(&GossipRecord::Fence(WriterKeyFence {
            journal_id: journal(j_id),
            scope_digest: [9; 32],
            fenced_writer_key: writer,
            fenced_after_seq: seq,
        }))
        .expect("valid fence record must publish");
    }
    Mutex::new(GossipState::new(log, &[journal(j_id)], move |_| accept))
}

fn run_async<F: std::future::Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("current-thread runtime must build")
        .block_on(fut)
}

async fn run_pair(
    a: &Mutex<GossipState>,
    b: &Mutex<GossipState>,
) -> (ExchangeTally, ExchangeTally) {
    let (left, right) = tokio::io::duplex(1 << 16);
    let (mut left_recv, mut left_send) = tokio::io::split(left);
    let (mut right_recv, mut right_send) = tokio::io::split(right);
    let (opened, answered) = tokio::join!(
        open_exchange(a, &mut left_recv, &mut left_send),
        answer_exchange(b, &mut right_recv, &mut right_send),
    );
    (
        opened.expect("open_exchange must succeed"),
        answered.expect("answer_exchange must succeed"),
    )
}

proptest! {
    #[test]
    fn gossip_stream_exchange_converges_to_set_union_and_is_idempotent(
        a_raw in prop::collection::vec(1u64..=32, 0..16),
        b_raw in prop::collection::vec(1u64..=32, 0..16),
    ) {
        let a_set: BTreeSet<u64> = a_raw.iter().copied().collect();
        let b_set: BTreeSet<u64> = b_raw.iter().copied().collect();
        let union: BTreeSet<u64> = a_set.union(&b_set).copied().collect();
        let missing_on_a = b_set.difference(&a_set).count();
        let missing_on_b = a_set.difference(&b_set).count();

        let a_vec: Vec<u64> = a_set.iter().copied().collect();
        let b_vec: Vec<u64> = b_set.iter().copied().collect();

        let (opened, answered, second_open, second_ans, count_a, count_b, summaries_eq) =
            run_async(async {
                let a = state_with(1, &a_vec, true);
                let b = state_with(1, &b_vec, true);
                let (opened, answered) = run_pair(&a, &b).await;
                let j = journal(1);
                let sa = a.lock().unwrap().log().summary(&j);
                let sb = b.lock().unwrap().log().summary(&j);
                let (second_open, second_ans) = run_pair(&a, &b).await;
                (opened, answered, second_open, second_ans, sa.count, sb.count, sa == sb)
            });

        prop_assert!(summaries_eq);
        prop_assert_eq!(count_a, union.len() as u64);
        prop_assert_eq!(count_b, union.len() as u64);
        prop_assert_eq!(opened.admitted, missing_on_a);
        prop_assert_eq!(answered.admitted, missing_on_b);
        prop_assert_eq!(opened.refused, 0);
        prop_assert_eq!(answered.refused, 0);
        prop_assert_eq!(opened.rejected, 0);
        prop_assert_eq!(answered.rejected, 0);
        prop_assert!(opened.turns.saturating_add(answered.turns) <= MAX_TURNS);

        prop_assert_eq!(second_open.admitted, 0);
        prop_assert_eq!(second_ans.admitted, 0);
        prop_assert_eq!(second_open.sent, 1);
        prop_assert_eq!(second_ans.sent, 0);
    }

    #[test]
    fn refusing_policy_admits_zero_and_counts_all_missing_as_refused(
        a_raw in prop::collection::vec(1u64..=24, 1..12),
        b_raw in prop::collection::vec(1u64..=24, 0..8),
    ) {
        let a_set: BTreeSet<u64> = a_raw.iter().copied().collect();
        let b_set: BTreeSet<u64> = b_raw.iter().copied().collect();
        let missing_on_b = a_set.difference(&b_set).count();
        let a_vec: Vec<u64> = a_set.iter().copied().collect();
        let b_vec: Vec<u64> = b_set.iter().copied().collect();

        let (answered, b_count_after) = run_async(async {
            let a = state_with(1, &a_vec, true);
            let b = state_with(1, &b_vec, false);
            let (_opened, answered) = run_pair(&a, &b).await;
            let count = b.lock().unwrap().log().summary(&journal(1)).count;
            (answered, count)
        });

        prop_assert_eq!(answered.admitted, 0);
        prop_assert_eq!(answered.refused, missing_on_b);
        prop_assert_eq!(b_count_after, b_set.len() as u64);
    }

    #[test]
    fn gossip_state_journals_and_opening_are_deterministic(
        j_ids in prop::collection::vec(1u8..=8, 0..10),
    ) {
        let journals: Vec<JournalId> = j_ids.iter().copied().map(journal).collect();
        let unique: BTreeSet<u8> = j_ids.iter().copied().collect();
        let state = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_| true);

        prop_assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
        prop_assert!(MAX_TURNS >= 2);
        prop_assert!(MAX_MESSAGES_PER_TURN >= 1);
        prop_assert_eq!(state.journals().len(), unique.len());

        let open_a = state.opening().expect("opening must encode");
        let open_b = state.opening().expect("opening must encode deterministically");
        prop_assert_eq!(open_a.len(), 1);
        prop_assert!(!open_a[0].is_empty());
        prop_assert_eq!(open_a, open_b);
    }

    #[test]
    fn malformed_turn_frame_fails_closed_on_answer_exchange(
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut garbage = vec![0xFFu8, 0xFFu8];
        garbage.extend_from_slice(&tail);

        let (is_err, count_after) = run_async(async {
            let b = state_with(1, &[], true);
            let (left, right) = tokio::io::duplex(1 << 16);
            let (_left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            write_frame_to(&mut left_send, &garbage)
                .await
                .expect("write garbage frame");
            write_frame_to(&mut left_send, &[])
                .await
                .expect("write turn terminator");
            let outcome = answer_exchange(&b, &mut right_recv, &mut right_send).await;
            let count = b.lock().unwrap().log().summary(&journal(1)).count;
            (outcome.is_err(), count)
        });

        prop_assert!(is_err);
        prop_assert_eq!(count_after, 0);
    }

    #[test]
    fn empty_turn_or_immediate_eof_completes_cleanly(
        send_empty_turn in any::<bool>(),
    ) {
        let tally = run_async(async {
            let b = state_with(1, &[1], true);
            let (mut left, right) = tokio::io::duplex(1 << 16);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            if send_empty_turn {
                write_frame_to(&mut left, &[])
                    .await
                    .expect("write empty turn");
            }
            // Drop the whole left stream: dropping only a split write
            // half keeps the DuplexStream alive via the read half, so
            // the answering side would never observe EOF.
            drop(left);
            answer_exchange(&b, &mut right_recv, &mut right_send)
                .await
                .expect("empty turn or EOF must complete cleanly")
        });

        prop_assert_eq!(tally.admitted, 0);
        prop_assert_eq!(tally.refused, 0);
        prop_assert_eq!(tally.rejected, 0);
        prop_assert_eq!(tally.sent, 0);
        prop_assert_eq!(tally.turns, usize::from(send_empty_turn));
    }
}
