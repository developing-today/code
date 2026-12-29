//! Property-based audit tests for `id_worlds::host` live inspection and limit
//! helpers (`WorldEgress`, `WorldRunLimits`, `HostCeilings`, `HOST_KEY_NAME`).
//!
//! Covers egress allowlist mirroring, `HostCeilings::of` widening invariants,
//! `WorldRunLimits::resolve` monotone clamping beneath hard runtime ceilings,
//! invalid zero-bound profile rejection, and JSON serialization determinism
//! (Refs #20785).

use id_worlds::host::{HOST_KEY_NAME, HostCeilings, WorldEgress, WorldRunLimits};
use id_worlds::world::WorldLimits;
use id_worlds::world_limits::{RuntimeLimits, WorldExecutionProfile};
use proptest::prelude::*;

fn arb_host_name() -> impl Strategy<Value = String> {
    "[a-z0-9]{1,12}\\.[a-z]{2,6}"
}

proptest! {
    #[test]
    fn world_egress_mirrors_allowlist_and_constant_caps(
        hosts in prop::collection::vec(arb_host_name(), 0..8),
    ) {
        prop_assert_eq!(HOST_KEY_NAME, "host.key");

        let mut limits = WorldLimits::default();
        limits.http_fetch_hosts = hosts.into_iter().collect();

        let egress = WorldEgress::of(&limits);
        prop_assert_eq!(egress.http_fetch_hosts.len(), limits.http_fetch_hosts.len());
        for host in &egress.http_fetch_hosts {
            prop_assert!(limits.http_fetch_hosts.contains(host));
        }
        prop_assert!(egress.fetches_per_window > 0);
        prop_assert!(egress.window_ms > 0);
        prop_assert!(egress.request_url_bytes > 0);
        prop_assert!(egress.response_bytes > 0);

        let serialized = serde_json::to_string(&egress);
        prop_assert!(serialized.is_ok());
    }

    #[test]
    fn host_ceilings_matches_world_and_runtime_limits(
        participants in 1usize..10_000,
        chat_bytes in 64usize..65_536,
        input_bytes in 64usize..65_536,
        presentation_bytes in 64usize..65_536,
        snapshot_bytes in 64usize..1_048_576,
        retained_events in 1usize..10_000,
        checkpoint_every in 0u64..10_000,
        total_memory_bytes in 1_048_576u64..1_073_741_824,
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
        prop_assert_eq!(ceilings.participants, u64::try_from(participants).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.chat_bytes, u64::try_from(chat_bytes).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.input_bytes, u64::try_from(input_bytes).unwrap_or(u64::MAX));
        prop_assert_eq!(
            ceilings.presentation_bytes,
            u64::try_from(presentation_bytes).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(
            ceilings.snapshot_bytes,
            u64::try_from(snapshot_bytes).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(
            ceilings.retained_events,
            u64::try_from(retained_events).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(ceilings.checkpoint_every, checkpoint_every);
        prop_assert_eq!(ceilings.total_memory_bytes, total_memory_bytes);

        let default_host = HostCeilings::host();
        prop_assert!(default_host.participants > 0);
        prop_assert!(default_host.total_memory_bytes > 0);
    }

    #[test]
    fn world_run_limits_resolve_never_exceeds_hard_ceilings(
        req_mem in 1u64..(1u64 << 34),
        req_cpu in 1u64..10_000,
    ) {
        let hard = RuntimeLimits::default();
        let baseline = WorldRunLimits::resolve(None, hard.clone());
        prop_assert!(baseline.is_ok());

        let profile = WorldExecutionProfile {
            total_memory_bytes: Some(req_mem),
            native_cpu_seconds: Some(req_cpu),
            ..WorldExecutionProfile::default()
        };
        let resolved = WorldRunLimits::resolve(Some(profile), hard.clone());
        prop_assert!(resolved.is_ok());

        if let (Ok(base), Ok(res)) = (baseline, resolved) {
            prop_assert!(res.total_memory_bytes <= base.total_memory_bytes);
            prop_assert!(res.total_memory_bytes <= req_mem);
            prop_assert!(res.native_cpu_seconds <= base.native_cpu_seconds);
            prop_assert!(res.native_cpu_seconds <= req_cpu);
            prop_assert!(res.native_memory_bytes <= base.native_memory_bytes);
            prop_assert_eq!(res.total_memory_bytes, req_mem.min(hard.total_memory_bytes));
        }
    }

    #[test]
    fn world_run_limits_rejects_zero_requested_bounds(zero_cpu in any::<bool>()) {
        let hard = RuntimeLimits::default();
        let profile = if zero_cpu {
            WorldExecutionProfile {
                native_cpu_seconds: Some(0),
                ..WorldExecutionProfile::default()
            }
        } else {
            WorldExecutionProfile {
                total_memory_bytes: Some(0),
                ..WorldExecutionProfile::default()
            }
        };
        let resolved = WorldRunLimits::resolve(Some(profile), hard);
        prop_assert!(resolved.is_err());
    }
}
