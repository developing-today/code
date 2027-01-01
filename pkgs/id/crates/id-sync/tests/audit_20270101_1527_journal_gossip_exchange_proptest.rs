//! Property-based tests for `id_sync::journal_gossip_exchange` wire codec and peer rules.

use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog};
use id_core::id_shape::{ContentId, HashProfile};
use id_sync::journal_gossip_exchange::{
    ExchangeError, GossipMessage, GossipPeer, JournalSummary, MAX_IDS_PER_MESSAGE,
    MAX_JOURNALS_PER_MESSAGE, MAX_MESSAGE_BYTES,
};
use proptest::prelude::*;

fn journal_id_from(digest: [u8; 32]) -> JournalId {
    id_core::signed_envelope::EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        digest,
    ))
}

fn summary_strategy() -> impl Strategy<Value = JournalSummary> {
    (any::<[u8; 32]>(), any::<u64>(), any::<[u8; 32]>()).prop_map(|(journal, count, digest)| {
        JournalSummary {
            journal,
            count,
            digest,
        }
    })
}

fn message_strategy() -> impl Strategy<Value = GossipMessage> {
    prop_oneof![
        prop::collection::vec(summary_strategy(), 0..8).prop_map(GossipMessage::Summaries),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..8)
        )
            .prop_map(|(journal, ids)| GossipMessage::Ids { journal, ids }),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..8)
        )
            .prop_map(|(journal, ids)| GossipMessage::Want { journal, ids }),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..32), 0..8),
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

proptest! {
    #[test]
    fn gossip_message_roundtrips_and_rejects_trailing_bytes(
        msg in message_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = msg.encode().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(encoded.len() <= MAX_MESSAGE_BYTES);

        let decoded = GossipMessage::decode(&encoded).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, msg);

        let mut with_tail = encoded;
        with_tail.extend_from_slice(&trailing);
        prop_assert_eq!(GossipMessage::decode(&with_tail), Err(ExchangeError::Malformed));
    }

    #[test]
    fn decode_rejects_oversize_buffers(extra in 1_usize..64_usize) {
        let oversize_len = MAX_MESSAGE_BYTES.saturating_add(extra);
        let buf = vec![0_u8; oversize_len];
        prop_assert_eq!(GossipMessage::decode(&buf), Err(ExchangeError::TooLarge(oversize_len)));
    }

    #[test]
    fn peer_ignores_unfollowed_journals_and_enforces_limits(
        followed_digest in any::<[u8; 32]>(),
        other_digest in any::<[u8; 32]>(),
        ids in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        bad_records in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..24), 0..6),
    ) {
        prop_assume!(followed_digest != other_digest);
        let followed = journal_id_from(followed_digest);
        let other = journal_id_from(other_digest);
        let peer = GossipPeer::new([&followed]);
        prop_assert!(peer.follows(&followed));
        prop_assert!(!peer.follows(&other));
        prop_assert_eq!(peer.journals(), vec![followed]);

        let mut log = GossipLog::new(GossipLimits::default());
        let mut accept_all = |_rec: &id_core::graph::journal_gossip::GossipRecord| true;

        let rep_ids = peer
            .handle(
                &mut log,
                GossipMessage::Ids {
                    journal: other_digest,
                    ids: ids.clone(),
                },
                &mut accept_all,
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(rep_ids.ignored);
        prop_assert!(rep_ids.replies.is_empty());

        let rep_want = peer
            .handle(
                &mut log,
                GossipMessage::Want {
                    journal: other_digest,
                    ids,
                },
                &mut accept_all,
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(rep_want.ignored);
        prop_assert!(rep_want.replies.is_empty());

        let rep_records = peer
            .handle(
                &mut log,
                GossipMessage::Records {
                    journal: other_digest,
                    records: bad_records,
                },
                &mut accept_all,
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(rep_records.ignored);
        prop_assert_eq!(rep_records.rejected, 0);
    }

    #[test]
    fn peer_rejects_over_limit_summaries_and_ids(
        extra_summaries in 1_usize..4_usize,
        extra_ids in 1_usize..4_usize,
        digest in any::<[u8; 32]>(),
    ) {
        let jid = journal_id_from(digest);
        let peer = GossipPeer::new([&jid]);
        let mut log = GossipLog::new(GossipLimits::default());
        let mut accept_all = |_rec: &id_core::graph::journal_gossip::GossipRecord| true;

        let sum_count = MAX_JOURNALS_PER_MESSAGE.saturating_add(extra_summaries);
        let summaries = vec![
            JournalSummary {
                journal: digest,
                count: 0,
                digest: [0_u8; 32],
            };
            sum_count
        ];
        prop_assert_eq!(
            peer.handle(&mut log, GossipMessage::Summaries(summaries), &mut accept_all),
            Err(ExchangeError::TooMany {
                count: sum_count,
                limit: MAX_JOURNALS_PER_MESSAGE,
            })
        );

        let id_count = MAX_IDS_PER_MESSAGE.saturating_add(extra_ids);
        let ids = vec![[0_u8; 32]; id_count];
        prop_assert_eq!(
            peer.handle(
                &mut log,
                GossipMessage::Ids {
                    journal: digest,
                    ids: ids.clone(),
                },
                &mut accept_all,
            ),
            Err(ExchangeError::TooMany {
                count: id_count,
                limit: MAX_IDS_PER_MESSAGE,
            })
        );
        prop_assert_eq!(
            peer.handle(
                &mut log,
                GossipMessage::Want {
                    journal: digest,
                    ids,
                },
                &mut accept_all,
            ),
            Err(ExchangeError::TooMany {
                count: id_count,
                limit: MAX_IDS_PER_MESSAGE,
            })
        );
    }

    #[test]
    fn peer_open_produces_matching_summaries_and_no_reply_on_self(
        digests in prop::collection::btree_set(any::<[u8; 32]>(), 0..6),
    ) {
        let journals: Vec<JournalId> = digests.iter().copied().map(journal_id_from).collect();
        let peer = GossipPeer::new(journals.iter());
        let mut log = GossipLog::new(GossipLimits::default());
        let mut accept_all = |_rec: &id_core::graph::journal_gossip::GossipRecord| true;

        let open_msg = peer.open(&log);
        let rep = peer
            .handle(&mut log, open_msg, &mut accept_all)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(rep.replies.is_empty());
        prop_assert!(!rep.ignored);
    }
}
