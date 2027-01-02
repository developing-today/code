//! Property-based tests for `id_sync::admission::BridgeBatchAdmission` durable
//! lazy file creation, memory/durable `Debug` parity, and strict topic boundary
//! enforcement (Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::{Arc, Mutex};

use id_sync::admission::BridgeBatchAdmission;
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;
use tempfile::TempDir;

proptest! {
    #[test]
    fn bridge_durable_is_lazy_and_matches_memory_debug(
        binding in "[a-zA-Z0-9._:/-]{1,48}",
    ) {
        let dir = TempDir::new().unwrap();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));

        let durable = BridgeBatchAdmission::durable(
            dir.path(),
            binding.clone(),
            Arc::clone(&revocations),
        );
        let memory = BridgeBatchAdmission::memory(binding.clone(), revocations);

        // Durable construction must not eagerly create the bridge-admission subdir or logs.
        let bridge_dir = dir.path().join("bridge-admission");
        prop_assert!(!bridge_dir.exists());
        prop_assert!(!bridge_dir.join("admission-ledger").exists());
        prop_assert!(!bridge_dir.join("admission-outbox").exists());

        // Binding ID and Debug representation match identically across constructors.
        prop_assert_eq!(durable.binding_id(), binding.as_str());
        prop_assert_eq!(durable.binding_id(), memory.binding_id());

        let durable_dbg = format!("{durable:?}");
        let memory_dbg = format!("{memory:?}");
        prop_assert_eq!(&durable_dbg, &memory_dbg);
        prop_assert!(durable_dbg.contains("BridgeBatchAdmission"));
        prop_assert!(durable_dbg.contains(&binding));
        prop_assert!(durable_dbg.contains("ws"));
        prop_assert!(durable_dbg.contains("http/pull"));
        prop_assert!(durable_dbg.contains("http/log"));
    }

    #[test]
    fn bridge_allows_topic_is_strict_on_case_whitespace_and_affixes(
        binding in "[a-zA-Z0-9._-]{1,24}",
        base in prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")],
        prefix in "[ /A-Z]{1,4}",
        suffix in "[ /A-Z]{1,4}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding, revocations);

        prop_assert!(admission.allows_topic(base));
        prop_assert!(!admission.allows_topic(&base.to_ascii_uppercase()));
        let prefixed = format!("{prefix}{base}");
        let suffixed = format!("{base}{suffix}");
        prop_assert!(!admission.allows_topic(&prefixed));
        prop_assert!(!admission.allows_topic(&suffixed));
        prop_assert!(!admission.allows_topic(""));
    }
}
