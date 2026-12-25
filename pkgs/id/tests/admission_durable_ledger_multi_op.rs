//! Multi-operation `FileOperationLedger` restart persistence and rebind
//! oracle (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, OperationId, PipelineOutcome,
    Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/ledger-multi/test";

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
fn ten_committed_operations_persist_and_reject_rebind_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("admission-ledger");
    let outbox = dir.path().join("admission-outbox");
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();

    let mut pairs = Vec::new();
    {
        let p1 = AdmissionPipeline::new(
            gate(),
            Arc::new(AlwaysOk),
            Arc::new(FileOperationLedger::new(&ledger)),
            Arc::new(FileOutboxJournal::new(&outbox)),
        );
        for i in 0..10 {
            let op = OperationId::new(format!("op-ten-{i}")).unwrap();
            let env = carrier(format!("payload-{i}").as_bytes());
            let out = p1.run(op.clone(), &env, &ctx, |_| Ok(())).unwrap();
            let PipelineOutcome::Committed { receipt, .. } = out else {
                panic!("expected Committed");
            };
            pairs.push((op, env, receipt));
        }
    }

    let p2 = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(FileOperationLedger::new(&ledger)),
        Arc::new(FileOutboxJournal::new(&outbox)),
    );
    let rival = carrier(b"rival-payload");
    for (op, env, orig_receipt) in pairs {
        match p2.run(op.clone(), &env, &ctx, |_| Ok(())).unwrap() {
            PipelineOutcome::AlreadyCommitted { receipt } => {
                assert_eq!(receipt.envelope_id(), orig_receipt.envelope_id());
            }
            other => panic!("expected AlreadyCommitted, got {other:?}"),
        }
        assert_eq!(
            p2.run(op, &rival, &ctx, |_| Ok(())).unwrap_err().class(),
            "replay"
        );
    }
}
