//! Out-of-order 4-event causal chain relay oracle for
//! `SyncAdmission::admit_shared` (P-SY-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::{EventStore, Ingest};
use id::store_traits::SharedEventStore;
use id::sync_admission::{SYNC_DOMAIN, SyncAdmission, SyncAdmissionOutcome};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

struct AlwaysOk;
impl Reauthorizer for AlwaysOk {
    fn policy_epoch(&self) -> u64 {
        1
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_event(seed: u8, seq: SeqNum, backlink: Option<Hash>) -> Event {
    let ck = ChainSigningKey::from_bytes(&[seed; 32]);
    let ext = ChainExt {
        kind: "message".to_owned(),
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
    sign(&ck, seq, backlink, None, ext).unwrap()
}

fn carrier(event: &Event) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: SYNC_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "peer-a".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
        payload_length: event.bytes.len() as u64,
    };
    Envelope::sign(body, event.bytes.clone(), &k).unwrap()
}

#[test]
fn out_of_order_four_event_chain_releases_when_root_arrives() {
    let mut dir = StaticSignerDirectory::new();
    dir.register("peer-a", key(11).verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let adm = SyncAdmission::new(
        AdmissionPipeline::new(
            gate,
            Arc::new(AlwaysOk),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        ),
        Arc::new(Mutex::new(RevocationRegistry::new())),
    );
    let storage = MemStorage::default();
    let shared = SharedEventStore::new(
        EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap(),
    );
    let ctx = AdmissionContext::new("peer-a", TENANT_A, "admission:write").unwrap();

    let e0 = signed_event(77, 0, None);
    let e1 = signed_event(77, 1, Some(e0.id));
    let e2 = signed_event(77, 2, Some(e1.id));
    let e3 = signed_event(77, 3, Some(e2.id));

    // Relay in order: e2, e1, e0, e3.
    for (op_name, ev, expect_waiting) in [
        ("op-2", &e2, true),
        ("op-1", &e1, true),
        ("op-0", &e0, false),
        ("op-3", &e3, false),
    ] {
        let out = adm
            .admit_shared(
                &shared,
                OperationId::new(op_name).unwrap(),
                &carrier(ev),
                &ctx,
                100,
            )
            .unwrap();
        let SyncAdmissionOutcome::Committed { ingest, .. } = out else {
            panic!("expected Committed");
        };
        if expect_waiting {
            assert!(
                matches!(ingest, Ingest::Waiting { .. }),
                "{op_name}: {ingest:?}"
            );
        } else {
            assert!(
                matches!(ingest, Ingest::Accepted { .. }),
                "{op_name}: {ingest:?}"
            );
        }
    }

    for ev in [&e0, &e1, &e2, &e3] {
        assert!(shared.read(|s| Ok(s.event_applied(&ev.id)?)).unwrap());
    }
}
