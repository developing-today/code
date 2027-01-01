//! Property-based tests for `id_sync::journal_gossip_net`: protocol constants,
//! `ExchangeTally` defaults, `GossipState` two-peer turn exchange convergence,
//! policy refusal accounting, and malformed frame rejection.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, MAX_MESSAGES_PER_TURN, MAX_TURNS,
};
use proptest::prelude::*;

fn journal_id(seed: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn state_with_fences(
    j_seed: u8,
    seqs: &BTreeSet<u64>,
    accept: bool,
) -> Result<GossipState, TestCaseError> {
    let j = journal_id(j_seed);
    let writer_key = SigningKey::from_bytes(&[j_seed.wrapping_add(1); 32])
        .verifying_key()
        .to_bytes();
    let mut log = GossipLog::new(GossipLimits::default());
    for &seq in seqs {
        log.publish(&GossipRecord::Fence(WriterKeyFence {
            journal_id: j,
            scope_digest: [j_seed; 32],
            fenced_writer_key: writer_key,
            fenced_after_seq: seq,
        }))
        .map_err(|err| TestCaseError::fail(format!("GossipLog::publish failed: {err}")))?;
    }
    Ok(GossipState::new(log, &[j], move |_| accept))
}

#[test]
fn journal_gossip_net_constants_and_default_tally() {
    assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
    assert_eq!(MAX_TURNS, 8);
    assert_eq!(MAX_MESSAGES_PER_TURN, 4_096);

    let tally = ExchangeTally::default();
    assert_eq!(tally.turns, 0);
    assert_eq!(tally.sent, 0);
    assert_eq!(tally.received, 0);
    assert_eq!(tally.admitted, 0);
    assert_eq!(tally.refused, 0);
    assert_eq!(tally.rejected, 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn gossip_state_turn_exchange_converges_and_respects_policy(
        j_seed in 1u8..=200,
        seqs_a_vec in prop::collection::vec(1u64..1_000, 0..=6),
        seqs_b_vec in prop::collection::vec(1u64..1_000, 0..=6),
        accept_b in any::<bool>(),
    ) {
        let seqs_a: BTreeSet<u64> = seqs_a_vec.into_iter().collect();
        let seqs_b: BTreeSet<u64> = seqs_b_vec.into_iter().collect();

        let mut peer_a = state_with_fences(j_seed, &seqs_a, true)?;
        let mut peer_b = state_with_fences(j_seed, &seqs_b, accept_b)?;

        prop_assert_eq!(peer_a.journals(), vec![journal_id(j_seed)]);
        prop_assert_eq!(peer_b.journals(), vec![journal_id(j_seed)]);

        let mut tally_a = ExchangeTally::default();
        let mut tally_b = ExchangeTally::default();

        let mut turn = peer_a
            .opening()
            .map_err(|err| TestCaseError::fail(format!("opening failed: {err}")))?;
        prop_assert!(!turn.is_empty());

        let mut b_turn = true;
        for _ in 0..MAX_TURNS {
            if turn.is_empty() {
                break;
            }
            turn = if b_turn {
                peer_b
                    .answer(turn, &mut tally_b)
                    .map_err(|err| TestCaseError::fail(format!("peer_b answer failed: {err}")))?
            } else {
                peer_a
                    .answer(turn, &mut tally_a)
                    .map_err(|err| TestCaseError::fail(format!("peer_a answer failed: {err}")))?
            };
            b_turn = !b_turn;
        }
        prop_assert!(turn.is_empty());

        let only_in_a = seqs_a.difference(&seqs_b).count();
        let only_in_b = seqs_b.difference(&seqs_a).count();

        prop_assert_eq!(tally_a.admitted, only_in_b);
        prop_assert_eq!(tally_a.refused, 0);
        prop_assert_eq!(tally_a.rejected, 0);
        prop_assert_eq!(tally_b.rejected, 0);

        if accept_b {
            prop_assert_eq!(tally_b.admitted, only_in_a);
            prop_assert_eq!(tally_b.refused, 0);
        } else {
            prop_assert_eq!(tally_b.admitted, 0);
            prop_assert_eq!(tally_b.refused, only_in_a);
        }
    }

    #[test]
    fn gossip_state_answer_rejects_malformed_frames(
        j_seed in any::<u8>(),
        garbage in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let mut state = GossipState::new(
            GossipLog::new(GossipLimits::default()),
            &[journal_id(j_seed)],
            |_| true,
        );
        let mut tally = ExchangeTally::default();
        // Prepending invalid CBOR break byte 0xff ensures decode fails cleanly.
        let mut bad_frame = Vec::with_capacity(garbage.len() + 1);
        bad_frame.push(0xff);
        bad_frame.extend_from_slice(&garbage);
        prop_assert!(state.answer(vec![bad_frame], &mut tally).is_err());
    }
}
