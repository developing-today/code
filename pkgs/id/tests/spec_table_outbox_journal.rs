//! Spec-derived test table (#20793, batch 2): deterministic `OutboxJournal`
//! state transitions on fixed inputs for `MemoryOutboxJournal` and
//! `FileOutboxJournal` parity, stable event ID format, and read-path
//! fail-closed corruption handling (#20568).
//!
//! Contract source: `pkgs/id/crates/id-store/src/admission.rs`
//! - `PendingDelivery` & `OutboxJournal` (lines 558-632)
//! - `event_id_for` (lines 829-838): `<64-hex-digest>:<hook_id>`
//! - `AdmissionPipeline::retry_outbox` (lines 1355-1383)
//! - `FileOutboxJournal` & `outbox_parse_record` (lines 2113-2418)

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOutboxJournal, HookId, LifecycleRejection,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OutboxEvent, OutboxHook,
    OutboxJournal, PendingDelivery, PipelineOutcome, Reauthorizer,
};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT: &str = "tenant-a";

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_file(tag: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "id-spec-table-outbox-journal-{}-{tag}-{id}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir.join("outbox.log")
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn envelope(payload: Vec<u8>) -> Envelope {
    let key = signing_key(31);
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &key).unwrap()
}

fn context() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(31).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn sample_pending(event_id: &str, hook: &str, attempts: u32, last_error: &str) -> PendingDelivery {
    let env = envelope(b"outbox-payload".to_vec());
    let receipt = gate().admit(&env, &context()).unwrap();
    let hook_id = HookId::new(hook).unwrap();
    PendingDelivery {
        event_id: event_id.to_owned(),
        hook_id,
        event: OutboxEvent {
            event_id: event_id.to_owned(),
            operation_id: OperationId::new("op-outbox-1").unwrap(),
            envelope_id: receipt.envelope_id().clone(),
            receipt,
            annotations: vec![Annotation::new("ns/a", "k", b"val".to_vec()).unwrap()],
        },
        last_error: last_error.to_owned(),
        attempts,
    }
}

fn run_journal_table(journal: Arc<dyn OutboxJournal>, reopen: impl Fn() -> Arc<dyn OutboxJournal>) {
    // 1. Empty journal
    assert!(journal.pending().unwrap().is_empty());

    // 2. Clear on absent key is a no-op
    let hook_z = HookId::new("hook-z").unwrap();
    journal.clear("ev-missing", &hook_z);
    assert!(reopen().pending().unwrap().is_empty());

    // 3. Insert out of order; pending() returns stable (event_id, hook_id) BTree order
    journal.record_pending(sample_pending("ev-2", "hook-b", 1, "err-2b"));
    journal.record_pending(sample_pending("ev-1", "hook-b", 1, "err-1b"));
    journal.record_pending(sample_pending("ev-1", "hook-a", 1, "err-1a"));

    let ordered: Vec<(String, String, u32)> = reopen()
        .pending()
        .unwrap()
        .into_iter()
        .map(|p| (p.event_id, p.hook_id.as_str().to_owned(), p.attempts))
        .collect();
    assert_eq!(
        ordered,
        vec![
            ("ev-1".to_owned(), "hook-a".to_owned(), 1),
            ("ev-1".to_owned(), "hook-b".to_owned(), 1),
            ("ev-2".to_owned(), "hook-b".to_owned(), 1),
        ]
    );

    // 4. Updating existing (event_id, hook_id) replaces snapshot (last-record-wins, no duplicate)
    journal.record_pending(sample_pending("ev-1", "hook-a", 2, "err-1a-retry"));
    let after_update = reopen().pending().unwrap();
    assert_eq!(after_update.len(), 3);
    assert_eq!(after_update[0].attempts, 2);
    assert_eq!(after_update[0].last_error, "err-1a-retry");
    assert_eq!(after_update[0].event.annotations.len(), 1);

    // 5. Clearing removes entry and survives reopen without resurrection
    journal.clear("ev-1", &HookId::new("hook-a").unwrap());
    let after_clear: Vec<(String, String)> = reopen()
        .pending()
        .unwrap()
        .into_iter()
        .map(|p| (p.event_id, p.hook_id.as_str().to_owned()))
        .collect();
    assert_eq!(
        after_clear,
        vec![
            ("ev-1".to_owned(), "hook-b".to_owned()),
            ("ev-2".to_owned(), "hook-b".to_owned()),
        ]
    );

    // 6. Re-recording a previously cleared key makes it pending again
    journal.record_pending(sample_pending("ev-1", "hook-a", 3, "err-1a-again"));
    let after_readd = reopen().pending().unwrap();
    assert_eq!(after_readd.len(), 3);
    assert_eq!(after_readd[0].attempts, 3);
}

