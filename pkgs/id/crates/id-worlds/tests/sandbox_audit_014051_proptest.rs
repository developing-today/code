//! Property-based and unit audit tests for `id_worlds::sandbox` (`sandbox-exec`).
//!
//! Run `014051` — strictly additive audit coverage for `GuestCall`, `CallStats`,
//! `CallMetrics`, `RuntimeProfile`, `StrictPins`, `AbiRefusal`,
//! `GuestProfileRefusal`, and `Sandbox::compile` / `compile_with_profile`
//! no-import and malformed-bytes rejection invariants.
//!
//! Refs #20785

#![cfg(feature = "sandbox-exec")]

use std::collections::BTreeSet;

use id_worlds::sandbox::{
    AbiRefusal, CallMetrics, CallStats, GuestCall, GuestProfileRefusal, RuntimeProfile, Sandbox,
    SandboxLimits, StrictPins,
};
use proptest::prelude::*;

fn guest_call_strategy() -> impl Strategy<Value = GuestCall> {
    prop::sample::select(GuestCall::ALL.to_vec())
}

fn runtime_profile_strategy() -> impl Strategy<Value = RuntimeProfile> {
    prop_oneof![
        Just(RuntimeProfile::LegacyV1),
        Just(RuntimeProfile::PooledHubV1),
        Just(RuntimeProfile::StrictV1),
    ]
}

#[test]
fn guest_call_names_are_unique_lowercase_and_json_roundtrip() -> anyhow::Result<()> {
    let mut seen = BTreeSet::new();
    for call in GuestCall::ALL {
        let name = call.name();
        assert!(!name.is_empty());
        assert!(name.bytes().all(|b| b.is_ascii_lowercase()));
        assert!(seen.insert(name), "duplicate GuestCall name: {name}");

        let json = serde_json::to_string(&call)?;
        let decoded: GuestCall = serde_json::from_str(&json)?;
        assert_eq!(decoded, call);
    }
    assert_eq!(seen.len(), GuestCall::ALL.len());
    Ok(())
}

#[test]
fn call_metrics_default_is_zeroed_and_iter_matches_guest_call_order() {
    let metrics = CallMetrics::default();
    let expected_zero = CallStats::default();
    assert_eq!(expected_zero.calls, 0);
    assert_eq!(expected_zero.fuel_total, 0);
    assert_eq!(expected_zero.fuel_max, 0);
    assert_eq!(expected_zero.fuel_last, 0);

    let iterated: Vec<(GuestCall, CallStats)> = metrics.iter().collect();
    assert_eq!(iterated.len(), GuestCall::ALL.len());
    for (idx, (call, stats)) in iterated.into_iter().enumerate() {
        assert_eq!(call, GuestCall::ALL[idx]);
        assert_eq!(stats, expected_zero);
        assert_eq!(metrics.get(call), expected_zero);
    }
}

#[test]
fn runtime_profile_ids_and_strict_pins_invariants() {
    assert_eq!(RuntimeProfile::default(), RuntimeProfile::LegacyV1);

    let profiles = [
        RuntimeProfile::LegacyV1,
        RuntimeProfile::PooledHubV1,
        RuntimeProfile::StrictV1,
    ];
    let mut ids = BTreeSet::new();
    for profile in profiles {
        let id = profile.runtime_profile_id();
        assert!(!id.is_empty());
        assert!(ids.insert(id), "duplicate profile id: {id}");
    }

    assert_eq!(RuntimeProfile::LegacyV1.strict_pins(), None);
    assert_eq!(RuntimeProfile::PooledHubV1.strict_pins(), None);
    assert_eq!(
        RuntimeProfile::StrictV1.strict_pins(),
        Some(StrictPins {
            nan_canonicalization: true,
            relaxed_simd: false,
            memory_init_cow: false,
            wasm_threads: false,
        })
    );
}

#[test]
fn refusal_errors_format_diagnostic_messages_cleanly() {
    let abi_err = AbiRefusal::UnsupportedVersion {
        version: -1,
        supported: 1,
    };
    let abi_text = abi_err.to_string();
    assert!(abi_text.contains("-1"));
    assert!(abi_text.contains("v1"));
    assert!(!format!("{abi_err:?}").is_empty());

    let profile_err = GuestProfileRefusal::IncompletePair {
        present: "plaza_compiler_dialect",
        missing: "plaza_state_codec",
    };
    let profile_text = profile_err.to_string();
    assert!(profile_text.contains("plaza_compiler_dialect"));
    assert!(profile_text.contains("plaza_state_codec"));
    assert!(!format!("{profile_err:?}").is_empty());
}

#[test]
fn sandbox_rejects_empty_and_import_bearing_wasm_under_all_profiles() -> anyhow::Result<()> {
    let import_wat = r#"
        (module
            (import "env" "forbidden" (func))
            (memory (export "memory") 1)
        )
    "#;
    let import_wasm = wat::parse_str(import_wat)?;

    for profile in [
        RuntimeProfile::LegacyV1,
        RuntimeProfile::PooledHubV1,
        RuntimeProfile::StrictV1,
    ] {
        assert!(Sandbox::compile_with_profile(&[], SandboxLimits::default(), profile).is_err());
        assert!(
            Sandbox::compile_with_profile(&import_wasm, SandboxLimits::default(), profile).is_err()
        );
    }
    assert!(Sandbox::compile(&[], SandboxLimits::default()).is_err());
    assert!(Sandbox::compile(&import_wasm, SandboxLimits::default()).is_err());
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_guest_call_serde_and_profile_id_stability(
        call in guest_call_strategy(),
        profile in runtime_profile_strategy(),
    ) {
        let encoded = serde_json::to_string(&call)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: GuestCall = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, call);
        prop_assert!(!call.name().is_empty());

        let is_strict = profile == RuntimeProfile::StrictV1;
        prop_assert_eq!(profile.strict_pins().is_some(), is_strict);
        prop_assert!(!profile.runtime_profile_id().is_empty());
    }

    #[test]
    fn prop_sandbox_compile_rejects_arbitrary_non_module_bytes_without_panic(
        raw in prop::collection::vec(any::<u8>(), 0..=128),
        profile in runtime_profile_strategy(),
    ) {
        let res = Sandbox::compile_with_profile(&raw, SandboxLimits::default(), profile);
        if let Ok(sandbox) = res {
            prop_assert_eq!(sandbox.runtime_profile(), profile);
        }
    }
}
