//! Property-based tests for `id_sync::journal_gossip_exchange`
//! (`GossipMessage` canonical postcard round-trips and limits, `GossipPeer`
//! follow sets, four-step peer convergence, idempotency, unfollowed journal
//! isolation, and policy/misfiled/duplicate/corrupt record accounting).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{Admitted, GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_exchange::{
    ExchangeError, GossipMessage, GossipPeer, HandleReport, JournalSummary, MAX_IDS_PER_MESSAGE,
    MAX_JOURNALS_PER_MESSAGE, MAX_MESSAGE_BYTES,
};
use proptest::prelude::*;

const fn journal_from(digest: [u8; 32]) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn make_fence(journal_tag: u8, seq: u64, writer_seed: u8) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_from([journal_tag; 32]),
        scope_digest: [journal_tag.wrapping_add(1); 32],
        fenced_writer_key: SigningKey::from_bytes(&[writer_seed; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn run_exchange(
    log_a: &mut GossipLog,
    peer_a: &GossipPeer,
    log_b: &mut GossipLog,
    peer_b: &GossipPeer,
) -> Result<(usize, HandleReport), TestCaseError> {
    let open_bytes = peer_a
        .open(log_a)
        .encode()
        .map_err(|err| TestCaseError::fail(format!("open encode failed: {err}")))?;
    let mut to_b = vec![open_bytes];
    let mut to_a: Vec<Vec<u8>> = Vec::new();
    let mut sent = 1usize;
    let mut total = HandleReport::default();

    for _ in 0..8 {
        if to_a.is_empty() && to_b.is_empty() {
            break;
        }
        for bytes in std::mem::take(&mut to_b) {
            let msg = GossipMessage::decode(&bytes)
                .map_err(|err| TestCaseError::fail(format!("decode to_b failed: {err}")))?;
            let report = peer_b
                .handle(log_b, msg, &mut |_| true)
                .map_err(|err| TestCaseError::fail(format!("handle B failed: {err}")))?;
            for reply in &report.replies {
                let encoded = reply
                    .encode()
                    .map_err(|err| TestCaseError::fail(format!("encode B reply failed: {err}")))?;
                to_a.push(encoded);
                sent += 1;
            }
            total.admitted += report.admitted;
            total.duplicate += report.duplicate;
            total.refused += report.refused;
            total.rejected += report.rejected;
        }
        for bytes in std::mem::take(&mut to_a) {
            let msg = GossipMessage::decode(&bytes)
                .map_err(|err| TestCaseError::fail(format!("decode to_a failed: {err}")))?;
            let report = peer_a
                .handle(log_a, msg, &mut |_| true)
                .map_err(|err| TestCaseError::fail(format!("handle A failed: {err}")))?;
            for reply in &report.replies {
                let encoded = reply
                    .encode()
                    .map_err(|err| TestCaseError::fail(format!("encode A reply failed: {err}")))?;
                to_b.push(encoded);
                sent += 1;
            }
            total.admitted += report.admitted;
            total.duplicate += report.duplicate;
            total.refused += report.refused;
            total.rejected += report.rejected;
        }
    }

    prop_assert!(to_a.is_empty() && to_b.is_empty());
    Ok((sent, total))
}

fn arb_gossip_message() -> impl Strategy<Value = GossipMessage> {
    let summaries = prop::collection::vec(
        (any::<[u8; 32]>(), any::<u64>(), any::<[u8; 32]>()).prop_map(
            |(journal, count, digest)| JournalSummary {
                journal,
                count,
                digest,
            },
        ),
        0..=8,
    )
    .prop_map(GossipMessage::Summaries);

    let ids = (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..=8),
    )
        .prop_map(|(journal, ids)| GossipMessage::Ids { journal, ids });

    let want = (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..=8),
    )
        .prop_map(|(journal, ids)| GossipMessage::Want { journal, ids });

    let records = (
        any::<[u8; 32]>(),
        prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=64), 0..=6),
    )
        .prop_map(|(journal, records)| GossipMessage::Records { journal, records });

    prop_oneof![summaries, ids, want, records]
}

