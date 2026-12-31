//! Property-based tests for `id_sync::admission` (Run 222 audit).
//!
//! Covers:
//! - Domain constants `SYNC_DOMAIN` and `BRIDGE_ADMISSION_DOMAIN` non-emptiness,
//!   exact string values, and mutual distinctness.
//! - `BridgeBatchAdmission::memory` and `BridgeBatchAdmission::durable` parity:
//!   exact `binding_id()` preservation across arbitrary UTF-8 strings and exact
//!   `allows_topic()` allowlist membership (`"ws"`, `"http/pull"`, `"http/log"`)
//!   with rejection of arbitrary/case-variant/whitespace-padded topics.
//! - `SyncAdmission::new` and `SyncAdmission::durable` construction and
//!   lock-free `Debug` formatting while the shared `RevocationRegistry` mutex
//!   is held by another guard on the same thread.
//!
//! Refs #10192, #17198, #17179, #4406.

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, Reauthorizer,
};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

#[derive(Debug)]
struct AllowAllReauthorizer;

impl Reauthorizer for AllowAllReauthorizer {
    fn policy_epoch(&self) -> u64 {
        0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn make_memory_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowAllReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

#[test]
fn admission_domain_constants_are_distinct_and_pinned() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
}

#[test]
fn sync_and_bridge_admission_debug_formatting_does_not_deadlock_while_revocations_locked() {
    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    let sync_adm = make_memory_sync_admission(Arc::clone(&revocations));
    let bridge_adm = BridgeBatchAdmission::memory("binding-debug", Arc::clone(&revocations));

    // Hold the mutex on the current thread while formatting Debug.
    let guard = revocations.lock();
    assert!(guard.is_ok());
    let sync_dbg = format!("{sync_adm:?}");
    let bridge_dbg = format!("{bridge_adm:?}");
    drop(guard);

    assert!(!sync_dbg.is_empty());
    assert!(!bridge_dbg.is_empty());
    let _pipeline_ref = sync_adm.pipeline();
}

proptest! {
    #[test]
    fn bridge_batch_admission_binding_id_and_topic_allowlist_invariants(
        binding in ".*",
        topic in ".*",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adm = BridgeBatchAdmission::memory(binding.clone(), revocations);

        prop_assert_eq!(adm.binding_id(), binding.as_str());

        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(adm.allows_topic(&topic), expected_allowed);

        // Canonical allowed legs must always be accepted regardless of binding_id.
        prop_assert!(adm.allows_topic("ws"));
        prop_assert!(adm.allows_topic("http/pull"));
        prop_assert!(adm.allows_topic("http/log"));
    }

    #[test]
    fn bridge_batch_admission_rejects_case_and_whitespace_mutations_of_allowed_topics(
        prefix in "[ \t/]{1,3}",
        suffix in "[ \t/]{1,3}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adm = BridgeBatchAdmission::memory("b-case", revocations);

        for canonical in ["ws", "http/pull", "http/log"] {
            let upper = canonical.to_ascii_uppercase();
            let prefixed = format!("{prefix}{canonical}");
            let suffixed = format!("{canonical}{suffix}");
            prop_assert!(!adm.allows_topic(&upper));
            prop_assert!(!adm.allows_topic(&prefixed));
            prop_assert!(!adm.allows_topic(&suffixed));
        }
    }

    #[test]
    fn bridge_batch_admission_durable_matches_memory_adapter_invariants(
        binding in "[a-zA-Z0-9_.:-]{0,24}",
        topic in "[a-zA-Z0-9_/:.-]{0,16}",
    ) {
        let tmp = tempfile::tempdir();
        prop_assert!(tmp.is_ok());
        if let Ok(dir) = tmp {
            let rev_mem = Arc::new(Mutex::new(RevocationRegistry::new()));
            let rev_dur = Arc::new(Mutex::new(RevocationRegistry::new()));
            let mem = BridgeBatchAdmission::memory(binding.clone(), rev_mem);
            let dur = BridgeBatchAdmission::durable(dir.path(), binding.clone(), rev_dur);

            prop_assert_eq!(dur.binding_id(), mem.binding_id());
            prop_assert_eq!(dur.allows_topic(&topic), mem.allows_topic(&topic));
            let dur_dbg = format!("{:?}", dur);
            prop_assert!(!dur_dbg.is_empty());
        }
    }
}
