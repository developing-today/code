//! Property-based invariant tests for the host live ceilings re-exported
//! at [`id_worlds::host`] (the `live` submodule itself is private).
//!
//! Covers [`HostCeilings::host`], [`HOST_KEY_NAME`], and
//! [`WorldRunLimits::resolve`] with default [`RuntimeLimits`].

use id_worlds::host::{HOST_KEY_NAME, HostCeilings, WorldRunLimits};
use id_worlds::world_limits::RuntimeLimits;
use proptest::prelude::*;

proptest! {
    #[test]
    fn host_key_name_and_ceilings_are_populated(_unit in any::<u8>()) {
        prop_assert!(!HOST_KEY_NAME.is_empty());
        let ceilings = HostCeilings::host();
        prop_assert!(ceilings.participants > 0);
        prop_assert!(ceilings.chat_bytes > 0);
        prop_assert!(ceilings.input_bytes > 0);
        prop_assert!(ceilings.presentation_bytes > 0);
        prop_assert!(ceilings.snapshot_bytes > 0);
        prop_assert!(ceilings.total_memory_bytes > 0);
    }

    #[test]
    fn world_run_limits_resolve_default_matches_runtime_ceilings(_unit in any::<u8>()) {
        let hard = RuntimeLimits::default();
        let resolved = WorldRunLimits::resolve(None, hard);
        prop_assert!(resolved.is_ok());
        if let Ok(limits) = resolved {
            prop_assert!(limits.total_memory_bytes <= hard.total_memory_bytes);
            prop_assert!(limits.native_cpu_seconds <= hard.native.cpu_seconds);
            prop_assert!(limits.native_memory_bytes <= hard.native.memory_bytes);
        }
    }
}
