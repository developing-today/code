//! Property-based tests for `id_sync::admission` domain constants and
//! `BridgeBatchAdmission` configuration invariants (Run 235, Refs #10192).

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

#[test]
fn admission_domains_and_default_allowed_topics_contract() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    let adapter = BridgeBatchAdmission::memory("binding-alpha", revocations);
    assert_eq!(adapter.binding_id(), "binding-alpha");
    assert!(adapter.allows_topic("ws"));
    assert!(adapter.allows_topic("http/pull"));
    assert!(adapter.allows_topic("http/log"));
    assert!(!adapter.allows_topic("http/push"));
    assert!(!adapter.allows_topic(""));

    let rendered = format!("{adapter:?}");
    assert!(rendered.contains("BridgeBatchAdmission"));
    assert!(rendered.contains("binding-alpha"));
}

proptest! {
    #[test]
    fn bridge_batch_admission_preserves_binding_id_and_restricts_topics(
        binding_id in any::<String>(),
        probe_topic in any::<String>(),
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory(binding_id.clone(), revocations);

        prop_assert_eq!(adapter.binding_id(), binding_id.as_str());

        let expected_allowed = matches!(
            probe_topic.as_str(),
            "ws" | "http/pull" | "http/log"
        );
        prop_assert_eq!(adapter.allows_topic(&probe_topic), expected_allowed);
    }
}
