//! Property-based tests for `id_sync::journal_gossip_exchange` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers canonical `GossipMessage` postcard encode/decode round-trips across
//! all four variants (`Summaries`, `Ids`, `Want`, `Records`), trailing-byte
//! `ExchangeError::Malformed` rejection, oversize `ExchangeError::TooLarge`
//! rejection, `JournalSummary` and `GossipMessage` JSON serde round-trips, and
//! `HandleReport::default` / exchange constant contracts.

use id_sync::journal_gossip_exchange::{
    ExchangeError, GossipMessage, HandleReport, JournalSummary, MAX_IDS_PER_MESSAGE,
    MAX_JOURNALS_PER_MESSAGE, MAX_MESSAGE_BYTES,
};
use proptest::prelude::*;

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
        prop::collection::vec(arb_summary(), 0..=8).prop_map(GossipMessage::Summaries),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        )
            .prop_map(|(journal, ids)| GossipMessage::Ids { journal, ids }),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        )
            .prop_map(|(journal, ids)| GossipMessage::Want { journal, ids }),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=64), 0..=6),
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

#[test]
fn exchange_constants_and_oversize_decode_rejection() {
    assert_eq!(MAX_MESSAGE_BYTES, 1 << 20);
    assert_eq!(MAX_IDS_PER_MESSAGE, 4_096);
    assert_eq!(MAX_JOURNALS_PER_MESSAGE, 1_024);

    let report = HandleReport::default();
    assert!(report.replies.is_empty());
    assert_eq!(report.admitted, 0);
    assert_eq!(report.duplicate, 0);
    assert_eq!(report.refused, 0);
    assert_eq!(report.rejected, 0);

    let oversize = vec![0_u8; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        GossipMessage::decode(&oversize),
        Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
    );
    assert!(!ExchangeError::Malformed.to_string().is_empty());
    assert!(
        !ExchangeError::TooMany {
            count: 5_000,
            limit: MAX_IDS_PER_MESSAGE,
        }
        .to_string()
        .is_empty()
    );
}

proptest! {
    #[test]
    fn gossip_message_canonical_roundtrip_and_trailing_bytes_rejected(
        msg in arb_gossip_message(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = match msg.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        prop_assert!(encoded.len() <= MAX_MESSAGE_BYTES);

        let decoded = match GossipMessage::decode(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(&decoded, &msg);

        // Re-encoding the decoded message is byte-identical (canonical).
        let reencoded = match decoded.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("re-encode failed: {err}"))),
        };
        prop_assert_eq!(&reencoded, &encoded);

        // Any trailing bytes must be rejected as Malformed.
        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(
            GossipMessage::decode(&with_trailing),
            Err(ExchangeError::Malformed)
        );
    }

    #[test]
    fn gossip_message_json_serde_roundtrip(msg in arb_gossip_message()) {
        let json = match serde_json::to_string(&msg) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("json serialize failed: {err}"))),
        };
        let back: GossipMessage = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("json deserialize failed: {err}"))),
        };
        prop_assert_eq!(back, msg);
    }
}
