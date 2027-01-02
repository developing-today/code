//! Property-based audit suite for `id_sync::admission`.
//!
//! Run: `210757` (`2027-01-01T21:07:57Z` / `2027-01-01T15:07:57-06:00`, Refs #10192, #17198).
//! Statically audited only (`compiled_by_producer: false`).

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

fn empty_registry() -> Arc<Mutex<RevocationRegistry>> {
    Arc::new(Mutex::new(RevocationRegistry::new()))
}

proptest! {
    /// `BridgeBatchAdmission::memory` preserves arbitrary binding IDs verbatim,
    /// admits the three canonical Bridge receive topics (`ws`, `http/pull`,
    /// `http/log`), and implements non-empty `Debug` output naming the struct
    /// and binding ID.
    #[test]
    fn bridge_batch_admission_binding_id_and_canonical_topics(
        binding_id in "[a-zA-Z0-9._:/-]{1,64}",
    ) {
        let adapter = BridgeBatchAdmission::memory(binding_id.clone(), empty_registry());
        prop_assert_eq!(adapter.binding_id(), binding_id.as_str());
        for topic in ["ws", "http/pull", "http/log"] {
            prop_assert!(adapter.allows_topic(topic));
        }
        let dbg = format!("{adapter:?}");
        prop_assert!(dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dbg.contains(binding_id.as_str()));
    }

    /// Arbitrary topic strings outside the canonical Bridge receive allow-list
    /// (`ws`, `http/pull`, `http/log`) are always refused by `allows_topic`,
    /// including case variants and strings with leading or trailing whitespace.
    #[test]
    fn bridge_batch_admission_rejects_non_allowlisted_topics(
        topic in "[a-zA-Z0-9 _:/-]{0,40}",
    ) {
        prop_assume!(topic != "ws" && topic != "http/pull" && topic != "http/log");
        let adapter = BridgeBatchAdmission::memory("binding-test", empty_registry());
        prop_assert!(!adapter.allows_topic(&topic));
    }

    /// Two distinct `BridgeBatchAdmission` instances retain independent binding
    /// IDs without cross-instance aliasing while sharing the exact same topic
    /// allow-list contract.
    #[test]
    fn bridge_batch_admission_instances_are_binding_independent(
        id_a in "[a-z0-9-]{1,24}",
        id_b in "[a-z0-9-]{1,24}",
        extra_topic in "[a-z]{1,12}",
    ) {
        let reg = empty_registry();
        let a = BridgeBatchAdmission::memory(id_a.clone(), Arc::clone(&reg));
        let b = BridgeBatchAdmission::memory(id_b.clone(), reg);
        prop_assert_eq!(a.binding_id(), id_a.as_str());
        prop_assert_eq!(b.binding_id(), id_b.as_str());
        prop_assert_eq!(a.binding_id() == b.binding_id(), id_a == id_b);
        prop_assert_eq!(a.allows_topic(&extra_topic), b.allows_topic(&extra_topic));
    }
}

#[test]
fn admission_domain_constants_are_distinct_and_namespaced() {
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    assert!(SYNC_DOMAIN.starts_with("id/"));
    assert!(BRIDGE_ADMISSION_DOMAIN.starts_with("id/"));
    assert!(SYNC_DOMAIN.is_ascii());
    assert!(BRIDGE_ADMISSION_DOMAIN.is_ascii());
    assert!(!SYNC_DOMAIN.contains(char::is_whitespace));
    assert!(!BRIDGE_ADMISSION_DOMAIN.contains(char::is_whitespace));
}
