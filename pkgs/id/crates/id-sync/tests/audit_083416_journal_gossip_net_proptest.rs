//! Property-based audit tests for `id_sync::journal_gossip_net` (Run 196).
//!
//! Covers two-peer duplex convergence to exact set union, second-exchange
//! idempotence, refusing and selective admission policies, malformed/truncated
//! stream error paths, and protocol constant invariants (Refs #27653, #4406,
//! #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn make_fence(j: JournalId, seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: j,
        scope_digest: [9u8; 32],
        fenced_writer_key: SigningKey::from_bytes(&[1u8; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn state_with(
    j: JournalId,
    seqs: &BTreeSet<u64>,
    accept: impl FnMut(&GossipRecord) -> bool + Send + 'static,
) -> Mutex<GossipState> {
    let mut log = GossipLog::new(GossipLimits::default());
    for &seq in seqs {
        log.publish(&make_fence(j, seq)).unwrap();
    }
    Mutex::new(GossipState::new(log, &[j], accept))
}

fn run_exchange(a: &Mutex<GossipState>, b: &Mutex<GossipState>) -> (ExchangeTally, ExchangeTally) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let (left, right) = tokio::io::duplex(1 << 16);
        let (mut left_recv, mut left_send) = tokio::io::split(left);
        let (mut right_recv, mut right_send) = tokio::io::split(right);
        let (opened, answered) = tokio::join!(
            open_exchange(a, &mut left_recv, &mut left_send),
            answer_exchange(b, &mut right_recv, &mut right_send),
        );
        (opened.unwrap(), answered.unwrap())
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    #[test]
    fn prop_two_peers_converge_to_exact_union_and_second_exchange_is_idempotent(
        journal_byte in 1u8..=16u8,
        seqs_a in prop::collection::btree_set(1u64..=40u64, 0..=10),
        seqs_b in prop::collection::btree_set(1u64..=40u64, 0..=10),
    ) {
        let j = journal(journal_byte);
        let a = state_with(j, &seqs_a, |_| true);
        let b = state_with(j, &seqs_b, |_| true);

        let union: BTreeSet<u64> = seqs_a.union(&seqs_b).copied().collect();
        let missing_on_a = seqs_b.difference(&seqs_a).count();
        let missing_on_b = seqs_a.difference(&seqs_b).count();

        let (opened, answered) = run_exchange(&a, &b);
        let sa = a.lock().unwrap().log().summary(&j);
        let sb = b.lock().unwrap().log().summary(&j);

        prop_assert_eq!(sa, sb);
        prop_assert_eq!(sa.count, union.len() as u64);
        prop_assert_eq!(opened.admitted, missing_on_a);
        prop_assert_eq!(answered.admitted, missing_on_b);
        prop_assert_eq!(opened.refused, 0);
        prop_assert_eq!(answered.refused, 0);
        prop_assert_eq!(opened.rejected, 0);
        prop_assert_eq!(answered.rejected, 0);
        prop_assert!(opened.turns <= MAX_TURNS);
        prop_assert!(answered.turns <= MAX_TURNS);

        // Second exchange on already-converged logs is idempotent.
        let (opened2, answered2) = run_exchange(&a, &b);
        prop_assert_eq!(opened2.admitted, 0);
        prop_assert_eq!(answered2.admitted, 0);
        prop_assert_eq!(opened2.sent, 1);
        prop_assert_eq!(answered2.sent, 0);
    }

    #[test]
    fn prop_refusing_policy_admits_zero_and_counts_every_missing_record(
        seqs_a in prop::collection::btree_set(1u64..=30u64, 1..=8),
        seqs_b in prop::collection::btree_set(1u64..=30u64, 0..=8),
    ) {
        let j = journal(1);
        let a = state_with(j, &seqs_a, |_| true);
        let b = state_with(j, &seqs_b, |_| false);
        let missing_on_b = seqs_a.difference(&seqs_b).count();

        let (_opened, answered) = run_exchange(&a, &b);
        prop_assert_eq!(answered.admitted, 0);
        prop_assert_eq!(answered.refused, missing_on_b);
        prop_assert_eq!(b.lock().unwrap().log().summary(&j).count, seqs_b.len() as u64);
    }

    #[test]
    fn prop_selective_policy_admits_only_even_missing_records(
        seqs_a in prop::collection::btree_set(1u64..=30u64, 0..=10),
        seqs_b in prop::collection::btree_set(1u64..=30u64, 0..=10),
    ) {
        let j = journal(2);
        let a = state_with(j, &seqs_a, |_| true);
        let b = state_with(j, &seqs_b, |record| match record {
            GossipRecord::Fence(f) => f.fenced_after_seq % 2 == 0,
            _ => false,
        });

        let expected_admitted = seqs_a
            .difference(&seqs_b)
            .filter(|&&seq| seq % 2 == 0)
            .count();
        let expected_refused = seqs_a
            .difference(&seqs_b)
            .filter(|&&seq| seq % 2 != 0)
            .count();

        let (_opened, answered) = run_exchange(&a, &b);
        prop_assert_eq!(answered.admitted, expected_admitted);
        prop_assert_eq!(answered.refused, expected_refused);
        prop_assert_eq!(
            b.lock().unwrap().log().summary(&j).count,
            (seqs_b.len() + expected_admitted) as u64
        );
    }

    #[test]
    fn prop_malformed_and_truncated_turns_return_errors(
        garbage_tail in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let j = journal(3);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        // Malformed message bytes inside a terminated turn -> Err.
        let mut bad_payload = vec![0xFF, 0xFF];
        bad_payload.extend_from_slice(&garbage_tail);
        let b_malformed = state_with(j, &BTreeSet::new(), |_| true);
        let malformed_outcome = rt.block_on(async {
            let (left, right) = tokio::io::duplex(1 << 16);
            let (left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            // Both peer halves must drop for the stream to close: split
            // halves share one DuplexStream, so holding left_recv open
            // keeps the answerer's read side alive forever (the same
            // defect class as xmod_r174's mid-turn-EOF test, round 4).
            drop(left_recv);
            write_frame_to(&mut left_send, &bad_payload).await.unwrap();
            write_frame_to(&mut left_send, &[]).await.unwrap();
            answer_exchange(&b_malformed, &mut right_recv, &mut right_send).await
        });
        prop_assert!(malformed_outcome.is_err());

        // Stream closed mid-turn without empty terminator frame -> Err.
        let b_truncated = state_with(j, &BTreeSet::new(), |_| true);
        let truncated_outcome = rt.block_on(async {
            let (left, right) = tokio::io::duplex(1 << 16);
            let (left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            write_frame_to(&mut left_send, &[0x01, 0x02]).await.unwrap();
            drop(left_send);
            drop(left_recv);
            answer_exchange(&b_truncated, &mut right_recv, &mut right_send).await
        });
        prop_assert!(truncated_outcome.is_err());
    }

    #[test]
    fn prop_gossip_state_journals_opening_and_constants(
        bytes in prop::collection::btree_set(1u8..=64u8, 1..=6),
    ) {
        let journals: Vec<JournalId> = bytes.into_iter().map(journal).collect();
        let state = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_| true);

        prop_assert_eq!(state.journals().len(), journals.len());
        let opening = state.opening().expect("opening encodes");
        prop_assert_eq!(opening.len(), 1);
        prop_assert!(!opening[0].is_empty());

        prop_assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
        prop_assert_eq!(MAX_TURNS, 8);
        prop_assert_eq!(MAX_MESSAGES_PER_TURN, 4_096);
    }
}
