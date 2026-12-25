// ABI scope: pure Rust id-sync cross-module proptest (`negative_cache`, `graph_frontier`, `log_sync`).
// Outside the Wasm32 guest FFI boundaries in `pkgs/id/examples/roc-world/ABI.md`
// (Plaza ABI v1) and `pkgs/id/examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1);
// defines no FFI exports, host shims, or Roc platform bindings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based contract tests for `negative_cache`, `graph_frontier`,
//! and `log_sync` (Run 21, `id-sync`).
//!
//! Refs #2036, Refs #3796, Refs #4406, Refs #5534, Refs #13043, Refs #22006.

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, Tally};
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Zero-TTL inserts are never retained, and positive-TTL inserts expire strictly
    /// at `now.saturating_add(ttl)` without wrapping on `u64::MAX`.
    #[test]
    fn negative_cache_ttl_and_saturation_invariants(
        key in any::<[u8; 32]>(),
        now in any::<u64>(),
        ttl in 1u64..=86_400u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.payload_bytes(), 0);

        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        cache.insert(key, now, ttl);
        let expires_at = now.saturating_add(ttl);
        if now < expires_at {
            prop_assert!(cache.contains(&key, now));
            prop_assert!(cache.payload_bytes() > 0);
            prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
            // At exact expiry timestamp, the entry is evicted and returns false.
            prop_assert!(!cache.contains(&key, expires_at));
            prop_assert_eq!(cache.payload_bytes(), 0);
        } else {
            // `now == u64::MAX` saturates `expires_at == u64::MAX`, so `now >= expires_at`.
            prop_assert!(!cache.contains(&key, now));
            prop_assert_eq!(cache.payload_bytes(), 0);
        }
    }

    /// Re-inserting the same key never duplicates accounted bytes, and inserting a zero TTL
    /// removes an existing live entry.
    #[test]
    fn negative_cache_overwrite_and_removal_accounting(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=24),
        base_now in 0u64..1_000_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        for &k in &keys {
            cache.insert(k, base_now, 60);
        }
        let first_bytes = cache.payload_bytes();
        prop_assert!(first_bytes > 0);
        prop_assert!(first_bytes <= MAX_NEGATIVE_CACHE_BYTES);

        // Re-inserting all keys must not grow accounted bytes.
        for &k in &keys {
            cache.insert(k, base_now, 120);
        }
        prop_assert_eq!(cache.payload_bytes(), first_bytes);

        // Zero-TTL removes every inserted key back to zero bytes.
        for &k in &keys {
            cache.insert(k, base_now, 0);
        }
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    /// `GraphFrontier` fails closed on any malformed origin hex or unknown/malformed group hash
    /// against an empty shared event store.
    #[test]
    fn graph_frontier_fails_closed_on_malformed_or_unknown_inputs(
        origin in ".*",
        group in ".*",
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .expect("open empty event store");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        prop_assert!(!frontier.is_authorized(&origin, &group));
    }

    /// `Tally` default and field-equality contracts plus `log_sync` ALPN and deadline constants.
    #[test]
    fn log_sync_tally_and_protocol_constants(
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        let zero = Tally::default();
        prop_assert_eq!(zero.accepted, 0);
        prop_assert_eq!(zero.duplicates, 0);
        prop_assert_eq!(zero.held, 0);
        prop_assert_eq!(zero.refused, 0);
        prop_assert_eq!(zero.forks, 0);
        prop_assert_eq!(zero.voided, 0);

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
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        prop_assert!(SESSION_DEADLINE.as_secs() > 0);
    }
}
