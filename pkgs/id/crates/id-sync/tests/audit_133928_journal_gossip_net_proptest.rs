//! Property-based audit tests for `id_sync::journal_gossip_net`.
//!
//! Producer batch: `id-sync-audit-133928-journal-gossip-net-v1`
//! Base SHA: `411d1a5bc8d847ac1e67d48b3bb2f652ee4b7f3a`
//! Refs #27653, Refs #4406, Refs #25105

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

fn state_with(j: JournalId, seqs: &BTreeSet<u64>, accept: bool) -> Mutex<GossipState> {
    let mut log = GossipLog::new(GossipLimits::default());
    let writer_key = SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes();
    for seq in seqs {
        log.publish(&GossipRecord::Fence(WriterKeyFence {
            journal_id: j,
            scope_digest: [9; 32],
            fenced_writer_key: writer_key,
            fenced_after_seq: *seq,
        }))
        .unwrap();
    }
    Mutex::new(GossipState::new(log, &[j], move |_| accept))
}

async fn run_duplex_exchange(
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
    (opened.unwrap(), answered.unwrap())
}

#[test]
fn protocol_constants_are_non_empty_and_bounded() {
    assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
    assert!(MAX_TURNS >= 2);
    assert!(MAX_MESSAGES_PER_TURN >= 1);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_two_peers_converge_to_union_and_second_round_is_quiet(
        journal_byte in any::<u8>(),
        seqs_a in prop::collection::btree_set(0u64..10_000, 0..=8),
        seqs_b in prop::collection::btree_set(0u64..10_000, 0..=8),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let j = journal(journal_byte);
            let a = state_with(j, &seqs_a, true);
            let b = state_with(j, &seqs_b, true);

            let (opened, answered) = run_duplex_exchange(&a, &b).await;

            let expected_union = seqs_a.union(&seqs_b).count();
            let missing_on_a = seqs_b.difference(&seqs_a).count();
            let missing_on_b = seqs_a.difference(&seqs_b).count();

            let sa = a.lock().unwrap().log().summary(&j);
            let sb = b.lock().unwrap().log().summary(&j);
            assert_eq!(sa, sb);
            assert_eq!(sa.count, expected_union as u64);
            assert_eq!(opened.admitted, missing_on_a);
            assert_eq!(answered.admitted, missing_on_b);
            assert_eq!(opened.refused, 0);
            assert_eq!(answered.refused, 0);
            assert_eq!(opened.rejected, 0);
            assert_eq!(answered.rejected, 0);
            assert!(opened.turns <= MAX_TURNS);
            assert!(answered.turns <= MAX_TURNS);

            // Second exchange after convergence admits nothing and answerer sends 0 messages.
            let (opened2, answered2) = run_duplex_exchange(&a, &b).await;
            assert_eq!(opened2.admitted, 0);
            assert_eq!(answered2.admitted, 0);
            assert_eq!(answered2.sent, 0);
        });
    }

    #[test]
    fn prop_refusing_policy_admits_zero_and_tallies_refused(
        journal_byte in any::<u8>(),
        seqs_a in prop::collection::btree_set(0u64..10_000, 1..=6),
        seqs_b in prop::collection::btree_set(0u64..10_000, 0..=6),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let j = journal(journal_byte);
            let a = state_with(j, &seqs_a, true);
            let b = state_with(j, &seqs_b, false);

            let (_opened, answered) = run_duplex_exchange(&a, &b).await;
            let expected_refused = seqs_a.difference(&seqs_b).count();

            assert_eq!(answered.admitted, 0);
            assert_eq!(answered.refused, expected_refused);
            assert_eq!(b.lock().unwrap().log().summary(&j).count, seqs_b.len() as u64);
        });
    }

    #[test]
    fn prop_opening_turn_is_non_empty_and_journals_matches_unique_set(
        ids in prop::collection::vec(any::<u8>(), 1..=6),
    ) {
        let journals: Vec<JournalId> = ids.iter().copied().map(journal).collect();
        let expected_unique: BTreeSet<[u8; 32]> =
            journals.iter().map(|j| *j.content_id().digest()).collect();

        let state = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_| true);
        let actual_unique: BTreeSet<[u8; 32]> = state
            .journals()
            .iter()
            .map(|j| *j.content_id().digest())
            .collect();
        prop_assert_eq!(actual_unique, expected_unique);

        let opening = state.opening().unwrap();
        prop_assert_eq!(opening.len(), 1);
        prop_assert!(!opening[0].is_empty());
    }

    #[test]
    fn prop_malformed_turn_payload_errors_cleanly(
        garbage in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        // Prefix with 0xFF bytes so CBOR/postcard decode is guaranteed invalid.
        let mut frame = vec![0xFF, 0xFF, 0xFF];
        frame.extend_from_slice(&garbage);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let state = state_with(journal(1), &BTreeSet::new(), true);
            let (left, right) = tokio::io::duplex(1 << 16);
            let (_left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);

            write_frame_to(&mut left_send, &frame).await.unwrap();
            write_frame_to(&mut left_send, &[]).await.unwrap();

            let outcome = answer_exchange(&state, &mut right_recv, &mut right_send).await;
            assert!(outcome.is_err());
        });
    }

    #[test]
    fn prop_truncated_turn_without_empty_terminator_errors(
        payload in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let state = state_with(journal(1), &BTreeSet::new(), true);
            let (left, right) = tokio::io::duplex(1 << 16);
            let (left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);

            write_frame_to(&mut left_send, &payload).await.unwrap();
            drop(left_send);
            // The peer side must be FULLY dropped for EOF to reach the
            // answerer (split halves share one DuplexStream) — holding
            // left_recv open hangs read_turn forever (the same defect
            // class as the r174/083416 gossip tests in rounds 4 and 7).
            drop(left_recv);

            let outcome = answer_exchange(&state, &mut right_recv, &mut right_send).await;
            assert!(outcome.is_err());
        });
    }
}
