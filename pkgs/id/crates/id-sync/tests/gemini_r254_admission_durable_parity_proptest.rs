#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::admission` durable/memory constructor parity.
//!
//! Verifies that `BridgeBatchAdmission::memory` and `BridgeBatchAdmission::durable`
//! agree identically on `binding_id()`, `allows_topic()`, and non-exhaustive `Debug`
//! output, that durable construction is lazy on disk, and that domain constants
//! remain distinct and canonically prefixed.
//! Refs #17198.

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

proptest! {
    #[test]
    fn memory_and_durable_constructors_agree_on_binding_topics_and_debug(
        binding_id in ".*",
        topic in prop_oneof![
            Just("ws".to_owned()),
            Just("http/pull".to_owned()),
            Just("http/log".to_owned()),
            ".*",
        ],
    ) {
        let dir = tempfile::tempdir().expect("create tempdir");
        let rev_mem = Arc::new(Mutex::new(RevocationRegistry::new()));
        let rev_dur = Arc::new(Mutex::new(RevocationRegistry::new()));

        let mem = BridgeBatchAdmission::memory(binding_id.clone(), rev_mem);
        let dur = BridgeBatchAdmission::durable(dir.path(), binding_id.clone(), rev_dur);

        prop_assert_eq!(mem.binding_id(), binding_id.as_str());
        prop_assert_eq!(dur.binding_id(), binding_id.as_str());

        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(mem.allows_topic(&topic), expected_allowed);
        prop_assert_eq!(dur.allows_topic(&topic), expected_allowed);

        let dbg_mem = format!("{mem:?}");
        let dbg_dur = format!("{dur:?}");
        prop_assert_eq!(&dbg_mem, &dbg_dur);
        prop_assert!(dbg_mem.contains("BridgeBatchAdmission"));
        prop_assert!(dbg_mem.contains("ws"));
        prop_assert!(dbg_mem.contains("http/pull"));
        prop_assert!(dbg_mem.contains("http/log"));
    }

    #[test]
    fn durable_constructor_is_lazy_on_disk_before_first_admission(
        binding_id in "[a-zA-Z0-9._:-]{0,32}",
        subdir in "[a-z0-9_-]{1,16}",
    ) {
        let root = tempfile::tempdir().expect("create tempdir");
        let target = root.path().join(subdir);
        let rev = Arc::new(Mutex::new(RevocationRegistry::new()));

        let dur = BridgeBatchAdmission::durable(&target, binding_id.clone(), rev);
        prop_assert_eq!(dur.binding_id(), binding_id.as_str());

        let bridge_dir = target.join("bridge-admission");
        prop_assert!(!bridge_dir.join("admission-ledger").exists());
        prop_assert!(!bridge_dir.join("admission-outbox").exists());
    }
}

#[test]
fn admission_domain_constants_are_distinct_and_prefixed() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    assert!(SYNC_DOMAIN.starts_with("id/"));
    assert!(BRIDGE_ADMISSION_DOMAIN.starts_with("id/"));
}
