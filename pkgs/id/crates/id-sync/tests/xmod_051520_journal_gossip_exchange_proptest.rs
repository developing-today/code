//! Property-based tests for `journal_gossip_exchange` wire codec,
//! two-peer convergence, journal isolation, record accounting, and
//! bounded-message limits.
//!
//! Refs #27653, #4406.
//!
//! # ABI Boundary Note
//!
//! Host-side Rust property tests exercising `journal_gossip_exchange`
//! (`GossipMessage`, `GossipPeer`, `HandleReport`, `JournalSummary`,
//! `ExchangeError`) strictly above the Roc host ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-world/platform.roc`.
//! No C/Wasm FFI symbols or Roc platform bindings are declared or crossed here.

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

const fn journal_id_from(digest: [u8; 32]) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn fence_record(journal_digest: [u8; 32], writer_seed: u8, seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_id_from(journal_digest),
        scope_digest: [0x5a; 32],
        fenced_writer_key: SigningKey::from_bytes(&[writer_seed; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn arb_summary() -> impl Strategy<Value = JournalSummary> {
    (
        prop::array::uniform32(any::<u8>()),
        any::<u64>(),
        prop::array::uniform32(any::<u8>()),
    )
        .prop_map(|(journal, count, digest)| JournalSummary {
            journal,
            count,
            digest,
        })
}

fn arb_gossip_message() -> impl Strategy<Value = GossipMessage> {
    prop_oneof![
        prop::collection::vec(arb_summary(), 0..=8).prop_map(GossipMessage::Summaries),
        (
            prop::array::uniform32(any::<u8>()),
            prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..=12),
        )
            .prop_map(|(journal, ids)| GossipMessage::Ids { journal, ids }),
        (
            prop::array::uniform32(any::<u8>()),
            prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..=12),
        )
            .prop_map(|(journal, ids)| GossipMessage::Want { journal, ids }),
        (
            prop::array::uniform32(any::<u8>()),
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=64), 0..=8),
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

fn run_exchange(
    log_a: &mut GossipLog,
    peer_a: &GossipPeer,
    log_b: &mut GossipLog,
    peer_b: &GossipPeer,
) -> Result<(usize, HandleReport), String> {
    let opener = peer_a
        .open(log_a)
        .encode()
        .map_err(|err| format!("open encode failed: {err}"))?;
    let mut to_b = vec![opener];
    let mut to_a: Vec<Vec<u8>> = Vec::new();
    let mut sent = 1_usize;
    let mut total = HandleReport::default();

    for _ in 0..8 {
        if to_a.is_empty() && to_b.is_empty() {
            break;
        }
        for bytes in std::mem::take(&mut to_b) {
            let msg =
                GossipMessage::decode(&bytes).map_err(|err| format!("b decode failed: {err}"))?;
            let report = peer_b
                .handle(log_b, msg, &mut |_| true)
                .map_err(|err| format!("b handle failed: {err}"))?;
            for reply in &report.replies {
                to_a.push(
                    reply
                        .encode()
                        .map_err(|err| format!("b reply encode failed: {err}"))?,
                );
                sent = sent.saturating_add(1);
            }
            total.admitted = total.admitted.saturating_add(report.admitted);
            total.duplicate = total.duplicate.saturating_add(report.duplicate);
            total.refused = total.refused.saturating_add(report.refused);
            total.rejected = total.rejected.saturating_add(report.rejected);
        }
        for bytes in std::mem::take(&mut to_a) {
            let msg =
                GossipMessage::decode(&bytes).map_err(|err| format!("a decode failed: {err}"))?;
            let report = peer_a
                .handle(log_a, msg, &mut |_| true)
                .map_err(|err| format!("a handle failed: {err}"))?;
            for reply in &report.replies {
                to_b.push(
                    reply
                        .encode()
                        .map_err(|err| format!("a reply encode failed: {err}"))?,
                );
                sent = sent.saturating_add(1);
            }
            total.admitted = total.admitted.saturating_add(report.admitted);
            total.duplicate = total.duplicate.saturating_add(report.duplicate);
            total.refused = total.refused.saturating_add(report.refused);
            total.rejected = total.rejected.saturating_add(report.rejected);
        }
    }

    if !to_a.is_empty() || !to_b.is_empty() {
        return Err("exchange did not reach quiet state within 8 rounds".to_owned());
    }
    Ok((sent, total))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_gossip_message_canonical_roundtrip_and_trailing_rejected(
        message in arb_gossip_message(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let Ok(encoded) = message.encode() else {
            return Err(TestCaseError::fail("GossipMessage::encode failed"));
        };
        prop_assert!(encoded.len() <= MAX_MESSAGE_BYTES);

        let Ok(decoded) = GossipMessage::decode(&encoded) else {
            return Err(TestCaseError::fail("GossipMessage::decode failed"));
        };
        prop_assert_eq!(&decoded, &message);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(
            GossipMessage::decode(&with_trailing),
            Err(ExchangeError::Malformed)
        );
    }

    #[test]
    fn prop_two_peer_exchange_converges_and_is_idempotent(
        seqs_a1 in prop::collection::btree_set(1_u64..20, 0..=8),
        seqs_b1 in prop::collection::btree_set(1_u64..20, 0..=8),
        seqs_a2 in prop::collection::btree_set(1_u64..20, 0..=8),
        seqs_b2 in prop::collection::btree_set(1_u64..20, 0..=8),
    ) {
        let d1 = [0x11; 32];
        let d2 = [0x22; 32];
        let j1 = journal_id_from(d1);
        let j2 = journal_id_from(d2);

        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        for &s in &seqs_a1 {
            if let Err(err) = log_a.publish(&fence_record(d1, 1, s)) {
                return Err(TestCaseError::fail(format!("publish a1 failed: {err}")));
            }
        }
        for &s in &seqs_b1 {
            if let Err(err) = log_b.publish(&fence_record(d1, 1, s)) {
                return Err(TestCaseError::fail(format!("publish b1 failed: {err}")));
            }
        }
        for &s in &seqs_a2 {
            if let Err(err) = log_a.publish(&fence_record(d2, 2, s)) {
                return Err(TestCaseError::fail(format!("publish a2 failed: {err}")));
            }
        }
        for &s in &seqs_b2 {
            if let Err(err) = log_b.publish(&fence_record(d2, 2, s)) {
                return Err(TestCaseError::fail(format!("publish b2 failed: {err}")));
            }
        }

        let peer = GossipPeer::new([&j1, &j2]);
        let Ok((_sent, report)) = run_exchange(&mut log_a, &peer, &mut log_b, &peer) else {
            return Err(TestCaseError::fail("first exchange failed"));
        };

        let union1: BTreeSet<u64> = seqs_a1.union(&seqs_b1).copied().collect();
        let union2: BTreeSet<u64> = seqs_a2.union(&seqs_b2).copied().collect();
        let expected_admitted = (union1.len() - seqs_a1.len())
            + (union1.len() - seqs_b1.len())
            + (union2.len() - seqs_a2.len())
            + (union2.len() - seqs_b2.len());

        prop_assert_eq!(log_a.summary(&j1), log_b.summary(&j1));
        prop_assert_eq!(log_a.summary(&j2), log_b.summary(&j2));
        prop_assert_eq!(log_a.summary(&j1).count, u64::try_from(union1.len()).unwrap_or(0));
        prop_assert_eq!(log_a.summary(&j2).count, u64::try_from(union2.len()).unwrap_or(0));
        prop_assert_eq!(report.admitted, expected_admitted);
        prop_assert_eq!(report.rejected, 0);
        prop_assert_eq!(report.refused, 0);

        let Ok((second_sent, second_report)) = run_exchange(&mut log_a, &peer, &mut log_b, &peer) else {
            return Err(TestCaseError::fail("second exchange failed"));
        };
        prop_assert_eq!(second_sent, 1);
        prop_assert_eq!(second_report.admitted, 0);
    }

    #[test]
    fn prop_unfollowed_journals_isolated_and_ignored(
        seqs_shared_a in prop::collection::btree_set(1_u64..15, 0..=6),
        seqs_shared_b in prop::collection::btree_set(1_u64..15, 0..=6),
        seqs_only_a in prop::collection::btree_set(1_u64..15, 1..=6),
    ) {
        let d_shared = [0x31; 32];
        let d_only_a = [0x32; 32];
        let j_shared = journal_id_from(d_shared);
        let j_only_a = journal_id_from(d_only_a);

        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        for &s in &seqs_shared_a {
            if let Err(err) = log_a.publish(&fence_record(d_shared, 3, s)) {
                return Err(TestCaseError::fail(format!("publish shared_a failed: {err}")));
            }
        }
        for &s in &seqs_shared_b {
            if let Err(err) = log_b.publish(&fence_record(d_shared, 3, s)) {
                return Err(TestCaseError::fail(format!("publish shared_b failed: {err}")));
            }
        }
        for &s in &seqs_only_a {
            if let Err(err) = log_a.publish(&fence_record(d_only_a, 4, s)) {
                return Err(TestCaseError::fail(format!("publish only_a failed: {err}")));
            }
        }

        let peer_a = GossipPeer::new([&j_shared, &j_only_a]);
        let peer_b = GossipPeer::new([&j_shared]);
        prop_assert!(peer_b.follows(&j_shared));
        prop_assert!(!peer_b.follows(&j_only_a));

        let Ok((_sent, _report)) = run_exchange(&mut log_a, &peer_a, &mut log_b, &peer_b) else {
            return Err(TestCaseError::fail("isolated exchange failed"));
        };
        prop_assert_eq!(log_a.summary(&j_shared), log_b.summary(&j_shared));
        prop_assert_eq!(log_b.summary(&j_only_a).count, 0);

        for msg in [
            GossipMessage::Ids {
                journal: d_only_a,
                ids: vec![[0xaa; 32]],
            },
            GossipMessage::Want {
                journal: d_only_a,
                ids: vec![[0xbb; 32]],
            },
            GossipMessage::Records {
                journal: d_only_a,
                records: vec![vec![1, 2, 3]],
            },
        ] {
            let Ok(rep) = peer_b.handle(&mut log_b, msg, &mut |_| true) else {
                return Err(TestCaseError::fail("ignored message handle failed"));
            };
            prop_assert!(rep.ignored);
            prop_assert!(rep.replies.is_empty());
            prop_assert_eq!(rep.admitted, 0);
        }
    }

    #[test]
    fn prop_records_policy_misfiled_duplicate_and_malformed_accounting(
        seq_good in 1_u64..1000,
        seq_refused in 1001_u64..2000,
        seq_other in 1_u64..1000,
    ) {
        let d1 = [0x41; 32];
        let d2 = [0x42; 32];
        let j1 = journal_id_from(d1);
        let peer = GossipPeer::new([&j1]);
        let mut log = GossipLog::new(GossipLimits::default());

        let Ok(wire_good) = fence_record(d1, 5, seq_good).encode() else {
            return Err(TestCaseError::fail("encode good failed"));
        };
        let Ok(wire_refused) = fence_record(d1, 5, seq_refused).encode() else {
            return Err(TestCaseError::fail("encode refused failed"));
        };
        let Ok(wire_misfiled) = fence_record(d2, 6, seq_other).encode() else {
            return Err(TestCaseError::fail("encode misfiled failed"));
        };

        // First admission: 1 admitted, 1 misfiled rejected, 1 malformed rejected.
        let batch = GossipMessage::Records {
            journal: d1,
            records: vec![wire_good.clone(), wire_misfiled, vec![0xff, 0xff]],
        };
        let Ok(rep1) = peer.handle(&mut log, batch, &mut |_| true) else {
            return Err(TestCaseError::fail("handle batch 1 failed"));
        };
        prop_assert_eq!(rep1.admitted, 1);
        prop_assert_eq!(rep1.duplicate, 0);
        prop_assert_eq!(rep1.refused, 0);
        prop_assert_eq!(rep1.rejected, 2);

        // Re-sending the admitted record counts as duplicate.
        let dup = GossipMessage::Records {
            journal: d1,
            records: vec![wire_good],
        };
        let Ok(rep2) = peer.handle(&mut log, dup, &mut |_| true) else {
            return Err(TestCaseError::fail("handle dup failed"));
        };
        prop_assert_eq!(rep2.admitted, 0);
        prop_assert_eq!(rep2.duplicate, 1);

        // Refusing via policy callback counts as refused and does not admit.
        let refused = GossipMessage::Records {
            journal: d1,
            records: vec![wire_refused],
        };
        let Ok(rep3) = peer.handle(&mut log, refused, &mut |_| false) else {
            return Err(TestCaseError::fail("handle refused failed"));
        };
        prop_assert_eq!(rep3.admitted, 0);
        prop_assert_eq!(rep3.refused, 1);
        prop_assert_eq!(log.summary(&j1).count, 1);
    }

    #[test]
    fn prop_limit_enforcement_too_many_and_too_large(
        extra in 1_usize..=16,
    ) {
        let j = journal_id_from([0x77; 32]);
        let peer = GossipPeer::new([&j]);
        let mut log = GossipLog::new(GossipLimits::default());

        let too_many_summaries = GossipMessage::Summaries(vec![
            JournalSummary {
                journal: [0x77; 32],
                count: 0,
                digest: [0; 32],
            };
            MAX_JOURNALS_PER_MESSAGE + extra
        ]);
        prop_assert_eq!(
            peer.handle(&mut log, too_many_summaries, &mut |_| true),
            Err(ExchangeError::TooMany {
                count: MAX_JOURNALS_PER_MESSAGE + extra,
                limit: MAX_JOURNALS_PER_MESSAGE,
            })
        );

        let too_many_ids = GossipMessage::Ids {
            journal: [0x88; 32],
            ids: vec![[0; 32]; MAX_IDS_PER_MESSAGE + extra],
        };
        prop_assert_eq!(
            peer.handle(&mut log, too_many_ids, &mut |_| true),
            Err(ExchangeError::TooMany {
                count: MAX_IDS_PER_MESSAGE + extra,
                limit: MAX_IDS_PER_MESSAGE,
            })
        );

        let too_many_want = GossipMessage::Want {
            journal: [0x88; 32],
            ids: vec![[0; 32]; MAX_IDS_PER_MESSAGE + extra],
        };
        prop_assert_eq!(
            peer.handle(&mut log, too_many_want, &mut |_| true),
            Err(ExchangeError::TooMany {
                count: MAX_IDS_PER_MESSAGE + extra,
                limit: MAX_IDS_PER_MESSAGE,
            })
        );

        let oversize = vec![0_u8; MAX_MESSAGE_BYTES + extra];
        prop_assert_eq!(
            GossipMessage::decode(&oversize),
            Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + extra))
        );
    }
}

#[test]
fn exchange_constants_and_empty_peer_open_invariants() {
    assert!(MAX_MESSAGE_BYTES > 64);
    assert!(MAX_IDS_PER_MESSAGE > 0);
    assert!(MAX_JOURNALS_PER_MESSAGE > 0);

    let peer = GossipPeer::default();
    let log = GossipLog::new(GossipLimits::default());
    assert_eq!(peer.open(&log), GossipMessage::Summaries(Vec::new()));
}
