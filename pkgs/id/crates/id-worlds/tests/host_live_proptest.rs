//! Property-based tests for `id_worlds::host::{HostCeilings, WorldEgress, WorldRunLimits}`.

use id_worlds::host::{HostCeilings, WorldEgress, WorldRunLimits};
use id_worlds::world::WorldLimits;
use id_worlds::world_caps::{
    HTTP_FETCH_RATE_WINDOW_MS, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_URL_BYTES,
};
use id_worlds::world_limits::{RuntimeLimits, WorldExecutionProfile};
use proptest::prelude::*;

proptest! {
    #[test]
    fn host_ceilings_mirrors_world_and_runtime_limits(
        participants in 1usize..=10_000,
        chat_bytes in 1usize..=1_000_000,
        input_bytes in 1usize..=1_000_000,
        presentation_bytes in 1usize..=4_000_000,
        snapshot_bytes in 1usize..=4_000_000,
        retained_events in 1usize..=100_000,
        checkpoint_every in 0u64..=100_000,
        total_memory_bytes in 1_048_576u64..=1_073_741_824,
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
        prop_assert_eq!(ceilings.participants, participants as u64);
        prop_assert_eq!(ceilings.chat_bytes, chat_bytes as u64);
        prop_assert_eq!(ceilings.input_bytes, input_bytes as u64);
        prop_assert_eq!(ceilings.presentation_bytes, presentation_bytes as u64);
        prop_assert_eq!(ceilings.snapshot_bytes, snapshot_bytes as u64);
        prop_assert_eq!(ceilings.retained_events, retained_events as u64);
        prop_assert_eq!(ceilings.checkpoint_every, checkpoint_every);
        prop_assert_eq!(ceilings.total_memory_bytes, total_memory_bytes);
    }

    #[test]
    fn world_egress_preserves_allowlist_and_cap_constants(
        hosts in prop::collection::vec("[a-z0-9-]{1,12}\\.example\\.com", 0..=8),
    ) {
        let mut world = WorldLimits::default();
        world.http_fetch_hosts.clear();
        world.http_fetch_hosts.extend(hosts.iter().cloned());

        let egress = WorldEgress::of(&world);
        let expected_hosts: Vec<String> = world.http_fetch_hosts.iter().cloned().collect();
        prop_assert_eq!(egress.http_fetch_hosts, expected_hosts);
        prop_assert_eq!(egress.fetches_per_window, MAX_HTTP_FETCH_BURST as u64);
        prop_assert_eq!(egress.window_ms, HTTP_FETCH_RATE_WINDOW_MS);
        prop_assert_eq!(egress.request_url_bytes, MAX_HTTP_FETCH_URL_BYTES as u64);
        prop_assert_eq!(egress.response_bytes, MAX_HTTP_FETCH_RESPONSE_BYTES as u64);
    }

    #[test]
    fn world_run_limits_resolve_never_exceeds_host_hard_ceilings(
        req_cpu_secs in 1u64..=3_600,
        req_native_mem in 64u64 * 1024 * 1024..=8 * 1024 * 1024 * 1024,
        req_total_mem in 64u64 * 1024 * 1024..=8 * 1024 * 1024 * 1024,
    ) {
        let hard = RuntimeLimits::default();
        let baseline = WorldRunLimits::resolve(None, hard.clone())
            .map_err(|err| TestCaseError::fail(format!("default resolve failed: {err}")))?;

        let mut profile = WorldExecutionProfile::default();
        profile.native_cpu_seconds = Some(req_cpu_secs);
        profile.native_memory_bytes = Some(req_native_mem);
        profile.total_memory_bytes = Some(req_total_mem);

        let resolved = WorldRunLimits::resolve(Some(profile), hard)
            .map_err(|err| TestCaseError::fail(format!("profile resolve failed: {err}")))?;

        // A world's requested profile can only lower bounds, never raise them above host ceilings.
        prop_assert!(resolved.native_cpu_seconds <= baseline.native_cpu_seconds);
        prop_assert!(resolved.native_memory_bytes <= baseline.native_memory_bytes);
        prop_assert!(resolved.total_memory_bytes <= baseline.total_memory_bytes);
        prop_assert_eq!(
            resolved.native_cpu_seconds,
            req_cpu_secs.min(baseline.native_cpu_seconds)
        );
        prop_assert_eq!(
            resolved.native_memory_bytes,
            req_native_mem.min(baseline.native_memory_bytes)
        );
        prop_assert_eq!(
            resolved.total_memory_bytes,
            req_total_mem.min(baseline.total_memory_bytes)
        );
    }
}

#[test]
fn host_ceilings_host_matches_default_limits_and_rejects_zero_profile_bounds() {
    let from_host = HostCeilings::host();
    let from_defaults = HostCeilings::of(&WorldLimits::default(), &RuntimeLimits::default());
    assert_eq!(from_host, from_defaults);

    let mut zero_cpu = WorldExecutionProfile::default();
    zero_cpu.native_cpu_seconds = Some(0);
    assert!(WorldRunLimits::resolve(Some(zero_cpu), RuntimeLimits::default()).is_err());

    let mut zero_mem = WorldExecutionProfile::default();
    zero_mem.total_memory_bytes = Some(0);
    assert!(WorldRunLimits::resolve(Some(zero_mem), RuntimeLimits::default()).is_err());
}
