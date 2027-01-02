//! Property-based carrier-gate audit suite for `id_sync::admission::SyncAdmission`.
//!
//! Run: `012326` (`2027-01-02T01:23:26Z` / `2027-01-01T19:23:26-06:00`, Refs #10192, #17198).
//! Statically audited only (`compiled_by_producer: false`).

#![forbid(unsafe_code)]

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
use id_store::chain::{ChainExt, sign};
use id_sync::admission::{SYNC_DOMAIN, SyncAdmission};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

struct AllowReauthorizer;

impl Reauthorizer for AllowReauthorizer {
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

fn build_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([String::from(SYNC_DOMAIN)]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn build_envelope(domain: &str, key: [u8; 32], payload: Vec<u8>) -> Option<Envelope> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).ok()?;
    let payload_length = u64::try_from(payload.len()).ok()?;
    let body = Body {
        domain: String::from(domain),
        context: String::from("tenant-audit"),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: String::from("peer-audit"),
        key,
        suite: String::from(SUITE_ED25519),
        payload_id,
        payload_length,
    };
    Some(Envelope {
        body,
        payload,
        signature: [0_u8; 64],
    })
}

fn build_signed_event_bytes(seed: [u8; 32]) -> Option<(Vec<u8>, [u8; 32])> {
    let key = SigningKey::from_bytes(&seed);
    let ext = ChainExt {
        kind: String::from("message"),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    let event = sign(&key, 0, None, None, ext).ok()?;
    let author = *event.header.verifying_key.as_bytes();
    Some((event.bytes, author))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]

    /// `SyncAdmission::admit` refuses any envelope whose domain differs from
    /// `SYNC_DOMAIN` at the carrier gate with stage `"gate"` and class `"malformed"`.
    #[test]
    fn sync_admission_rejects_foreign_domains_at_carrier_gate(
        domain in "[a-z][a-z0-9/_-]{0,31}",
        seed in any::<[u8; 32]>(),
        now_ms in any::<u64>(),
    ) {
        prop_assume!(domain != SYNC_DOMAIN);
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation failed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open failed");
            return Ok(());
        };
        let Some((bytes, author)) = build_signed_event_bytes(seed) else {
            prop_assert!(false, "chain event signing failed");
            return Ok(());
        };
        let Some(envelope) = build_envelope(&domain, author, bytes) else {
            prop_assert!(false, "envelope construction failed");
            return Ok(());
        };
        let Ok(context) = AdmissionContext::new("peer-audit", "tenant-audit", "admission:write") else {
            prop_assert!(false, "AdmissionContext construction failed");
            return Ok(());
        };
        let Ok(op_id) = OperationId::new(String::from("op-foreign-domain")) else {
            prop_assert!(false, "OperationId construction failed");
            return Ok(());
        };
        let admission = build_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        let Err(err) = admission.admit(&mut store, op_id, &envelope, &context, now_ms) else {
            prop_assert!(false, "expected foreign domain to be rejected");
            return Ok(());
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
    }

    /// `SyncAdmission::admit` refuses arbitrary short garbage payloads under
    /// `SYNC_DOMAIN` at the carrier gate as `"gate"` / `"malformed"`.
    #[test]
    fn sync_admission_rejects_non_chain_payload_bytes_at_carrier_gate(
        garbage in prop::collection::vec(any::<u8>(), 0..=32),
        key in any::<[u8; 32]>(),
        now_ms in any::<u64>(),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation failed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open failed");
            return Ok(());
        };
        let Some(envelope) = build_envelope(SYNC_DOMAIN, key, garbage) else {
            prop_assert!(false, "envelope construction failed");
            return Ok(());
        };
        let Ok(context) = AdmissionContext::new("peer-audit", "tenant-audit", "admission:write") else {
            prop_assert!(false, "AdmissionContext construction failed");
            return Ok(());
        };
        let Ok(op_id) = OperationId::new(String::from("op-malformed-payload")) else {
            prop_assert!(false, "OperationId construction failed");
            return Ok(());
        };
        let admission = build_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        let Err(err) = admission.admit(&mut store, op_id, &envelope, &context, now_ms) else {
            prop_assert!(false, "expected malformed chain payload to be rejected");
            return Ok(());
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
    }

    /// Relaying an event authored by a revoked key is always refused at the
    /// carrier gate with stage `"gate"` and class `"policy"`, even when the
    /// presenting peer's envelope key is distinct and unrevoked.
    #[test]
    fn sync_admission_rejects_revoked_author_even_via_unrevoked_relayer(
        author_seed in any::<[u8; 32]>(),
        relayer_key in any::<[u8; 32]>(),
        effective_from in 0_u64..=10_000_u64,
        delta in 0_u64..=10_000_u64,
    ) {
        let Some((bytes, author)) = build_signed_event_bytes(author_seed) else {
            prop_assert!(false, "chain event signing failed");
            return Ok(());
        };
        prop_assume!(relayer_key != author);

        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation failed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open failed");
            return Ok(());
        };
        let Some(envelope) = build_envelope(SYNC_DOMAIN, relayer_key, bytes) else {
            prop_assert!(false, "envelope construction failed");
            return Ok(());
        };
        let Ok(context) = AdmissionContext::new("peer-relayer", "tenant-audit", "admission:write") else {
            prop_assert!(false, "AdmissionContext construction failed");
            return Ok(());
        };
        let Ok(op_id) = OperationId::new(String::from("op-revoked-author")) else {
            prop_assert!(false, "OperationId construction failed");
            return Ok(());
        };

        let mut registry = RevocationRegistry::new();
        let applied = registry.apply_revocation(RevocationRecord {
            record_id: String::from("rev-author"),
            subject: RevocationSubject::Key(author),
            effective_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        });
        prop_assert!(applied.is_ok());

        let admission = build_sync_admission(Arc::new(Mutex::new(registry)));
        let now_ms = effective_from.saturating_add(delta);
        let Err(err) = admission.admit(&mut store, op_id, &envelope, &context, now_ms) else {
            prop_assert!(false, "expected revoked author to be rejected at carrier gate");
            return Ok(());
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");
    }
}

#[test]
fn sync_admission_debug_format_names_struct() {
    let admission = build_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
    let rendered = format!("{admission:?}");
    assert!(rendered.contains("SyncAdmission"));
    let _pipeline_ref = admission.pipeline();
}
