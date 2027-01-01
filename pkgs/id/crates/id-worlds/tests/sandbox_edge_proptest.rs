//! Property-based edge-case tests for `id_worlds::sandbox`
//! `GuestCall`, `CallMetrics`, `RuntimeProfile`, and `StrictPins` invariants.

#![cfg(feature = "sandbox-exec")]
#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::sandbox::{CallMetrics, CallStats, GuestCall, RuntimeProfile, StrictPins};
use proptest::prelude::*;

fn guest_call_strategy() -> impl Strategy<Value = GuestCall> {
    prop_oneof![
        Just(GuestCall::Init),
        Just(GuestCall::Update),
        Just(GuestCall::View),
        Just(GuestCall::Layout),
        Just(GuestCall::Records),
        Just(GuestCall::Wants),
        Just(GuestCall::Snapshot),
        Just(GuestCall::Restore),
    ]
}

fn runtime_profile_strategy() -> impl Strategy<Value = RuntimeProfile> {
    prop_oneof![
        Just(RuntimeProfile::LegacyV1),
        Just(RuntimeProfile::PooledHubV1),
        Just(RuntimeProfile::StrictV1),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn guest_call_names_and_serde_round_trip_are_unique_and_lossless(
        call in guest_call_strategy(),
    ) {
        let name = call.name();
        prop_assert!(!name.is_empty());
        prop_assert!(name.bytes().all(|b| b.is_ascii_lowercase()));

        let encoded = serde_json::to_string(&call);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<GuestCall, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(rt) = decoded {
                prop_assert_eq!(rt, call);
            }
        }

        // GuestCall::ALL contains every variant with strictly unique names
        let names: BTreeSet<&str> = GuestCall::ALL.iter().map(|c| c.name()).collect();
        prop_assert_eq!(names.len(), GuestCall::ALL.len());
        prop_assert!(GuestCall::ALL.contains(&call));
    }

    #[test]
    fn default_call_metrics_is_zeroed_for_all_guest_calls(
        call in guest_call_strategy(),
    ) {
        let metrics = CallMetrics::default();
        let zero = CallStats::default();
        prop_assert_eq!(zero.calls, 0);
        prop_assert_eq!(zero.fuel_total, 0);
        prop_assert_eq!(zero.fuel_max, 0);
        prop_assert_eq!(zero.fuel_last, 0);
        prop_assert_eq!(metrics.get(call), zero);

        let collected: Vec<(GuestCall, CallStats)> = metrics.iter().collect();
        prop_assert_eq!(collected.len(), GuestCall::ALL.len());
        for (idx, (iter_call, stats)) in collected.iter().enumerate() {
            prop_assert_eq!(GuestCall::ALL.get(idx).copied(), Some(*iter_call));
            prop_assert_eq!(*stats, zero);
        }
    }

    #[test]
    fn runtime_profile_ids_and_strict_pins_contract(
        profile in runtime_profile_strategy(),
    ) {
        prop_assert_eq!(RuntimeProfile::default(), RuntimeProfile::LegacyV1);
        let id = profile.runtime_profile_id();
        prop_assert!(!id.is_empty());
        prop_assert!(id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));

        let expected_strict = StrictPins {
            nan_canonicalization: true,
            relaxed_simd: false,
            memory_init_cow: false,
            wasm_threads: false,
        };
        match profile {
            RuntimeProfile::StrictV1 => {
                prop_assert_eq!(profile.strict_pins(), Some(expected_strict));
                prop_assert_eq!(id, "strict-v1");
            }
            RuntimeProfile::LegacyV1 => {
                prop_assert_eq!(profile.strict_pins(), None);
                prop_assert_eq!(id, "legacy-v1");
            }
            RuntimeProfile::PooledHubV1 => {
                prop_assert_eq!(profile.strict_pins(), None);
                prop_assert_eq!(id, "pooled-hub-v1");
            }
        }
    }
}
