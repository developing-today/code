#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::admission`
//! (run `071117`, `SyncAdmission` and `BridgeBatchAdmission` constructors & durability laziness).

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

struct AllowReauthorizer {
    epoch: u64,
}

impl Reauthorizer for AllowReauthorizer {
    fn policy_epoch(&self) -> u64 {
        self.epoch
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn make_gate(domain: &str) -> AdmissionGate {
    AdmissionGate::new(
        GatePolicy::admitting([domain.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    )
}

fn make_memory_pipeline(domain: &str, epoch: u64) -> AdmissionPipeline {
    AdmissionPipeline::new(
        make_gate(domain),
        Arc::new(AllowReauthorizer { epoch }),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    )
}

proptest! {
    #[test]
    fn bridge_durable_is_lazy_on_disk_and_enforces_topic_policy(
        dir_tag in "[a-z0-9]{8,20}",
        binding_id in "[a-z0-9._:/-]{1,32}",
        topic in "[a-zA-Z0-9/_ -]{0,24}",
    ) {
        let path = std::env::temp_dir().join(format!("id-sync-xmod-071117-bridge-{dir_tag}"));
        prop_assume!(!path.exists());

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adm = BridgeBatchAdmission::durable(&path, binding_id.clone(), revocations);
        prop_assert!(!path.exists());
        prop_assert_eq!(adm.binding_id(), binding_id.as_str());
        let expected = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(adm.allows_topic(&topic), expected);
    }

    #[test]
    fn sync_admission_new_formats_debug_and_exposes_pipeline(epoch in any::<u64>()) {
        let pipeline = make_memory_pipeline(SYNC_DOMAIN, epoch);
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adm = SyncAdmission::new(pipeline, revocations);

        let dbg_text = format!("{adm:?}");
        prop_assert!(dbg_text.contains("SyncAdmission"));
        let _pipeline_ref = adm.pipeline();
    }

    #[test]
    fn sync_admission_durable_is_lazy_on_disk_and_formats_debug(
        dir_tag in "[a-z0-9]{8,20}",
        epoch in any::<u64>(),
    ) {
        let path = std::env::temp_dir().join(format!("id-sync-xmod-071117-sync-{dir_tag}"));
        prop_assume!(!path.exists());

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let adm = SyncAdmission::durable(
            &path,
            make_gate(SYNC_DOMAIN),
            Arc::new(AllowReauthorizer { epoch }),
            revocations,
        );
        prop_assert!(!path.exists());
        let dbg_text = format!("{adm:?}");
        prop_assert!(dbg_text.contains("SyncAdmission"));
    }

    #[test]
    fn bridge_new_matches_memory_constructor_policy(
        binding_id in "[a-z0-9._-]{1,24}",
        topic in "[a-zA-Z0-9/_ -]{0,24}",
        epoch in any::<u64>(),
    ) {
        let rev_a = Arc::new(Mutex::new(RevocationRegistry::new()));
        let rev_b = Arc::new(Mutex::new(RevocationRegistry::new()));
        let via_new = BridgeBatchAdmission::new(
            make_memory_pipeline(BRIDGE_ADMISSION_DOMAIN, epoch),
            binding_id.clone(),
            rev_a,
        );
        let via_mem = BridgeBatchAdmission::memory(binding_id.clone(), rev_b);

        prop_assert_eq!(via_new.binding_id(), via_mem.binding_id());
        prop_assert_eq!(via_new.allows_topic(&topic), via_mem.allows_topic(&topic));
    }

    #[test]
    fn admission_domains_share_id_prefix_and_contain_no_whitespace(
        extra in "[a-z0-9_-]{1,12}",
    ) {
        prop_assert!(SYNC_DOMAIN.starts_with("id/"));
        prop_assert!(BRIDGE_ADMISSION_DOMAIN.starts_with("id/"));
        prop_assert!(!SYNC_DOMAIN.chars().any(char::is_whitespace));
        prop_assert!(!BRIDGE_ADMISSION_DOMAIN.chars().any(char::is_whitespace));

        let extended_sync = format!("{SYNC_DOMAIN}-{extra}");
        let extended_bridge = format!("{BRIDGE_ADMISSION_DOMAIN}-{extra}");
        prop_assert_ne!(extended_sync.as_str(), SYNC_DOMAIN);
        prop_assert_ne!(extended_bridge.as_str(), BRIDGE_ADMISSION_DOMAIN);
    }
}
