//! Property-based audit tests for `id_worlds::host::live`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/host/live.rs`.
//! Run: `gemini-id-worlds-audit-20261230-033757` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use id_worlds::host::{
    HOST_FILE_VERSION, HOST_KEY_NAME, HostCeilings, HostFile, WorldEgress, WorldRunLimits,
    settings_body,
};
use id_worlds::world::WorldLimits;
use id_worlds::world_caps::{
    HTTP_FETCH_RATE_WINDOW_MS, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_URL_BYTES,
};
use id_worlds::world_limits::{RuntimeLimits, WorldExecutionProfile};
use proptest::prelude::*;

fn wide_u64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_world_run_limits_resolve_is_monotone_and_clamped_by_hard_ceilings(
        cpu_a in 1u64..=3_600u64,
        cpu_b in 1u64..=3_600u64,
        native_mem_a in 64u64 * 1024 * 1024..=4 * 1024 * 1024 * 1024,
        native_mem_b in 64u64 * 1024 * 1024..=4 * 1024 * 1024 * 1024,
        total_mem_a in 64u64 * 1024 * 1024..=4 * 1024 * 1024 * 1024,
        total_mem_b in 64u64 * 1024 * 1024..=4 * 1024 * 1024 * 1024,
    ) {
        let hard = RuntimeLimits::default();
        let Ok(baseline) = WorldRunLimits::resolve(None, hard.clone()) else {
            return Err(TestCaseError::fail("baseline WorldRunLimits::resolve failed"));
        };

        let mut low_profile = WorldExecutionProfile::default();
        low_profile.native_cpu_seconds = Some(cpu_a.min(cpu_b));
        low_profile.native_memory_bytes = Some(native_mem_a.min(native_mem_b));
        low_profile.total_memory_bytes = Some(total_mem_a.min(total_mem_b));

        let mut high_profile = WorldExecutionProfile::default();
        high_profile.native_cpu_seconds = Some(cpu_a.max(cpu_b));
        high_profile.native_memory_bytes = Some(native_mem_a.max(native_mem_b));
        high_profile.total_memory_bytes = Some(total_mem_a.max(total_mem_b));

        let Ok(low) = WorldRunLimits::resolve(Some(low_profile), hard.clone()) else {
            return Err(TestCaseError::fail("low profile resolve failed"));
        };
        let Ok(high) = WorldRunLimits::resolve(Some(high_profile), hard) else {
            return Err(TestCaseError::fail("high profile resolve failed"));
        };

        // Never exceeds host hard ceilings.
        prop_assert!(high.native_cpu_seconds <= baseline.native_cpu_seconds);
        prop_assert!(high.native_memory_bytes <= baseline.native_memory_bytes);
        prop_assert!(high.total_memory_bytes <= baseline.total_memory_bytes);

        // Monotonic with respect to requested bounds.
        prop_assert!(low.native_cpu_seconds <= high.native_cpu_seconds);
        prop_assert!(low.native_memory_bytes <= high.native_memory_bytes);
        prop_assert!(low.total_memory_bytes <= high.total_memory_bytes);

        #[cfg(not(feature = "sandbox-exec"))]
        {
            prop_assert_eq!(low.wasm_fuel, None);
            prop_assert_eq!(low.wasm_memory_bytes, None);
            prop_assert_eq!(high.wasm_fuel, None);
            prop_assert_eq!(high.wasm_memory_bytes, None);
        }
    }

    #[test]
    fn prop_host_ceilings_json_mirrors_world_and_runtime_limits(
        participants in 1usize..=10_000usize,
        chat_bytes in 1usize..=1_000_000usize,
        input_bytes in 1usize..=1_000_000usize,
        presentation_bytes in 1usize..=4_000_000usize,
        snapshot_bytes in 1usize..=4_000_000usize,
        retained_events in 1usize..=100_000usize,
        checkpoint_every in 0u64..=100_000u64,
        total_memory_bytes in 1_048_576u64..=1_073_741_824u64,
    ) {
        let mut world = WorldLimits::default();
        world.participants = participants;
        world.chat_bytes = chat_bytes;
        world.input_bytes = input_bytes;
        world.presentation_bytes = presentation_bytes;
        world.snapshot_bytes = snapshot_bytes;
        world.retained_events = retained_events;
        world.checkpoint_every = checkpoint_every;

        let mut runtime = RuntimeLimits::default();
        runtime.total_memory_bytes = total_memory_bytes;

        let ceilings = HostCeilings::of(&world, &runtime);
        let Ok(json) = serde_json::to_value(ceilings) else {
            return Err(TestCaseError::fail("HostCeilings serialization failed"));
        };

        prop_assert_eq!(json["participants"].as_u64(), Some(wide_u64(participants)));
        prop_assert_eq!(json["chat_bytes"].as_u64(), Some(wide_u64(chat_bytes)));
        prop_assert_eq!(json["input_bytes"].as_u64(), Some(wide_u64(input_bytes)));
        prop_assert_eq!(
            json["presentation_bytes"].as_u64(),
            Some(wide_u64(presentation_bytes))
        );
        prop_assert_eq!(json["snapshot_bytes"].as_u64(), Some(wide_u64(snapshot_bytes)));
        prop_assert_eq!(json["retained_events"].as_u64(), Some(wide_u64(retained_events)));
        prop_assert_eq!(json["checkpoint_every"].as_u64(), Some(checkpoint_every));
        prop_assert_eq!(json["total_memory_bytes"].as_u64(), Some(total_memory_bytes));
    }

    #[test]
    fn prop_world_egress_deduplicates_sorts_allowlist_and_serializes_caps(
        hosts in prop::collection::vec("[a-z0-9-]{1,12}\\.example\\.org", 0..=10),
    ) {
        let mut world = WorldLimits::default();
        world.http_fetch_hosts.clear();
        world.http_fetch_hosts.extend(hosts.iter().cloned());

        let expected_set: BTreeSet<String> = hosts.into_iter().collect();
        let expected_vec: Vec<String> = expected_set.into_iter().collect();

        let egress = WorldEgress::of(&world);
        prop_assert_eq!(&egress.http_fetch_hosts, &expected_vec);

        let Ok(json) = serde_json::to_value(&egress) else {
            return Err(TestCaseError::fail("WorldEgress serialization failed"));
        };
        prop_assert_eq!(
            json["fetches_per_window"].as_u64(),
            Some(wide_u64(MAX_HTTP_FETCH_BURST))
        );
        prop_assert_eq!(json["window_ms"].as_u64(), Some(HTTP_FETCH_RATE_WINDOW_MS));
        prop_assert_eq!(
            json["request_url_bytes"].as_u64(),
            Some(wide_u64(MAX_HTTP_FETCH_URL_BYTES))
        );
        prop_assert_eq!(
            json["response_bytes"].as_u64(),
            Some(wide_u64(MAX_HTTP_FETCH_RESPONSE_BYTES))
        );
    }

    #[test]
    fn prop_settings_body_rejects_unrecorded_world_names(
        missing_world in "[a-z][a-z0-9-]{1,20}",
    ) {
        let empty = HostFile {
            version: HOST_FILE_VERSION,
            data_root: PathBuf::from("/tmp/id-worlds-empty-root"),
            worlds: BTreeMap::new(),
            snapshots: None,
            snapshot_dir: None,
        };
        prop_assert!(settings_body(&empty, &missing_world).is_err());
    }
}

#[test]
fn host_ceilings_host_matches_default_world_and_runtime_limits() {
    let expected = HostCeilings::of(&WorldLimits::default(), &RuntimeLimits::default());
    assert_eq!(HostCeilings::host(), expected);
    assert_eq!(HOST_KEY_NAME, "host.key");
}

#[test]
fn world_run_limits_zero_bounds_rejected_by_validation() {
    let hard = RuntimeLimits::default();

    let mut zero_cpu = WorldExecutionProfile::default();
    zero_cpu.native_cpu_seconds = Some(0);
    assert!(WorldRunLimits::resolve(Some(zero_cpu), hard.clone()).is_err());

    let mut zero_native_mem = WorldExecutionProfile::default();
    zero_native_mem.native_memory_bytes = Some(0);
    assert!(WorldRunLimits::resolve(Some(zero_native_mem), hard.clone()).is_err());

    let mut zero_total_mem = WorldExecutionProfile::default();
    zero_total_mem.total_memory_bytes = Some(0);
    assert!(WorldRunLimits::resolve(Some(zero_total_mem), hard).is_err());
}
