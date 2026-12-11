#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger,
    Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::EventStore;
use id::sync_admission::{SYNC_DOMAIN, SyncAdmission, SyncAdmissionOutcome};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn chain_key(seed: u8) -> ChainSigningKey {
    ChainSigningKey::from_bytes(&[seed; 32])
}

fn signed_event(seed: u8, seq: SeqNum, backlink: Option<Hash>) -> Event {
    let key = chain_key(seed);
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
    sign(&key, seq, backlink, None, ext).unwrap()
}

fn carrier_domain(
    domain: &str,
    signer_id: &str,
    seed: u8,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let k = signing_key(seed);
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &k).unwrap()
}

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_sync() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        3
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

#[test]
fn durable_sync_admission_replays_and_refuses_rebind_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let ev1 = signed_event(22, 0, None);
    let ev2 = signed_event(22, 1, Some(ev1.id));
    let env1 = carrier_domain(SYNC_DOMAIN, "alice", 11, TENANT_A, ev1.bytes.clone());
    let env2 = carrier_domain(SYNC_DOMAIN, "alice", 11, TENANT_A, ev2.bytes.clone());

    let id1 = {
        let admission = SyncAdmission::durable(
            dir.path(),
            gate_sync(),
            Arc::new(AllowReauth),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let out = admission
            .admit(
                &mut store,
                op("op-sync-dur"),
                &env1,
                &ctx("alice", TENANT_A),
                0,
            )
            .unwrap();
        match out {
            SyncAdmissionOutcome::Committed { receipt, .. } => *receipt.envelope_id(),
            SyncAdmissionOutcome::AlreadyCommitted { .. } => panic!("expected commit"),
        }
    };

    let restarted = SyncAdmission::durable(
        dir.path(),
        gate_sync(),
        Arc::new(AllowReauth),
        Arc::new(Mutex::new(RevocationRegistry::new())),
    );
    let replay = restarted
        .admit(
            &mut store,
            op("op-sync-dur"),
            &env1,
            &ctx("alice", TENANT_A),
            0,
        )
        .unwrap();
    match replay {
        SyncAdmissionOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt.envelope_id(), &id1)
        }
        SyncAdmissionOutcome::Committed { .. } => panic!("expected AlreadyCommitted"),
    }

    let err = restarted
        .admit(
            &mut store,
            op("op-sync-dur"),
            &env2,
            &ctx("alice", TENANT_A),
            0,
        )
        .unwrap_err();
    assert_eq!(err.stage(), "replay");
}
