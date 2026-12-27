//! Commit-time reauthorization ordering oracle: proves reauthorization
//! always executes strictly after prepare hooks and before commit
//! (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/reauth-order/test";

struct RevokingPrepare {
    id: HookId,
    revoked: Arc<AtomicBool>,
    trace: Arc<Mutex<Vec<&'static str>>>,
}

impl PrepareHook for RevokingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/revoker"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.trace.lock().unwrap().push("prepare");
        // Flip revocation during prepare: commit-time reauthorization MUST see it.
        self.revoked.store(true, Ordering::SeqCst);
        PrepareDecision::Proceed
    }
}

struct FlagReauth {
    revoked: Arc<AtomicBool>,
    trace: Arc<Mutex<Vec<&'static str>>>,
}

impl Reauthorizer for FlagReauth {
    fn policy_epoch(&self) -> u64 {
        4
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.trace.lock().unwrap().push("reauthorize");
        if self.revoked.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked during prepare".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn carrier(payload: &[u8]) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: DOMAIN.to_string(),
        context: "tenant-a".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), &k).unwrap()
}

#[test]
fn policy_revocation_triggered_during_prepare_blocks_commit_at_reauthorize() {
    let revoked = Arc::new(AtomicBool::new(false));
    let trace = Arc::new(Mutex::new(Vec::new()));
    let mut p = AdmissionPipeline::new(
        gate(),
        Arc::new(FlagReauth {
            revoked: revoked.clone(),
            trace: trace.clone(),
        }),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    p.register_prepare(Arc::new(RevokingPrepare {
        id: HookId::new("flip").unwrap(),
        revoked,
        trace: trace.clone(),
    }));

    let commits = AtomicUsize::new(0);
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let err = p
        .run(
            OperationId::new("op-toctou").unwrap(),
            &carrier(b"hi"),
            &ctx,
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "policy");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    assert_eq!(*trace.lock().unwrap(), ["prepare", "reauthorize"]);
}
