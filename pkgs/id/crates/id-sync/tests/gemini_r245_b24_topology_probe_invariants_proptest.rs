//! Complementary invariant property-based tests for
//! `id_sync::federation::slices::b24_topology_probe` (Run 245, Refs #10265).
//!
//! Focuses on `Evidence::is_fresh` / `Evidence::remaining_ttl` boundary
//! monotonicity and zero saturation, `REQUEST_DOMAIN` vs. `RESPONSE_DOMAIN`
//! separation, and `Prober::disable` / `enable` state transitions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    Evidence, ProbeConfig, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
};
use proptest::prelude::*;

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![
        Just(LinkStatus::Reachable),
        Just(LinkStatus::Unreachable),
    ]
}

#[test]
fn probe_domain_tags_are_non_empty_and_distinct() {
    assert!(!REQUEST_DOMAIN.is_empty());
    assert!(!RESPONSE_DOMAIN.is_empty());
    assert_ne!(REQUEST_DOMAIN, RESPONSE_DOMAIN);
}

proptest! {
    /// `Evidence::is_fresh(now)` is strictly equivalent to `remaining_ttl(now) > 0`,
    /// and `remaining_ttl` saturates cleanly at `0` for `now >= expires_at`.
    #[test]
    fn evidence_freshness_matches_positive_remaining_ttl(
        status in arb_link_status(),
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let ev = Evidence {
            status,
            observed_at,
            expires_at,
        };
        let ttl = ev.remaining_ttl(now);
        prop_assert_eq!(ev.is_fresh(now), ttl > 0);
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        if now >= expires_at {
            prop_assert_eq!(ttl, 0);
        }
    }

    /// Disabling and re-enabling a `Prober` toggles `is_enabled()` cleanly
    /// without altering `peer_count()` or leaving phantom in-flight probes.
    #[test]
    fn prober_disable_enable_preserves_peer_count(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        now in 0u64..=100_000,
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert(String::from("peer-b"), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 10,
            jitter: 0,
            timeout: 5,
            ttl: 20,
        };
        let mut prober = Prober::new(
            String::from("node-a"),
            me_key,
            String::from("scope-r245"),
            cfg,
            peers,
            now,
        )
        .unwrap();

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(now), 0);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert!(prober.due(now.saturating_add(100)).is_empty());

        prober.enable(now.saturating_add(100));
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
    }
}
