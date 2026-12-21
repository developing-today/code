//! Backup mesh upload/delete ingress through the fixed admission
//! pipeline (P-ING-06, issue #10192).
//!
//! Bypass & model oracle: verifies that `BackupAdmission` enforces the
//! mandatory ordering `carrier gate -> envelope gate -> replay ledger
//! -> prepare hooks -> reauthorize -> commit (BackupStore) -> outbox`
//! and that no carrier/gate refusal, replay conflict, policy
//! revocation, or stale-epoch commit failure leaks state into
//! `BackupStore` or fires outbox hooks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::backup::{
    BACKUP_DELETE_DOMAIN, BACKUP_UPLOAD_DOMAIN, BackupAdmission, BackupAdmissionOutcome,
    BackupStore, create_backup, delete_message, key_hash, sign_delete, sign_upload,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";
const PASSPHRASE: &[u8] = b"correct horse battery staple";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn valid_backup_blob(seed: u8) -> Vec<u8> {
    create_backup(PASSPHRASE, &[seed; 32]).unwrap().envelope
}

fn carrier_envelope(
    domain: &str,
    signer_id: &str,
    seed: u8,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let key = signing_key(seed);
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &key).unwrap()
}

fn context(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register("alice", signing_key(11).verifying_key().to_bytes());
    directory.register("bob", signing_key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([
            BACKUP_UPLOAD_DOMAIN.to_string(),
            BACKUP_DELETE_DOMAIN.to_string(),
        ]),
        directory,
        ScopeBindingAuthorizer,
    )
}

struct TraceReauthorizer {
    trace: Arc<Mutex<Vec<String>>>,
    revoked: Mutex<bool>,
}

impl Reauthorizer for TraceReauthorizer {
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
                problem: "signer revoked at current policy epoch".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

struct TracePrepareHook {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for TracePrepareHook {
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

struct TraceOutboxHook {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for TraceOutboxHook {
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
    admission: BackupAdmission,
    reauthorizer: Arc<TraceReauthorizer>,
    ledger: Arc<MemoryOperationLedger>,
    trace: Arc<Mutex<Vec<String>>>,
    store: BackupStore,
}

fn rig() -> Rig {
    let trace: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let reauthorizer = Arc::new(TraceReauthorizer {
        trace: trace.clone(),
        revoked: Mutex::new(false),
    });
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        reauthorizer.clone(),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(TracePrepareHook {
        id: HookId::new("a").unwrap(),
        trace: trace.clone(),
    }));
    pipeline.register_outbox(Arc::new(TraceOutboxHook {
        id: HookId::new("audit").unwrap(),
        trace: trace.clone(),
    }));
    Rig {
        admission: BackupAdmission::new(pipeline),
        reauthorizer,
        ledger,
        trace,
        store: BackupStore::new(),
    }
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

/// Every carrier and gate refusal class on backup upload fails at
/// stage `gate` before any hook runs, leaves no ledger entry, and
/// leaves `BackupStore` untouched.
#[test]
fn upload_gate_refusals_never_reach_hooks_or_store() {
    let alice_key = signing_key(11);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let blob = valid_backup_blob(11);
    let good_sig = sign_upload(&alice_key, &blob, 1).unwrap();

    let mut forged_outer =
        carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob.clone());
    forged_outer.signature[0] ^= 0xff;

    let mut tampered_payload =
        carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob.clone());
    tampered_payload.payload = valid_backup_blob(12);

    let unknown_signer =
        carrier_envelope(BACKUP_UPLOAD_DOMAIN, "mallory", 33, TENANT_A, blob.clone());
    let mallory_pub = signing_key(33).verifying_key().to_bytes();
    let mallory_sig = sign_upload(&signing_key(33), &blob, 1).unwrap();

