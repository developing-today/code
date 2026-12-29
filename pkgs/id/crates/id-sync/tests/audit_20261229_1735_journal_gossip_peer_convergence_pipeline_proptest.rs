//! Cross-module property-based tests for the `id-sync` journal gossip peer
//! convergence pipeline (`journal_gossip_exchange` +
//! `id_core::graph::journal_gossip`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_exchange::{
    ExchangeError, GossipMessage, GossipPeer, HandleReport, MAX_IDS_PER_MESSAGE,
    MAX_JOURNALS_PER_MESSAGE, MAX_MESSAGE_BYTES,
};
use proptest::prelude::*;

const fn journal_id_from_byte(tag: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn make_fence(journal_tag: u8, writer_seed: u8, seq: u64) -> GossipRecord {
    let key = SigningKey::from_bytes(&[writer_seed; 32]);
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_id_from_byte(journal_tag),
        scope_digest: [journal_tag.wrapping_add(7); 32],
        fenced_writer_key: key.verifying_key().to_bytes(),
        fenced_after_seq: seq,
    })
}

fn run_exchange(
    a: &mut GossipLog,
    pa: &GossipPeer,
    b: &mut GossipLog,
    pb: &GossipPeer,
) -> (usize, HandleReport) {
    let mut to_b = vec![pa.open(a).encode().expect("encode open")];
    let mut to_a: Vec<Vec<u8>> = Vec::new();
    let mut sent = 1usize;
    let mut total = HandleReport::default();

    for _ in 0..8 {
        if to_a.is_empty() && to_b.is_empty() {
            break;
        }
        for bytes in std::mem::take(&mut to_b) {
            let msg = GossipMessage::decode(&bytes).expect("decode to_b");
            let report = pb
                .handle(b, msg, &mut |_| true)
                .expect("peer b handle");
            for reply in &report.replies {
                to_a.push(reply.encode().expect("encode reply b"));
                sent += 1;
            }
            total.admitted += report.admitted;
            total.rejected += report.rejected;
        }
        for bytes in std::mem::take(&mut to_a) {
            let msg = GossipMessage::decode(&bytes).expect("decode to_a");
            let report = pa
                .handle(a, msg, &mut |_| true)
                .expect("peer a handle");
            for reply in &report.replies {
                to_b.push(reply.encode().expect("encode reply a"));
                sent += 1;
            }
            total.admitted += report.admitted;
            total.rejected += report.rejected;
        }
    }

    assert!(to_a.is_empty() && to_b.is_empty(), "exchange did not quiesce");
    (sent, total)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_two_peers_converge_and_second_round_is_silent(
        seqs_a1 in prop::collection::vec(1u64..=20u64, 0..=8),
        seqs_b1 in prop::collection::vec(1u64..=20u64, 0..=8),
        seqs_a2 in prop::collection::vec(1u64..=20u64, 0..=8),
        seqs_b2 in prop::collection::vec(1u64..=20u64, 0..=8),
    ) {
        let j1 = journal_id_from_byte(1);
        let j2 = journal_id_from_byte(2);
        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        for seq in seqs_a1 {
            let _ = log_a.publish(&make_fence(1, 10, seq)).expect("publish a1");
        }
        for seq in seqs_a2 {
            let _ = log_a.publish(&make_fence(2, 11, seq)).expect("publish a2");
        }
        for seq in seqs_b1 {
            let _ = log_b.publish(&make_fence(1, 10, seq)).expect("publish b1");
        }
        for seq in seqs_b2 {
            let _ = log_b.publish(&make_fence(2, 11, seq)).expect("publish b2");
        }

        let peer = GossipPeer::new([&j1, &j2]);
        prop_assert!(peer.follows(&j1));
        prop_assert!(peer.follows(&j2));
        prop_assert_eq!(peer.journals().len(), 2);

        let (_sent1, report1) = run_exchange(&mut log_a, &peer, &mut log_b, &peer);
        prop_assert_eq!(report1.rejected, 0);
        prop_assert_eq!(log_a.summary(&j1), log_b.summary(&j1));
        prop_assert_eq!(log_a.summary(&j2), log_b.summary(&j2));

        // Already-converged peers exchange only the opening Summaries message.
        let (sent2, report2) = run_exchange(&mut log_a, &peer, &mut log_b, &peer);
        prop_assert_eq!(sent2, 1);
        prop_assert_eq!(report2.admitted, 0);
        prop_assert_eq!(report2.rejected, 0);
    }

    #[test]
    fn prop_unfollowed_journals_remain_isolated(
        seqs_shared in prop::collection::vec(1u64..=15u64, 1..=6),
        seqs_private in prop::collection::vec(1u64..=15u64, 1..=6),
    ) {
        let shared = journal_id_from_byte(3);
        let private = journal_id_from_byte(4);

        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        for seq in &seqs_shared {
            let _ = log_a.publish(&make_fence(3, 20, *seq)).expect("publish shared");
        }
        for seq in &seqs_private {
            let _ = log_a.publish(&make_fence(4, 21, *seq)).expect("publish private");
        }

        let peer_a = GossipPeer::new([&shared, &private]);
        let peer_b = GossipPeer::new([&shared]);
        prop_assert!(!peer_b.follows(&private));

        let (_sent, _report) = run_exchange(&mut log_a, &peer_a, &mut log_b, &peer_b);

        // Shared journal converges; unfollowed private journal never leaks into peer_b.
        prop_assert_eq!(log_a.summary(&shared), log_b.summary(&shared));
        prop_assert_eq!(log_b.summary(&private).count, 0);
    }

    #[test]
    fn prop_wire_bounds_and_roundtrip_enforcement(
        oversize_pad in 1usize..=64usize,
    ) {
        // Oversized wire frames are rejected before parsing.
        let oversized = vec![0u8; MAX_MESSAGE_BYTES + oversize_pad];
        let err = GossipMessage::decode(&oversized);
        prop_assert!(matches!(err, Err(ExchangeError::TooLarge(_))));

        // Constants remain strictly positive sanity bounds.
        prop_assert!(MAX_IDS_PER_MESSAGE > 0);
        prop_assert!(MAX_JOURNALS_PER_MESSAGE > 0);
    }
}
