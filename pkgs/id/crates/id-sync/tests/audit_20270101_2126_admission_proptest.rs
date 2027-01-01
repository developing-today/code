//! Property-based tests for `id_sync::admission` domain and topic invariants.

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

proptest! {
    #[test]
    fn bridge_batch_admission_preserves_binding_id_and_allows_exact_topics(
        binding_id in "[a-z0-9_.:-]{1,48}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id.clone(), revocations);
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        prop_assert!(admission.allows_topic("ws"));
        prop_assert!(admission.allows_topic("http/pull"));
        prop_assert!(admission.allows_topic("http/log"));
        let dbg = format!("{admission:?}");
        prop_assert!(dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dbg.contains(binding_id.as_str()));
    }

    #[test]
    fn bridge_batch_admission_rejects_unknown_topics(topic in "[a-z0-9/_-]{1,32}") {
        prop_assume!(topic != "ws" && topic != "http/pull" && topic != "http/log");
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory("test-binding", revocations);
        prop_assert!(!admission.allows_topic(&topic));
    }
}

#[test]
fn admission_domains_are_distinct_and_non_empty() {
    assert!(!SYNC_DOMAIN.is_empty());
    assert!(!BRIDGE_ADMISSION_DOMAIN.is_empty());
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
}