#[test]
fn spec_table_memory_and_file_outbox_journal_parity() {
    let mem = Arc::new(MemoryOutboxJournal::new());
    let mem_clone = mem.clone();
    run_journal_table(mem, move || mem_clone.clone());

    let path = temp_file("parity");
    let file_j = Arc::new(FileOutboxJournal::new(path.clone()));
    let p_clone = path.clone();
    run_journal_table(file_j, move || {
        Arc::new(FileOutboxJournal::new(p_clone.clone()))
    });
    let _ = fs::remove_dir_all(path.parent().unwrap());
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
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

struct FailNTimesOutbox {
    id: HookId,
    remaining_failures: Mutex<u32>,
    seen_event_ids: Mutex<Vec<String>>,
}

impl OutboxHook for FailNTimesOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }

    fn deliver(&self, event: &OutboxEvent) -> Result<(), String> {
        self.seen_event_ids
            .lock()
            .unwrap()
            .push(event.event_id.clone());
        let mut rem = self.remaining_failures.lock().unwrap();
        if *rem > 0 {
            *rem -= 1;
            Err(format!("fail-remaining-{}", *rem))
        } else {
            Ok(())
        }
    }
}

#[test]
fn spec_table_stable_event_id_format_and_retry_attempt_progression() {
    let journal = Arc::new(MemoryOutboxJournal::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        journal.clone(),
    );
    let hook = Arc::new(FailNTimesOutbox {
        id: HookId::new("webhook/primary").unwrap(),
        remaining_failures: Mutex::new(2),
        seen_event_ids: Mutex::new(Vec::new()),
    });
    pipeline.register_outbox(hook.clone());

    let env = envelope(b"stable-event-id-body".to_vec());
    let outcome = pipeline
        .run(
            OperationId::new("op-ev-1").unwrap(),
            &env,
            &context(),
            |_| Ok(()),
        )
        .unwrap();
    let expected_prefix: String = env
        .id(id_core::id_shape::HashProfile::RawBlake3_256)
        .unwrap()
        .content_id()
        .digest()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let expected_event_id = format!("{expected_prefix}:webhook/primary");

    match outcome {
        PipelineOutcome::Committed { pending_outbox, .. } => {
            assert_eq!(
                pending_outbox,
                vec![HookId::new("webhook/primary").unwrap()]
            );
        }
        other => panic!("expected Committed, got {other:?}"),
    }

    // Attempt 1 recorded
    let p1 = journal.pending().unwrap();
    assert_eq!(p1.len(), 1);
    assert_eq!(p1[0].event_id, expected_event_id);
    assert_eq!(p1[0].attempts, 1);

    // Retry 1 fails -> attempts increments to 2
    let still = pipeline.retry_outbox().unwrap();
    assert_eq!(still, vec![HookId::new("webhook/primary").unwrap()]);
    assert_eq!(journal.pending().unwrap()[0].attempts, 2);

    // Retry 2 succeeds -> cleared
    let done = pipeline.retry_outbox().unwrap();
    assert!(done.is_empty());
    assert!(journal.pending().unwrap().is_empty());
    assert_eq!(
        *hook.seen_event_ids.lock().unwrap(),
        vec![
            expected_event_id.clone(),
            expected_event_id.clone(),
            expected_event_id
        ]
    );
}

#[test]
fn spec_table_file_outbox_read_path_fail_closed_preserves_corrupt_bytes() {
    let cases: &[(&str, &str)] = &[
        ("bad_header", "adm-outbox-v9 kind=cleared evid=61 hook=62\n"),
        (
            "unknown_kind",
            "adm-outbox-v1 kind=mystery evid=61 hook=62\n",
        ),
        (
            "cleared_trailing_token",
            "adm-outbox-v1 kind=cleared evid=61 hook=62 extra=1\n",
        ),
        (
            "invalid_hook_id_space",
            "adm-outbox-v1 kind=cleared evid=61 hook=20\n",
        ),
        (
            "truncated_pending",
            "adm-outbox-v1 kind=pending evid=61 hook=62 op=63\n",
        ),
    ];

    for (name, content) in cases {
        let path = temp_file(name);
        fs::write(&path, content).unwrap();

        let journal = Arc::new(FileOutboxJournal::new(path.clone()));
        assert!(
            journal.pending().is_err(),
            "corrupt outbox case {name} must return Err on pending()"
        );

        let pipeline = AdmissionPipeline::new(
            gate(),
            Arc::new(AllowReauth),
            Arc::new(MemoryOperationLedger::new()),
            journal,
        );
        let err = pipeline
            .retry_outbox()
            .expect_err(&format!("case {name} must return OutboxUnavailable"));
        assert_eq!(err.stage(), "outbox", "case {name}");
        assert_eq!(err.class(), "outbox_unavailable", "case {name}");
        assert!(matches!(err, LifecycleRejection::OutboxUnavailable { .. }));

        // Corrupt bytes remain preserved verbatim for operator repair
        assert_eq!(fs::read_to_string(&path).unwrap(), *content, "case {name}");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
