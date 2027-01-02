//! Property-based tests for `id_sync::admission` shared `RevocationRegistry`
//! `Arc` lifecycle across `SyncAdmission` and `BridgeBatchAdmission` and
//! arbitrary UTF-8 `binding_id` preservation (Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, Reauthorizer,
};
use id_sync::admission::{BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;
use tempfile::TempDir;

struct StaticEpochReauthorizer(u64);

impl Reauthorizer for StaticEpochReauthorizer {
    fn policy_epoch(&self) -> u64 {
        self.0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn sync_gate() -> AdmissionGate {
    AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    )
}

proptest! {
    #[test]
    fn shared_revocation_registry_refcount_tracks_adapter_lifetimes(
        binding in "[a-zA-Z0-9._:/-]{0,40}",
        epoch in any::<u64>(),
    ) {
        let dir = TempDir::new().unwrap();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        prop_assert_eq!(Arc::strong_count(&revocations), 1);

        {
            let sync_mem = SyncAdmission::new(
                AdmissionPipeline::new(
                    sync_gate(),
                    Arc::new(StaticEpochReauthorizer(epoch)),
                    Arc::new(MemoryOperationLedger::new()),
                    Arc::new(MemoryOutboxJournal::new()),
                ),
                Arc::clone(&revocations),
            );
            prop_assert_eq!(Arc::strong_count(&revocations), 2);

            let bridge_mem = BridgeBatchAdmission::memory(binding.clone(), Arc::clone(&revocations));
            prop_assert_eq!(Arc::strong_count(&revocations), 3);

            let bridge_dur = BridgeBatchAdmission::durable(
                dir.path(),
                binding.clone(),
                Arc::clone(&revocations),
            );
            prop_assert_eq!(Arc::strong_count(&revocations), 4);

            prop_assert_eq!(bridge_mem.binding_id(), binding.as_str());
            prop_assert_eq!(bridge_dur.binding_id(), binding.as_str());
            let _ = sync_mem.pipeline();
        }

        // Dropping all adapters returns the shared registry refcount to 1.
        prop_assert_eq!(Arc::strong_count(&revocations), 1);
    }

    #[test]
    fn bridge_preserves_arbitrary_utf8_binding_ids_and_fixed_topics(
        binding in ".*",
        topic in "[a-zA-Z0-9/_-]{0,20}",
    ) {
        let dir = TempDir::new().unwrap();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));

        let mem = BridgeBatchAdmission::memory(binding.clone(), Arc::clone(&revocations));
        let dur = BridgeBatchAdmission::durable(dir.path(), binding.clone(), revocations);

        prop_assert_eq!(mem.binding_id(), binding.as_str());
        prop_assert_eq!(dur.binding_id(), binding.as_str());

        let expected = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(mem.allows_topic(&topic), expected);
        prop_assert_eq!(dur.allows_topic(&topic), expected);
    }
}
