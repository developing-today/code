//! Property-based tests for [`id_sync::admission`] public Bridge admission
//! surface, topic allow-list invariants, and `Debug` contracts.
//!
//! Refs #10192 #17198 #17179 #4406

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

const ALLOWED_TOPICS: [&str; 3] = ["ws", "http/pull", "http/log"];

proptest! {
    #[test]
    fn bridge_batch_admission_memory_preserves_binding_and_exact_topic_allowlist(
        binding_id in ".{0,48}",
        topic in prop_oneof![
            Just("ws".to_owned()),
            Just("http/pull".to_owned()),
            Just("http/log".to_owned()),
            Just("WS".to_owned()),
            Just("HTTP/PULL".to_owned()),
            Just(" ws".to_owned()),
            Just("ws ".to_owned()),
            Just("ws/v2".to_owned()),
            Just("http/log/".to_owned()),
            ".{0,32}",
        ],
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory(binding_id.clone(), revocations);

        prop_assert_eq!(adapter.binding_id(), binding_id.as_str());
        prop_assert_eq!(
            adapter.allows_topic(&topic),
            ALLOWED_TOPICS.contains(&topic.as_str())
        );

        let rendered = format!("{adapter:?}");
        prop_assert!(rendered.contains("BridgeBatchAdmission"));
        let expected_binding = format!("{binding_id:?}");
        prop_assert!(rendered.contains(&expected_binding));
    }

    #[test]
    fn bridge_batch_admission_durable_matches_memory_binding_and_topics(
        binding_id in "[a-zA-Z0-9_.:/-]{0,32}",
        topic in ".{0,24}",
    ) {
        let temp = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => {
                prop_assert!(false, "failed to create tempdir: {err}");
                return Ok(());
            }
        };
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        let dur = BridgeBatchAdmission::durable(temp.path(), binding_id, revocations);

        prop_assert_eq!(dur.binding_id(), mem.binding_id());
        prop_assert_eq!(dur.allows_topic(&topic), mem.allows_topic(&topic));
        for allowed in ALLOWED_TOPICS {
            prop_assert!(dur.allows_topic(allowed));
            prop_assert!(mem.allows_topic(allowed));
        }

        let dur_debug = format!("{dur:?}");
        let mem_debug = format!("{mem:?}");
        prop_assert_eq!(dur_debug, mem_debug);
    }

    #[test]
    fn bridge_topic_mutations_are_rejected_strictly(
        base_idx in 0usize..3usize,
        prefix in "[a-zA-Z0-9 /_-]{1,8}",
        suffix in "[a-zA-Z0-9 /_-]{1,8}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory("binding-strict", revocations);

        let base = ALLOWED_TOPICS[base_idx];
        let prefixed = format!("{prefix}{base}");
        let suffixed = format!("{base}{suffix}");
        prop_assert!(adapter.allows_topic(base));
        prop_assert!(!adapter.allows_topic(&base.to_ascii_uppercase()));
        prop_assert!(!adapter.allows_topic(&prefixed));
        prop_assert!(!adapter.allows_topic(&suffixed));
    }
}

#[test]
fn admission_domain_constants_are_distinct_and_well_formed() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    assert!(SYNC_DOMAIN.starts_with("id/"));
    assert!(BRIDGE_ADMISSION_DOMAIN.starts_with("id/"));
}
