//! B02 revocation-window timing and multi-peer relay matrix for
//! `SyncAdmission` (P-SY-01, issue #10192).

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
use id::sync_admission::{SYNC_DOMAIN, SyncAdmission, SyncAdmissionOutcome};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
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

fn carrier(peer: &str, peer_seed: u8, event: &Event) -> Envelope {
    let k = key(peer_seed);
    let body = Body {
        domain: SYNC_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: peer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
        payload_length: event.bytes.len() as u64,
    };
    Envelope::sign(body, event.bytes.clone(), &k).unwrap()
}

fn ctx(peer: &str) -> AdmissionContext {
    AdmissionContext::new(peer, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

#[test]
fn b02_revocation_window_and_multi_peer_duplicate_relay_matrix() {
    let mut dir = StaticSignerDirectory::new();
    dir.register("peer-a", key(11).verifying_key().to_bytes());
    dir.register("peer-b", key(22).verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );

    let mut reg = RevocationRegistry::new();
    // Windowed revocation on peer-b: active on [1000, 2000).
    reg.apply_revocation(RevocationRecord {
        record_id: "rev-window".to_owned(),
        subject: RevocationSubject::Peer("peer-b".to_owned()),
        effective_from: 1000,
        effective_until: Some(2000),
        reason: RevocationReason::PeerCompromise,
        recorded_at: 900,
    })
    .unwrap();

    let adm = SyncAdmission::new(pipeline, Arc::new(Mutex::new(reg)));
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();

    let ev0 = signed_event(44, 0, None);
    let ev1 = signed_event(44, 1, Some(ev0.id));

    // Before window (t=500): peer-b is allowed.
    let env_b0 = carrier("peer-b", 22, &ev0);
    assert!(matches!(
        adm.admit(&mut store, op("op-b-before"), &env_b0, &ctx("peer-b"), 500)
            .unwrap(),
        SyncAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));

    // During window (t=1500): peer-b is refused at gate, while peer-a still succeeds.
    let env_b1 = carrier("peer-b", 22, &ev1);
    let err = adm
        .admit(&mut store, op("op-b-during"), &env_b1, &ctx("peer-b"), 1500)
        .unwrap_err();
    assert_eq!(err.stage(), "gate");

    let env_a1 = carrier("peer-a", 11, &ev1);
    assert!(matches!(
        adm.admit(&mut store, op("op-a-during"), &env_a1, &ctx("peer-a"), 1500)
            .unwrap(),
        SyncAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));

    // After window (t=2500): peer-b is allowed again and relays ev1 as Duplicate.
    assert!(matches!(
        adm.admit(&mut store, op("op-b-after"), &env_b1, &ctx("peer-b"), 2500)
            .unwrap(),
        SyncAdmissionOutcome::Committed {
            ingest: Ingest::Duplicate { .. },
            ..
        }
    ));
}
