//! Property-based tests for `journal_gossip_exchange`, `relay_ingest`, and `transfer`
//! (`id-sync` crate audit, Refs #4406, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::journal_gossip_exchange::{
    ExchangeError, GossipMessage, JournalSummary, MAX_IDS_PER_MESSAGE, MAX_JOURNALS_PER_MESSAGE,
    MAX_MESSAGE_BYTES,
};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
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
        prop::collection::vec(arb_summary(), 0..6).prop_map(GossipMessage::Summaries),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..8),
        )
            .prop_map(|(journal, ids)| GossipMessage::Ids { journal, ids }),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..8),
        )
            .prop_map(|(journal, ids)| GossipMessage::Want { journal, ids }),
        (
            any::<[u8; 32]>(),
            prop::collection::vec(prop::collection::vec(any::<u8>(), 0..32), 0..6),
        )
            .prop_map(|(journal, records)| GossipMessage::Records { journal, records }),
    ]
}

fn arb_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
    )
        .prop_map(
            |(forwarded, duplicates, decode_refused, boundary_refused, gate_refused)| {
                RelayIngestMetrics {
                    forwarded,
                    duplicates,
                    decode_refused,
                    boundary_refused,
                    gate_refused,
                }
            },
        )
}

#[test]
fn journal_gossip_and_relay_constants_are_stable() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
    assert_eq!(MAX_MESSAGE_BYTES, 1 << 20);
    assert_eq!(MAX_IDS_PER_MESSAGE, 4_096);
    assert_eq!(MAX_JOURNALS_PER_MESSAGE, 1_024);
    assert_eq!(TransferOutcome::Copied.as_str(), "copied");
    assert_eq!(TransferOutcome::AlreadyPresent.as_str(), "already_present");
    assert_eq!(TransferOutcome::Replaced.as_str(), "replaced");
}

#[test]
fn gossip_message_decode_rejects_empty_and_oversize_buffers() {
    assert_eq!(GossipMessage::decode(&[]), Err(ExchangeError::Malformed));
    let oversized = vec![0u8; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        GossipMessage::decode(&oversized),
        Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
    );
}

proptest! {
    #[test]
    fn gossip_message_encode_decode_roundtrip_and_trailing_rejection(
        msg in arb_gossip_message(),
        trailing in any::<u8>(),
    ) {
        let encoded = msg.encode().expect("bounded GossipMessage must encode");
        prop_assert!(encoded.len() <= MAX_MESSAGE_BYTES);

        let decoded = GossipMessage::decode(&encoded).expect("canonical bytes must decode");
        prop_assert_eq!(decoded, msg);

        let mut with_trailing = encoded;
        with_trailing.push(trailing);
        prop_assert_eq!(
            GossipMessage::decode(&with_trailing),
            Err(ExchangeError::Malformed)
        );
    }

    #[test]
    fn relay_ingest_metrics_totals_rates_and_delta_invariants(
        a in arb_metrics(),
        b in arb_metrics(),
    ) {
        let expected_refused = a
            .decode_refused
            .saturating_add(a.boundary_refused)
            .saturating_add(a.gate_refused);
        let expected_total = a
            .forwarded
            .saturating_add(a.duplicates)
            .saturating_add(expected_refused);

        prop_assert_eq!(a.total_refused(), expected_refused);
        prop_assert_eq!(a.total_received(), expected_total);
        prop_assert_eq!(a.is_empty(), expected_total == 0);

        let accept_bps = a.acceptance_rate_bps();
        let refuse_bps = a.refusal_rate_bps();
        prop_assert!(accept_bps <= 10_000);
        prop_assert!(refuse_bps <= 10_000);
        if expected_total == 0 {
            prop_assert_eq!(accept_bps, 0);
            prop_assert_eq!(refuse_bps, 0);
        } else if a.forwarded.checked_add(a.duplicates).and_then(|v| v.checked_add(expected_refused)).is_some() {
            prop_assert!(accept_bps.saturating_add(refuse_bps) <= 10_000);
        }

        let self_delta = a.delta_since(&a);
        prop_assert_eq!(self_delta, RelayIngestMetrics::default());
        prop_assert!(self_delta.is_empty());

        let delta = a.delta_since(&b);
        prop_assert_eq!(delta.forwarded, a.forwarded.saturating_sub(b.forwarded));
        prop_assert_eq!(delta.duplicates, a.duplicates.saturating_sub(b.duplicates));
        prop_assert_eq!(
            delta.decode_refused,
            a.decode_refused.saturating_sub(b.decode_refused)
        );
        prop_assert_eq!(
            delta.boundary_refused,
            a.boundary_refused.saturating_sub(b.boundary_refused)
        );
        prop_assert_eq!(
            delta.gate_refused,
            a.gate_refused.saturating_sub(b.gate_refused)
        );
    }

    #[test]
    fn transfer_receipt_outcome_classification_and_flags(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,20}",
        dest_name in "[a-z0-9._-]{1,20}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: SecretKey::from_bytes(&key_bytes).public(),
            already_present,
            replaced,
        };

        let expected = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };

        prop_assert_eq!(receipt.outcome(), expected);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);
    }
}
