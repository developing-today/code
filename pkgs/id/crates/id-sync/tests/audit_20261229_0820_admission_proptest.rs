//! Property-based tests for `id_sync::admission` (`BridgeBatchAdmission`
//! binding/topic invariants, durable construction, and domain separation constants).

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
