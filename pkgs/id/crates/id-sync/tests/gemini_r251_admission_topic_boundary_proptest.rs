//! Complementary topic prefix-truncation, path-traversal, and Unicode
//! `binding_id` property-based tests for `id_sync::admission`
//! (Run 251, `2027-01-02T04:20:19Z`; Refs #10192).
//!
//! Focuses on strict rejection of proper prefixes of allowed Bridge topics,
//! leading-slash/double-slash/dot-segment traversal mutations, and exact
//! `binding_id()` preservation for arbitrary UTF-8 strings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::{Arc, Mutex};

use id_sync::admission::BridgeBatchAdmission;
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

#[test]
fn traversal_and_slash_mutations_of_allowed_topics_are_rejected() {
    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    let adapter = BridgeBatchAdmission::memory("traversal-check", revocations);

    let rejected = [
        "",
        "/",
        "/ws",
        "ws/",
        "//ws",
        "./ws",
        "../ws",
        "/http/pull",
        "http/pull/",
        "http//pull",
        "http/./pull",
        "http/../pull",
        "http/../log",
        "/http/log",
        "http/log/",
        "http//log",
        "http\\pull",
        "http\\log",
    ];
    for topic in rejected {
        assert!(
            !adapter.allows_topic(topic),
            "mutated topic must be rejected: {topic:?}"
        );
    }
}

proptest! {
    /// Every proper prefix of `"ws"`, `"http/pull"`, or `"http/log"` is
    /// rejected by `BridgeBatchAdmission::allows_topic`.
    #[test]
    fn proper_prefixes_of_allowed_topics_are_rejected(
        base in prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")],
        cut_ratio in 0usize..100usize,
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory("prefix-check", revocations);

        let cut = (base.len() * cut_ratio) / 100;
        if cut < base.len() {
            prop_assert!(!adapter.allows_topic(&base[..cut]));
        }
        prop_assert!(adapter.allows_topic(base));
    }

    /// Arbitrary UTF-8 `binding_id` values round-trip verbatim through
    /// `BridgeBatchAdmission::memory` without altering the topic allow-list.
    #[test]
    fn unicode_binding_id_round_trips_and_keeps_allow_list(
        binding_id in ".{0,64}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory(binding_id.clone(), revocations);

        prop_assert_eq!(adapter.binding_id(), binding_id.as_str());
        prop_assert!(adapter.allows_topic("ws"));
        prop_assert!(adapter.allows_topic("http/pull"));
        prop_assert!(adapter.allows_topic("http/log"));
        if !matches!(binding_id.as_str(), "ws" | "http/pull" | "http/log") {
            prop_assert!(!adapter.allows_topic(&binding_id));
        }
    }
}
