//! Property-based tests for `id_sync::journal_gossip_net` (#27653, #4406).
//!
//! Run 151 (`gemini-id-sync-audit-r151`) producer-authored test suite.

use std::collections::BTreeSet;
use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_exchange::GossipMessage;
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, MAX_MESSAGES_PER_TURN, MAX_TURNS,
    answer_exchange, open_exchange,
};
use proptest::prelude::*;

fn make_journal(n: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn build_state(
    journal: JournalId,
    seqs: &[u64],
    accept: bool,
) -> Result<Mutex<GossipState>, anyhow::Error> {
    let mut log = GossipLog::new(GossipLimits::default());
    let writer_key = SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes();
    for seq in seqs {
        log.publish(&GossipRecord::Fence(WriterKeyFence {
            journal_id: journal,
            scope_digest: [9; 32],
            fenced_writer_key: writer_key,
            fenced_after_seq: *seq,
        }))?;
    }
    Ok(Mutex::new(GossipState::new(log, &[journal], move |_| {
        accept
    })))
}

async fn run_duplex_exchange(
    a: &Mutex<GossipState>,
    b: &Mutex<GossipState>,
) -> Result<(ExchangeTally, ExchangeTally), anyhow::Error> {
    let (left, right) = tokio::io::duplex(1 << 16);
    let (mut left_recv, mut left_send) = tokio::io::split(left);
    let (mut right_recv, mut right_send) = tokio::io::split(right);
    let (opened, answered) = tokio::join!(
        open_exchange(a, &mut left_recv, &mut left_send),
        answer_exchange(b, &mut right_recv, &mut right_send),
    );
    Ok((opened?, answered?))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn proptest_duplex_convergence_and_idempotent_second_round(
        j_byte in any::<u8>(),
        seqs_a in prop::collection::vec(0u64..16u64, 0..8),
        seqs_b in prop::collection::vec(0u64..16u64, 0..8),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().build() else {
            prop_assert!(false, "building current-thread tokio runtime must succeed");
            return Ok(());
        };
        let journal = make_journal(j_byte);
        let set_a: BTreeSet<u64> = seqs_a.iter().copied().collect();
        let set_b: BTreeSet<u64> = seqs_b.iter().copied().collect();
        let union: BTreeSet<u64> = set_a.union(&set_b).copied().collect();

        let Ok(a) = build_state(journal, &seqs_a, true) else {
            prop_assert!(false, "building peer A state must succeed");
            return Ok(());
        };
        let Ok(b) = build_state(journal, &seqs_b, true) else {
            prop_assert!(false, "building peer B state must succeed");
            return Ok(());
        };

        let Ok((opened, answered)) = rt.block_on(run_duplex_exchange(&a, &b)) else {
            prop_assert!(false, "first duplex exchange must succeed");
            return Ok(());
        };

        let Ok(guard_a) = a.lock() else {
            prop_assert!(false, "locking peer A must succeed");
            return Ok(());
        };
        let Ok(guard_b) = b.lock() else {
            prop_assert!(false, "locking peer B must succeed");
            return Ok(());
        };
        let sum_a = guard_a.log().summary(&journal);
        let sum_b = guard_b.log().summary(&journal);
        drop(guard_a);
        drop(guard_b);

        prop_assert_eq!(sum_a, sum_b);
        prop_assert_eq!(sum_a.count, union.len() as u64);
        prop_assert_eq!(opened.admitted, union.len().saturating_sub(set_a.len()));
        prop_assert_eq!(answered.admitted, union.len().saturating_sub(set_b.len()));
        prop_assert_eq!(opened.refused, 0);
        prop_assert_eq!(answered.refused, 0);
        prop_assert_eq!(opened.rejected, 0);
        prop_assert_eq!(answered.rejected, 0);

        // Second exchange after convergence admits nothing new.
        let Ok((opened2, answered2)) = rt.block_on(run_duplex_exchange(&a, &b)) else {
            prop_assert!(false, "second duplex exchange must succeed");
            return Ok(());
        };
        prop_assert_eq!(opened2.admitted, 0);
        prop_assert_eq!(answered2.admitted, 0);
        prop_assert_eq!(opened2.sent, 1);
        prop_assert_eq!(answered2.sent, 0);
    }

    #[test]
    fn proptest_refusal_policy_blocks_admission_and_counts_refused(
        j_byte in any::<u8>(),
        seqs_a in prop::collection::vec(0u64..16u64, 1..8),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().build() else {
            prop_assert!(false, "building current-thread tokio runtime must succeed");
            return Ok(());
        };
        let journal = make_journal(j_byte);
        let unique_a: BTreeSet<u64> = seqs_a.iter().copied().collect();

        let Ok(a) = build_state(journal, &seqs_a, true) else {
            prop_assert!(false, "building peer A state must succeed");
            return Ok(());
        };
        let Ok(b) = build_state(journal, &[], false) else {
            prop_assert!(false, "building rejecting peer B state must succeed");
            return Ok(());
        };

        let Ok((opened, answered)) = rt.block_on(run_duplex_exchange(&a, &b)) else {
            prop_assert!(false, "duplex exchange with rejecting peer must succeed");
            return Ok(());
        };

        let Ok(guard_b) = b.lock() else {
            prop_assert!(false, "locking peer B must succeed");
            return Ok(());
        };
        prop_assert_eq!(guard_b.log().summary(&journal).count, 0);
        drop(guard_b);

        prop_assert_eq!(opened.admitted, 0);
        prop_assert_eq!(answered.admitted, 0);
        prop_assert_eq!(answered.refused, unique_a.len());
    }

    #[test]
    fn proptest_constants_journals_and_malformed_turn_rejection(
        j_byte in any::<u8>(),
        raw in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
        prop_assert_eq!(MAX_TURNS, 8);
        prop_assert_eq!(MAX_MESSAGES_PER_TURN, 4_096);

        let journal = make_journal(j_byte);
        let mut state = GossipState::new(GossipLog::new(GossipLimits::default()), &[journal], |_| true);
        prop_assert_eq!(state.journals(), vec![journal]);

        let Ok(opening) = state.opening() else {
            prop_assert!(false, "opening() on valid GossipState must succeed");
            return Ok(());
        };
        prop_assert_eq!(opening.len(), 1);
        prop_assert!(!opening[0].is_empty());

        if GossipMessage::decode(&raw).is_err() {
            let mut tally = ExchangeTally::default();
            prop_assert!(state.answer(vec![raw], &mut tally).is_err());
        }
    }
}
