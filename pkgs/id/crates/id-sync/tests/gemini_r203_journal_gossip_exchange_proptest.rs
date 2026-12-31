//! Property-based tests for `id_sync::journal_gossip_exchange`.
//!
//! Covers canonical `GossipMessage` postcard encode/decode round-trips,
//! trailing/truncated/oversized refusal, `GossipPeer` journal ordering and
//! deduplication, `MAX_JOURNALS_PER_MESSAGE` and `MAX_IDS_PER_MESSAGE` caps,
//! unfollowed-journal ignore semantics, malformed/misfiled record rejection,
//! and full two-peer convergence over encoded wire messages.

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

const fn journal_id(digest: [u8; 32]) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn fence_record(journal: [u8; 32], seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_id(journal),
        scope_digest: [0x55; 32],
        fenced_writer_key: SigningKey::from_bytes(&[0x11; 32])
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

fn arb_message() -> impl Strategy<Value = GossipMessage> {
    prop_oneof![
        prop::collection::vec(arb_summary(), 0..=8).prop_map(GossipMessage::Summaries),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..=8)
        )
            .prop_map(|(journal, ids)| GossipMessage::Ids { journal, ids }),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..=8)
        )
            .prop_map(|(journal, ids)| GossipMessage::Want { journal, ids }),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=32), 0..=6)
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn gossip_message_encode_decode_canonical_roundtrip(msg in arb_message()) {
        let bytes = msg
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        prop_assert!(bytes.len() <= MAX_MESSAGE_BYTES);

        let decoded = GossipMessage::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &msg);

        let reencoded = decoded
            .encode()
            .map_err(|err| TestCaseError::fail(format!("re-encode failed: {err}")))?;
        prop_assert_eq!(reencoded, bytes);
    }

    #[test]
    fn gossip_message_decode_rejects_trailing_truncated_and_oversized(
        msg in arb_message(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
        cut_ratio in 0_u8..=99,
        extra in 1_usize..=16,
    ) {
        let bytes = msg
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;

        let mut with_trailing = bytes.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(GossipMessage::decode(&with_trailing), Err(ExchangeError::Malformed));

        let cut = (bytes.len() * usize::from(cut_ratio)) / 100;
        prop_assert_eq!(GossipMessage::decode(&bytes[..cut]), Err(ExchangeError::Malformed));

        let oversized = vec![0_u8; MAX_MESSAGE_BYTES + extra];
        prop_assert_eq!(
            GossipMessage::decode(&oversized),
            Err(ExchangeError::TooLarge(oversized.len()))
        );
    }

    #[test]
    fn peer_handle_enforces_item_caps_and_ignores_unfollowed_journals(
        followed in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        garbage in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=24), 1..=5),
    ) {
        prop_assume!(followed != other);
        let j_followed = journal_id(followed);
        let j_other = journal_id(other);
        let peer = GossipPeer::new([&j_followed, &j_followed]);
        prop_assert_eq!(peer.journals(), vec![j_followed]);
        prop_assert!(peer.follows(&j_followed));
        prop_assert!(!peer.follows(&j_other));

        let mut log = GossipLog::new(GossipLimits::default());

        // Over MAX_JOURNALS_PER_MESSAGE summaries -> TooMany.
        let too_many_summaries = vec![
            JournalSummary {
                journal: followed,
                count: 0,
                digest: [0; 32],
            };
            MAX_JOURNALS_PER_MESSAGE + 1
        ];
        prop_assert_eq!(
            peer.handle(&mut log, GossipMessage::Summaries(too_many_summaries), &mut |_| true),
            Err(ExchangeError::TooMany {
                count: MAX_JOURNALS_PER_MESSAGE + 1,
                limit: MAX_JOURNALS_PER_MESSAGE,
            })
        );

        // Over MAX_IDS_PER_MESSAGE ids -> TooMany.
        let too_many_ids = vec![[0_u8; 32]; MAX_IDS_PER_MESSAGE + 1];
        prop_assert_eq!(
            peer.handle(
                &mut log,
                GossipMessage::Ids {
                    journal: followed,
                    ids: too_many_ids.clone(),
                },
                &mut |_| true,
            ),
            Err(ExchangeError::TooMany {
                count: MAX_IDS_PER_MESSAGE + 1,
                limit: MAX_IDS_PER_MESSAGE,
            })
        );
        prop_assert_eq!(
            peer.handle(
                &mut log,
                GossipMessage::Want {
                    journal: followed,
                    ids: too_many_ids,
                },
                &mut |_| true,
            ),
            Err(ExchangeError::TooMany {
                count: MAX_IDS_PER_MESSAGE + 1,
                limit: MAX_IDS_PER_MESSAGE,
            })
        );

        // Unfollowed journal messages are ignored with empty replies.
        for msg in [
            GossipMessage::Ids {
                journal: other,
                ids: vec![[1; 32]],
            },
            GossipMessage::Want {
                journal: other,
                ids: vec![[1; 32]],
            },
            GossipMessage::Records {
                journal: other,
                records: garbage.clone(),
            },
        ] {
            let report = peer
                .handle(&mut log, msg, &mut |_| true)
                .map_err(|err| TestCaseError::fail(format!("unfollowed handle failed: {err}")))?;
            prop_assert!(report.ignored);
            prop_assert!(report.replies.is_empty());
        }

        // Malformed record bytes on a followed journal are counted as rejected, never Err.
        let bad_report = peer
            .handle(
                &mut log,
                GossipMessage::Records {
                    journal: followed,
                    records: garbage.clone(),
                },
                &mut |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("records handle failed: {err}")))?;
        prop_assert!(!bad_report.ignored);
        prop_assert_eq!(bad_report.rejected, garbage.len());
        prop_assert_eq!(bad_report.admitted, 0);
    }

    #[test]
    fn two_peers_converge_on_shared_journal_over_encoded_messages(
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

        let peer_a = GossipPeer::new([&j]);
        let peer_b = GossipPeer::new([&j]);

        let opening = peer_a
            .open(&log_a)
            .encode()
            .map_err(|err| TestCaseError::fail(format!("open encode failed: {err}")))?;
        let mut to_b = vec![opening];
        let mut to_a: Vec<Vec<u8>> = Vec::new();

        for _ in 0..8 {
            if to_a.is_empty() && to_b.is_empty() {
                break;
            }
            for raw in std::mem::take(&mut to_b) {
                let msg = GossipMessage::decode(&raw)
                    .map_err(|err| TestCaseError::fail(format!("decode b failed: {err}")))?;
                let rep = peer_b
                    .handle(&mut log_b, msg, &mut |_| true)
                    .map_err(|err| TestCaseError::fail(format!("handle b failed: {err}")))?;
                for reply in rep.replies {
                    to_a.push(
                        reply
                            .encode()
                            .map_err(|err| TestCaseError::fail(format!("encode reply a: {err}")))?,
                    );
                }
            }
            for raw in std::mem::take(&mut to_a) {
                let msg = GossipMessage::decode(&raw)
                    .map_err(|err| TestCaseError::fail(format!("decode a failed: {err}")))?;
                let rep = peer_a
                    .handle(&mut log_a, msg, &mut |_| true)
                    .map_err(|err| TestCaseError::fail(format!("handle a failed: {err}")))?;
                for reply in rep.replies {
                    to_b.push(
                        reply
                            .encode()
                            .map_err(|err| TestCaseError::fail(format!("encode reply b: {err}")))?,
                    );
                }
            }
        }

        prop_assert!(to_a.is_empty() && to_b.is_empty());
        prop_assert_eq!(log_a.summary(&j), log_b.summary(&j));
        let expected_count = seqs_a.union(&seqs_b).count();
        prop_assert_eq!(usize::try_from(log_a.summary(&j).count), Ok(expected_count));
    }
}
