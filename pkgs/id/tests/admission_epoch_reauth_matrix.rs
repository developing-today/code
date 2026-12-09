//! `DurableEpochReauthorizer` and `FilePolicyEpochSource` matrix oracles
//! (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, DurableEpochReauthorizer, FilePolicyEpochSource, MemoryOperationLedger,
    MemoryOutboxJournal, OperationId, PipelineOutcome, PolicyEpochSource, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/epoch-matrix/test";

struct ToggleReauth {
    deny: Arc<AtomicBool>,
}

impl Reauthorizer for ToggleReauth {
    fn policy_epoch(&self) -> u64 {
        0
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        if self.deny.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "denied by inner reauthorizer".to_string(),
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap()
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
fn uninitialized_epoch_fails_closed_and_advances_reflect_in_commits() {
    let dir = tempfile::tempdir().unwrap();
    let epoch_path = dir.path().join("policy-epoch");
    let deny = Arc::new(AtomicBool::new(false));
    let reauth = Arc::new(DurableEpochReauthorizer::new(
        FilePolicyEpochSource::new(&epoch_path),
        ToggleReauth { deny: deny.clone() },
    ));
    let p = AdmissionPipeline::new(
        gate(),
        reauth,
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );

    let commits = AtomicUsize::new(0);
    // Uninitialized epoch file must fail closed before commit.
    let err = p
        .run(
            OperationId::new("op-uninit").unwrap(),
            &carrier(b"a"),
            &ctx(),
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(commits.load(Ordering::SeqCst), 0);

    // Advance epoch across steps 1 -> 3 -> 10.
    let src = FilePolicyEpochSource::new(&epoch_path);
    for (idx, epoch) in [1u64, 3, 10].into_iter().enumerate() {
        src.advance_to(epoch).unwrap();
        let out = p
            .run(
                OperationId::new(format!("op-ep-{idx}")).unwrap(),
                &carrier(format!("payload-{idx}").as_bytes()),
                &ctx(),
                |_| Ok(()),
            )
            .unwrap();
        let PipelineOutcome::Committed { policy_epoch, .. } = out else {
            panic!("expected Committed");
        };
        assert_eq!(policy_epoch, epoch);
    }

    // Regression 10 -> 9 fails without corrupting recorded epoch 10.
    assert!(src.advance_to(9).is_err());
    assert_eq!(src.current_epoch().unwrap(), 10);

    // Inner reauthorizer denial still blocks commit at healthy epoch 10.
    deny.store(true, Ordering::SeqCst);
    let denied = p
        .run(
            OperationId::new("op-denied").unwrap(),
            &carrier(b"z"),
            &ctx(),
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(denied.stage(), "reauthorize");
    assert_eq!(denied.class(), "policy");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
}
