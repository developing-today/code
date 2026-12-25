//! Integration oracle verifying that `admit_work_submission` denies when
//! the supplied `host` names a recorded `Journal` rather than an `ExecutionHost`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId,
    Scope,
};
use id_core::residency_inventory::{Inventory, ResourceKind, admit_work_submission};

struct TestVerifier {
    sig_ok: bool,
    revoked: bool,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, _: &Evidence) -> bool {
        self.sig_ok
    }

    fn revoked(&self, _: &Evidence) -> bool {
        self.revoked
    }
}

const OK: TestVerifier = TestVerifier {
    sig_ok: true,
    revoked: false,
};
const NOW: u64 = 50;

fn sample_policy() -> Policy {
    let mut p = Policy::new([String::from("root")]);
    for (plane, resources) in [
        (Plane::Storage, &["journal", "blobs", "backup"][..]),
        (Plane::Processing, &["host"][..]),
        (Plane::Metadata, &["telemetry"][..]),
    ] {
        p = p
            .allow(plane, &["eu"], resources)
            .trust_evidence_source(plane, "control-plane");
    }
    p
}

fn sample_evidence(plane: Plane, res: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: String::from("root"),
        resource: ResourceId(String::from(res)),
        plane,
        jurisdiction: Jurisdiction(String::from("eu")),
        source: String::from("control-plane"),
        expires_at,
        serial: String::from("1"),
        signature: Vec::new(),
    }
}

fn complete_inventory() -> Inventory {
    Inventory::new()
        .add_resource("journal", ResourceKind::Journal)
        .add_resource("blobs", ResourceKind::BlobStore)
        .add_resource("backup", ResourceKind::Backup)
        .add_resource("telemetry", ResourceKind::Telemetry)
        .add_resource("host", ResourceKind::ExecutionHost)
        .declare_absent(ResourceKind::Replica)
        .declare_absent(ResourceKind::Cache)
        .declare_absent(ResourceKind::Outbox)
        .add_evidence(sample_evidence(Plane::Storage, "journal", 100))
        .add_evidence(sample_evidence(Plane::Storage, "blobs", 100))
        .add_evidence(sample_evidence(Plane::Storage, "backup", 100))
        .add_evidence(sample_evidence(Plane::Metadata, "telemetry", 100))
        .add_evidence(sample_evidence(Plane::Processing, "host", 100))
}

#[test]
fn journal_resource_id_is_rejected_as_work_execution_host() {
    let inv = complete_inventory();
    let scope = Scope::Scoped(sample_policy());
    let journal = ResourceId(String::from("journal"));

    match admit_work_submission(&inv, &scope, &journal, NOW, &OK) {
        Decision::Deny(reasons) => {
            assert!(
                reasons.contains(&DenyReason::PlaneUnknown(Plane::Processing)),
                "got {reasons:?}"
            );
        }
        Decision::Allow => unreachable!("journal must not be accepted as execution host"),
    }
}