#[test]
fn oversize_messages_and_limit_caps_are_rejected() {
    let oversize = vec![0u8; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        GossipMessage::decode(&oversize),
        Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
    );
    assert_eq!(GossipMessage::decode(&[]), Err(ExchangeError::Malformed));

    let j = journal_from([1u8; 32]);
    let peer = GossipPeer::new([&j]);
    let mut log = GossipLog::new(GossipLimits::default());

    let too_many_summaries = GossipMessage::Summaries(vec![
        JournalSummary {
            journal: [1u8; 32],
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
        journal: [1u8; 32],
        ids: vec![[0u8; 32]; MAX_IDS_PER_MESSAGE + 1],
    };
    assert_eq!(
        peer.handle(&mut log, too_many_ids, &mut |_| true),
        Err(ExchangeError::TooMany {
            count: MAX_IDS_PER_MESSAGE + 1,
            limit: MAX_IDS_PER_MESSAGE,
        })
    );

    let too_many_want = GossipMessage::Want {
        journal: [1u8; 32],
        ids: vec![[0u8; 32]; MAX_IDS_PER_MESSAGE + 1],
    };
    assert_eq!(
        peer.handle(&mut log, too_many_want, &mut |_| true),
        Err(ExchangeError::TooMany {
            count: MAX_IDS_PER_MESSAGE + 1,
            limit: MAX_IDS_PER_MESSAGE,
        })
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn gossip_message_canonical_roundtrip_and_trailing_rejection(
        msg in arb_gossip_message(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = msg
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = GossipMessage::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &msg);

        let mut with_trailing = encoded;
        with_trailing.push(extra_byte);
        prop_assert_eq!(
            GossipMessage::decode(&with_trailing),
            Err(ExchangeError::Malformed)
        );
    }

    #[test]
    fn peer_follow_set_is_sorted_deduplicated_and_matches_open(
        tags in prop::collection::vec(1u8..=32u8, 0..=16),
    ) {
        let journals: Vec<JournalId> = tags.iter().map(|t| journal_from([*t; 32])).collect();
        let peer = GossipPeer::new(journals.iter());
        let unique: BTreeSet<[u8; 32]> = tags.iter().map(|t| [*t; 32]).collect();

        let listed = peer.journals();
        prop_assert_eq!(listed.len(), unique.len());
        for (j, expected_digest) in listed.iter().zip(unique.iter()) {
            prop_assert_eq!(j.content_id().digest(), expected_digest);
            prop_assert!(peer.follows(j));
        }
        prop_assert!(!peer.follows(&journal_from([0xFFu8; 32])));

        let log = GossipLog::new(GossipLimits::default());
        let opened = peer.open(&log);
        let opened_debug = format!("{opened:?}");
        let GossipMessage::Summaries(summaries) = opened else {
            return Err(TestCaseError::fail(format!(
                "expected Summaries, got {opened_debug}"
            )));
        };
        prop_assert_eq!(summaries.len(), unique.len());
        for (summary, expected_digest) in summaries.iter().zip(unique.iter()) {
            prop_assert_eq!(&summary.journal, expected_digest);
            prop_assert_eq!(summary.count, 0);
        }
    }

    #[test]
    fn two_peers_converge_on_shared_journals_and_isolate_unfollowed(
        a_seqs_j1 in prop::collection::btree_set(1u64..=25u64, 0..=8),
        b_seqs_j1 in prop::collection::btree_set(1u64..=25u64, 0..=8),
        a_seqs_j2 in prop::collection::btree_set(1u64..=25u64, 0..=6),
        b_seqs_j2 in prop::collection::btree_set(1u64..=25u64, 0..=6),
        unfollowed_seqs in prop::collection::btree_set(1u64..=10u64, 1..=4),
    ) {
        let j1 = journal_from([1u8; 32]);
        let j2 = journal_from([2u8; 32]);
        let j3 = journal_from([3u8; 32]);

        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        for seq in &a_seqs_j1 {
            let _ = log_a
                .publish(&make_fence(1, *seq, 10))
                .map_err(|err| TestCaseError::fail(format!("publish a j1: {err}")))?;
        }
        for seq in &b_seqs_j1 {
            let _ = log_b
                .publish(&make_fence(1, *seq, 10))
                .map_err(|err| TestCaseError::fail(format!("publish b j1: {err}")))?;
        }
        for seq in &a_seqs_j2 {
            let _ = log_a
                .publish(&make_fence(2, *seq, 20))
                .map_err(|err| TestCaseError::fail(format!("publish a j2: {err}")))?;
        }
        for seq in &b_seqs_j2 {
            let _ = log_b
                .publish(&make_fence(2, *seq, 20))
                .map_err(|err| TestCaseError::fail(format!("publish b j2: {err}")))?;
        }
        for seq in &unfollowed_seqs {
            let _ = log_a
                .publish(&make_fence(3, *seq, 30))
                .map_err(|err| TestCaseError::fail(format!("publish a j3: {err}")))?;
        }

        let peer_a = GossipPeer::new([&j1, &j2, &j3]);
        let peer_b = GossipPeer::new([&j1, &j2]);

        let (_sent, report) = run_exchange(&mut log_a, &peer_a, &mut log_b, &peer_b)?;
        prop_assert_eq!(report.rejected, 0);
        prop_assert_eq!(report.refused, 0);

        // Shared journals converge to exact union.
        let union_j1: BTreeSet<u64> = a_seqs_j1.union(&b_seqs_j1).copied().collect();
        let union_j2: BTreeSet<u64> = a_seqs_j2.union(&b_seqs_j2).copied().collect();
        prop_assert_eq!(log_a.summary(&j1), log_b.summary(&j1));
        prop_assert_eq!(log_a.summary(&j2), log_b.summary(&j2));
        prop_assert_eq!(
            u64::try_from(union_j1.len()).unwrap_or(u64::MAX),
            log_a.summary(&j1).count
        );
        prop_assert_eq!(
            u64::try_from(union_j2.len()).unwrap_or(u64::MAX),
            log_a.summary(&j2).count
        );

        // Unfollowed journal j3 never leaks to peer_b.
        prop_assert_eq!(log_b.summary(&j3).count, 0);

        // Second exchange on already-converged logs sends only the opening Summaries.
        let (sent_again, report_again) = run_exchange(&mut log_a, &peer_a, &mut log_b, &peer_b)?;
        prop_assert_eq!(sent_again, 1);
        prop_assert_eq!(report_again.admitted, 0);
    }

    #[test]
    fn handle_counts_ignored_refused_misfiled_corrupt_and_duplicate_records(
        seq in 1u64..=100u64,
        garbage in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let j1 = journal_from([1u8; 32]);
        let j2 = journal_from([2u8; 32]);
        let peer_j1 = GossipPeer::new([&j1]);

        let mut src_log = GossipLog::new(GossipLimits::default());
        let admitted_j1 = src_log
            .publish(&make_fence(1, seq, 11))
            .map_err(|err| TestCaseError::fail(format!("publish j1: {err}")))?;
        let Admitted::New(id_j1) = admitted_j1 else {
            return Err(TestCaseError::fail(format!(
                "expected Admitted::New for j1, got {admitted_j1:?}"
            )));
        };
        let admitted_j2 = src_log
            .publish(&make_fence(2, seq, 22))
            .map_err(|err| TestCaseError::fail(format!("publish j2: {err}")))?;
        let Admitted::New(id_j2) = admitted_j2 else {
            return Err(TestCaseError::fail(format!(
                "expected Admitted::New for j2, got {admitted_j2:?}"
            )));
        };

        let wire_j1 = src_log
            .get(id_j1)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| TestCaseError::fail("missing wire_j1"))?;
        let wire_j2 = src_log
            .get(id_j2)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| TestCaseError::fail("missing wire_j2"))?;

        let mut dst_log = GossipLog::new(GossipLimits::default());

        // Unfollowed journal messages are marked ignored.
        let ignored_rep = peer_j1
            .handle(
                &mut dst_log,
                GossipMessage::Records {
                    journal: [2u8; 32],
                    records: vec![wire_j2.clone()],
                },
                &mut |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("ignored handle failed: {err}")))?;
        prop_assert!(ignored_rep.ignored);
        prop_assert_eq!(ignored_rep.admitted, 0);

        // Policy refusal increments refused, not rejected.
        let refused_rep = peer_j1
            .handle(
                &mut dst_log,
                GossipMessage::Records {
                    journal: [1u8; 32],
                    records: vec![wire_j1.clone()],
                },
                &mut |_| false,
            )
            .map_err(|err| TestCaseError::fail(format!("refused handle failed: {err}")))?;
        prop_assert_eq!(refused_rep.refused, 1);
        prop_assert_eq!(refused_rep.admitted, 0);
        prop_assert_eq!(refused_rep.rejected, 0);

        // Admitting valid + duplicate + misfiled (j2 under j1) + corrupt bytes.
        let mixed_rep = peer_j1
            .handle(
                &mut dst_log,
                GossipMessage::Records {
                    journal: [1u8; 32],
                    records: vec![wire_j1.clone(), wire_j1, wire_j2, garbage],
                },
                &mut |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("mixed handle failed: {err}")))?;
        prop_assert!(!mixed_rep.ignored);
        prop_assert_eq!(mixed_rep.admitted, 1);
        prop_assert_eq!(mixed_rep.duplicate, 1);
        prop_assert_eq!(mixed_rep.refused, 0);
        prop_assert_eq!(mixed_rep.rejected, 2);
    }
}
