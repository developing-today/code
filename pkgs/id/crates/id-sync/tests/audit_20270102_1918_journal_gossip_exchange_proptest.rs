//! Property-based tests for `id_sync::journal_gossip_exchange`.
//!
//! Covers canonical postcard encode/decode round-trips, trailing-byte and
//! oversize refusal, `MAX_JOURNALS_PER_MESSAGE`/`MAX_IDS_PER_MESSAGE` limits,
//! unfollowed-journal ignore semantics, and two-peer CRDT convergence.

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_exchange::{
    ExchangeError, GossipMessage, GossipPeer, JournalSummary, MAX_IDS_PER_MESSAGE,
    MAX_JOURNALS_PER_MESSAGE, MAX_MESSAGE_BYTES,
};
use proptest::prelude::*;

const fn journal_from(digest: [u8; 32]) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn make_fence(journal_digest: [u8; 32], seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_from(journal_digest),
        scope_digest: [7; 32],
        fenced_writer_key: SigningKey::from_bytes(&[3; 32]).verifying_key().to_bytes(),
        fenced_after_seq: seq,
    })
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
        (any::<[u8; 32]>(), prop::collection::vec(any::<[u8; 32]>(), 0..8))
            .prop_map(|(journal, ids)| GossipMessage::Ids { journal, ids }),
        (any::<[u8; 32]>(), prop::collection::vec(any::<[u8; 32]>(), 0..8))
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
    fn gossip_message_roundtrip_and_trailing_byte_rejection(
        msg in message_strategy(),
        trailing in any::<u8>(),
    ) {
        let Ok(encoded) = msg.encode() else {
            prop_assert!(false, "encode failed for small message");
            return Ok(());
        };
        let Ok(decoded) = GossipMessage::decode(&encoded) else {
            prop_assert!(false, "decode failed for canonical message");
            return Ok(());
        };
        prop_assert_eq!(decoded, msg);

        let mut with_trailing = encoded;
        with_trailing.push(trailing);
        prop_assert_eq!(GossipMessage::decode(&with_trailing), Err(ExchangeError::Malformed));
    }

    #[test]
    fn decode_refuses_oversize_payload(extra in 1usize..64) {
        let size = MAX_MESSAGE_BYTES + extra;
        let buf = vec![0u8; size];
        prop_assert_eq!(GossipMessage::decode(&buf), Err(ExchangeError::TooLarge(size)));
    }

    #[test]
    fn handle_enforces_journal_and_id_count_limits(
        journal in any::<[u8; 32]>(),
        over_j in 1usize..16,
        over_i in 1usize..16,
    ) {
        let peer = GossipPeer::new(&[journal_from(journal)]);
        let mut log = GossipLog::new(GossipLimits::default());

        let too_many_summaries = vec![
            JournalSummary {
                journal,
                count: 0,
                digest: [0; 32],
            };
            MAX_JOURNALS_PER_MESSAGE + over_j
        ];
        prop_assert_eq!(
            peer.handle(&mut log, GossipMessage::Summaries(too_many_summaries), &mut |_| true),
            Err(ExchangeError::TooMany {
                count: MAX_JOURNALS_PER_MESSAGE + over_j,
                limit: MAX_JOURNALS_PER_MESSAGE,
            })
        );

        let too_many_ids = vec![[0u8; 32]; MAX_IDS_PER_MESSAGE + over_i];
        prop_assert_eq!(
            peer.handle(
                &mut log,
                GossipMessage::Ids {
                    journal,
                    ids: too_many_ids.clone(),
                },
                &mut |_| true,
            ),
            Err(ExchangeError::TooMany {
                count: MAX_IDS_PER_MESSAGE + over_i,
                limit: MAX_IDS_PER_MESSAGE,
            })
        );
        prop_assert_eq!(
            peer.handle(
                &mut log,
                GossipMessage::Want {
                    journal,
                    ids: too_many_ids,
                },
                &mut |_| true,
            ),
            Err(ExchangeError::TooMany {
                count: MAX_IDS_PER_MESSAGE + over_i,
                limit: MAX_IDS_PER_MESSAGE,
            })
        );
    }

    #[test]
    fn unfollowed_journal_messages_are_ignored(
        followed in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        prop_assume!(followed != other);
        let followed_id = journal_from(followed);
        let other_id = journal_from(other);
        let peer = GossipPeer::new(&[followed_id]);
        prop_assert!(peer.follows(&followed_id));
        prop_assert!(!peer.follows(&other_id));
        prop_assert_eq!(peer.journals(), vec![followed_id]);

        let mut log = GossipLog::new(GossipLimits::default());
        for msg in [
            GossipMessage::Ids { journal: other, ids: vec![[1; 32]] },
            GossipMessage::Want { journal: other, ids: vec![[1; 32]] },
            GossipMessage::Records { journal: other, records: vec![vec![1, 2, 3]] },
        ] {
            let Ok(report) = peer.handle(&mut log, msg, &mut |_| true) else {
                prop_assert!(false, "unfollowed message returned Err");
                return Ok(());
            };
            prop_assert!(report.ignored);
            prop_assert!(report.replies.is_empty());
            prop_assert_eq!(report.admitted, 0);
            prop_assert_eq!(report.rejected, 0);
        }
    }

    #[test]
    fn two_peer_exchange_converges_for_shared_journal(
        journal_digest in any::<[u8; 32]>(),
        seqs_a in prop::collection::vec(0u64..1_000, 0..10),
        seqs_b in prop::collection::vec(0u64..1_000, 0..10),
    ) {
        let journal = journal_from(journal_digest);
        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        for seq in seqs_a {
            let _ = log_a.publish(&make_fence(journal_digest, seq));
        }
        for seq in seqs_b {
            let _ = log_b.publish(&make_fence(journal_digest, seq));
        }

        let peer_a = GossipPeer::new(&[journal]);
        let peer_b = GossipPeer::new(&[journal]);

        let Ok(open_bytes) = peer_a.open(&log_a).encode() else {
            prop_assert!(false, "open encode failed");
            return Ok(());
        };
        let mut to_b = vec![open_bytes];
        let mut to_a: Vec<Vec<u8>> = Vec::new();

        for _ in 0..8 {
            if to_a.is_empty() && to_b.is_empty() {
                break;
            }
            for bytes in std::mem::take(&mut to_b) {
                let Ok(msg) = GossipMessage::decode(&bytes) else {
                    prop_assert!(false, "decode to_b failed");
                    return Ok(());
                };
                let Ok(report) = peer_b.handle(&mut log_b, msg, &mut |_| true) else {
                    prop_assert!(false, "handle to_b failed");
                    return Ok(());
                };
                for reply in &report.replies {
                    let Ok(enc) = reply.encode() else {
                        prop_assert!(false, "reply encode to_a failed");
                        return Ok(());
                    };
                    to_a.push(enc);
                }
            }
            for bytes in std::mem::take(&mut to_a) {
                let Ok(msg) = GossipMessage::decode(&bytes) else {
                    prop_assert!(false, "decode to_a failed");
                    return Ok(());
                };
                let Ok(report) = peer_a.handle(&mut log_a, msg, &mut |_| true) else {
                    prop_assert!(false, "handle to_a failed");
                    return Ok(());
                };
                for reply in &report.replies {
                    let Ok(enc) = reply.encode() else {
                        prop_assert!(false, "reply encode to_b failed");
                        return Ok(());
                    };
                    to_b.push(enc);
                }
            }
        }

        prop_assert!(to_a.is_empty() && to_b.is_empty());
        prop_assert_eq!(log_a.summary(&journal), log_b.summary(&journal));
        prop_assert_eq!(log_a.ids(&journal), log_b.ids(&journal));
    }
}
