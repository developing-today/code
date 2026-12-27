//! Property-based tests for `id_sync::admission` (`SyncAdmission` and
//! `BridgeBatchAdmission` `Debug` formatting).
//!
//! REMOVED-PREMISE (fix-forward r9): the bridge gate/idempotency properties
//! that stood here constructed `VerifiedBridgeBatchReceipt` directly. That
//! constructor is `pub(crate)` on current main by design — the receipt is
//! documented "Unforgeable (outside this crate)" — so the properties are no
//! longer testable from an integration test; production's in-crate tests
//! cover them (`bridge.rs`, `admission.rs` unit tests).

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

struct TestAllowReauthorizer;

impl Reauthorizer for TestAllowReauthorizer {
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

fn binding_strategy() -> impl Strategy<Value = String> {
    "tenant-[a-z0-9]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn admission_adapters_format_debug_without_locking_revocations(
        binding_id in binding_strategy(),
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        let bridge_dbg = format!("{bridge:?}");
        prop_assert!(bridge_dbg.contains("BridgeBatchAdmission"));
        prop_assert!(bridge_dbg.contains(&binding_id));

        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(TestAllowReauthorizer),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let sync = SyncAdmission::new(pipeline, revocations);
        let sync_dbg = format!("{sync:?}");
        prop_assert!(sync_dbg.contains("SyncAdmission"));
    }

}
