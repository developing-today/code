//! Property-based tests for `id_sync::admission` carrier gate invariants,
//! lock-free `Debug` formatting, durable vs. in-memory adapter parity, and
//! `BridgeBatchAdmission` binding/topic allowlist checks.
//!
//! Producer telemetry:
//! - Model: Gemini (runtime exposes generic `Gemini` only)
//! - Timestamp (UTC): 2026-12-31T06:49:26Z
//! - Timestamp (America/Chicago): 2026-12-31T00:49:26-06:00
//! - Selection seed: `63e967d3b5e90ff5` (Rank #14 `pkgs/id/crates/id-sync/src/admission.rs`)

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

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

fn make_durable_sync_admission(
    dir: &std::path::Path,
    revocations: Arc<Mutex<RevocationRegistry>>,
) -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    SyncAdmission::durable(dir, gate, Arc::new(AllowAllReauthorizer), revocations)
}

fn make_envelope(domain: String, context: String, payload: Vec<u8>, key: [u8; 32]) -> Envelope {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
    let payload_length = u64::try_from(payload.len()).unwrap();
    Envelope {
        body: Body {
            domain,
            context,
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "peer-sender".to_owned(),
            key,
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length,
        },
        payload,
        signature: [0_u8; 64],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `SYNC_DOMAIN` and `BRIDGE_ADMISSION_DOMAIN` stay pinned, and both
    /// `BridgeBatchAdmission::memory` and `BridgeBatchAdmission::durable`
    /// preserve arbitrary `binding_id` values while admitting strictly the
    /// three canonical Bridge receive topics (`ws`, `http/pull`, `http/log`).
    #[test]
    fn domain_constants_and_bridge_topic_allowlist_invariants(
        binding_id in "[a-zA-Z0-9._:-]{1,32}",
        topic in "[a-zA-Z0-9/_-]{0,32}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        prop_assert_eq!(mem.binding_id(), binding_id.as_str());
        prop_assert!(mem.allows_topic("ws"));
        prop_assert!(mem.allows_topic("http/pull"));
        prop_assert!(mem.allows_topic("http/log"));

        let expected = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(mem.allows_topic(&topic), expected);

        let dir = tempfile::tempdir().unwrap();
        let durable = BridgeBatchAdmission::durable(dir.path(), binding_id.clone(), revocations);
        prop_assert_eq!(durable.binding_id(), binding_id.as_str());
        prop_assert_eq!(durable.allows_topic(&topic), expected);
    }

    /// Manual `Debug` implementations on `SyncAdmission` and
    /// `BridgeBatchAdmission` never lock the shared `RevocationRegistry` mutex:
    /// formatting succeeds even while the same thread holds the mutex guard.
    #[test]
    fn debug_impls_format_without_locking_revocation_mutex(
        binding_id in "tenant-[a-z0-9_-]{1,16}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        let sync = make_memory_sync_admission(Arc::clone(&revocations));

        // Hold the lock on this thread; attempting to lock inside Debug would deadlock.
        let _held_guard = revocations.lock().unwrap();
        let bridge_dbg = format!("{bridge:?}");
        let sync_dbg = format!("{sync:?}");
        drop(_held_guard);

        prop_assert!(bridge_dbg.contains("BridgeBatchAdmission"));
        prop_assert!(bridge_dbg.contains(&binding_id));
        prop_assert!(sync_dbg.contains("SyncAdmission"));
    }

    /// Any envelope whose domain differs from `SYNC_DOMAIN` is refused at the
    /// carrier gate (`stage == "gate"`, `class == "malformed"`) by both
    /// in-memory and durable `SyncAdmission` adapters without creating a
    /// durable ledger file.
    #[test]
    fn sync_admission_refuses_foreign_domain_without_ledger_write(
        domain in "[a-z0-9/_-]{1,24}".prop_filter("must not equal SYNC_DOMAIN", |d| d != SYNC_DOMAIN),
        tenant in "tenant-[a-z0-9]{1,12}",
        payload in prop::collection::vec(any::<u8>(), 0..64),
        key in any::<[u8; 32]>(),
        now_ms in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
    ) {
        let store_dir = tempfile::tempdir().unwrap();
        let ledger_dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(store_dir.path(), WaitingLimits::default(), 0).unwrap();

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = make_memory_sync_admission(Arc::clone(&revocations));
        let durable = make_durable_sync_admission(ledger_dir.path(), revocations);
        let _pipeline_ref = durable.pipeline();

        let envelope = make_envelope(domain, tenant.clone(), payload, key);
        let ctx = AdmissionContext::new("peer-sender", &tenant, "admission:write").unwrap();
        let op_a = OperationId::new("sync:foreign-mem").unwrap();
        let op_b = OperationId::new("sync:foreign-durable").unwrap();

        let err_mem = mem.admit(&mut store, op_a, &envelope, &ctx, now_ms).unwrap_err();
        let err_dur = durable.admit(&mut store, op_b, &envelope, &ctx, now_ms).unwrap_err();

        prop_assert_eq!(err_mem.stage(), "gate");
        prop_assert_eq!(err_mem.class(), "malformed");
        prop_assert_eq!(err_dur.stage(), "gate");
        prop_assert_eq!(err_dur.class(), "malformed");
        prop_assert!(!ledger_dir.path().join("admission-ledger").exists());
    }

    /// Even with `domain == SYNC_DOMAIN`, arbitrary undecodable chain payloads
    /// are rejected at the carrier gate (`stage == "gate"`, `class == "malformed"`)
    /// across boundary timestamps, leaving durable ledger state untouched.
    #[test]
    fn sync_admission_refuses_malformed_chain_payload_before_ledger(
        tenant in "tenant-[a-z0-9]{1,12}",
        payload in prop::collection::vec(any::<u8>(), 0..96),
        key in any::<[u8; 32]>(),
        now_ms in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
    ) {
        let store_dir = tempfile::tempdir().unwrap();
        let ledger_dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(store_dir.path(), WaitingLimits::default(), 0).unwrap();

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let durable = make_durable_sync_admission(ledger_dir.path(), revocations);

        let envelope = make_envelope(SYNC_DOMAIN.to_owned(), tenant.clone(), payload, key);
        let ctx = AdmissionContext::new("peer-sender", &tenant, "admission:write").unwrap();
        let op_id = OperationId::new("sync:malformed-payload").unwrap();

        let err = durable.admit(&mut store, op_id, &envelope, &ctx, now_ms).unwrap_err();
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
        prop_assert!(!ledger_dir.path().join("admission-ledger").exists());
    }
}
