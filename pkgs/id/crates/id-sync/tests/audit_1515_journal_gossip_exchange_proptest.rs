//! Property-based tests for `id_sync::journal_gossip_exchange` invariants,
//! canonical postcard wire round-trips, limit enforcement, and peer handling.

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

fn journal_from_byte(tag: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn sample_fence(journal_tag: u8, writer_tag: u8, seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_from_byte(journal_tag),
        scope_digest: [journal_tag.wrapping_add(1); 32],
        fenced_writer_key: SigningKey::from_bytes(&[writer_tag; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn arb_summary() -> impl Strategy<Value = JournalSummary> {
    (any::<[u8; 32]>(), any::<u64>(), any::<[u8; 32]>()).prop_map(|(journal, count, digest)| {
        JournalSummary {
            journal,
            count,
            digest,
        }
    })
}

fn arb_gossip_message() -> impl Strategy<Value = GossipMessage> {
    prop_oneof![
        prop::collection::vec(arb_summary(), 0..8).prop_map(GossipMessage::Summaries),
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
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..6)
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn gossip_message_canonical_roundtrip(msg in arb_gossip_message()) {
        let encoded = match msg.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        let decoded = match GossipMessage::decode(&encoded) {
            Ok(val) => val,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(decoded, msg);
    }

    #[test]
    fn gossip_message_rejects_trailing_bytes(
        msg in arb_gossip_message(),
        extra in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let mut encoded = match msg.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        encoded.extend_from_slice(&extra);
        let decoded = GossipMessage::decode(&encoded);
        prop_assert_eq!(decoded, Err(ExchangeError::Malformed));
    }

    #[test]
    fn gossip_peer_open_sorts_and_deduplicates_followed_journals(
        tags in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let journals: Vec<JournalId> = tags.iter().copied().map(journal_from_byte).collect();
        let peer = GossipPeer::new(journals.iter());
        let log = GossipLog::new(GossipLimits::default());

        let followed = peer.journals();
        for pair in followed.windows(2) {
            prop_assert!(pair[0].content_id().digest() < pair[1].content_id().digest());
        }
        for j in &journals {
            prop_assert!(peer.follows(j));
        }

        match peer.open(&log) {
            GossipMessage::Summaries(summaries) => {
                prop_assert_eq!(summaries.len(), followed.len());
                for (summary, j) in summaries.iter().zip(followed.iter()) {
                    prop_assert_eq!(summary.journal, *j.content_id().digest());
                    prop_assert_eq!(summary.count, 0);
                }
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Summaries, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn gossip_peer_ignores_unfollowed_journal_messages(
        followed_tag in 0u8..128,
        other_tag in 128u8..=255,
    ) {
        let followed = journal_from_byte(followed_tag);
        let peer = GossipPeer::new([&followed]);
        let mut log = GossipLog::new(GossipLimits::default());
        let other_digest = [other_tag; 32];

        for msg in [
            GossipMessage::Ids {
                journal: other_digest,
                ids: vec![[1u8; 32]],
            },
            GossipMessage::Want {
                journal: other_digest,
                ids: vec![[2u8; 32]],
            },
            GossipMessage::Records {
                journal: other_digest,
                records: vec![vec![0xFFu8; 8]],
            },
        ] {
            let report = match peer.handle(&mut log, msg, &mut |_| true) {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("handle failed: {err}"))),
            };
            prop_assert!(report.ignored);
            prop_assert!(report.replies.is_empty());
            prop_assert_eq!(report.admitted, 0);
            prop_assert_eq!(report.duplicate, 0);
            prop_assert_eq!(report.refused, 0);
            prop_assert_eq!(report.rejected, 0);
        }
    }

    #[test]
    fn gossip_peer_handle_records_accounting(
        journal_tag in 1u8..120,
        wrong_tag in 121u8..=250,
        writer_tag in any::<u8>(),
        seq in any::<u64>(),
    ) {
        let j = journal_from_byte(journal_tag);
        let peer = GossipPeer::new([&j]);
        let mut log = GossipLog::new(GossipLimits::default());

        let good_wire = match sample_fence(journal_tag, writer_tag, seq).encode() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode fence failed: {err}"))),
        };
        let misfiled_wire = match sample_fence(wrong_tag, writer_tag, seq).encode() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode misfiled failed: {err}"))),
        };
        let garbage_wire = vec![0xDEu8, 0xADu8, 0xBEu8, 0xEFu8];

        let msg = GossipMessage::Records {
            journal: [journal_tag; 32],
            records: vec![
                good_wire.clone(),
                good_wire.clone(),
                misfiled_wire,
                garbage_wire,
            ],
        };
        let report = match peer.handle(&mut log, msg, &mut |_| true) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("handle failed: {err}"))),
        };
        prop_assert!(!report.ignored);
        prop_assert_eq!(report.admitted, 1);
        prop_assert_eq!(report.duplicate, 1);
        prop_assert_eq!(report.refused, 0);
        prop_assert_eq!(report.rejected, 2);

        // Policy refusal on a fresh record increments refused without failing.
        let refused_wire = match sample_fence(
            journal_tag,
            writer_tag.wrapping_add(1),
            seq.wrapping_add(1),
        )
        .encode()
        {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode refused failed: {err}"))),
        };
        let refused_msg = GossipMessage::Records {
            journal: [journal_tag; 32],
            records: vec![refused_wire],
        };
        let refused_report = match peer.handle(&mut log, refused_msg, &mut |_| false) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("handle failed: {err}"))),
        };
        prop_assert_eq!(refused_report.admitted, 0);
        prop_assert_eq!(refused_report.refused, 1);
        prop_assert_eq!(refused_report.rejected, 0);
    }

    #[test]
    fn gossip_peer_identical_summaries_produce_no_replies(
        tags in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let journals: Vec<JournalId> = tags.iter().copied().map(journal_from_byte).collect();
        let peer_a = GossipPeer::new(journals.iter());
        let peer_b = GossipPeer::new(journals.iter());
        let log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        let opening = peer_a.open(&log_a);
        let report = match peer_b.handle(&mut log_b, opening, &mut |_| true) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("handle failed: {err}"))),
        };
        prop_assert!(report.replies.is_empty());
        prop_assert!(!report.ignored);
    }
}