    let wrong_tenant = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_B, blob.clone());
    let wrong_domain = carrier_envelope("id/other", "alice", 11, TENANT_A, blob.clone());
    let holder_mismatch = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "bob", 22, TENANT_A, blob.clone());
    let malformed_blob = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, vec![0; 16]);
    let good_outer = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob.clone());
    let mut forged_inner = good_sig;
    forged_inner[0] ^= 0xff;

    let cases: [(&str, Envelope, [u8; 32], [u8; 64], &str, &'static str); 8] = [
        (
            "forged outer signature",
            forged_outer,
            alice_pub,
            good_sig,
            "alice",
            "bad_signature",
        ),
        (
            "tampered outer payload",
            tampered_payload,
            alice_pub,
            good_sig,
            "alice",
            "bad_signature",
        ),
        (
            "unknown signer",
            unknown_signer,
            mallory_pub,
            mallory_sig,
            "mallory",
            "signer_binding",
        ),
        (
            "wrong tenant",
            wrong_tenant,
            alice_pub,
            good_sig,
            "alice",
            "unauthorized",
        ),
        (
            "wrong carrier domain",
            wrong_domain,
            alice_pub,
            good_sig,
            "alice",
            "malformed",
        ),
        (
            "envelope signer is not backup key holder",
            holder_mismatch,
            alice_pub,
            good_sig,
            "bob",
            "signer_binding",
        ),
        (
            "malformed backup envelope",
            malformed_blob,
            alice_pub,
            good_sig,
            "alice",
            "malformed",
        ),
        (
            "forged inner backup signature",
            good_outer,
            alice_pub,
            forged_inner,
            "alice",
            "bad_signature",
        ),
    ];

    for (name, envelope, pub_key, sig, principal, expected_class) in cases {
        let mut rig = rig();
        let err = rig
            .admission
            .admit_upload(
                &mut rig.store,
                op("op-upload-refused"),
                &envelope,
                &pub_key,
                1,
                &sig,
                &context(principal, TENANT_A),
                1000,
            )
            .unwrap_err();
        assert_eq!(err.stage(), "gate", "{name}");
        assert_eq!(err.class(), expected_class, "{name}");
        assert!(rig.trace.lock().unwrap().is_empty(), "{name}: no hook ran");
        assert!(
            rig.store.record(&pub_key).is_none(),
            "{name}: nothing stored"
        );
        assert!(
            rig.ledger.entry(&op("op-upload-refused")).is_none(),
            "{name}: no ledger entry"
        );
    }
}

/// Happy-path upload runs the mandatory hook trace and stores the
/// encrypted backup record; replaying the same operation resolves as
/// `AlreadyCommitted` while rebinding the operation ID fails as a
/// replay conflict.
#[test]
fn upload_happy_path_replay_and_rebind() {
    let mut rig = rig();
    let alice_key = signing_key(11);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let blob1 = valid_backup_blob(11);
    let sig1 = sign_upload(&alice_key, &blob1, 1).unwrap();
    let env1 = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob1.clone());

    let outcome = rig
        .admission
        .admit_upload(
            &mut rig.store,
            op("op-up-1"),
            &env1,
            &alice_pub,
            1,
            &sig1,
            &context("alice", TENANT_A),
            1000,
        )
        .unwrap();
    let BackupAdmissionOutcome::Committed {
        policy_epoch,
        pending_outbox,
        result,
        ..
    } = outcome
    else {
        panic!("expected Committed upload");
    };
    assert_eq!(policy_epoch, 3);
    assert!(pending_outbox.is_empty());
    assert_eq!(result.epoch, 1);
    assert_eq!(
        *rig.trace.lock().unwrap(),
        ["prepare:a", "reauthorize", "outbox:deliver"]
    );
    assert_eq!(
        rig.store.record(&alice_pub).unwrap().envelope(),
        blob1.as_slice()
    );

    // Exact replay resolves as AlreadyCommitted without re-running hooks.
    let replayed = rig
        .admission
        .admit_upload(
            &mut rig.store,
            op("op-up-1"),
            &env1,
            &alice_pub,
            1,
            &sig1,
            &context("alice", TENANT_A),
            2000,
        )
        .unwrap();
    assert!(matches!(
        replayed,
        BackupAdmissionOutcome::AlreadyCommitted { .. }
    ));
    assert_eq!(rig.trace.lock().unwrap().len(), 3);

    // Rebinding the same OperationId to a different envelope is rejected.
    let blob2 = valid_backup_blob(12);
    let sig2 = sign_upload(&alice_key, &blob2, 2).unwrap();
    let env2 = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob2);
    let err = rig
        .admission
        .admit_upload(
            &mut rig.store,
            op("op-up-1"),
            &env2,
            &alice_pub,
            2,
            &sig2,
            &context("alice", TENANT_A),
            3000,
        )
        .unwrap_err();
    assert_eq!(err.class(), "replay");
}

