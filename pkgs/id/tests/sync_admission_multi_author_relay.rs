//! Multi-author relay and mid-stream author revocation oracles for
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

#[test]
fn mid_stream_author_revocation_blocks_only_the_revoked_author() {
    let mut dir = StaticSignerDirectory::new();
    dir.register("relay-peer", key(11).verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let rev = Arc::new(Mutex::new(RevocationRegistry::new()));
    let adm = SyncAdmission::new(
        AdmissionPipeline::new(
            gate,
            Arc::new(AlwaysOk),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        ),
        rev.clone(),
    );
    let storage = MemStorage::default();
    let shared = SharedEventStore::new(
        EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap(),
    );
    let ctx = AdmissionContext::new("relay-peer", TENANT_A, "admission:write").unwrap();

    let a0 = signed_event(41, 0, None);
    let a1 = signed_event(41, 1, Some(a0.id));
    let b0 = signed_event(52, 0, None);

    // Relay a0 succeeds.
    assert!(matches!(
        adm.admit_shared(
            &shared,
            OperationId::new("op-a0").unwrap(),
            &carrier("relay-peer", 11, &a0),
            &ctx,
            100,
        )
        .unwrap(),
        SyncAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));

    // Revoke author 41 mid-stream.
    rev.lock()
        .unwrap()
        .apply_revocation(RevocationRecord {
            record_id: "rev-41".to_owned(),
            subject: RevocationSubject::Key(*a0.header.verifying_key.as_bytes()),
            effective_from: 200,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 200,
        })
        .unwrap();

    // Author 41's next event is refused at gate, while author 52's event still commits.
    let err = adm
        .admit_shared(
            &shared,
            OperationId::new("op-a1").unwrap(),
            &carrier("relay-peer", 11, &a1),
            &ctx,
            250,
        )
        .unwrap_err();
    assert_eq!(err.stage(), "gate");
    assert!(
        shared
            .read(|s| Ok(s.event_by_id(&a1.id)?))
            .unwrap()
            .is_none()
    );

    assert!(matches!(
        adm.admit_shared(
            &shared,
            OperationId::new("op-b0").unwrap(),
            &carrier("relay-peer", 11, &b0),
            &ctx,
            250,
        )
        .unwrap(),
        SyncAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));
}
