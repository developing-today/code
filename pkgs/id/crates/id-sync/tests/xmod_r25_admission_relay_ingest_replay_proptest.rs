//! Cross-module property-based tests for `admission`, `relay_ingest`,
//! and `replay` invariants (Run 25).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use id_sync::replay::{ALPN as REPLAY_ALPN, check_id};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RelayIngestMetrics` totals are monotonic, never overflow/panic even at
    /// `u64::MAX`, and satisfy `total_received >= max(forwarded, duplicates, total_refused)`.
    #[test]
    fn relay_ingest_metrics_saturating_totals_never_overflow(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>(),
    ) {
        let m = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        let refused = m.total_refused();
        let received = m.total_received();

        prop_assert!(refused >= decode_refused);
        prop_assert!(refused >= boundary_refused);
        prop_assert!(refused >= gate_refused);
        prop_assert!(received >= forwarded);
        prop_assert!(received >= duplicates);
        prop_assert!(received >= refused);

        let expected_refused = decode_refused
            .saturating_add(boundary_refused)
            .saturating_add(gate_refused);
        let expected_received = forwarded
            .saturating_add(duplicates)
            .saturating_add(expected_refused);
        prop_assert_eq!(refused, expected_refused);
        prop_assert_eq!(received, expected_received);
    }

    /// `replay::check_id` accepts every 64-character lowercase hex digest and
    /// rejects wrong-length, uppercase, or non-hex strings.
    #[test]
    fn replay_check_id_accepts_valid_hex_and_rejects_malformed(
        raw in any::<[u8; 32]>(),
        bad_suffix in "[g-zG-Z!@#]{1,4}",
    ) {
        let mut valid_hex = String::with_capacity(64);
        for b in raw {
            use std::fmt::Write as _;
            let _ = write!(&mut valid_hex, "{b:02x}");
        }
        prop_assert!(check_id(&valid_hex).is_ok());

        // Truncated IDs must fail.
        prop_assert!(check_id(&valid_hex[..63]).is_err());

        // Overlong IDs must fail.
        let mut overlong = valid_hex.clone();
        overlong.push('a');
        prop_assert!(check_id(&overlong).is_err());

        // Non-hex characters must fail.
        let corrupted = format!("{}{}", &valid_hex[..64 - bad_suffix.len()], bad_suffix);
        prop_assert!(check_id(&corrupted).is_err());

        // Uppercase hex must fail (if the digest contains any a-f digit).
        let upper = valid_hex.to_ascii_uppercase();
        if upper != valid_hex {
            prop_assert!(check_id(&upper).is_err());
        }
    }

    /// `BridgeBatchAdmission::memory` accepts arbitrary binding IDs without
    /// panicking, and admission/relay/replay protocol constants stay distinct.
    #[test]
    fn admission_domains_and_protocol_alpns_are_distinct(
        binding_id in "[a-z0-9_-]{1,32}",
    ) {
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
        prop_assert_ne!(CHAINED_RELAY_ALPN, REPLAY_ALPN);
        prop_assert!(!CHAINED_RELAY_ALPN.is_empty());
        prop_assert!(!REPLAY_ALPN.is_empty());

        let revocations = Arc::new(Mutex::new(RevocationRegistry::default()));
        let _bridge = BridgeBatchAdmission::memory(binding_id, revocations);
    }
}
