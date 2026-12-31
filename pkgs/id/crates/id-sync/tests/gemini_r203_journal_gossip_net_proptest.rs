//! Property-based tests for `id_sync::journal_gossip_net`.
//!
//! Covers synchronous `GossipState` turn-exchange convergence between two
//! peers, agreeing-peer zero-reply quiet termination, policy refusal tally
//! accounting, malformed/oversized wire-turn error paths, empty-turn no-op
//! behavior, and protocol constants (`JOURNAL_GOSSIP_ALPN`, `MAX_TURNS`,
//! `MAX_MESSAGES_PER_TURN`).

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_exchange::{ExchangeError, GossipMessage, MAX_MESSAGE_BYTES};
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, MAX_MESSAGES_PER_TURN, MAX_TURNS,
};
use proptest::prelude::*;

const fn journal_id(digest: [u8; 32]) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn fence_record(journal: [u8; 32], seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_id(journal),
        scope_digest: [0x33; 32],
        fenced_writer_key: SigningKey::from_bytes(&[0x22; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn gossip_state_turn_exchange_converges_and_updates_tallies(
        journal_byte in 1_u8..=250,
        seqs_a in prop::collection::btree_set(1_u64..64, 0..=6),
        seqs_b in prop::collection::btree_set(1_u64..64, 0..=6),
    ) {
        let j_bytes = [journal_byte; 32];
        let j = journal_id(j_bytes);

        let mut log_a = GossipLog::new(GossipLimits::default());
        for &seq in &seqs_a {
            log_a
                .publish(&fence_record(j_bytes, seq))
                .map_err(|err| TestCaseError::fail(format!("publish a failed: {err}")))?;
        }
        let mut log_b = GossipLog::new(GossipLimits::default());
        for &seq in &seqs_b {
            log_b
                .publish(&fence_record(j_bytes, seq))
                .map_err(|err| TestCaseError::fail(format!("publish b failed: {err}")))?;
        }

        let mut state_a = GossipState::new(log_a, &[j], |_| true);
        let mut state_b = GossipState::new(log_b, &[j], |_| true);
        prop_assert_eq!(state_a.journals(), vec![j]);
        prop_assert_eq!(state_b.journals(), vec![j]);

        let mut tally_a = ExchangeTally::default();
        let mut tally_b = ExchangeTally::default();

        let mut turn = state_a
            .opening()
            .map_err(|err| TestCaseError::fail(format!("opening failed: {err}")))?;
        prop_assert_eq!(turn.len(), 1);

        let mut to_b = true;
        let mut rounds = 0_usize;
        while !turn.is_empty() && rounds < MAX_TURNS {
            rounds += 1;
            turn = if to_b {
                state_b
                    .answer(turn, &mut tally_b)
                    .map_err(|err| TestCaseError::fail(format!("answer b failed: {err}")))?
            } else {
                state_a
                    .answer(turn, &mut tally_a)
                    .map_err(|err| TestCaseError::fail(format!("answer a failed: {err}")))?
            };
            to_b = !to_b;
        }

        prop_assert!(turn.is_empty());
        prop_assert!(rounds <= MAX_TURNS);
        prop_assert_eq!(state_a.log().summary(&j), state_b.log().summary(&j));

        let missing_on_a = seqs_b.difference(&seqs_a).count();
        let missing_on_b = seqs_a.difference(&seqs_b).count();
        prop_assert_eq!(tally_a.admitted, missing_on_a);
        prop_assert_eq!(tally_b.admitted, missing_on_b);
        prop_assert_eq!(tally_a.refused, 0);
        prop_assert_eq!(tally_b.refused, 0);
        prop_assert_eq!(tally_a.rejected, 0);
        prop_assert_eq!(tally_b.rejected, 0);

        // Agreeing peers exchange only the opening summary and terminate immediately.
        let mut quiet_tally = ExchangeTally::default();
        let second_open = state_a
            .opening()
            .map_err(|err| TestCaseError::fail(format!("second opening failed: {err}")))?;
        let quiet_reply = state_b
            .answer(second_open, &mut quiet_tally)
            .map_err(|err| TestCaseError::fail(format!("quiet answer failed: {err}")))?;
        prop_assert!(quiet_reply.is_empty());
        prop_assert_eq!(quiet_tally.received, 1);
        prop_assert_eq!(quiet_tally.admitted, 0);
    }

    #[test]
    fn gossip_state_rejects_malformed_and_oversized_turns_and_counts_bad_records(
        journal_bytes in any::<[u8; 32]>(),
        garbage_records in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=20), 1..=4),
        extra in 1_usize..=16,
    ) {
        let j = journal_id(journal_bytes);
        let mut state = GossipState::new(GossipLog::new(GossipLimits::default()), &[j], |_| false);
        let mut tally = ExchangeTally::default();

        // Empty turn is a pure no-op.
        let empty_reply = state
            .answer(Vec::new(), &mut tally)
            .map_err(|err| TestCaseError::fail(format!("empty turn failed: {err}")))?;
        prop_assert!(empty_reply.is_empty());
        prop_assert_eq!(tally, ExchangeTally::default());

        // Malformed wire message returns Err(Malformed) without mutating received count.
        prop_assert_eq!(
            state.answer(vec![vec![0xFF, 0xFE, 0xFD]], &mut tally),
            Err(ExchangeError::Malformed)
        );
        prop_assert_eq!(tally.received, 0);

        // Oversized wire message returns Err(TooLarge) before parsing.
        let oversized = vec![0_u8; MAX_MESSAGE_BYTES + extra];
        prop_assert_eq!(
            state.answer(vec![oversized.clone()], &mut tally),
            Err(ExchangeError::TooLarge(oversized.len()))
        );
        prop_assert_eq!(tally.received, 0);

        // Valid Records envelope with malformed inner record wire bytes increments rejected.
        let encoded_records = GossipMessage::Records {
            journal: journal_bytes,
            records: garbage_records.clone(),
        }
        .encode()
        .map_err(|err| TestCaseError::fail(format!("encode records failed: {err}")))?;
        let replies = state
            .answer(vec![encoded_records], &mut tally)
            .map_err(|err| TestCaseError::fail(format!("records answer failed: {err}")))?;
        prop_assert!(replies.is_empty());
        prop_assert_eq!(tally.received, 1);
        prop_assert_eq!(tally.rejected, garbage_records.len());
        prop_assert_eq!(tally.admitted, 0);

        prop_assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
        prop_assert!(MAX_TURNS >= 4);
        prop_assert!(MAX_MESSAGES_PER_TURN >= 1);
    }
}
