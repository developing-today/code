//! Integration property-based tests for `id_sync::admission`.
//!
//! Covers signing-domain separation (`SYNC_DOMAIN`, `BRIDGE_ADMISSION_DOMAIN`),
//! `BridgeBatchAdmission::memory` binding preservation, allowed topic policy,
//! and panic-free `Debug` formatting (`Refs #10192`, `Refs #17198`).

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

fn make_bridge(binding_id: String) -> BridgeBatchAdmission {
    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    BridgeBatchAdmission::memory(binding_id, revocations)
}

#[test]
fn admission_domains_are_distinct_and_well_formed() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    assert!(!SYNC_DOMAIN.is_empty());
    assert!(!BRIDGE_ADMISSION_DOMAIN.is_empty());
    assert!(SYNC_DOMAIN.is_ascii());
    assert!(BRIDGE_ADMISSION_DOMAIN.is_ascii());
}

proptest! {
    #[test]
    fn bridge_memory_preserves_binding_id_and_debug_output(
        binding_id in ".{0,48}",
    ) {
        let admission = make_bridge(binding_id.clone());
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        let dbg = format!("{admission:?}");
        prop_assert!(dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dbg.contains("allowed_topics"));
    }

    #[test]
    fn bridge_allows_only_canonical_receive_topics(
        binding_id in "[a-zA-Z0-9_-]{1,24}",
        topic in ".{0,32}",
    ) {
        let admission = make_bridge(binding_id);
        prop_assert!(admission.allows_topic("ws"));
        prop_assert!(admission.allows_topic("http/pull"));
        prop_assert!(admission.allows_topic("http/log"));

        let expected = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(admission.allows_topic(&topic), expected);
    }

    #[test]
    fn bridge_rejects_near_miss_topic_variants(
        binding_id in "[a-z0-9]{1,12}",
        pad in "[ 	/]{1,4}",
        base in prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")],
    ) {
        let admission = make_bridge(binding_id);
        let leading = format!("{pad}{base}");
        let trailing = format!("{base}{pad}");
        let upper = base.to_ascii_uppercase();
        prop_assert!(!admission.allows_topic(&leading));
        prop_assert!(!admission.allows_topic(&trailing));
        prop_assert!(!admission.allows_topic(&upper));
    }
}
