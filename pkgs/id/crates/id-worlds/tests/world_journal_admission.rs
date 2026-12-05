//! World journal commit ingress through the fixed admission pipeline
//! (P-WR-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
};
use id_worlds::world::JournalEntry;
use id_worlds::world_store::{
    FileJournal, WORLD_JOURNAL_DOMAIN, WorldJournalAdmission, WorldJournalAdmissionOutcome,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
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
    Envelope::sign(body, payload, k).unwrap()
}

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WORLD_JOURNAL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct TraceReauth {
    trace: Arc<Mutex<Vec<String>>>,
    revoked: Mutex<bool>,
}

impl Reauthorizer for TraceReauth {
    fn policy_epoch(&self) -> u64 {
        3
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.trace.lock().unwrap().push("reauthorize".to_string());
        if *self.revoked.lock().unwrap() {
            Err(AdmissionRejection::Policy {
                problem: "revoked".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

struct TracePrepare {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for TracePrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/trace"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.trace
            .lock()
            .unwrap()
            .push(format!("prepare:{}", self.id.as_str()));
        PrepareDecision::Proceed
    }
}

struct TraceOutbox {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for TraceOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.trace
            .lock()
            .unwrap()
            .push("outbox:deliver".to_string());
        Ok(())
    }
}

struct Rig {
    admission: WorldJournalAdmission,
    reauth: Arc<TraceReauth>,
    ledger: Arc<MemoryOperationLedger>,
    trace: Arc<Mutex<Vec<String>>>,
}

fn rig() -> Rig {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let reauth = Arc::new(TraceReauth {
        trace: trace.clone(),
        revoked: Mutex::new(false),
    });
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        reauth.clone(),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(TracePrepare {
        id: HookId::new("a").unwrap(),
        trace: trace.clone(),
    }));
    pipeline.register_outbox(Arc::new(TraceOutbox {
        id: HookId::new("audit").unwrap(),
        trace: trace.clone(),
    }));
    Rig {
        admission: WorldJournalAdmission::new(pipeline),
        reauth,
        ledger,
        trace,
    }
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn sample_entry(participant_id: u64) -> JournalEntry {
    JournalEntry::Revoked {
        participant_id,
        by: None,
        revoked_at: None,
    }
}

#[test]
fn gate_refusals_never_append_to_file_journal() {
    let alice = key(11);
    let mallory = key(33);
    let e1 = serde_json::to_vec(&sample_entry(1)).unwrap();
    let e2 = serde_json::to_vec(&sample_entry(2)).unwrap();

    let mut forged = carrier(WORLD_JOURNAL_DOMAIN, "alice", &alice, TENANT_A, e1.clone());
    forged.signature[0] ^= 0xff;

    let mut tampered = carrier(WORLD_JOURNAL_DOMAIN, "alice", &alice, TENANT_A, e1.clone());
    tampered.payload = e2;

    let unknown = carrier(
        WORLD_JOURNAL_DOMAIN,
        "mallory",
        &mallory,
        TENANT_A,
        e1.clone(),
    );
    let wrong_tenant = carrier(WORLD_JOURNAL_DOMAIN, "alice", &alice, TENANT_B, e1.clone());
    let wrong_domain = carrier("id/other", "alice", &alice, TENANT_A, e1);
    let bad_json = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        b"bad".to_vec(),
    );

    let cases: [(&str, Envelope, &str, &'static str); 6] = [
        ("forged sig", forged, "alice", "bad_signature"),
        ("tampered payload", tampered, "alice", "payload"),
        ("unknown signer", unknown, "mallory", "signer_binding"),
        ("wrong tenant", wrong_tenant, "alice", "unauthorized"),
        ("wrong domain", wrong_domain, "alice", "malformed"),
        ("bad json", bad_json, "alice", "malformed"),
    ];

    for (name, env, principal, expected_class) in cases {
        let dir = tempfile::tempdir().unwrap();
        let jpath = dir.path().join("journal.jsonl");
        let (mut journal, initial) = FileJournal::open(&jpath, "world-1").unwrap();
        let initial_len = initial.len();
        let rig = rig();

        let err = rig
            .admission
            .admit_append(&mut journal, op("op-ref"), &env, &ctx(principal, TENANT_A))
            .unwrap_err();
        assert_eq!(err.stage(), "gate", "{name}");
        assert_eq!(err.class(), expected_class, "{name}");
        assert!(rig.trace.lock().unwrap().is_empty(), "{name}");
        assert!(rig.ledger.entry(&op("op-ref")).is_none(), "{name}");

        drop(journal);
        let (_reopened, entries) = FileJournal::open(&jpath, "world-1").unwrap();
        assert_eq!(entries.len(), initial_len, "{name}: nothing appended");
    }
}

#[test]
fn happy_path_replay_rebind_and_revocation_on_file_journal() {
    let dir = tempfile::tempdir().unwrap();
    let jpath = dir.path().join("journal.jsonl");
    let (mut journal, initial) = FileJournal::open(&jpath, "world-1").unwrap();
    let initial_len = initial.len();
    let rig = rig();

    let alice = key(11);
    let env1 = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&sample_entry(10)).unwrap(),
    );
    let env2 = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&sample_entry(20)).unwrap(),
    );

    *rig.reauth.revoked.lock().unwrap() = true;
    let err = rig
        .admission
        .admit_append(&mut journal, op("op-j1"), &env1, &ctx("alice", TENANT_A))
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "policy");
    rig.trace.lock().unwrap().clear();

    *rig.reauth.revoked.lock().unwrap() = false;
    let out = rig
        .admission
        .admit_append(&mut journal, op("op-j1"), &env1, &ctx("alice", TENANT_A))
        .unwrap();
    assert!(matches!(
        out,
        WorldJournalAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(
        *rig.trace.lock().unwrap(),
        ["prepare:a", "reauthorize", "outbox:deliver"]
    );

    let replay = rig
        .admission
        .admit_append(&mut journal, op("op-j1"), &env1, &ctx("alice", TENANT_A))
        .unwrap();
    assert!(matches!(
        replay,
        WorldJournalAdmissionOutcome::AlreadyCommitted { .. }
    ));

    let rebind = rig
        .admission
        .admit_append(&mut journal, op("op-j1"), &env2, &ctx("alice", TENANT_A))
        .unwrap_err();
    assert_eq!(rebind.class(), "replay");

    drop(journal);
    let (_reopened, entries) = FileJournal::open(&jpath, "world-1").unwrap();
    assert_eq!(entries.len(), initial_len + 1, "exactly one entry appended");
}
