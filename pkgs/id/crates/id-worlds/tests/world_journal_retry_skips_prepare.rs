//! Commit retry prepare-cursor resume oracle for `WorldJournalAdmission` (P-WR-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id_worlds::world::JournalEntry;
use id_worlds::world_store::{
    FileJournal, WORLD_JOURNAL_DOMAIN, WorldJournalAdmission, WorldJournalAdmissionOutcome,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn entry_payload(participant_id: u64) -> Vec<u8> {
    serde_json::to_vec(&JournalEntry::Revoked {
        participant_id,
        by: None,
        revoked_at: None,
    })
    .unwrap()
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: WORLD_JOURNAL_DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WORLD_JOURNAL_DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AlwaysAllow;
impl Reauthorizer for AlwaysAllow {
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

struct ToggleReauth {
    allow: Mutex<bool>,
}

impl Reauthorizer for ToggleReauth {
    fn policy_epoch(&self) -> u64 {
        2
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        if *self.allow.lock().unwrap() {
            Ok(())
        } else {
            Err(AdmissionRejection::Policy {
                problem: "temporarily denied".to_owned(),
            })
        }
    }
}

struct CountingPrepare {
    id: HookId,
    calls: Arc<AtomicUsize>,
}

impl PrepareHook for CountingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/count"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Annotate(vec![
            Annotation::new("ns/count", "once", b"yes".to_vec()).unwrap(),
        ])
    }
}

#[test]
fn retrying_after_reauth_denial_starts_fresh_and_reruns_prepare_hook() {
    let reauth = Arc::new(ToggleReauth {
        allow: Mutex::new(false),
    });
    let calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        reauth.clone(),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(CountingPrepare {
        id: HookId::new("prep-once").unwrap(),
        calls: calls.clone(),
    }));
    let admission = WorldJournalAdmission::new(pipeline);
    let alice = key(11);
    let env = carrier("alice", &alice, entry_payload(1));
    let dir = tempfile::tempdir().unwrap();
    let jpath = dir.path().join("journal.jsonl");
    let (mut journal, _initial) = FileJournal::open(&jpath, "world-1").unwrap();
    let err = admission
        .admit_append(&mut journal, op("op-skip-prep"), &env, &ctx("alice"))
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    *reauth.allow.lock().unwrap() = true;
    let outcome = admission
        .admit_append(&mut journal, op("op-skip-prep"), &env, &ctx("alice"))
        .unwrap();
    let WorldJournalAdmissionOutcome::Committed { annotations, .. } = outcome else {
        panic!("expected Committed outcome");
    };
    // Production contract: a retry after a reauthorization denial starts
    // the lifecycle fresh — prepare re-runs (calls 1 -> 2) — and the
    // rejected attempt's annotations are discarded, so the committed
    // outcome carries exactly one annotation, from the fresh attempt.
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(annotations.len(), 1);
}
