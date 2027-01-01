//! Complementary invariant property-based tests for `id_sync::admission`
//! (Run 244, `2027-01-01T21:45:11Z`; Refs #10192).
//!
//! Focuses on `BridgeBatchAdmission` topic allow-list stability across
//! repeated calls, exact domain prefix formatting invariants, and rejection
//! of control-character and multi-segment sub-path topics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

#[test]
fn admission_domains_have_id_namespace_prefix() {
    assert!(SYNC_DOMAIN.starts_with("id/"));
    assert!(BRIDGE_ADMISSION_DOMAIN.starts_with("id/"));
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
}

proptest! {
    /// `BridgeBatchAdmission::allows_topic` is deterministic across repeated
    /// calls on the same adapter and never accepts sub-paths beneath allowed topics.
    #[test]
    fn allows_topic_is_deterministic_and_denies_subpaths(
        binding_id in "[a-zA-Z0-9._-]{0,32}",
        base in prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")],
        subpath in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory(binding_id.clone(), revocations);

        prop_assert_eq!(adapter.binding_id(), binding_id.as_str());
        prop_assert!(adapter.allows_topic(base));
        prop_assert!(adapter.allows_topic(base));

        let nested = format!("{base}/{subpath}");
        prop_assert!(!adapter.allows_topic(&nested));
    }

    /// Arbitrary ASCII/unicode strings containing control characters or null
    /// bytes are always rejected as bridge topics.
    #[test]
    fn control_chars_never_allowed_as_topic(
        ctrl in prop_oneof![Just('\0'), Just('\r'), Just('\n'), Just('\t')],
        base in prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")],
        at_start in any::<bool>(),
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory("binding-ctrl", revocations);
        let mutated = if at_start {
            format!("{ctrl}{base}")
        } else {
            format!("{base}{ctrl}")
        };
        prop_assert!(!adapter.allows_topic(&mutated));
    }
}
