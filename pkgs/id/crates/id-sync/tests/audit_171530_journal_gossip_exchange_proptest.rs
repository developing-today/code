//! Property-based tests for `id_sync::journal_gossip_exchange`.
//!
//! Covers canonical postcard encoding/decoding and trailing/oversize
//! rejection across all `GossipMessage` variants, full two-peer gossip
//! convergence and quiet-round idempotence, unfollowed-journal isolation,
//! `MAX_JOURNALS_PER_MESSAGE` / `MAX_IDS_PER_MESSAGE` limit enforcement,
//! and malformed/policy-refused record accounting.
//!
//! Refs #27653.

use std::collections::BTreeSet;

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

fn journal_id(byte: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

fn make_fence(journal: u8, seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_id(journal),
        scope_digest: [9_u8; 32],
        fenced_writer_key: SigningKey::from_bytes(&[1_u8; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn arb_message() -> impl Strategy<Value = GossipMessage> {
    prop_oneof![
        prop::collection::vec(
            (any::<[u8; 32]>(), any::<u64>(), any::<[u8; 32]>()).prop_map(
                |(journal, count, digest)| JournalSummary {
                    journal,
                    count,
                    digest,
                }
            ),
            0..=6,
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
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=32), 0..=6)
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Every `GossipMessage` variant round-trips losslessly through canonical
    /// postcard, while trailing bytes and oversize frames are rejected.
    #[test]
    fn prop_gossip_message_canonical_roundtrip_and_framing_errors(
        msg in arb_message(),
        extra_byte in any::<u8>(),
    ) {
        let bytes = msg
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        prop_assert!(bytes.len() <= MAX_MESSAGE_BYTES);

        let decoded = GossipMessage::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &msg);

        let mut with_trailing = bytes;
        with_trailing.push(extra_byte);
        prop_assert_eq!(
            GossipMessage::decode(&with_trailing),
            Err(ExchangeError::Malformed)
        );

        prop_assert_eq!(GossipMessage::decode(&[]), Err(ExchangeError::Malformed));
    }

    /// Two peers following overlapping journals converge to identical
    /// summaries for every shared journal, ignore unfollowed journals, and
    /// exchange only the opening summary once already in sync.
    #[test]
    fn prop_two_peer_exchange_converges_and_isolates_unfollowed(
        a_seqs in prop::collection::btree_set(1_u64..=20_u64, 0..=5),
        b_seqs in prop::collection::btree_set(1_u64..=20_u64, 0..=5),
        unfollowed_seqs in prop::collection::btree_set(1_u64..=10_u64, 0..=3),
    ) {
        let j_shared = journal_id(1);
        let j_other = journal_id(2);

        let mut log_a = GossipLog::new(GossipLimits::default());
        for seq in &a_seqs {
            log_a
                .publish(&make_fence(1, *seq))
                .map_err(|err| TestCaseError::fail(format!("publish a failed: {err}")))?;
        }
        for seq in &unfollowed_seqs {
            log_a
                .publish(&make_fence(2, *seq))
                .map_err(|err| TestCaseError::fail(format!("publish unfollowed failed: {err}")))?;
        }

        let mut log_b = GossipLog::new(GossipLimits::default());
        for seq in &b_seqs {
            log_b
                .publish(&make_fence(1, *seq))
                .map_err(|err| TestCaseError::fail(format!("publish b failed: {err}")))?;
        }

        let peer_a = GossipPeer::new([&j_shared, &j_other]);
        let peer_b = GossipPeer::new([&j_shared]);
        prop_assert!(peer_a.follows(&j_shared));
        prop_assert!(peer_a.follows(&j_other));
        prop_assert!(peer_b.follows(&j_shared));
        prop_assert!(!peer_b.follows(&j_other));

        let mut to_b = vec![
            peer_a
                .open(&log_a)
                .encode()
                .map_err(|err| TestCaseError::fail(format!("open encode failed: {err}")))?,
        ];
        let mut to_a: Vec<Vec<u8>> = Vec::new();
        for _ in 0..8 {
            if to_b.is_empty() && to_a.is_empty() {
                break;
            }
            for wire in std::mem::take(&mut to_b) {
                let msg = GossipMessage::decode(&wire)
                    .map_err(|err| TestCaseError::fail(format!("decode b failed: {err}")))?;
                let rep = peer_b
                    .handle(&mut log_b, msg, &mut |_| true)
                    .map_err(|err| TestCaseError::fail(format!("handle b failed: {err}")))?;
                for r in rep.replies {
                    to_a.push(
                        r.encode()
                            .map_err(|err| TestCaseError::fail(format!("reply encode: {err}")))?,
                    );
                }
            }
            for wire in std::mem::take(&mut to_a) {
                let msg = GossipMessage::decode(&wire)
                    .map_err(|err| TestCaseError::fail(format!("decode a failed: {err}")))?;
                let rep = peer_a
                    .handle(&mut log_a, msg, &mut |_| true)
                    .map_err(|err| TestCaseError::fail(format!("handle a failed: {err}")))?;
                for r in rep.replies {
                    to_b.push(
                        r.encode()
                            .map_err(|err| TestCaseError::fail(format!("reply encode: {err}")))?,
                    );
                }
            }
        }
        prop_assert!(to_a.is_empty() && to_b.is_empty());

        let union_count: BTreeSet<u64> = a_seqs.union(&b_seqs).copied().collect();
        let sum_a = log_a.summary(&j_shared);
        let sum_b = log_b.summary(&j_shared);
        prop_assert_eq!(sum_a.count, union_count.len() as u64);
        prop_assert_eq!(sum_b.count, union_count.len() as u64);
        prop_assert_eq!(sum_a.digest, sum_b.digest);

        // Unfollowed journal was never replicated to peer_b.
        prop_assert_eq!(log_b.summary(&j_other).count, 0);

        // Second round when synced produces zero replies.
        let rep_quiet = peer_b
            .handle(&mut log_b, peer_a.open(&log_a), &mut |_| true)
            .map_err(|err| TestCaseError::fail(format!("quiet handle failed: {err}")))?;
        prop_assert!(rep_quiet.replies.is_empty());
    }

    /// `handle` rejects messages over journal/id limits with `TooMany`,
    /// ignores unfollowed journals, and counts malformed records as `rejected`.
    #[test]
    fn prop_handle_enforces_limits_and_accounts_bad_records(
        bad_records in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=24), 1..=6),
    ) {
        let j_followed = journal_id(10);
        let peer = GossipPeer::new([&j_followed]);
        let mut log = GossipLog::new(GossipLimits::default());

        // Unfollowed journal Ids/Want/Records are ignored without error.
        let unfollowed = [99_u8; 32];
        let rep_ign = peer
            .handle(
                &mut log,
                GossipMessage::Records {
                    journal: unfollowed,
                    records: bad_records.clone(),
                },
                &mut |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("ignored handle failed: {err}")))?;
        prop_assert!(rep_ign.ignored);
        prop_assert_eq!(rep_ign.rejected, 0);

        // Malformed wire records for a followed journal are counted as rejected.
        let expected_bad = bad_records.len();
        let rep_bad = peer
            .handle(
                &mut log,
                GossipMessage::Records {
                    journal: [10_u8; 32],
                    records: bad_records,
                },
                &mut |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("bad records handle failed: {err}")))?;
        prop_assert!(!rep_bad.ignored);
        prop_assert_eq!(rep_bad.rejected, expected_bad);
        prop_assert_eq!(rep_bad.admitted, 0);

        // TooMany on Summaries and Ids.
        let too_many_summaries = vec![
            JournalSummary {
                journal: [10_u8; 32],
                count: 0,
                digest: [0_u8; 32],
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

        let too_many_ids = vec![[1_u8; 32]; MAX_IDS_PER_MESSAGE + 1];
        prop_assert_eq!(
            peer.handle(
                &mut log,
                GossipMessage::Ids {
                    journal: [10_u8; 32],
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
}

#[test]
fn oversize_buffer_rejected_before_parsing() {
    let oversize = vec![0_u8; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        GossipMessage::decode(&oversize),
        Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
    );
}
