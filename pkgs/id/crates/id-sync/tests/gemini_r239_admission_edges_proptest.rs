//! Complementary boundary property-based tests for `id_sync::admission`
//! (Run 239, `2027-01-01T16:42:00Z`; Refs #10192).
//!
//! Covers `BridgeBatchAdmission` topic case-sensitivity, whitespace/control
//! rejection, slash-prefixed/suffixed lookalike topics, and cloning/Debug
//! stability across arbitrary binding IDs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

#[test]
fn admission_domain_strings_are_non_empty_and_distinct() {
    assert!(!SYNC_DOMAIN.is_empty());
    assert!(!BRIDGE_ADMISSION_DOMAIN.is_empty());
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
}

#[test]
fn bridge_batch_admission_rejects_case_and_whitespace_lookalikes() {
    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    let adapter = BridgeBatchAdmission::memory("binding-edge", revocations);

    for rejected in [
        "WS",
        "Ws",
        " ws",
        "ws ",
        "ws/",
        "/ws",
        "HTTP/PULL",
        "http/pull ",
        "http/pull/",
        "http/log\n",
        "http/push",
        "http/admin",
        "",
    ] {
        assert!(
            !adapter.allows_topic(rejected),
            "lookalike topic must be rejected: {rejected:?}"
        );
    }

    for allowed in ["ws", "http/pull", "http/log"] {
        assert!(
            adapter.allows_topic(allowed),
            "expected allowed topic: {allowed:?}"
        );
    }
}

proptest! {
    /// Any prefix or suffix added to an allowed topic must be rejected by
    /// `BridgeBatchAdmission::allows_topic`.
    #[test]
    fn allowed_topic_with_extra_affix_rejected(
        base in prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")],
        prefix in ".{0,8}",
        suffix in ".{0,8}",
    ) {
        prop_assume!(!prefix.is_empty() || !suffix.is_empty());
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory("binding-affix", revocations);
        let mutated = format!("{prefix}{base}{suffix}");
        prop_assert!(!adapter.allows_topic(&mutated));
    }

    /// `BridgeBatchAdmission::binding_id` preserves arbitrary UTF-8 strings
    /// including empty, unicode, and punctuation payloads without panicking.
    #[test]
    fn binding_id_round_trips_unicode_and_debug_never_panics(
        binding_id in "[\\s\\S]{0,64}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adapter = BridgeBatchAdmission::memory(binding_id.clone(), revocations);
        prop_assert_eq!(adapter.binding_id(), binding_id.as_str());
        let debug_out = format!("{adapter:?}");
        prop_assert!(debug_out.contains("BridgeBatchAdmission"));
    }
}
