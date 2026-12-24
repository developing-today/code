//! Cross-module property-based tests for `forwarding_sink`, `log_sync`, and `host`
//! (#15912, #2036, #2249, #5534, #4406).
//!
//! Producer batch `20261222-180716` (seed `83a792d64aec13e8d7f011487ddd54f27141f3b0260353bf11213e52571dd505`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::forwarding_sink::{DropLocal, NextPeers};
use id_sync::host::{Availability, EnvelopeReceived};
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, Tally};
use iroh::{EndpointAddr, SecretKey};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn log_sync_tally_and_protocol_constants_invariants(
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        let default_tally = Tally::default();
        prop_assert_eq!(default_tally.accepted, 0);
        prop_assert_eq!(default_tally.duplicates, 0);
        prop_assert_eq!(default_tally.held, 0);
        prop_assert_eq!(default_tally.refused, 0);
        prop_assert_eq!(default_tally.forks, 0);
        prop_assert_eq!(default_tally.voided, 0);

        let tally = Tally {
            accepted,
            duplicates,
            held,
            refused,
            forks,
            voided,
        };
        let cloned = tally;
        prop_assert_eq!(tally, cloned);
        prop_assert!(!format!("{tally:?}").is_empty(), "condition must hold");

        prop_assert!(!SYNC_ALPN.is_empty());
        prop_assert!(!SYNC_ALPN_V2.is_empty());
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        prop_assert!(SESSION_DEADLINE.as_secs() > 0);
    }

    #[test]
    fn host_availability_and_envelope_received_invariants(
        applied in any::<bool>(),
        count in any::<u64>(),
    ) {
        let status = if applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        prop_assert_ne!(EnvelopeReceived::Applied, EnvelopeReceived::Duplicate);

        let avail = Availability::Available((status, count));
        match avail {
            Availability::Available((got_status, got_count)) => {
                prop_assert_eq!(got_status, status);
                prop_assert_eq!(got_count, count);
            }
            Availability::Busy => prop_assert!(false, "expected Available"),
        }

        let busy: Availability<EnvelopeReceived> = Availability::Busy;
        prop_assert!(matches!(busy, Availability::Busy));
        prop_assert!(!format!("{busy:?}").is_empty(), "condition must hold");
    }

    #[test]
    fn forwarding_sink_next_peers_vec_preserves_order_and_identities(
        seeds in prop::collection::vec(any::<[u8; 32]>(), 0..8),
    ) {
        let peers: Vec<(String, EndpointAddr)> = seeds
            .iter()
            .enumerate()
            .map(|(idx, seed)| {
                let id = SecretKey::from_bytes(seed).public();
                (format!("relay-{idx}"), EndpointAddr::new(id))
            })
            .collect();

        let returned = peers.next_peers();
        prop_assert_eq!(returned.len(), peers.len());
        for ((expected_name, expected_addr), (got_name, got_addr)) in peers.iter().zip(returned.iter()) {
            prop_assert_eq!(got_name, expected_name);
            prop_assert_eq!(got_addr.id, expected_addr.id);
        }

        let drop_local = DropLocal;
        let copy = drop_local;
        prop_assert!(!format!("{copy:?}").is_empty(), "condition must hold");
    }
}
