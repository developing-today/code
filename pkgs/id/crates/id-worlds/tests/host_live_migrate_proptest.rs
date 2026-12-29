//! Property-based invariants for `id_worlds::host` live ceilings, egress bounds,
//! run-limit resolution, and migration metadata (Wave 29, `20261225-041616`).
//!
//! Audited submodules:
//! - `pkgs/id/crates/id-worlds/src/host/live.rs`
//! - `pkgs/id/crates/id-worlds/src/host/migrate.rs`
//!
//! Refs #20785.

#![allow(missing_docs)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use id_worlds::host::{HOST_KEY_NAME, HostCeilings, MigrationOut, WorldEgress, WorldRunLimits};
use id_worlds::world::WorldLimits;
use id_worlds::world_limits::{RuntimeLimits, WorldExecutionProfile};
use proptest::prelude::*;

fn host_name_strategy() -> impl Strategy<Value = String> {
    r"[a-z][a-z0-9-]{1,12}\.(example|test|local)"
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_egress_of_preserves_sorted_allowlist_and_static_caps(
        hosts in prop::collection::btree_set(host_name_strategy(), 0..=8),
    ) {
        let limits = WorldLimits {
            http_fetch_hosts: hosts.clone(),
            ..WorldLimits::default()
        };
        let egress = WorldEgress::of(&limits);
        let expected_hosts: Vec<String> = hosts.into_iter().collect();
        prop_assert_eq!(&egress.http_fetch_hosts, &expected_hosts);
        prop_assert!(egress.fetches_per_window > 0);
        prop_assert!(egress.window_ms > 0);
        prop_assert!(egress.request_url_bytes > 0);
        prop_assert!(egress.response_bytes > 0);

        let serialized = serde_json::to_value(&egress);
        prop_assert!(serialized.is_ok());
        if let Ok(val) = serialized {
            prop_assert_eq!(
                val["http_fetch_hosts"].as_array().map(Vec::len),
                Some(expected_hosts.len())
            );
        }
    }

    #[test]
    fn host_ceilings_of_widens_world_and_runtime_limits_faithfully(
        participants in 1_usize..=10_000,
        chat_bytes in 64_usize..=65_536,
        input_bytes in 64_usize..=65_536,
        presentation_bytes in 64_usize..=262_144,
        snapshot_bytes in 128_usize..=524_288,
        retained_events in 1_usize..=4_096,
        checkpoint_every in 0_u64..=10_000,
        total_memory_bytes in 1_048_576_u64..=1_073_741_824,
    ) {
        let world = WorldLimits {
            participants,
            chat_bytes,
            input_bytes,
            presentation_bytes,
            snapshot_bytes,
            retained_events,
            checkpoint_every,
            ..WorldLimits::default()
        };
        let mut runtime = RuntimeLimits::default();
        runtime.total_memory_bytes = total_memory_bytes;

        let ceilings = HostCeilings::of(&world, &runtime);
        prop_assert_eq!(ceilings.participants, u64::try_from(participants).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.chat_bytes, u64::try_from(chat_bytes).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.input_bytes, u64::try_from(input_bytes).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.presentation_bytes, u64::try_from(presentation_bytes).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.snapshot_bytes, u64::try_from(snapshot_bytes).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.retained_events, u64::try_from(retained_events).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.checkpoint_every, checkpoint_every);
        prop_assert_eq!(ceilings.total_memory_bytes, total_memory_bytes);

        prop_assert_eq!(
            HostCeilings::host(),
            HostCeilings::of(&WorldLimits::default(), &RuntimeLimits::default())
        );
    }

    #[test]
    fn world_run_limits_resolve_none_matches_default_profile(
        extra_mem in 0_u64..=64_000_000,
    ) {
        let mut hard = RuntimeLimits::default();
        hard.total_memory_bytes = hard.total_memory_bytes.saturating_add(extra_mem);

        let from_none = WorldRunLimits::resolve(None, hard.clone());
        let from_default = WorldRunLimits::resolve(Some(WorldExecutionProfile::default()), hard.clone());
        prop_assert!(from_none.is_ok());
        prop_assert!(from_default.is_ok());
        if let (Ok(a), Ok(b)) = (from_none, from_default) {
            prop_assert_eq!(a, b);
            prop_assert_eq!(a.total_memory_bytes, hard.total_memory_bytes);
            prop_assert_eq!(a.native_cpu_seconds, hard.native.cpu_seconds);
            prop_assert_eq!(a.native_memory_bytes, hard.native.memory_bytes);
        }
    }

    #[test]
    fn world_run_limits_never_exceeds_hard_runtime_ceilings(
        scale_div in 1_u64..=8,
    ) {
        let mut hard = RuntimeLimits::default();
        hard.total_memory_bytes = (hard.total_memory_bytes / scale_div).max(1);
        let resolved = WorldRunLimits::resolve(None, hard.clone());
        prop_assert!(resolved.is_ok());
        if let Ok(run_limits) = resolved {
            prop_assert!(run_limits.total_memory_bytes <= hard.total_memory_bytes);
            prop_assert!(run_limits.native_cpu_seconds <= hard.native.cpu_seconds);
            prop_assert!(run_limits.native_memory_bytes <= hard.native.memory_bytes);
            prop_assert!(serde_json::to_value(run_limits).is_ok());
        }
    }

    #[test]
    fn migration_out_serde_json_roundtrip_and_host_key_name_contract(
        at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        journal_digest in hex64_strategy(),
        source in hex64_strategy(),
        file_stem in "[a-z][a-z0-9_-]{1,20}",
    ) {
        prop_assert_eq!(HOST_KEY_NAME, "host.key");
        let rec = MigrationOut {
            at_secs,
            journal_entries,
            journal_digest,
            source,
            file: PathBuf::from(format!("/tmp/{file_stem}.export")),
        };
        prop_assert!(!format!("{:?}", rec).is_empty(), "assertion failed");

        let encoded = serde_json::to_string(&rec);
        prop_assert!(encoded.is_ok());
        if let Ok(json_text) = encoded {
            let decoded: Result<MigrationOut, _> = serde_json::from_str(&json_text);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, rec);
            }
        }

        // Verify BTreeSet egress construction with empty set stays empty.
        let empty_egress = WorldEgress::of(&WorldLimits {
            http_fetch_hosts: BTreeSet::new(),
            ..WorldLimits::default()
        });
        prop_assert!(empty_egress.http_fetch_hosts.is_empty());
    }
}
