//! Property-based tests for `id_sync::journal_gossip_net` state and turn invariants.

use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog};
use id_core::id_shape::{ContentId, HashProfile};
use id_sync::journal_gossip_exchange::{ExchangeError, GossipMessage, MAX_MESSAGE_BYTES};
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, MAX_MESSAGES_PER_TURN, MAX_TURNS,
};
use proptest::prelude::*;

fn journal_id_from(digest: [u8; 32]) -> JournalId {
    id_core::signed_envelope::EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        digest,
    ))
}

#[test]
fn protocol_constants_are_well_formed() {
    assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
    assert!(MAX_TURNS >= 2);
    assert!(MAX_MESSAGES_PER_TURN >= 1);
    assert_eq!(
        ExchangeTally::default(),
        ExchangeTally {
            turns: 0,
            sent: 0,
            received: 0,
            admitted: 0,
            refused: 0,
            rejected: 0,
        }
    );
}

proptest! {
    #[test]
    fn gossip_state_opening_converges_against_identical_peer(
        digests in prop::collection::btree_set(any::<[u8; 32]>(), 0..6),
    ) {
        let journals: Vec<JournalId> = digests.iter().copied().map(journal_id_from).collect();
        let opener = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_r| true);
        let mut responder = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_r| true);

        prop_assert_eq!(opener.journals(), journals);
        prop_assert_eq!(responder.journals(), opener.journals());

        let turn = opener.opening().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(turn.len(), 1);
        prop_assert!(!turn[0].is_empty());

        let mut tally = ExchangeTally::default();
        let replies = responder
            .answer(turn, &mut tally)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(replies.is_empty());
        prop_assert_eq!(tally.received, 1);
        prop_assert_eq!(tally.admitted, 0);
        prop_assert_eq!(tally.refused, 0);
        prop_assert_eq!(tally.rejected, 0);
    }

    #[test]
    fn empty_turn_is_a_noop_on_gossip_state(
        digests in prop::collection::btree_set(any::<[u8; 32]>(), 0..4),
    ) {
        let journals: Vec<JournalId> = digests.iter().copied().map(journal_id_from).collect();
        let mut state = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_r| true);
        let mut tally = ExchangeTally::default();
        let replies = state
            .answer(Vec::new(), &mut tally)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(replies.is_empty());
        prop_assert_eq!(tally, ExchangeTally::default());
    }

    #[test]
    fn oversize_frame_in_turn_is_rejected_without_tally_mutation(
        extra in 1_usize..32_usize,
    ) {
        let mut state = GossipState::new(GossipLog::new(GossipLimits::default()), &[], |_r| true);
        let mut tally = ExchangeTally::default();
        let bad_len = MAX_MESSAGE_BYTES.saturating_add(extra);
        let err = state.answer(vec![vec![0_u8; bad_len]], &mut tally);
        prop_assert_eq!(err, Err(ExchangeError::TooLarge(bad_len)));
        prop_assert_eq!(tally, ExchangeTally::default());
    }

    #[test]
    fn malformed_empty_frame_in_turn_returns_error(
        digests in prop::collection::btree_set(any::<[u8; 32]>(), 0..3),
    ) {
        let journals: Vec<JournalId> = digests.iter().copied().map(journal_id_from).collect();
        let mut state = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_r| true);
        let mut tally = ExchangeTally::default();
        prop_assert_eq!(state.answer(vec![Vec::new()], &mut tally), Err(ExchangeError::Malformed));
        prop_assert_eq!(tally.received, 0);

        let unfollowed = GossipMessage::Summaries(Vec::new());
        let encoded = unfollowed.encode().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let replies = state
            .answer(vec![encoded], &mut tally)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(replies.is_empty());
        prop_assert_eq!(tally.received, 1);
    }
}
