//! Property-based tests for `id_sync::admission` (`BridgeBatchAdmission`
//! binding/topic invariants, durable construction, and domain separation constants).
//!
//! # ABI.md Drift Audit (`2027-01-01T02:08:43Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `9103e0d1851311df003b27945ef827588749e5ec`.
//!
//! - **Surface**: Pure Rust `id-sync` property-based test suite for `BridgeBatchAdmission`
//!   binding/topic invariants; defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or
//!   `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest calling-convention boundary is
//!   crossed by this test module.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

const ALLOWED_TOPICS: [&str; 3] = ["ws", "http/pull", "http/log"];

proptest! {
    #[test]
    fn bridge_batch_admission_memory_preserves_binding_and_topic_allowlist(
        binding_id in "[a-zA-Z0-9:._/-]{1,48}",
        bad_topic in "[a-zA-Z0-9/_-]{0,32}".prop_filter(
            "must not be an allowed Bridge receive topic",
            |t| !ALLOWED_TOPICS.contains(&t.as_str()),
        ),
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id.clone(), revocations);

        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        for topic in ALLOWED_TOPICS {
            prop_assert!(admission.allows_topic(topic));
        }
        prop_assert!(!admission.allows_topic(&bad_topic));

        let dbg = format!("{admission:?}");
        prop_assert!(dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dbg.contains(&binding_id));
    }

    #[test]
    fn bridge_batch_admission_durable_preserves_binding_and_topic_allowlist(
        binding_id in "[a-zA-Z0-9._-]{1,32}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::durable(dir.path(), binding_id.clone(), revocations);

        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        for topic in ALLOWED_TOPICS {
            prop_assert!(admission.allows_topic(topic));
        }
        prop_assert!(!admission.allows_topic("WS"));
        prop_assert!(!admission.allows_topic("http/push"));
        prop_assert!(!admission.allows_topic(""));
    }
}

#[test]
fn admission_domains_are_distinct_and_match_spec() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
}