/// Revoked policy blocks both upload and delete at reauthorization
/// and leaves `BackupStore` unchanged; clearing revocation lets both
/// operations commit cleanly.
#[test]
fn revoked_policy_blocks_upload_and_delete_until_restored() {
    let mut rig = rig();
    let alice_key = signing_key(11);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let blob = valid_backup_blob(11);
    let up_sig = sign_upload(&alice_key, &blob, 1).unwrap();
    let up_env = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob);

    *rig.reauthorizer.revoked.lock().unwrap() = true;
    let err = rig
        .admission
        .admit_upload(
            &mut rig.store,
            op("op-rev-up"),
            &up_env,
            &alice_pub,
            1,
            &up_sig,
            &context("alice", TENANT_A),
            1000,
        )
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "policy");
    assert!(rig.store.record(&alice_pub).is_none());

    *rig.reauthorizer.revoked.lock().unwrap() = false;
    assert!(matches!(
        rig.admission
            .admit_upload(
                &mut rig.store,
                op("op-rev-up"),
                &up_env,
                &alice_pub,
                1,
                &up_sig,
                &context("alice", TENANT_A),
                1000,
            )
            .unwrap(),
        BackupAdmissionOutcome::Committed { .. }
    ));

    let del_payload = delete_message(&key_hash(&alice_pub), 1);
    let del_sig = sign_delete(&alice_key, 1);
    let del_env = carrier_envelope(BACKUP_DELETE_DOMAIN, "alice", 11, TENANT_A, del_payload);

    *rig.reauthorizer.revoked.lock().unwrap() = true;
    let err = rig
        .admission
        .admit_delete(
            &mut rig.store,
            op("op-rev-del"),
            &del_env,
            &alice_pub,
            1,
            &del_sig,
            &context("alice", TENANT_A),
        )
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "policy");
    assert!(rig.store.record(&alice_pub).is_some());

    *rig.reauthorizer.revoked.lock().unwrap() = false;
    let deleted = rig
        .admission
        .admit_delete(
            &mut rig.store,
            op("op-rev-del"),
            &del_env,
            &alice_pub,
            1,
            &del_sig,
            &context("alice", TENANT_A),
        )
        .unwrap();
    let BackupAdmissionOutcome::Committed { result, .. } = deleted else {
        panic!("expected Committed delete");
    };
    assert_eq!(result.final_epoch, 1);
    assert!(rig.store.record(&alice_pub).is_none());
    assert!(rig.store.tombstone(&alice_pub).is_some());
}

/// Delete gate refusals (wrong domain, wrong delete payload, forged
/// inner delete signature, wrong tenant) fail before hooks and leave
/// a live backup intact; stale-epoch uploads fail at commit without
/// firing outbox hooks.
#[test]
fn delete_gate_refusals_and_stale_epoch_commit_isolation() {
    let mut rig = rig();
    let alice_key = signing_key(11);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let blob = valid_backup_blob(11);
    let sig2 = sign_upload(&alice_key, &blob, 2).unwrap();
    let env2 = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob.clone());
    rig.admission
        .admit_upload(
            &mut rig.store,
            op("op-seed"),
            &env2,
            &alice_pub,
            2,
            &sig2,
            &context("alice", TENANT_A),
            1000,
        )
        .unwrap();
    rig.trace.lock().unwrap().clear();

    // Stale epoch (1 <= 2) passes carrier/gate but fails at commit; outbox must not fire.
    let sig1 = sign_upload(&alice_key, &blob, 1).unwrap();
    let env1 = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob);
    let stale_err = rig
        .admission
        .admit_upload(
            &mut rig.store,
            op("op-stale"),
            &env1,
            &alice_pub,
            1,
            &sig1,
            &context("alice", TENANT_A),
            2000,
        )
        .unwrap_err();
    assert_eq!(stale_err.stage(), "commit");
    assert_eq!(
        *rig.trace.lock().unwrap(),
        ["prepare:a", "reauthorize"],
        "outbox must not fire on failed commit"
    );
    assert_eq!(rig.store.record(&alice_pub).unwrap().epoch(), 2);
    rig.trace.lock().unwrap().clear();

    // Delete refusals never reach hooks or delete the live backup.
    let del_payload = delete_message(&key_hash(&alice_pub), 2);
    let del_sig = sign_delete(&alice_key, 2);
    let mut bad_del_sig = del_sig;
    bad_del_sig[0] ^= 0xff;

    let wrong_domain = carrier_envelope("id/other", "alice", 11, TENANT_A, del_payload.clone());
    let wrong_payload = carrier_envelope(
        BACKUP_DELETE_DOMAIN,
        "alice",
        11,
        TENANT_A,
        delete_message(&key_hash(&alice_pub), 99),
    );
    let wrong_tenant = carrier_envelope(
        BACKUP_DELETE_DOMAIN,
        "alice",
        11,
        TENANT_B,
        del_payload.clone(),
    );
    let good_del_env = carrier_envelope(BACKUP_DELETE_DOMAIN, "alice", 11, TENANT_A, del_payload);

    for (name, env, sig, expected_class) in [
        ("wrong domain", wrong_domain, del_sig, "malformed"),
        ("wrong delete payload", wrong_payload, del_sig, "malformed"),
        (
            "forged inner delete sig",
            good_del_env,
            bad_del_sig,
            "bad_signature",
        ),
        ("wrong tenant", wrong_tenant, del_sig, "unauthorized"),
    ] {
        let err = rig
            .admission
            .admit_delete(
                &mut rig.store,
                op("op-del-refused"),
                &env,
                &alice_pub,
                2,
                &sig,
                &context("alice", TENANT_A),
            )
            .unwrap_err();
        assert_eq!(err.stage(), "gate", "{name}");
        assert_eq!(err.class(), expected_class, "{name}");
        assert!(rig.trace.lock().unwrap().is_empty(), "{name}: no hook ran");
        assert!(
            rig.store.record(&alice_pub).is_some(),
            "{name}: live backup preserved"
        );
    }
}