#[test]
fn gossip_message_rejects_oversize_payload() {
    let oversize = vec![0u8; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        GossipMessage::decode(&oversize),
        Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
    );
}

#[test]
fn gossip_peer_rejects_messages_over_item_limits() {
    let j = journal_from_byte(7);
    let peer = GossipPeer::new([&j]);
    let mut log = GossipLog::new(GossipLimits::default());

    let too_many_summaries = GossipMessage::Summaries(vec![
        JournalSummary {
            journal: [7u8; 32],
            count: 0,
            digest: [0u8; 32],
        };
        MAX_JOURNALS_PER_MESSAGE + 1
    ]);
    assert_eq!(
        peer.handle(&mut log, too_many_summaries, &mut |_| true),
        Err(ExchangeError::TooMany {
            count: MAX_JOURNALS_PER_MESSAGE + 1,
            limit: MAX_JOURNALS_PER_MESSAGE,
        })
    );

    let too_many_ids = GossipMessage::Ids {
        journal: [7u8; 32],
        ids: vec![[1u8; 32]; MAX_IDS_PER_MESSAGE + 1],
    };
    assert_eq!(
        peer.handle(&mut log, too_many_ids, &mut |_| true),
        Err(ExchangeError::TooMany {
            count: MAX_IDS_PER_MESSAGE + 1,
            limit: MAX_IDS_PER_MESSAGE,
        })
    );

    let too_many_want = GossipMessage::Want {
        journal: [7u8; 32],
        ids: vec![[2u8; 32]; MAX_IDS_PER_MESSAGE + 1],
    };
    assert_eq!(
        peer.handle(&mut log, too_many_want, &mut |_| true),
        Err(ExchangeError::TooMany {
            count: MAX_IDS_PER_MESSAGE + 1,
            limit: MAX_IDS_PER_MESSAGE,
        })
    );
}
