//! Core `AdmissionPipeline` fail-closed durability, policy-epoch
//! monotonicity, and follow-up sink invariants (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, FilePolicyEpochSource, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, PipelineOutcome, PolicyEpochSource,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/invariants/test";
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

struct FollowUpPrepare {
    id: HookId,
    follow_up_op: OperationId,
    follow_up_env: Envelope,
}

impl PrepareHook for FollowUpPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/followup"
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        input
            .follow_ups
            .request(self.follow_up_op.clone(), self.follow_up_env.clone());
        PrepareDecision::Proceed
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn carrier(payload: &[u8]) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: DOMAIN.to_string(),
        context: TENANT_A.to_string(),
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
fn policy_epoch_source_is_strictly_monotone_and_fail_closed_on_corruption() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("policy-epoch");
    let source = FilePolicyEpochSource::new(&path);

    // Missing file fails closed on read until initialized.
    assert!(source.current_epoch().is_err());
    assert_eq!(source.advance_to(5).unwrap(), 5);
    assert_eq!(source.current_epoch().unwrap(), 5);

    // Non-advancing epochs (equal or lower) are refused.
    assert!(source.advance_to(5).is_err());
    assert!(source.advance_to(4).is_err());
    assert_eq!(source.advance_to(6).unwrap(), 6);

    // Corrupt record halts fail-closed and refuses overwrite.
    fs::write(&path, b"corrupt-epoch-bytes").unwrap();
    assert!(source.current_epoch().is_err());
    assert!(source.advance_to(99).is_err());
}

#[test]
fn corrupt_operation_ledger_halts_pipeline_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let ledger_path = dir.path().join("admission-ledger");
    fs::write(
        &ledger_path,
        b"not-valid-ledger-record
",
    )
    .unwrap();

    let pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(FileOperationLedger::new(&ledger_path)),
        Arc::new(FileOutboxJournal::new(dir.path().join("admission-outbox"))),
    );
    let env = carrier(b"hello");
    // The OperationLedger trait has no error channel (entry returns
    // Option, record returns ()), so production's documented
    // fail-closed behaviour for an untrustworthy ledger is to halt
    // via `ledger_fail_closed` rather than improvise state (see
    // crates/id-store/src/admission.rs). The oracle's intent — a
    // corrupt ledger halts the pipeline fail-closed and the commit
    // step never runs — is asserted against that panic.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pipeline.run(
            OperationId::new("op-corrupt").unwrap(),
            &env,
            &ctx(),
            |_| Ok(()),
        )
    }));
    let payload = outcome.expect_err("corrupt ledger must halt the pipeline fail-closed");
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or_default();
    assert!(
        message.contains("durable admission ledger"),
        "unexpected fail-closed panic: {message}"
    );
}

#[test]
fn prepare_hook_follow_ups_are_returned_without_inline_recursion() {
    let env1 = carrier(b"primary");
    let env2 = carrier(b"follow-up");
    let follow_op = OperationId::new("op-followup-child").unwrap();

    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(FollowUpPrepare {
        id: HookId::new("queue-child").unwrap(),
        follow_up_op: follow_op.clone(),
        follow_up_env: env2,
    }));

    let out = pipeline
        .run(
            OperationId::new("op-parent").unwrap(),
            &env1,
            &ctx(),
            |_| Ok(()),
        )
        .unwrap();
    let PipelineOutcome::Committed { follow_ups, .. } = out else {
        panic!("expected Committed");
    };
    assert_eq!(follow_ups.len(), 1);
    assert_eq!(follow_ups[0].operation_id, follow_op);
}

#[test]
fn lifecycle_rejection_labels_cover_lifecycle_owned_failures() {
    use id::admission::LifecycleRejection as R;

    let op = OperationId::new("op-1").unwrap();
    let hook = HookId::new("hook-1").unwrap();
    let cases = [
        (
            R::InvalidLabel {
                field: "operation_id",
                problem: "bad",
            },
            "input",
            "malformed",
        ),
        (
            R::Replay {
                operation_id: op.clone(),
                problem: "rebound".into(),
            },
            "replay",
            "replay",
        ),
        (
            R::ReentrantOperation { operation_id: op },
            "replay",
            "reentrant",
        ),
        (
            R::Vetoed {
                hook: hook.clone(),
                reason: "policy".into(),
            },
            "prepare",
            "vetoed",
        ),
        (
            R::HookContract {
                hook,
                problem: "over budget".into(),
            },
            "prepare",
            "hook_contract",
        ),
        (
            R::CommitFailed {
                problem: "store busy".into(),
            },
            "commit",
            "commit_failed",
        ),
        (
            R::OutboxUnavailable {
                problem: "unreadable journal".into(),
            },
            "outbox",
            "outbox_unavailable",
        ),
    ];

    for (rejection, stage, class) in cases {
        assert_eq!(
            (rejection.stage(), rejection.class()),
            (stage, class),
            "{rejection:?}"
        );
    }
}

#[test]
fn lifecycle_rejection_labels_preserve_gate_classes_at_both_stages() {
    use id::admission::LifecycleRejection;
    use id_core::signed_envelope::EnvelopeError;

    let cases = [
        (
            AdmissionRejection::InvalidContext {
                field: "principal",
                problem: "empty",
            },
            "malformed",
        ),
        (
            AdmissionRejection::Malformed(EnvelopeError::Field {
                field: "domain",
                problem: "missing",
            }),
            "malformed",
        ),
        (
            AdmissionRejection::Unsupported(EnvelopeError::UnsupportedVersion(99)),
            "unsupported",
        ),
        (
            AdmissionRejection::Payload(EnvelopeError::PayloadLength {
                declared: 10,
                actual: 4,
            }),
            "payload",
        ),
        (AdmissionRejection::BadSignature, "bad_signature"),
        (
            AdmissionRejection::SignerBinding {
                signer_id: "alice".into(),
                problem: "unknown signer",
            },
            "signer_binding",
        ),
        (
            AdmissionRejection::Unauthorized {
                problem: "tenant mismatch".into(),
            },
            "unauthorized",
        ),
        (
            AdmissionRejection::Policy {
                problem: "domain denied".into(),
            },
            "policy",
        ),
    ];

    for (cause, class) in cases {
        let stages = [
            (LifecycleRejection::Gate(cause.clone()), "gate"),
            (LifecycleRejection::Reauthorization(cause), "reauthorize"),
        ];
        for (rejection, stage) in stages {
            assert_eq!(
                (rejection.stage(), rejection.class()),
                (stage, class),
                "{rejection:?}"
            );
        }
    }
}
