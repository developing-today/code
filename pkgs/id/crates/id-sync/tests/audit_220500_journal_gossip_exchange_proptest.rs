//! ABI.md boundary audit (Run 253, `2027-01-01T18:21:30Z` / `2027-01-01T12:21:30-0600`).
//!
//! This Rust property-based test exercises `id_sync::journal_gossip_exchange`
//! purely on the native host side and does not export or call any Wasm32 guest
//! symbols (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

//! Property-based audit suite for `id_sync::journal_gossip_exchange` (run 20261229-220500).
//!
//! Covers canonical postcard encode/decode round-trips across all `GossipMessage`
//! variants, trailing-byte and oversize rejections, `MAX_JOURNALS_PER_MESSAGE` /
//! `MAX_IDS_PER_MESSAGE` limit enforcement, unfollowed-journal isolation, and
//! deterministic two-peer gossip convergence.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
use proptest::test_runner::TestCaseError;

fn journal_id(byte: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

fn make_fence(journal: u8, seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_id(journal),
        scope_digest: [7_u8; 32],
        fenced_writer_key: SigningKey::from_bytes(&[3_u8; 32])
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn gossip_message_canonical_roundtrip_and_trailing_byte_rejection(
        msg in arb_message(),
        extra_byte in any::<u8>(),
    ) {
        let Ok(bytes) = msg.encode() else {
            return Err(TestCaseError::fail("GossipMessage::encode failed"));
        };
        prop_assert!(bytes.len() <= MAX_MESSAGE_BYTES);

        let Ok(decoded) = GossipMessage::decode(&bytes) else {
            return Err(TestCaseError::fail("GossipMessage::decode failed"));
        };
        prop_assert_eq!(&decoded, &msg);

        let mut with_trailing = bytes;
        with_trailing.push(extra_byte);
        prop_assert_eq!(GossipMessage::decode(&with_trailing), Err(ExchangeError::Malformed));
    }

    #[test]
    fn gossip_peer_follows_set_and_ignores_unfollowed_journals(
        followed_byte in 1_u8..=120,
        other_byte in 121_u8..=250,
    ) {
        let j_followed = journal_id(followed_byte);
        let j_other = journal_id(other_byte);
        let peer = GossipPeer::new([&j_followed]);

        prop_assert!(peer.follows(&j_followed));
        prop_assert!(!peer.follows(&j_other));
        prop_assert_eq!(peer.journals(), vec![j_followed]);

        let mut log = GossipLog::new(GossipLimits::default());
        let msg = GossipMessage::Ids {
            journal: [other_byte; 32],
            ids: vec![[1_u8; 32]],
        };
        let Ok(report) = peer.handle(&mut log, msg, &mut |_| true) else {
            return Err(TestCaseError::fail("handle unfollowed failed"));
        };
        prop_assert!(report.ignored);
        prop_assert!(report.replies.is_empty());
        prop_assert_eq!(report.admitted, 0);
    }

    #[test]
    fn two_peer_exchange_converges_and_second_round_is_quiet(
        j_byte in 1_u8..=200,
        seqs_a in prop::collection::btree_set(0_u64..=16_u64, 0..=4),
        seqs_b in prop::collection::btree_set(0_u64..=16_u64, 0..=4),
    ) {
        let jid = journal_id(j_byte);
        let peer_a = GossipPeer::new([&jid]);
        let peer_b = GossipPeer::new([&jid]);
        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());

        for seq in &seqs_a {
            let _ = log_a.admit(&make_fence(j_byte, *seq).encode().expect("fence record encodes"), |_| true);
        }
        for seq in &seqs_b {
            let _ = log_b.admit(&make_fence(j_byte, *seq).encode().expect("fence record encodes"), |_| true);
        }

        // Drive message exchange between peer_a and peer_b until quiescent.
        let mut queue_to_b = vec![peer_a.open(&log_a)];
        let mut queue_to_a = vec![peer_b.open(&log_b)];
        for _ in 0..8 {
            if queue_to_b.is_empty() && queue_to_a.is_empty() {
                break;
            }
            let batch_b = std::mem::take(&mut queue_to_b);
            for msg in batch_b {
                let Ok(rep) = peer_b.handle(&mut log_b, msg, &mut |_| true) else {
                    return Err(TestCaseError::fail("peer_b handle failed"));
                };
                queue_to_a.extend(rep.replies);
            }
            let batch_a = std::mem::take(&mut queue_to_a);
            for msg in batch_a {
                let Ok(rep) = peer_a.handle(&mut log_a, msg, &mut |_| true) else {
                    return Err(TestCaseError::fail("peer_a handle failed"));
                };
                queue_to_b.extend(rep.replies);
            }
        }

        // Both logs must converge to identical open summaries, and a follow-up open is quiet.
        let open_a = peer_a.open(&log_a);
        let open_b = peer_b.open(&log_b);
        prop_assert_eq!(&open_a, &open_b);

        let Ok(rep) = peer_b.handle(&mut log_b, open_a, &mut |_| true) else {
            return Err(TestCaseError::fail("quiet-round handle failed"));
        };
        prop_assert!(rep.replies.is_empty());
        prop_assert_eq!(rep.admitted, 0);
    }
}

#[test]
fn oversize_message_and_item_caps_are_enforced() {
    let oversize = vec![0_u8; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        GossipMessage::decode(&oversize),
        Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
    );

    let jid = journal_id(1);
    let peer = GossipPeer::new([&jid]);
    let mut log = GossipLog::new(GossipLimits::default());

    let too_many_summaries = GossipMessage::Summaries(vec![
        JournalSummary {
            journal: [1_u8; 32],
            count: 0,
            digest: [0_u8; 32],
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
        journal: [1_u8; 32],
        ids: vec![[2_u8; 32]; MAX_IDS_PER_MESSAGE + 1],
    };
    assert_eq!(
        peer.handle(&mut log, too_many_ids, &mut |_| true),
        Err(ExchangeError::TooMany {
            count: MAX_IDS_PER_MESSAGE + 1,
            limit: MAX_IDS_PER_MESSAGE,
        })
    );
}
