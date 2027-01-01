//! Property-based tests auditing `id_sync::admission` (`SYNC_DOMAIN`,
//! `BRIDGE_ADMISSION_DOMAIN`, and `BridgeBatchAdmission::memory` binding ID
//! fidelity, exact topic allow-list enforcement, and `Debug` formatting).
//!
//! Producer telemetry:
//! - Model: `Gemini` (runtime exposes generic name `Gemini`)
//! - Timestamp (UTC): `2027-01-01T11:47:07Z`
//! - Timestamp (America/Chicago): `2027-01-01T05:47:07-06:00`
//! - Seed: `71687c70b93b7350` (Rank `#1`, `pkgs/id/crates/id-sync/src/admission.rs`)
//! - Refs: `#10192`, `#17198`, `#17179`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

const ALLOWED_BRIDGE_TOPICS: [&str; 3] = ["ws", "http/pull", "http/log"];

fn make_memory_bridge(binding_id: String) -> BridgeBatchAdmission {
    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    BridgeBatchAdmission::memory(binding_id, revocations)
}

fn topic_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just(String::from(" ")),
        Just(String::from("ws")),
        Just(String::from("WS")),
        Just(String::from(" ws ")),
        Just(String::from("http/pull")),
        Just(String::from("http/log")),
        Just(String::from("http/push")),
        Just(String::from("http/pull/extra")),
        Just(String::from("HTTP/PULL")),
        Just(String::from("HTTP/LOG")),
        Just(String::from("grpc")),
        "\\PC{0,64}",
    ]
}

fn binding_id_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just(String::from("default")),
        Just(String::from("tenant-a/bridge-0")),
        Just(String::from("binding:with:colons")),
        "\\PC{0,64}",
    ]
}

proptest! {
    #[test]
    fn bridge_batch_admission_preserves_binding_id_and_debug_output(
        binding_id in binding_id_strategy(),
    ) {
        let admission = make_memory_bridge(binding_id.clone());
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());

        let dbg = format!("{admission:?}");
        prop_assert!(dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dbg.contains(".."));
    }

    #[test]
    fn bridge_batch_admission_topic_allowlist_is_exact(
        binding_id in binding_id_strategy(),
        topic in topic_strategy(),
    ) {
        let admission = make_memory_bridge(binding_id);
        let expected = ALLOWED_BRIDGE_TOPICS.contains(&topic.as_str());
        prop_assert_eq!(admission.allows_topic(&topic), expected);
    }

    #[test]
    fn bridge_batch_admission_rejects_decorated_allowed_topics(
        binding_id in binding_id_strategy(),
        prefix in ".{1,8}",
        suffix in ".{1,8}",
        idx in 0usize..3usize,
    ) {
        let admission = make_memory_bridge(binding_id);
        let base = ALLOWED_BRIDGE_TOPICS[idx];
        let prefixed = format!("{prefix}{base}");
        let suffixed = format!("{base}{suffix}");
        let upper = base.to_ascii_uppercase();

        prop_assert!(admission.allows_topic(base));
        prop_assert!(!admission.allows_topic(&prefixed));
        prop_assert!(!admission.allows_topic(&suffixed));
        prop_assert!(!admission.allows_topic(&upper));
    }

    #[test]
    fn bridge_batch_admission_topic_policy_is_independent_of_binding_id(
        binding_a in binding_id_strategy(),
        binding_b in binding_id_strategy(),
        topic in topic_strategy(),
    ) {
        let a = make_memory_bridge(binding_a);
        let b = make_memory_bridge(binding_b);
        prop_assert_eq!(a.allows_topic(&topic), b.allows_topic(&topic));
    }
}

#[test]
fn admission_domain_constants_are_distinct_and_namespaced() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    assert!(SYNC_DOMAIN.starts_with("id/"));
    assert!(BRIDGE_ADMISSION_DOMAIN.starts_with("id/"));
}

#[test]
fn bridge_batch_admission_accepts_exactly_the_three_documented_topics() {
    let admission = make_memory_bridge(String::from("binding-exact"));
    for topic in ALLOWED_BRIDGE_TOPICS {
        assert!(admission.allows_topic(topic));
    }
    for rejected in ["", "wss", "http", "http/push", "http/pull/", "/ws", "ws\n"] {
        assert!(!admission.allows_topic(rejected));
    }
}
