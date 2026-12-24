//! Carrier and gate refusal oracle suite for `SyncAdmission::admit_shared`
//! (P-SY-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::EventStore;
use id::store_traits::SharedEventStore;
use id::sync_admission::{SYNC_DOMAIN, SyncAdmission};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use p2panda_core::SigningKey as ChainSigningKey;

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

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

struct TracePrepare {
    id: HookId,
    hits: Arc<Mutex<usize>>,
}

impl PrepareHook for TracePrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/hits"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        *self.hits.lock().unwrap() += 1;
        PrepareDecision::Proceed
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_event(seed: u8) -> Event {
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
    sign(&ck, 0, None, None, ext).unwrap()
}

fn carrier(domain: &str, signer: &str, seed: u8, tenant: &str, payload: Vec<u8>) -> Envelope {
    let k = key(seed);
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &k).unwrap()
}

#[test]
fn carrier_and_gate_refusals_never_run_hooks_or_touch_shared_store() {
    let ev1 = signed_event(41);
    let ev2 = signed_event(42);

    let mut forged = carrier(SYNC_DOMAIN, "peer-a", 11, TENANT_A, ev1.bytes.clone());
    forged.signature[0] ^= 0xff;
    let mut tampered = carrier(SYNC_DOMAIN, "peer-a", 11, TENANT_A, ev1.bytes.clone());
    tampered.payload = ev2.bytes.clone();

    let cases: [(&str, Envelope, &str, &'static str); 6] = [
        ("forged sig", forged, "peer-a", "bad_signature"),
        ("tampered payload", tampered, "peer-a", "payload"),
        (
            "unknown peer",
            carrier(SYNC_DOMAIN, "mallory", 33, TENANT_A, ev1.bytes.clone()),
            "mallory",
            "signer_binding",
        ),
        (
            "wrong tenant",
            carrier(SYNC_DOMAIN, "peer-a", 11, TENANT_B, ev1.bytes.clone()),
            "peer-a",
            "unauthorized",
        ),
        (
            "wrong domain",
            carrier("id/other", "peer-a", 11, TENANT_A, ev1.bytes.clone()),
            "peer-a",
            "malformed",
        ),
        (
            "undecodable payload",
            carrier(SYNC_DOMAIN, "peer-a", 11, TENANT_A, vec![0xaa; 10]),
            "peer-a",
            "malformed",
        ),
    ];

    for (name, env, peer, expected_class) in cases {
        let mut dir = StaticSignerDirectory::new();
        dir.register("peer-a", key(11).verifying_key().to_bytes());
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_string()]),
            dir,
            ScopeBindingAuthorizer,
        );
        let hits = Arc::new(Mutex::new(0));
        let ledger = Arc::new(MemoryOperationLedger::new());
        let mut pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(AlwaysOk),
            ledger.clone(),
            Arc::new(MemoryOutboxJournal::new()),
        );
        pipeline.register_prepare(Arc::new(TracePrepare {
            id: HookId::new("trace").unwrap(),
            hits: hits.clone(),
        }));
        let adm = SyncAdmission::new(pipeline, Arc::new(Mutex::new(RevocationRegistry::new())));
        let storage = MemStorage::default();
        let shared = SharedEventStore::new(
            EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap(),
        );
        let op = OperationId::new("op-sync-ref").unwrap();
        let ctx = AdmissionContext::new(peer, TENANT_A, "admission:write").unwrap();

        let err = adm
            .admit_shared(&shared, op.clone(), &env, &ctx, 100)
            .unwrap_err();
        assert_eq!(err.stage(), "gate", "{name}");
        assert_eq!(err.class(), expected_class, "{name}");
        assert_eq!(*hits.lock().unwrap(), 0, "{name}: no hook ran");
        assert!(ledger.entry(&op).is_none(), "{name}: no ledger entry");
        assert!(
            shared
                .read(|s| Ok(s.event_by_id(&ev1.id)?))
                .unwrap()
                .is_none(),
            "{name}"
        );
    }
}
