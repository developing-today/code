//! Property-based tests for `id_sync::journal_gossip_exchange`.
//!
//! Covers canonical postcard encode/decode round-trips and trailing/oversize
//! rejection, multi-round convergence across followed journals, quiet
//! summaries-only exchange when already converged, unfollowed journal
//! isolation, misfiled/corrupt/refused record accounting, and item caps.

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_exchange::{
    ExchangeError, GossipMessage, GossipPeer, HandleReport, JournalSummary, MAX_IDS_PER_MESSAGE,
    MAX_JOURNALS_PER_MESSAGE, MAX_MESSAGE_BYTES,
};
use proptest::prelude::*;

fn journal_id_from(digest: [u8; 32]) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn make_fence(journal_digest: [u8; 32], seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_id_from(journal_digest),
        scope_digest: [0x55; 32],
        fenced_writer_key: SigningKey::from_bytes(&[7u8; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn run_exchange(
    a: &mut GossipLog,
    pa: &GossipPeer,
    b: &mut GossipLog,
    pb: &GossipPeer,
) -> Result<(usize, HandleReport), ExchangeError> {
    let mut to_b = vec![pa.open(a).encode()?];
    let mut to_a: Vec<Vec<u8>> = Vec::new();
    let mut sent = 1usize;
    let mut total = HandleReport::default();

    for _ in 0..8 {
        if to_a.is_empty() && to_b.is_empty() {
            break;
        }
        for bytes in std::mem::take(&mut to_b) {
            let report = pb.handle(b, GossipMessage::decode(&bytes)?, &mut |_| true)?;
            for reply in &report.replies {
                to_a.push(reply.encode()?);
                sent += 1;
            }
            total.admitted += report.admitted;
            total.duplicate += report.duplicate;
            total.refused += report.refused;
            total.rejected += report.rejected;
        }
        for bytes in std::mem::take(&mut to_a) {
            let report = pa.handle(a, GossipMessage::decode(&bytes)?, &mut |_| true)?;
            for reply in &report.replies {
                to_b.push(reply.encode()?);
                sent += 1;
            }
            total.admitted += report.admitted;
            total.duplicate += report.duplicate;
            total.refused += report.refused;
            total.rejected += report.rejected;
        }
    }
    Ok((sent, total))
}

fn arb_gossip_message() -> impl Strategy<Value = GossipMessage> {
    prop_oneof![
        prop::collection::vec(
            (any::<[u8; 32]>(), any::<u64>(), any::<[u8; 32]>()).prop_map(
                |(journal, count, digest)| JournalSummary {
                    journal,
                    count,
                    digest,
                }
            ),
            0..=8
        )
        .prop_map(GossipMessage::Summaries),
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
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=64), 0..=8)
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_gossip_message_encode_decode_roundtrip_and_trailing_rejection(
        msg in arb_gossip_message(),
        trailing in any::<u8>(),
    ) {
        let encoded = match msg.encode() {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "encode failed: {err}");
                return Ok(());
            }
        };
        let decoded = match GossipMessage::decode(&encoded) {
            Ok(m) => m,
            Err(err) => {
                prop_assert!(false, "decode failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&decoded, &msg);

        let mut with_trailing = encoded;
        with_trailing.push(trailing);
        prop_assert_eq!(GossipMessage::decode(&with_trailing), Err(ExchangeError::Malformed));
    }

    #[test]
    fn prop_two_peers_converge_to_identical_summaries(
        seqs_a in prop::collection::vec((0u8..3, 1u64..100), 0..=10),
        seqs_b in prop::collection::vec((0u8..3, 1u64..100), 0..=10),
    ) {
        let journals = [
            journal_id_from([1u8; 32]),
            journal_id_from([2u8; 32]),
            journal_id_from([3u8; 32]),
        ];

        let mut log_a = GossipLog::new(GossipLimits::default());
        for (j_idx, seq) in &seqs_a {
            let d = [j_idx + 1; 32];
            prop_assert!(log_a.publish(&make_fence(d, *seq)).is_ok());
        }
        let mut log_b = GossipLog::new(GossipLimits::default());
        for (j_idx, seq) in &seqs_b {
            let d = [j_idx + 1; 32];
            prop_assert!(log_b.publish(&make_fence(d, *seq)).is_ok());
        }

        let peer_a = GossipPeer::new(journals.iter());
        let peer_b = GossipPeer::new(journals.iter());
        prop_assert_eq!(peer_a.journals().len(), 3);
        for j in &journals {
            prop_assert!(peer_a.follows(j));
        }

        let (_sent, report) = match run_exchange(&mut log_a, &peer_a, &mut log_b, &peer_b) {
            Ok(res) => res,
            Err(err) => {
                prop_assert!(false, "exchange failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(report.rejected, 0);
        prop_assert_eq!(report.refused, 0);

        for j in &journals {
            prop_assert_eq!(log_a.summary(j), log_b.summary(j));
            prop_assert_eq!(log_a.ids(j), log_b.ids(j));
        }

        // Second exchange after convergence sends only the opening Summaries message.
        let (sent_quiet, quiet_report) = match run_exchange(&mut log_a, &peer_a, &mut log_b, &peer_b) {
            Ok(res) => res,
            Err(err) => {
                prop_assert!(false, "quiet exchange failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(sent_quiet, 1);
        prop_assert_eq!(quiet_report.admitted, 0);
    }

    #[test]
    fn prop_unfollowed_journals_are_ignored(
        followed_byte in 1u8..128,
        unfollowed_byte in 128u8..=255,
        ids in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
    ) {
        let followed = journal_id_from([followed_byte; 32]);
        let unfollowed_digest = [unfollowed_byte; 32];
        let peer = GossipPeer::new([&followed]);
        let mut log = GossipLog::new(GossipLimits::default());

        let rep_ids = match peer.handle(
            &mut log,
            GossipMessage::Ids {
                journal: unfollowed_digest,
                ids: ids.clone(),
            },
            &mut |_| true,
        ) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "handle Ids failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(rep_ids.ignored);
        prop_assert!(rep_ids.replies.is_empty());

        let rep_want = match peer.handle(
            &mut log,
            GossipMessage::Want {
                journal: unfollowed_digest,
                ids,
            },
            &mut |_| true,
        ) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "handle Want failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(rep_want.ignored);
        prop_assert!(rep_want.replies.is_empty());

        let rep_rec = match peer.handle(
            &mut log,
            GossipMessage::Records {
                journal: unfollowed_digest,
                records: vec![vec![1, 2, 3]],
            },
            &mut |_| true,
        ) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "handle Records failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(rep_rec.ignored);
        prop_assert_eq!(rep_rec.admitted, 0);
        prop_assert_eq!(rep_rec.rejected, 0);
    }

    #[test]
    fn prop_misfiled_corrupt_and_refused_records_accounted_cleanly(
        seq_valid in 1u64..1_000,
        seq_wrong in 1u64..1_000,
        junk in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let j_a = [10u8; 32];
        let j_b = [20u8; 32];
        let j_a_id = journal_id_from(j_a);
        let j_b_id = journal_id_from(j_b);

        let mut src = GossipLog::new(GossipLimits::default());
        prop_assert!(src.publish(&make_fence(j_a, seq_valid)).is_ok());
        prop_assert!(src.publish(&make_fence(j_b, seq_wrong)).is_ok());

        let wire_valid = match src.ids(&j_a_id).first().and_then(|id| src.get(*id)) {
            Some(w) => w.to_vec(),
            None => {
                prop_assert!(false, "missing valid wire record");
                return Ok(());
            }
        };
        let wire_misfiled = match src.ids(&j_b_id).first().and_then(|id| src.get(*id)) {
            Some(w) => w.to_vec(),
            None => {
                prop_assert!(false, "missing misfiled wire record");
                return Ok(());
            }
        };

        let peer = GossipPeer::new([&j_a_id]);
        let mut dst = GossipLog::new(GossipLimits::default());
        let report = match peer.handle(
            &mut dst,
            GossipMessage::Records {
                journal: j_a,
                records: vec![wire_valid.clone(), wire_misfiled, junk],
            },
            &mut |_| true,
        ) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "handle Records failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(report.admitted, 1);
        prop_assert_eq!(report.rejected, 2);
        prop_assert_eq!(report.refused, 0);

        // Sending the same valid record again counts as duplicate.
        let dup_report = match peer.handle(
            &mut dst,
            GossipMessage::Records {
                journal: j_a,
                records: vec![wire_valid.clone()],
            },
            &mut |_| true,
        ) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "handle duplicate failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(dup_report.duplicate, 1);
        prop_assert_eq!(dup_report.admitted, 0);

        // Policy refusal increments `refused` on a fresh log.
        let mut strict_dst = GossipLog::new(GossipLimits::default());
        let ref_report = match peer.handle(
            &mut strict_dst,
            GossipMessage::Records {
                journal: j_a,
                records: vec![wire_valid],
            },
            &mut |_| false,
        ) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "handle refused failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(ref_report.refused, 1);
        prop_assert_eq!(ref_report.admitted, 0);
    }
}

#[test]
fn oversize_and_over_limit_messages_are_rejected() {
    let oversize = vec![0u8; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        GossipMessage::decode(&oversize),
        Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
    );

    let j = journal_id_from([1u8; 32]);
    let peer = GossipPeer::new([&j]);
    let mut log = GossipLog::new(GossipLimits::default());

    let too_many_summaries = vec![
        JournalSummary {
            journal: [1u8; 32],
            count: 0,
            digest: [0u8; 32],
        };
        MAX_JOURNALS_PER_MESSAGE + 1
    ];
    assert_eq!(
        peer.handle(
            &mut log,
            GossipMessage::Summaries(too_many_summaries),
            &mut |_| true
        ),
        Err(ExchangeError::TooMany {
            count: MAX_JOURNALS_PER_MESSAGE + 1,
            limit: MAX_JOURNALS_PER_MESSAGE,
        })
    );

    let too_many_ids = vec![[2u8; 32]; MAX_IDS_PER_MESSAGE + 1];
    assert_eq!(
        peer.handle(
            &mut log,
            GossipMessage::Ids {
                journal: [1u8; 32],
                ids: too_many_ids.clone(),
            },
            &mut |_| true,
        ),
        Err(ExchangeError::TooMany {
            count: MAX_IDS_PER_MESSAGE + 1,
            limit: MAX_IDS_PER_MESSAGE,
        })
    );

    assert_eq!(
        peer.handle(
            &mut log,
            GossipMessage::Want {
                journal: [1u8; 32],
                ids: too_many_ids,
            },
            &mut |_| true,
        ),
        Err(ExchangeError::TooMany {
            count: MAX_IDS_PER_MESSAGE + 1,
            limit: MAX_IDS_PER_MESSAGE,
        })
    );
}
