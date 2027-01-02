//! Complementary durable/memory parity, case-sensitivity, and `Debug`
//! property-based tests for `id_sync::admission`
//! (Run 248, `2027-01-02T01:29:12Z`; Refs #10192).
//!
//! Focuses on `BridgeBatchAdmission::durable` vs `BridgeBatchAdmission::memory`
//! topic allow-list parity, strict case sensitivity and whitespace rejection on
//! Bridge topics, and non-panicking `Debug` formatting containing `binding_id`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

#[test]
fn bridge_admission_case_variants_are_rejected() {
    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    let adapter = BridgeBatchAdmission::memory("case-check", revocations);

    for allowed in ["ws", "http/pull", "http/log"] {
        assert!(adapter.allows_topic(allowed));
        assert!(!adapter.allows_topic(&allowed.to_ascii_uppercase()));
    }
    assert!(!adapter.allows_topic("Ws"));
    assert!(!adapter.allows_topic("Http/pull"));
    assert!(!adapter.allows_topic("http/Pull"));
    assert!(!adapter.allows_topic("http/Log"));
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
}

proptest! {
    /// `BridgeBatchAdmission::durable` and `BridgeBatchAdmission::memory`
    /// agree on `binding_id()`, `allows_topic(...)`, and include `binding_id`
    /// in their `Debug` representation.
    #[test]
    fn durable_and_memory_adapters_share_topic_policy_and_debug_info(
        binding_id in "[a-zA-Z0-9._-]{1,32}",
        probe in prop_oneof![
            Just("ws".to_owned()),
            Just("http/pull".to_owned()),
            Just("http/log".to_owned()),
            "[a-zA-Z0-9/_ -]{0,24}",
        ],
    ) {
        let tmp = tempfile::tempdir().unwrap();
        let rev_mem = Arc::new(Mutex::new(RevocationRegistry::new()));
        let rev_dur = Arc::new(Mutex::new(RevocationRegistry::new()));

        let mem = BridgeBatchAdmission::memory(binding_id.clone(), rev_mem);
        let dur = BridgeBatchAdmission::durable(tmp.path(), binding_id.clone(), rev_dur);

        prop_assert_eq!(mem.binding_id(), dur.binding_id());
        prop_assert_eq!(mem.binding_id(), binding_id.as_str());
        prop_assert_eq!(mem.allows_topic(&probe), dur.allows_topic(&probe));

        let expected_allowed = matches!(probe.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(dur.allows_topic(&probe), expected_allowed);

        let mem_dbg = format!("{mem:?}");
        let dur_dbg = format!("{dur:?}");
        prop_assert!(mem_dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dur_dbg.contains("BridgeBatchAdmission"));
        prop_assert!(mem_dbg.contains(&binding_id));
        prop_assert!(dur_dbg.contains(&binding_id));
    }

    /// Leading or trailing ASCII whitespace around any valid topic is always
    /// rejected by `allows_topic`.
    #[test]
    fn whitespace_padded_topics_are_always_rejected(
        base in prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")],
        lead in "[ ]{0,4}",
        trail in "[ ]{0,4}",
    ) {
        prop_assume!(!lead.is_empty() || !trail.is_empty());
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory("ws-pad", revocations);
        let padded = format!("{lead}{base}{trail}");
        prop_assert!(!adapter.allows_topic(&padded));
    }
}
