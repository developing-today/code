//! Run 64 property-based audit tests for `id_sync::dht`.
//!
//! Covers:
//! - `DhtPolicy::from_worlds` deduplication, lexicographical ordering, order independence,
//!   and empty-set normalization to `DhtPolicy::Off`.
//! - `DhtPolicy::from_server` and `DhtPolicy::default()` predicate mutual exclusion.
//! - Direct `DhtPolicy::Endpoint(BTreeSet::new())` edge-case behavior.
//! - `with_lookup` mounting vs immediate drop when `DhtPolicy` is on vs off (synchronous,
//!   no UDP/network I/O).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_lite::stream::Boxed;
use id_sync::dht::{DhtPolicy, with_lookup};
use iroh::{
    Endpoint, EndpointId,
    address_lookup::{AddressLookup, EndpointData, Error as LookupError, Item},
    endpoint::presets,
};
use proptest::prelude::*;

#[derive(Debug)]
struct DropSpyLookup {
    dropped: Arc<AtomicBool>,
}

impl Drop for DropSpyLookup {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

impl AddressLookup for DropSpyLookup {
    fn publish(&self, _data: &EndpointData) {}

    fn resolve(&self, _endpoint_id: EndpointId) -> Option<Boxed<Result<Item, LookupError>>> {
        None
    }
}

proptest! {
    #[test]
    fn dht_policy_from_worlds_deduplicates_sorts_and_normalizes_empty(
        worlds in proptest::collection::vec(".*", 0..=16),
        probe in ".*",
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds.iter().cloned());
        let reversed = DhtPolicy::from_worlds(worlds.iter().rev().cloned());

        prop_assert_eq!(&policy, &reversed);
        prop_assert_eq!(policy.is_on(), !expected.is_empty());
        prop_assert_eq!(policy.is_off(), expected.is_empty());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.opted_in_count(), expected.len());
        prop_assert_eq!(policy.has_opted_in_world(&probe), expected.contains(&probe));

        let listed: Vec<String> = policy.opted_in().map(str::to_owned).collect();
        let expected_vec: Vec<String> = expected.iter().cloned().collect();
        prop_assert_eq!(listed, expected_vec);

        if expected.is_empty() {
            prop_assert_eq!(policy, DhtPolicy::Off);
        } else {
            prop_assert_eq!(policy, DhtPolicy::Endpoint(expected));
        }
    }

    #[test]
    fn dht_policy_from_server_and_default_predicates(
        enabled in any::<bool>(),
        probe in ".*",
    ) {
        let default_policy = DhtPolicy::default();
        prop_assert_eq!(default_policy, DhtPolicy::Off);
        prop_assert!(default_policy.is_off());
        prop_assert!(!default_policy.is_on());
        prop_assert!(!default_policy.is_server_wide());
        prop_assert_eq!(default_policy.opted_in_count(), 0);
        prop_assert!(!default_policy.has_opted_in_world(&probe));

        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe));
    }

    #[test]
    fn with_lookup_drops_immediately_iff_policy_is_off(
        mode in 0u8..3,
        worlds in proptest::collection::vec("[a-z0-9_-]{1,12}", 0..=6),
    ) {
        let policy = match mode {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::from_worlds(worlds),
        };
        let dropped = Arc::new(AtomicBool::new(false));
        let spy = DropSpyLookup {
            dropped: Arc::clone(&dropped),
        };

        let builder = with_lookup(&policy, Endpoint::builder(presets::Minimal), spy);
        if policy.is_off() {
            prop_assert!(
                dropped.load(Ordering::SeqCst),
                "lookup must be dropped unmounted when DhtPolicy is Off"
            );
        } else {
            prop_assert!(
                !dropped.load(Ordering::SeqCst),
                "lookup must remain mounted on Builder while DhtPolicy is on"
            );
        }
        drop(builder);
        prop_assert!(dropped.load(Ordering::SeqCst));
    }
}

#[test]
fn direct_empty_endpoint_variant_pins_current_behavior() {
    let empty_endpoint = DhtPolicy::Endpoint(BTreeSet::new());
    assert!(empty_endpoint.is_on());
    assert!(!empty_endpoint.is_off());
    assert!(!empty_endpoint.is_server_wide());
    assert_eq!(empty_endpoint.opted_in_count(), 0);
    assert_eq!(empty_endpoint.opted_in().count(), 0);
    assert!(!empty_endpoint.has_opted_in_world("any"));
}
