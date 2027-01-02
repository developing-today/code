#![cfg(feature = "sandbox-exec")]
//! Offline-replay verification tests for [`id_worlds::sandbox`]
//! (Refs #13941, #4408).
//!
//! These tests lock pure runtime-profile determinism pins, stable profile IDs,
//! `GuestCall` metric taxonomy & defaults, and typed ABI/profile/hibernation
//! refusal formatting without compiling guest Wasm or touching disk/network.

use id_worlds::sandbox::{
    AbiRefusal, CallMetrics, CallStats, GuestCall, GuestProfileRefusal, HibernationRefusalReason,
    RuntimeProfile, StrictPins,
};

#[test]
fn runtime_profile_ids_are_distinct_and_default_is_legacy_v1() {
    assert_eq!(RuntimeProfile::default(), RuntimeProfile::LegacyV1);
    assert_eq!(RuntimeProfile::LegacyV1.runtime_profile_id(), "legacy-v1");
    assert_eq!(
        RuntimeProfile::PooledHubV1.runtime_profile_id(),
        "pooled-hub-v1"
    );
    assert_eq!(RuntimeProfile::StrictV1.runtime_profile_id(), "strict-v1");
}

#[test]
fn only_strict_v1_exposes_replay_certification_pins() {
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
fn guest_call_all_names_are_stable_and_unique() {
    let expected = [
        "init", "update", "view", "layout", "records", "wants", "snapshot", "restore",
    ];
    let names: Vec<&str> = GuestCall::ALL
        .iter()
        .copied()
        .map(GuestCall::name)
        .collect();
    assert_eq!(names.as_slice(), expected.as_slice());
}

#[test]
fn call_metrics_default_and_iter_cover_all_guest_calls_in_order() {
    let metrics = CallMetrics::default();
    let collected: Vec<(GuestCall, CallStats)> = metrics.iter().collect();
    assert_eq!(collected.len(), GuestCall::ALL.len());

    for (idx, (call, stats)) in collected.into_iter().enumerate() {
        assert_eq!(call, GuestCall::ALL[idx]);
        assert_eq!(stats, CallStats::default());
        assert_eq!(metrics.get(call), CallStats::default());
    }
}

#[test]
fn abi_refusal_displays_exact_version_and_supported_floor() {
    let unsupported = AbiRefusal::UnsupportedVersion {
        version: -3,
        supported: 1,
    };
    let rendered = unsupported.to_string();
    assert!(rendered.contains("-3"));
    assert!(rendered.contains("v1"));

    let malformed = AbiRefusal::MalformedGetter("wrong return".to_owned());
    assert!(malformed.to_string().contains("plaza_abi_version"));
    assert!(malformed.to_string().contains("() -> i32"));

    let failed = AbiRefusal::GetterFailed("fuel exhausted".to_owned());
    assert!(failed.to_string().contains("fuel exhausted"));
}

#[test]
fn guest_profile_refusal_variants_format_distinct_actionable_diagnostics() {
    let incomplete = GuestProfileRefusal::IncompletePair {
        present: "plaza_compiler_dialect",
        missing: "plaza_state_codec",
    };
    let inc_msg = incomplete.to_string();
    assert!(inc_msg.contains("plaza_compiler_dialect"));
    assert!(inc_msg.contains("plaza_state_codec"));

    let malformed = GuestProfileRefusal::MalformedGetter {
        getter: "plaza_state_codec",
        diagnostic: "bad signature".to_owned(),
    };
    assert!(malformed.to_string().contains("plaza_state_codec"));

    let failed = GuestProfileRefusal::GetterFailed {
        getter: "plaza_compiler_dialect",
        diagnostic: "trapped".to_owned(),
    };
    assert!(failed.to_string().contains("trapped"));

    let unsupported = GuestProfileRefusal::UnsupportedVersion {
        getter: "plaza_state_codec",
        version: 99,
        supported: 1,
    };
    assert!(unsupported.to_string().contains("99"));
    assert!(unsupported.to_string().contains("v1"));
}

#[test]
fn hibernation_refusal_reasons_are_distinct_and_human_readable() {
    let reasons = [
        HibernationRefusalReason::NotPooledHub,
        HibernationRefusalReason::Poisoned,
        HibernationRefusalReason::NoSnapshotRestore,
        HibernationRefusalReason::GuestCallInProgress,
        HibernationRefusalReason::SnapshotFailed("trap".to_owned()),
    ];
    let messages: Vec<String> = reasons.iter().map(ToString::to_string).collect();
    for msg in &messages {
        assert!(!msg.is_empty());
    }
    assert!(messages[0].contains("PooledHubV1"));
    assert!(messages[1].contains("poisoned"));
    assert!(messages[2].contains("plaza_snapshot"));
    assert!(messages[2].contains("plaza_restore"));
    assert!(messages[3].contains("in progress"));
    assert!(messages[4].contains("trap"));
}
