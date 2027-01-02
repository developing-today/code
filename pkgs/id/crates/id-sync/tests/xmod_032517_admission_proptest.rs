#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::admission`
//! (run `032517`, Bridge adapter and domain invariants).

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

fn arb_canonical_topic() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")]
}

proptest! {
    #[test]
    fn bridge_memory_preserves_arbitrary_binding_id_and_debug(
        binding_id in "[a-zA-Z0-9._:/-]{0,48}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id.clone(), revocations);
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());

        let dbg_text = format!("{admission:?}");
        prop_assert!(dbg_text.contains("BridgeBatchAdmission"));
        prop_assert!(dbg_text.contains(binding_id.as_str()));
    }

    #[test]
    fn bridge_allows_exact_three_canonical_topics_only(
        binding_id in "[a-z0-9_-]{1,24}",
        topic in "[a-zA-Z0-9/_ -]{0,32}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id, revocations);
        let expected = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(admission.allows_topic(&topic), expected);
    }

    #[test]
    fn bridge_topic_matching_is_case_and_whitespace_sensitive(
        binding_id in "[a-z0-9_-]{1,16}",
        canonical in arb_canonical_topic(),
        pad in "[ \t\n]{1,4}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id, revocations);
        prop_assert!(admission.allows_topic(canonical));

        let upper = canonical.to_ascii_uppercase();
        prop_assert!(!admission.allows_topic(&upper));

        let leading = format!("{pad}{canonical}");
        let trailing = format!("{canonical}{pad}");
        prop_assert!(!admission.allows_topic(&leading));
        prop_assert!(!admission.allows_topic(&trailing));
    }

    #[test]
    fn sync_and_bridge_domains_are_distinct_nonempty_and_scoped(
        suffix in "[a-z0-9_-]{1,16}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
        prop_assert!(!SYNC_DOMAIN.is_empty());
        prop_assert!(!BRIDGE_ADMISSION_DOMAIN.is_empty());

        let sync_child = format!("{SYNC_DOMAIN}/{suffix}");
        let bridge_child = format!("{BRIDGE_ADMISSION_DOMAIN}/{suffix}");
        prop_assert_ne!(sync_child.as_str(), SYNC_DOMAIN);
        prop_assert_ne!(bridge_child.as_str(), BRIDGE_ADMISSION_DOMAIN);
    }

    #[test]
    fn shared_revocation_registry_keeps_adapter_bindings_independent(
        binding_a in "[a-z0-9_-]{1,20}",
        binding_b in "[a-z0-9_-]{1,20}",
        topic in arb_canonical_topic(),
    ) {
        prop_assume!(binding_a != binding_b);
        let shared = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adm_a = BridgeBatchAdmission::memory(binding_a.clone(), Arc::clone(&shared));
        let adm_b = BridgeBatchAdmission::memory(binding_b.clone(), shared);

        prop_assert_eq!(adm_a.binding_id(), binding_a.as_str());
        prop_assert_eq!(adm_b.binding_id(), binding_b.as_str());
        prop_assert_ne!(adm_a.binding_id(), adm_b.binding_id());
        prop_assert!(adm_a.allows_topic(topic));
        prop_assert!(adm_b.allows_topic(topic));
    }
}
