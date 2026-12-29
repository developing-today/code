//! Property-based integration tests for `id_sync::journal_gossip_exchange`
//! (Run 88, Refs #4406, #27653).
//!
//! Covers:
//! - Canonical postcard encode/decode round-trip across all `GossipMessage` variants,
//!   trailing-byte rejection, and `MAX_MESSAGE_BYTES` cap enforcement.
//! - Multi-journal two-peer convergence over encoded wire bytes, unfollowed-journal
//!   isolation, and 1-message quiescent re-runs once converged.
//! - Misfiled, malformed, duplicate, and policy-refused record accounting without
//!   aborting the exchange.
//! - `MAX_JOURNALS_PER_MESSAGE` and `MAX_IDS_PER_MESSAGE` limit enforcement (`TooMany`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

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

fn journal_from(digest: [u8; 32]) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn fence_record(journal_byte: u8, seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_from([journal_byte; 32]),
        scope_digest: [9u8; 32],
        fenced_writer_key: SigningKey::from_bytes(&[1u8; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn gossip_message_strategy() -> impl Strategy<Value = GossipMessage> {
    prop_oneof![
        prop::collection::vec(
            (any::<[u8; 32]>(), any::<u64>(), any::<[u8; 32]>()).prop_map(
                |(journal, count, digest)| JournalSummary {
                    journal,
                    count,
                    digest,
                }
            ),
            0..8,
        )
        .prop_map(GossipMessage::Summaries),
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
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..6),
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

fn drive_exchange(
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

    if !to_a.is_empty() || !to_b.is_empty() {
        return Err(ExchangeError::Malformed);
    }
    Ok((sent, total))
}

proptest! {
    #[test]
    fn gossip_message_canonical_round_trip_and_trailing_bytes_rejected(
        msg in gossip_message_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let Ok(encoded) = msg.encode() else {
            return Err(TestCaseError::fail("small GossipMessage must encode"));
        };
        let Ok(decoded) = GossipMessage::decode(&encoded) else {
            return Err(TestCaseError::fail("encoded GossipMessage must decode"));
        };
        prop_assert_eq!(decoded, msg);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(
            GossipMessage::decode(&with_trailing),
            Err(ExchangeError::Malformed)
        );
    }

    #[test]
    fn two_peers_converge_on_shared_journals_and_isolate_unfollowed(
        a_recs in prop::collection::vec((1u8..=4, 0u64..16), 0..16),
        b_recs in prop::collection::vec((1u8..=4, 0u64..16), 0..16),
    ) {
        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        let mut expected_shared: [BTreeSet<u64>; 2] = [BTreeSet::new(), BTreeSet::new()];
        let mut b_j1_initial = BTreeSet::new();
        let mut a_j4_initial = BTreeSet::new();

        for (j, seq) in a_recs {
            let _ = log_a.publish(&fence_record(j, seq));
            if j == 2 {
                expected_shared[0].insert(seq);
            } else if j == 3 {
                expected_shared[1].insert(seq);
            } else if j == 4 {
                a_j4_initial.insert(seq);
            }
        }
        for (j, seq) in b_recs {
            let _ = log_b.publish(&fence_record(j, seq));
            if j == 2 {
                expected_shared[0].insert(seq);
            } else if j == 3 {
                expected_shared[1].insert(seq);
            } else if j == 1 {
                b_j1_initial.insert(seq);
            }
        }

        let j1 = journal_from([1; 32]);
        let j2 = journal_from([2; 32]);
        let j3 = journal_from([3; 32]);
        let j4 = journal_from([4; 32]);

        let pa = GossipPeer::new([&j1, &j2, &j3]);
        let pb = GossipPeer::new([&j2, &j3, &j4]);

        let Ok((_sent, report)) = drive_exchange(&mut log_a, &pa, &mut log_b, &pb) else {
            return Err(TestCaseError::fail("exchange must converge cleanly"));
        };
        prop_assert_eq!(report.rejected, 0);
        prop_assert_eq!(report.refused, 0);

        // Shared journals converge to exact union.
        prop_assert_eq!(log_a.summary(&j2), log_b.summary(&j2));
        prop_assert_eq!(log_a.summary(&j3), log_b.summary(&j3));
        prop_assert_eq!(log_a.summary(&j2).count, expected_shared[0].len() as u64);
        prop_assert_eq!(log_a.summary(&j3).count, expected_shared[1].len() as u64);

        // Unfollowed journals remain completely isolated.
        prop_assert_eq!(log_b.summary(&j1).count, b_j1_initial.len() as u64);
        prop_assert_eq!(log_a.summary(&j4).count, a_j4_initial.len() as u64);

        // Second pass over already-converged peers sends only the opening Summaries message.
        let Ok((sent2, report2)) = drive_exchange(&mut log_a, &pa, &mut log_b, &pb) else {
            return Err(TestCaseError::fail("quiescent re-run must succeed"));
        };
        prop_assert_eq!(sent2, 1);
        prop_assert_eq!(report2.admitted, 0);
    }

    #[test]
    fn misfiled_and_corrupt_records_are_counted_without_aborting_valid_ones(
        valid_seq in 0u64..1000,
        misfiled_seq in 0u64..1000,
        policy_allow in any::<bool>(),
    ) {
        let j1 = journal_from([1; 32]);
        let peer = GossipPeer::new([&j1]);
        let mut log = GossipLog::new(GossipLimits::default());

        let Ok(valid_wire) = fence_record(1, valid_seq).encode() else {
            return Err(TestCaseError::fail("valid fence record must encode"));
        };
        let Ok(misfiled_wire) = fence_record(2, misfiled_seq).encode() else {
            return Err(TestCaseError::fail("misfiled fence record must encode"));
        };

        let batch = GossipMessage::Records {
            journal: [1; 32],
            records: vec![
                misfiled_wire,
                vec![0xff, 0x00, 0xfe],
                valid_wire.clone(),
                valid_wire,
            ],
        };

        let Ok(report) = peer.handle(&mut log, batch, &mut |_| policy_allow) else {
            return Err(TestCaseError::fail("Records handling must not error on bad records"));
        };
        prop_assert!(!report.ignored);
        prop_assert_eq!(report.rejected, 2);
        if policy_allow {
            prop_assert_eq!(report.admitted, 1);
            prop_assert_eq!(report.duplicate, 1);
            prop_assert_eq!(report.refused, 0);
            prop_assert_eq!(log.summary(&j1).count, 1);
        } else {
            prop_assert_eq!(report.admitted, 0);
            prop_assert_eq!(report.duplicate, 0);
            prop_assert_eq!(report.refused, 2);
            prop_assert_eq!(log.summary(&j1).count, 0);
        }
    }
}

#[test]
fn oversize_messages_and_over_limit_counts_return_typed_errors() {
    let oversize = vec![0u8; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        GossipMessage::decode(&oversize),
        Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
    );

    let j1 = journal_from([1; 32]);
    let peer = GossipPeer::new([&j1]);
    let mut log = GossipLog::new(GossipLimits::default());

    let too_many_summaries = GossipMessage::Summaries(vec![
        JournalSummary {
            journal: [1; 32],
            count: 0,
            digest: [0; 32],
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
        journal: [1; 32],
        ids: vec![[0; 32]; MAX_IDS_PER_MESSAGE + 1],
    };
    assert_eq!(
        peer.handle(&mut log, too_many_ids, &mut |_| true),
        Err(ExchangeError::TooMany {
            count: MAX_IDS_PER_MESSAGE + 1,
            limit: MAX_IDS_PER_MESSAGE,
        })
    );

    let ignored = peer
        .handle(
            &mut log,
            GossipMessage::Ids {
                journal: [9; 32],
                ids: vec![[0; 32]],
            },
            &mut |_| true,
        )
        .unwrap();
    assert!(ignored.ignored);
    assert!(ignored.replies.is_empty());
}
