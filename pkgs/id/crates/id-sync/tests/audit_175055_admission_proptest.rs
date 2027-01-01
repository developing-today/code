//! Property-based tests for [`id_sync::admission`] (issues #10192, #17198).
//!
//! Covers domain separation constants, `BridgeBatchAdmission::memory` binding ID
//! preservation and `Debug` formatting, exact canonical Bridge receive topic
//! allowlisting, and rejection of whitespace/casing variants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

fn make_bridge_adapter(binding_id: String) -> BridgeBatchAdmission {
    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    BridgeBatchAdmission::memory(binding_id, revocations)
}

proptest! {
    #[test]
    fn bridge_batch_admission_memory_preserves_binding_id_and_debug(
        binding_id in "[a-zA-Z0-9._:-]{0,64}",
    ) {
        let adapter = make_bridge_adapter(binding_id.clone());
        prop_assert_eq!(adapter.binding_id(), binding_id.as_str());

        let dbg = format!("{adapter:?}");
        prop_assert!(dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dbg.contains(&binding_id));
    }

    #[test]
    fn bridge_batch_admission_allows_only_canonical_topics(
        topic in "[a-zA-Z0-9/_:-]{0,32}",
    ) {
        let adapter = make_bridge_adapter(String::from("binding-1"));
        let expected = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(adapter.allows_topic(&topic), expected);
    }

    #[test]
    fn bridge_batch_admission_rejects_whitespace_and_case_variants(
        base in prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")],
        leading in prop::collection::vec(prop_oneof![Just(' '), Just('\t'), Just('\n')], 0..=3),
        trailing in prop::collection::vec(prop_oneof![Just(' '), Just('\t'), Just('\n')], 0..=3),
    ) {
        let adapter = make_bridge_adapter(String::from("binding-1"));
        prop_assert!(adapter.allows_topic(base));

        if !leading.is_empty() || !trailing.is_empty() {
            let mut padded = String::new();
            for ch in leading {
                padded.push(ch);
            }
            padded.push_str(base);
            for ch in trailing {
                padded.push(ch);
            }
            prop_assert!(!adapter.allows_topic(&padded));
        }

        let upper = base.to_ascii_uppercase();
        prop_assert!(!adapter.allows_topic(&upper));
    }

    #[test]
    fn admission_domains_are_distinct_and_disjoint_from_arbitrary_suffixes(
        suffix in "[a-z0-9-]{1,24}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

        let candidate = format!("id/other/{suffix}");
        prop_assert_ne!(candidate.as_str(), SYNC_DOMAIN);
        prop_assert_ne!(candidate.as_str(), BRIDGE_ADMISSION_DOMAIN);
    }
}
