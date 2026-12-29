//! Property-based audit suite for `id_sync::admission` (run 20261229-212543).
//!
//! Covers `BridgeBatchAdmission` in-memory and durable construction, binding ID
//! preservation, exact Bridge receive topic allowlist invariants, `Debug`
//! formatting hygiene, and domain separation constants.

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

const ALLOWED_BRIDGE_TOPICS: [&str; 3] = ["ws", "http/pull", "http/log"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn bridge_batch_admission_memory_preserves_binding_and_exact_topic_allowlist(
        binding_id in "[a-zA-Z0-9:._/-]{1,64}",
        other_topic in "[a-zA-Z0-9/_ -]{0,40}".prop_filter(
            "must not match an allowed Bridge receive topic",
            |candidate| !ALLOWED_BRIDGE_TOPICS.contains(&candidate.as_str()),
        ),
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id.clone(), revocations);

        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        for allowed in ALLOWED_BRIDGE_TOPICS {
            prop_assert!(admission.allows_topic(allowed));
        }
        prop_assert!(!admission.allows_topic(&other_topic));

        // Case-sensitive and whitespace-sensitive rejections around allowed topics.
        prop_assert!(!admission.allows_topic("WS"));
        prop_assert!(!admission.allows_topic(" ws"));
        prop_assert!(!admission.allows_topic("ws "));
        prop_assert!(!admission.allows_topic("http/PULL"));
        prop_assert!(!admission.allows_topic("http/LOG"));
        prop_assert!(!admission.allows_topic("http/push"));
        prop_assert!(!admission.allows_topic(""));

        let dbg = format!("{admission:?}");
        prop_assert!(dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dbg.contains(&binding_id));
    }

    #[test]
    fn bridge_batch_admission_durable_matches_memory_invariants(
        binding_id in "[a-zA-Z0-9._:-]{1,48}",
        extra_topic in "[a-z]{1,12}/[a-z]{1,12}".prop_filter(
            "must not match an allowed Bridge receive topic",
            |candidate| !ALLOWED_BRIDGE_TOPICS.contains(&candidate.as_str()),
        ),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::durable(
            dir.path(),
            binding_id.clone(),
            Arc::clone(&revocations),
        );

        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        for allowed in ALLOWED_BRIDGE_TOPICS {
            prop_assert!(admission.allows_topic(allowed));
        }
        prop_assert!(!admission.allows_topic(&extra_topic));

        let dbg = format!("{admission:?}");
        prop_assert!(dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dbg.contains(&binding_id));
    }
}

#[test]
fn admission_domain_constants_are_distinct_and_non_empty() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    assert!(!SYNC_DOMAIN.is_empty());
    assert!(!BRIDGE_ADMISSION_DOMAIN.is_empty());
}
